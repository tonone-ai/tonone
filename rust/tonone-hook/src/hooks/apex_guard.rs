//! apex-guard: port of team/apex/hooks/apex-guard.js (PreToolUse; Bash, Edit,
//! MultiEdit, Write, NotebookEdit). Opt-in advisory guard armed by
//! `.claude/tonone-guard.json`. Prints a PreToolUse decision JSON (ask/deny) or
//! nothing; always exit 0. Every error path fails open.
//!
//! Behaviour parity with the JS hook, quirks included. No regex crate: `rx` is a
//! small backtracking matcher (same leftmost, greedy/lazy, lookahead semantics as
//! JS for the constructs used). The pattern strings below are copied from the JS
//! `re.source` values. Equivalence is checked by the unit tests (random corpus vs
//! the JS module) and by tests/parity_apex_guard.rs (fixtures through the binary).
//!
//! Not ported (not reachable from hooks.json): `--check`, `--status`, the 3s stdin
//! timeout. Known gaps vs JS are listed in the T2 report: >4M-unit stdin is
//! processed here (JS skips it), non-ISO `armed_at` strings, `armed_at` without a
//! zone is read as UTC (JS: local time), lone-surrogate / invalid UTF-8 / >128
//! nesting inputs are unparseable here (JS parses them).

use crate::event::emit;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::Write;

const STATE_REL: &str = ".claude/tonone-guard.json";
const MAX_WALK: usize = 20;
const MAX_STATE_BYTES: u64 = 64 * 1024;
const MAX_CONFIG_BYTES: u64 = 1024 * 1024;
const MAX_AGE_MS: i64 = 24 * 60 * 60 * 1000;

// ── Backtracking regex (JS semantics, no captures/backrefs) ──────────────────

mod rx {
    use std::cell::Cell;
    use std::time::Instant;

    thread_local! {
        static DEADLINE: Cell<Option<Instant>> = const { Cell::new(None) };
        static EXPIRED: Cell<bool> = const { Cell::new(false) };
    }

    /// Time budget for matching on this thread. After it passes, every match
    /// returns false at once and `expired()` is true. The caller must fail closed.
    pub fn set_deadline(d: Option<Instant>) {
        DEADLINE.with(|c| c.set(d));
        EXPIRED.with(|c| c.set(false));
    }

    pub fn expired() -> bool {
        EXPIRED.with(|c| c.get())
    }

    #[derive(Clone, Copy)]
    enum Item {
        Range(char, char),
        Digit,
        NotDigit,
        Word,
        NotWord,
        Space,
        NotSpace,
    }

    enum Node {
        Char(char),
        Any,
        Class(Vec<Item>, bool),
        Seq(Vec<Node>),
        Alt(Vec<Node>),
        Rep { n: Box<Node>, min: u8, max_one: bool, greedy: bool },
        Bol,
        Eol,
        WordB,
        Look { n: Box<Node>, neg: bool },
    }

    #[derive(Clone)]
    enum Inst {
        Char(char),
        Any,
        Class(usize),
        Bol,
        Eol,
        WordB,
        Look(bool, usize),
        Split(usize, usize),
        Jmp(usize),
        Match,
    }

    /// JS `\s`: WhiteSpace + LineTerminator.
    pub fn is_space(c: char) -> bool {
        matches!(
            c,
            '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}'
                | '\u{2000}'..='\u{200a}'
                | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
        )
    }
    fn is_word(c: char) -> bool {
        c.is_ascii_alphanumeric() || c == '_'
    }

    struct Parser<'a> {
        p: &'a [char],
        i: usize,
    }

    impl Parser<'_> {
        fn peek(&self) -> Option<char> {
            self.p.get(self.i).copied()
        }
        fn alt(&mut self) -> Node {
            let mut branches = vec![self.seq()];
            while self.peek() == Some('|') {
                self.i += 1;
                branches.push(self.seq());
            }
            if branches.len() == 1 { branches.pop().unwrap() } else { Node::Alt(branches) }
        }
        fn seq(&mut self) -> Node {
            let mut v = Vec::new();
            while let Some(c) = self.peek() {
                if c == '|' || c == ')' {
                    break;
                }
                let atom = self.atom();
                v.push(self.quant(atom));
            }
            Node::Seq(v)
        }
        fn quant(&mut self, atom: Node) -> Node {
            let (min, max_one) = match self.peek() {
                Some('*') => (0, false),
                Some('+') => (1, false),
                Some('?') => (0, true),
                _ => return atom,
            };
            self.i += 1;
            let greedy = if self.peek() == Some('?') {
                self.i += 1;
                false
            } else {
                true
            };
            Node::Rep { n: Box::new(atom), min, max_one, greedy }
        }
        fn escape_class(c: char) -> Option<Item> {
            Some(match c {
                'd' => Item::Digit,
                'D' => Item::NotDigit,
                'w' => Item::Word,
                'W' => Item::NotWord,
                's' => Item::Space,
                'S' => Item::NotSpace,
                _ => return None,
            })
        }
        fn escape_char(c: char) -> char {
            match c {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                'f' => '\u{c}',
                'v' => '\u{b}',
                '0' => '\0',
                o => o,
            }
        }
        fn atom(&mut self) -> Node {
            let c = self.peek().unwrap();
            self.i += 1;
            match c {
                '(' => {
                    let mut look = None;
                    if self.peek() == Some('?') {
                        self.i += 1;
                        match self.peek() {
                            Some(':') => {}
                            Some('=') => look = Some(false),
                            Some('!') => look = Some(true),
                            other => panic!("unsupported group {other:?}"),
                        }
                        self.i += 1;
                    }
                    let inner = self.alt();
                    assert_eq!(self.peek(), Some(')'), "unclosed group");
                    self.i += 1;
                    match look {
                        Some(neg) => Node::Look { n: Box::new(inner), neg },
                        None => inner,
                    }
                }
                '[' => self.class(),
                '.' => Node::Any,
                '^' => Node::Bol,
                '$' => Node::Eol,
                '\\' => {
                    let e = self.peek().expect("dangling escape");
                    self.i += 1;
                    if e == 'b' {
                        Node::WordB
                    } else if let Some(it) = Self::escape_class(e) {
                        Node::Class(vec![it], false)
                    } else {
                        Node::Char(Self::escape_char(e))
                    }
                }
                o => Node::Char(o),
            }
        }
        fn class(&mut self) -> Node {
            let neg = if self.peek() == Some('^') {
                self.i += 1;
                true
            } else {
                false
            };
            let mut items = Vec::new();
            loop {
                let c = self.peek().expect("unclosed class");
                self.i += 1;
                if c == ']' {
                    break;
                }
                let lo = if c == '\\' {
                    let e = self.peek().expect("dangling escape");
                    self.i += 1;
                    if let Some(it) = Self::escape_class(e) {
                        items.push(it);
                        continue;
                    }
                    if e == 'b' { '\u{8}' } else { Self::escape_char(e) }
                } else {
                    c
                };
                if self.peek() == Some('-') && self.p.get(self.i + 1).is_some_and(|&n| n != ']') {
                    self.i += 1;
                    let h = self.peek().unwrap();
                    self.i += 1;
                    let hi = if h == '\\' {
                        let e = self.peek().expect("dangling escape");
                        self.i += 1;
                        Self::escape_char(e)
                    } else {
                        h
                    };
                    items.push(Item::Range(lo, hi));
                } else {
                    items.push(Item::Range(lo, lo));
                }
            }
            Node::Class(items, neg)
        }
    }

    pub struct Regex {
        insts: Vec<Inst>,
        classes: Vec<(Vec<Item>, bool)>,
        icase: bool,
        first: Option<Vec<usize>>,
        anchored: bool,
    }

    impl Regex {
        pub fn new(pattern: &str, icase: bool) -> Regex {
            let chars: Vec<char> = pattern.chars().collect();
            let mut p = Parser { p: &chars, i: 0 };
            let node = p.alt();
            assert_eq!(p.i, chars.len(), "trailing pattern text in {pattern}");
            let mut re = Regex { insts: Vec::new(), classes: Vec::new(), icase, first: None, anchored: false };
            re.emit(&node);
            re.insts.push(Inst::Match);
            re.anchored = matches!(re.insts[0], Inst::Bol);
            re.first = re.compute_first();
            re
        }

        fn emit(&mut self, n: &Node) {
            match n {
                Node::Char(c) => {
                    let c = if self.icase { c.to_ascii_lowercase() } else { *c };
                    self.insts.push(Inst::Char(c));
                }
                Node::Any => self.insts.push(Inst::Any),
                Node::Class(items, neg) => {
                    self.classes.push((items.clone(), *neg));
                    self.insts.push(Inst::Class(self.classes.len() - 1));
                }
                Node::Bol => self.insts.push(Inst::Bol),
                Node::Eol => self.insts.push(Inst::Eol),
                Node::WordB => self.insts.push(Inst::WordB),
                Node::Seq(v) => v.iter().for_each(|x| self.emit(x)),
                Node::Alt(v) => {
                    let mut jmps = Vec::new();
                    for (k, x) in v.iter().enumerate() {
                        if k + 1 < v.len() {
                            let split = self.insts.len();
                            self.insts.push(Inst::Split(0, 0));
                            self.emit(x);
                            jmps.push(self.insts.len());
                            self.insts.push(Inst::Jmp(0));
                            let next = self.insts.len();
                            self.insts[split] = Inst::Split(split + 1, next);
                        } else {
                            self.emit(x);
                        }
                    }
                    let end = self.insts.len();
                    for j in jmps {
                        self.insts[j] = Inst::Jmp(end);
                    }
                }
                Node::Rep { n, min, max_one, greedy } => {
                    let l = self.insts.len();
                    if *max_one {
                        self.insts.push(Inst::Split(0, 0));
                        self.emit(n);
                        let end = self.insts.len();
                        self.insts[l] = if *greedy { Inst::Split(l + 1, end) } else { Inst::Split(end, l + 1) };
                    } else if *min == 0 {
                        self.insts.push(Inst::Split(0, 0));
                        self.emit(n);
                        self.insts.push(Inst::Jmp(l));
                        let end = self.insts.len();
                        self.insts[l] = if *greedy { Inst::Split(l + 1, end) } else { Inst::Split(end, l + 1) };
                    } else {
                        self.emit(n);
                        let s = self.insts.len();
                        self.insts.push(Inst::Split(0, 0));
                        let end = self.insts.len();
                        self.insts[s] = if *greedy { Inst::Split(l, end) } else { Inst::Split(end, l) };
                    }
                }
                Node::Look { n, neg } => {
                    let l = self.insts.len();
                    self.insts.push(Inst::Look(*neg, 0));
                    self.emit(n);
                    self.insts.push(Inst::Match);
                    self.insts[l] = Inst::Look(*neg, self.insts.len());
                }
            }
        }

        /// First-consuming instructions; None when the pattern can match empty.
        fn compute_first(&self) -> Option<Vec<usize>> {
            let mut seen = vec![false; self.insts.len() + 1];
            let mut stack = vec![0usize];
            let mut out = Vec::new();
            while let Some(pc) = stack.pop() {
                if seen[pc] {
                    continue;
                }
                seen[pc] = true;
                match &self.insts[pc] {
                    Inst::Match => return None,
                    Inst::Char(_) | Inst::Any | Inst::Class(_) => out.push(pc),
                    Inst::Bol | Inst::Eol | Inst::WordB => stack.push(pc + 1),
                    Inst::Split(a, b) => {
                        stack.push(*a);
                        stack.push(*b);
                    }
                    Inst::Jmp(a) => stack.push(*a),
                    Inst::Look(_, next) => stack.push(*next),
                }
            }
            Some(out)
        }

        fn item_match(it: &Item, c: char) -> bool {
            match *it {
                Item::Range(lo, hi) => lo <= c && c <= hi,
                Item::Digit => c.is_ascii_digit(),
                Item::NotDigit => !c.is_ascii_digit(),
                Item::Word => is_word(c),
                Item::NotWord => !is_word(c),
                Item::Space => is_space(c),
                Item::NotSpace => !is_space(c),
            }
        }

        fn class_match(&self, idx: usize, c: char) -> bool {
            let (items, neg) = &self.classes[idx];
            let mut m = items.iter().any(|i| Self::item_match(i, c));
            if !m && self.icase && c.is_ascii_alphabetic() {
                let sw = if c.is_ascii_lowercase() { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() };
                m = items.iter().any(|i| Self::item_match(i, sw));
            }
            m != *neg
        }

        fn consume_match(&self, pc: usize, c: char) -> bool {
            match &self.insts[pc] {
                Inst::Char(p) => {
                    if self.icase { c.to_ascii_lowercase() == *p } else { c == *p }
                }
                Inst::Any => !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}'),
                Inst::Class(i) => self.class_match(*i, c),
                _ => false,
            }
        }

        fn run(&self, t: &[char], pc0: usize, pos0: usize) -> bool {
            if expired() {
                return false;
            }
            let mut stack: Vec<(usize, usize)> = Vec::new();
            let (mut pc, mut pos) = (pc0, pos0);
            let mut steps: u32 = 0;
            loop {
                steps = steps.wrapping_add(1);
                if steps & 0x3FFF == 0
                    && DEADLINE.with(|c| c.get()).is_some_and(|d| Instant::now() >= d)
                {
                    EXPIRED.with(|c| c.set(true));
                    return false;
                }
                let ok = match &self.insts[pc] {
                    Inst::Match => return true,
                    Inst::Char(_) | Inst::Any | Inst::Class(_) => {
                        if pos < t.len() && self.consume_match(pc, t[pos]) {
                            pos += 1;
                            pc += 1;
                            true
                        } else {
                            false
                        }
                    }
                    Inst::Bol => {
                        pc += 1;
                        pos == 0
                    }
                    Inst::Eol => {
                        pc += 1;
                        pos == t.len()
                    }
                    Inst::WordB => {
                        let a = pos > 0 && is_word(t[pos - 1]);
                        let b = pos < t.len() && is_word(t[pos]);
                        pc += 1;
                        a != b
                    }
                    Inst::Split(a, b) => {
                        stack.push((*b, pos));
                        pc = *a;
                        true
                    }
                    Inst::Jmp(a) => {
                        pc = *a;
                        true
                    }
                    Inst::Look(neg, next) => {
                        let m = self.run(t, pc + 1, pos);
                        if m != *neg {
                            pc = *next;
                            true
                        } else {
                            false
                        }
                    }
                };
                if !ok {
                    match stack.pop() {
                        Some((p, q)) => {
                            pc = p;
                            pos = q;
                        }
                        None => return false,
                    }
                }
            }
        }

        /// Unanchored search (JS `re.test`).
        pub fn is_match(&self, t: &[char]) -> bool {
            let last = if self.anchored { 0 } else { t.len() };
            for start in 0..=last {
                if expired() {
                    return false;
                }
                if let Some(first) = &self.first
                    && (start >= t.len() || !first.iter().any(|&pc| self.consume_match(pc, t[start])))
                {
                    continue;
                }
                if self.run(t, 0, start) {
                    return true;
                }
            }
            false
        }

        pub fn test(&self, s: &str) -> bool {
            let t: Vec<char> = s.chars().collect();
            self.is_match(&t)
        }
    }
}
use rx::{is_space, Regex};

// ── Rules (data; pattern strings are the JS `re.source`) ─────────────────────

struct Spec {
    id: &'static str,
    decision: &'static str,
    re: &'static str,
    icase: bool,
    unless: Option<&'static str>,
    reason: &'static str,
}
struct Sig {
    re: &'static str,
    icase: bool,
    label: &'static str,
}
struct Family {
    id: &'static str,
    file: &'static str,
    added: &'static [Sig],
    removed: &'static [Sig],
}

const RULES: &[Spec] = &[
    Spec { id: "forkbomb", decision: "deny", re: r##":\s*\(\s*\)\s*\{\s*:\s*\|\s*:\s*&\s*\}\s*;\s*:"##, icase: false, unless: None, reason: "fork bomb" },
    Spec { id: "mkfs-disk", decision: "deny", re: r##"\bmkfs\S*[^;&|\n]*\s\/dev\/(?:sd|hd|vd|nvme|r?disk)"##, icase: false, unless: None, reason: "mkfs on a physical disk device" },
    Spec { id: "dd-disk", decision: "deny", re: r##"\bdd\b[^;&|\n]*\bof=\/dev\/(?:sd|hd|vd|nvme|r?disk)"##, icase: false, unless: None, reason: "dd writing to a physical disk device" },
    Spec { id: "git-no-verify", decision: "ask", re: r##"^(?:[^"'\\]|\\.|"(?:\\.|[^"\\])*"|'[^']*')*?(?:^|[;&|(\n])\s*(?:(?:[A-Za-z_]\w*=\S*|env|sudo|command|nohup|time)\s+)*git\s+(?:-[cC]\s+(?:"[^"]*"|'[^']*'|\S+)\s+|--[\w-]+(?:=\S+)?\s+|-[pP]\s+)*(?:commit|push|merge|am|rebase|pull)(?=\s)(?:[^"'\n;&|]|"(?:\\.|[^"\\])*"|'[^']*')*\s--no-verify(?![\w=-])"##, icase: false, unless: None, reason: "git --no-verify skips the repo's hooks. Fix what the hook reports; bypass only if the user asked for it" },
    Spec { id: "git-commit-n", decision: "ask", re: r##"^(?:[^"'\\]|\\.|"(?:\\.|[^"\\])*"|'[^']*')*?(?:^|[;&|(\n])\s*(?:(?:[A-Za-z_]\w*=\S*|env|sudo|command|nohup|time)\s+)*git\s+(?:-[cC]\s+(?:"[^"]*"|'[^']*'|\S+)\s+|--[\w-]+(?:=\S+)?\s+|-[pP]\s+)*commit(?=\s)(?:[^"'\n;&|]|"(?:\\.|[^"\\])*"|'[^']*')*\s-[apqvseioz]*n(?=[a-zA-Z]*(?:\s|$|[;&|)]))"##, icase: false, unless: None, reason: "git commit -n is --no-verify and skips the pre-commit hooks. Fix what the hook reports; bypass only if the user asked for it" },
    Spec { id: "git-hookspath", decision: "ask", re: r##"^(?:[^"'\\]|\\.|"(?:\\.|[^"\\])*"|'[^']*')*?(?:^|[;&|(\n])\s*(?:(?:[A-Za-z_]\w*=\S*|env|sudo|command|nohup|time)\s+)*git\s+(?:[^"'\n;&|]|"(?:\\.|[^"\\])*"|'[^']*')*core\.hookspath"##, icase: true, unless: Some(r##"\s--(?:get|get-all|get-regexp|unset|unset-all|list)(?![\w-])"##), reason: "overriding core.hooksPath redirects or disables git hooks. Confirm this is meant to enable hooks, not skip them" },
    Spec { id: "git-hook-skip-env", decision: "ask", re: r##"^(?:[^"'\\]|\\.|"(?:\\.|[^"\\])*"|'[^']*')*?(?:^|[;&|(\n])\s*(?:export\s+(?:HUSKY=0(?![\w.])|HUSKY_SKIP_HOOKS=\S+|SKIP=\S+)|(?:[A-Za-z_]\w*=\S*\s+)*(?:HUSKY=0(?![\w.])|HUSKY_SKIP_HOOKS=\S+|SKIP=\S+)\s+(?:[A-Za-z_]\w*=\S*\s+)*git\s)"##, icase: false, unless: None, reason: "HUSKY=0 / HUSKY_SKIP_HOOKS / SKIP= disables git hooks for this command. Fix what the hook reports; bypass only if the user asked for it" },
    Spec { id: "git-force-push", decision: "ask", re: r##"\bgit\s+(?:-\S+\s+)*push\b[^;&|\n]*?\s(?:--force(?![-\w])|-[a-zA-Z]*f[a-zA-Z]*)(?=\s|$)"##, icase: false, unless: None, reason: "git push --force rewrites remote history (use --force-with-lease)" },
    Spec { id: "git-reset-hard", decision: "ask", re: r##"\bgit\s+(?:-\S+\s+)*reset\b[^;&|\n]*\s--hard\b"##, icase: false, unless: None, reason: "git reset --hard discards uncommitted work" },
    Spec { id: "git-clean", decision: "ask", re: r##"\bgit\s+(?:-\S+\s+)*clean\b[^;&|\n]*\s(?:-[a-zA-Z]*f|--force)"##, icase: false, unless: Some(r##"\s(?:-[a-zA-Z]*n|--dry-run)\b"##), reason: "git clean -f deletes untracked files permanently" },
    Spec { id: "git-mass-discard", decision: "ask", re: r##"\bgit\s+(?:-\S+\s+)*(?:checkout\s+(?:--\s+)?|restore\s+(?:[^;&|\n]*\s)?)\.(?=\s|$|[;&|])"##, icase: false, unless: Some(r##"\s--staged\b(?![^;&|\n]*(?:--worktree|\s-W\b))"##), reason: "mass discard of working-tree changes" },
    Spec { id: "git-branch-D", decision: "ask", re: r##"\bgit\s+(?:-\S+\s+)*branch\b[^;&|\n]*\s-[a-zA-Z]*D"##, icase: false, unless: None, reason: "git branch -D force-deletes an unmerged branch" },
    Spec { id: "sql-drop", decision: "ask", re: r##"\bdrop\s+(?:table|database|schema)\b"##, icase: true, unless: None, reason: "SQL DROP" },
    Spec { id: "sql-truncate", decision: "ask", re: r##"\btruncate\s+table\b"##, icase: true, unless: None, reason: "SQL TRUNCATE" },
    Spec { id: "sql-truncate-bare", decision: "ask", re: r##"\bTRUNCATE\s+["'`\w]"##, icase: false, unless: None, reason: "SQL TRUNCATE" },
    Spec { id: "sql-delete-all", decision: "ask", re: r##"\bdelete\s+from\s+[\w."`[\]]+(?=\s*(?:;|["')]|$))"##, icase: true, unless: None, reason: "SQL DELETE FROM without WHERE" },
    Spec { id: "kubectl-delete", decision: "ask", re: r##"\bkubectl\b[^;&|\n]*\sdelete\b"##, icase: false, unless: None, reason: "kubectl delete removes cluster resources" },
    Spec { id: "terraform-destroy", decision: "ask", re: r##"\b(?:terraform|tofu)\s+(?:-\S+\s+)*destroy\b"##, icase: false, unless: None, reason: "terraform destroy tears down infrastructure" },
    Spec { id: "docker-prune", decision: "ask", re: r##"\bdocker\s+(?:system\s+prune|volume\s+(?:rm|prune))\b"##, icase: false, unless: None, reason: "docker prune / volume rm deletes data" },
    Spec { id: "chmod-777-recursive", decision: "ask", re: r##"\bchmod\b(?=[^;&|\n]*\s(?:-[a-zA-Z]*R|--recursive)(?:\s|$))(?=[^;&|\n]*\b0?777\b)"##, icase: false, unless: None, reason: "recursive chmod 777" },
    Spec { id: "dd-dev", decision: "ask", re: r##"\bdd\b[^;&|\n]*\bof=\/dev\/(?!null\b|zero\b|stdout\b|stderr\b|fd\/)"##, icase: false, unless: None, reason: "dd writing to a device" },
    Spec { id: "mkfs", decision: "ask", re: r##"(?:^|[\s;&|])(?:\/\S*\/)?mkfs(?:\.\w+)?(?=\s|$)"##, icase: false, unless: None, reason: "mkfs formats a filesystem" },
];

const FAMILIES: &[Family] = &[
    Family { id: "eslint", file: r##"^(?:\.eslintrc(?:\.\w+)?|eslint\.config(?:\.[\w-]+)*\.[cm]?[jt]s)$"##, added: &[Sig { re: r##"["'][@\w/-]+["']\s*:\s*(?:["']off["']|0)(?![\w.])"##, icase: false, label: "rule set to off" }, Sig { re: r##"["'][@\w/-]+["']\s*:\s*\[\s*(?:["']off["']|0)(?![\w.])"##, icase: false, label: "rule set to off" }, Sig { re: r##"\b(?:ignores|ignorePatterns)["']?\s*:"##, icase: false, label: "new ignore list" }, Sig { re: r##"\breportUnusedDisableDirectives\s*:\s*(?:false|["']off["']|0)"##, icase: false, label: "disable-directive check off" }], removed: &[] },
    Family { id: "eslintignore", file: r##"^\.eslintignore$"##, added: &[Sig { re: r##"^[^#\s]"##, icase: false, label: "new ignored path" }], removed: &[] },
    Family { id: "tsconfig", file: r##"^tsconfig(?:\.[\w-]+)*\.json$"##, added: &[Sig { re: r##"["'](?:strict|noImplicitAny|strictNullChecks|strictFunctionTypes|strictBindCallApply|strictPropertyInitialization|noImplicitThis|useUnknownInCatchVariables|alwaysStrict|noUncheckedIndexedAccess|noImplicitReturns|noUnusedLocals|noUnusedParameters|exactOptionalPropertyTypes|noFallthroughCasesInSwitch|noImplicitOverride)["']\s*:\s*false\b"##, icase: false, label: "strictness flag set to false" }], removed: &[Sig { re: r##"["'](?:strict|noImplicitAny|strictNullChecks|strictFunctionTypes|strictBindCallApply|strictPropertyInitialization|noImplicitThis|useUnknownInCatchVariables|alwaysStrict|noUncheckedIndexedAccess|noImplicitReturns|noUnusedLocals|noUnusedParameters|exactOptionalPropertyTypes|noFallthroughCasesInSwitch|noImplicitOverride)["']\s*:\s*true\b"##, icase: false, label: "strictness flag removed" }] },
    Family { id: "biome", file: r##"^\.?biome\.jsonc?$"##, added: &[Sig { re: r##":\s*["']off["']"##, icase: false, label: "rule set to off" }, Sig { re: r##"["']level["']\s*:\s*["']off["']"##, icase: false, label: "rule set to off" }, Sig { re: r##"["']ignore["']\s*:"##, icase: false, label: "new ignore list" }, Sig { re: r##"^\s*["']!"##, icase: false, label: "negated include pattern" }], removed: &[] },
    Family { id: "ruff", file: r##"^(?:\.?ruff\.toml|pyproject\.toml)$"##, added: &[Sig { re: r##"^\s*(?:extend-)?(?:per-file-)?ignores?\s*="##, icase: false, label: "new ignore list" }, Sig { re: r##"^\s*extend-per-file-ignores\s*="##, icase: false, label: "new ignore list" }, Sig { re: r##"^\s*\[(?:tool\.ruff\.(?:lint\.)?)?per-file-ignores\]"##, icase: false, label: "new ignore list" }, Sig { re: r##"^\s*(?:ignore_errors|ignore_missing_imports)\s*=\s*true\b"##, icase: true, label: "type errors ignored" }, Sig { re: r##"^\s*(?:strict|disallow_untyped_defs|check_untyped_defs)\s*=\s*false\b"##, icase: true, label: "type strictness off" }], removed: &[] },
];

const ARTIFACT_DIRS: &[&str] =
    &["node_modules", "dist", "build", ".next", "target", "__pycache__", ".cache", "coverage"];
const CATASTROPHIC_TARGETS: &[&str] = &[
    "/", "/*", "~", "~/", "~/*", "$HOME", "$HOME/", "$HOME/*", "${HOME}", "${HOME}/", "${HOME}/*",
];
const WRAPPERS: &[&str] = &["sudo", "command", "env", "time", "nohup", "builtin"];

// ── JS-compatible helpers ────────────────────────────────────────────────────

/// JS Number::toString(10).
fn num_to_js(f: f64) -> String {
    if f.is_nan() {
        return "NaN".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if f == 0.0 {
        return "0".into();
    }
    let sign = if f < 0.0 { "-" } else { "" };
    let e = format!("{:e}", f.abs());
    let (mant, exp) = e.split_once('e').unwrap();
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let k = digits.len() as i32;
    let n = exp.parse::<i32>().unwrap() + 1;
    let body = if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let x = n - 1;
        let xs = format!("{}{}", if x < 0 { "-" } else { "+" }, x.abs());
        if k == 1 { format!("{digits}e{xs}") } else { format!("{}.{}e{xs}", &digits[..1], &digits[1..]) }
    };
    format!("{sign}{body}")
}

/// JS String(v) for a JSON value.
fn js_to_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => num_to_js(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(|x| if x.is_null() { String::new() } else { js_to_string(x) })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

fn get<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    v.as_object().and_then(|o| o.get(k))
}
/// `input.tool_input.<k>` (tool_input falsy or non-object: undefined).
fn ti_get<'a>(input: &'a Value, k: &str) -> Option<&'a Value> {
    get(input, "tool_input").and_then(|t| get(t, k))
}
fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}
fn as_str(v: Option<&Value>) -> Option<&str> {
    match v {
        Some(Value::String(s)) => Some(s),
        _ => None,
    }
}
/// `typeof x === "string" && x` -> the string.
fn nonempty_str(v: Option<&Value>) -> Option<&str> {
    as_str(v).filter(|s| !s.is_empty())
}
/// `x || ""` then String(x).
fn or_empty_js(v: Option<&Value>) -> String {
    if truthy(v) { js_to_string(v.unwrap()) } else { String::new() }
}

// posix path helpers (node path semantics)
fn normalize(p: &str) -> String {
    if p.is_empty() {
        return ".".into();
    }
    let abs = p.starts_with('/');
    let trailing = p.ends_with('/');
    let mut out: Vec<&str> = Vec::new();
    for seg in p.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if out.last().is_some_and(|l| *l != "..") {
                    out.pop();
                } else if !abs {
                    out.push("..");
                }
            }
            s => out.push(s),
        }
    }
    let mut r = out.join("/");
    if r.is_empty() && !abs {
        r = ".".into();
    }
    if !r.is_empty() && trailing {
        r.push('/');
    }
    if abs { format!("/{r}") } else { r }
}
fn join2(a: &str, b: &str) -> String {
    match (a.is_empty(), b.is_empty()) {
        (true, true) => ".".into(),
        (_, true) => normalize(a),
        (true, _) => normalize(b),
        _ => normalize(&format!("{a}/{b}")),
    }
}
fn process_cwd() -> Option<String> {
    std::env::current_dir().ok().map(|p| p.to_string_lossy().into_owned())
}
/// path.resolve(base, p): right-to-left until absolute, falling back to process cwd.
fn resolve2(base: &str, p: &str) -> Option<String> {
    let mut acc = String::new();
    let mut abs = false;
    for seg in [p, base] {
        if seg.is_empty() {
            continue;
        }
        acc = format!("{seg}/{acc}");
        if seg.starts_with('/') {
            abs = true;
            break;
        }
    }
    if !abs {
        acc = format!("{}/{acc}", process_cwd()?);
    }
    let n = normalize(&acc);
    let n = n.trim_end_matches('/');
    Some(if n.is_empty() { "/".into() } else { n.to_string() })
}
fn resolve1(a: &str) -> Option<String> {
    resolve2("", a)
}
fn basename(p: &str) -> String {
    p.trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string()
}
fn dirname(p: &str) -> String {
    match p.rfind('/') {
        None => ".".into(),
        Some(0) => "/".into(),
        Some(i) => p[..i].to_string(),
    }
}

// civil time
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}
fn iso_now(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let rem = ms.rem_euclid(86_400_000);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3_600_000,
        rem / 60_000 % 60,
        rem / 1000 % 60,
        rem % 1000
    )
}
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Date.parse for the ISO-8601 forms (`toISOString`, `date -u +%FT%TZ`, date-only).
/// Anything else is None (JS may accept legacy formats). No zone => UTC (JS: local).
fn parse_iso_ms(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    let digits = |i: usize, n: usize| -> Option<i64> {
        if i + n > b.len() {
            return None;
        }
        let mut v = 0i64;
        for k in 0..n {
            if !b[i + k].is_ascii_digit() {
                return None;
            }
            v = v * 10 + (b[i + k] - b'0') as i64;
        }
        Some(v)
    };
    let (year, mut i) = if matches!(b.first(), Some(b'+') | Some(b'-')) {
        let y = digits(1, 6)?;
        if b[0] == b'-' && y == 0 {
            return None;
        }
        (if b[0] == b'-' { -y } else { y }, 7)
    } else {
        (digits(0, 4)?, 4)
    };
    let (mut mo, mut d) = (1, 1);
    if b.get(i) == Some(&b'-') {
        mo = digits(i + 1, 2)?;
        i += 3;
        if !(1..=12).contains(&mo) {
            return None;
        }
        if b.get(i) == Some(&b'-') {
            d = digits(i + 1, 2)?;
            i += 3;
            if !(1..=31).contains(&d) {
                return None;
            }
        }
    }
    let (mut h, mut mi, mut sec, mut ms, mut off) = (0, 0, 0, 0, 0i64);
    if b.get(i) == Some(&b'T') {
        h = digits(i + 1, 2)?;
        if b.get(i + 3) != Some(&b':') {
            return None;
        }
        mi = digits(i + 4, 2)?;
        i += 6;
        if b.get(i) == Some(&b':') {
            sec = digits(i + 1, 2)?;
            i += 3;
            if b.get(i) == Some(&b'.') {
                let st = i + 1;
                let mut j = st;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                if j == st {
                    return None;
                }
                ms = (0..3).fold(0, |v, k| v * 10 + if st + k < j { (b[st + k] - b'0') as i64 } else { 0 });
                i = j;
            }
        }
        if h > 24 || mi > 59 || sec > 59 || (h == 24 && (mi | sec | ms) != 0) {
            return None;
        }
        match b.get(i) {
            Some(b'Z') => i += 1,
            Some(&sg) if sg == b'+' || sg == b'-' => {
                let oh = digits(i + 1, 2)?;
                if b.get(i + 3) != Some(&b':') {
                    return None;
                }
                let om = digits(i + 4, 2)?;
                if oh > 23 || om > 59 {
                    return None;
                }
                off = (if sg == b'+' { 1 } else { -1 }) * (oh * 60 + om);
                i += 6;
            }
            _ => {}
        }
    }
    if i != b.len() {
        return None;
    }
    let days = days_from_civil(year, mo, 1) + (d - 1);
    let t = (((days * 24 + h) * 60 + mi) * 60 + sec) * 1000 + ms - off * 60_000;
    if t.abs() > 8_640_000_000_000_000 { None } else { Some(t) }
}

// ── Order-preserving JSON (for the session-bind rewrite) ─────────────────────

enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

struct JParser<'a> {
    b: &'a [u8],
    s: &'a str,
    i: usize,
}

impl JParser<'_> {
    fn ws(&mut self) {
        while matches!(self.b.get(self.i), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }
    fn lit(&mut self, w: &str) -> Option<()> {
        if self.s[self.i..].starts_with(w) {
            self.i += w.len();
            Some(())
        } else {
            None
        }
    }
    fn value(&mut self, depth: usize) -> Option<J> {
        if depth > 5000 {
            return None;
        }
        self.ws();
        match *self.b.get(self.i)? {
            b'n' => self.lit("null").map(|_| J::Null),
            b't' => self.lit("true").map(|_| J::Bool(true)),
            b'f' => self.lit("false").map(|_| J::Bool(false)),
            b'"' => self.string().map(J::Str),
            b'[' => {
                self.i += 1;
                let mut v = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Some(J::Arr(v));
                }
                loop {
                    v.push(self.value(depth + 1)?);
                    self.ws();
                    match self.b.get(self.i)? {
                        b',' => self.i += 1,
                        b']' => {
                            self.i += 1;
                            return Some(J::Arr(v));
                        }
                        _ => return None,
                    }
                }
            }
            b'{' => {
                self.i += 1;
                let mut v: Vec<(String, J)> = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Some(J::Obj(v));
                }
                loop {
                    self.ws();
                    if self.b.get(self.i) != Some(&b'"') {
                        return None;
                    }
                    let k = self.string()?;
                    self.ws();
                    if self.b.get(self.i) != Some(&b':') {
                        return None;
                    }
                    self.i += 1;
                    let val = self.value(depth + 1)?;
                    if let Some(slot) = v.iter_mut().find(|(kk, _)| *kk == k) {
                        slot.1 = val; // duplicate key: last value, first position
                    } else {
                        v.push((k, val));
                    }
                    self.ws();
                    match self.b.get(self.i)? {
                        b',' => self.i += 1,
                        b'}' => {
                            self.i += 1;
                            return Some(J::Obj(order_keys(v)));
                        }
                        _ => return None,
                    }
                }
            }
            b'-' | b'0'..=b'9' => self.number(),
            _ => None,
        }
    }
    fn number(&mut self) -> Option<J> {
        let st = self.i;
        if self.b.get(self.i) == Some(&b'-') {
            self.i += 1;
        }
        match self.b.get(self.i)? {
            b'0' => self.i += 1,
            b'1'..=b'9' => {
                while self.b.get(self.i).is_some_and(|c| c.is_ascii_digit()) {
                    self.i += 1;
                }
            }
            _ => return None,
        }
        if self.b.get(self.i) == Some(&b'.') {
            self.i += 1;
            let d = self.i;
            while self.b.get(self.i).is_some_and(|c| c.is_ascii_digit()) {
                self.i += 1;
            }
            if self.i == d {
                return None;
            }
        }
        if matches!(self.b.get(self.i), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.b.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            let d = self.i;
            while self.b.get(self.i).is_some_and(|c| c.is_ascii_digit()) {
                self.i += 1;
            }
            if self.i == d {
                return None;
            }
        }
        self.s[st..self.i].parse::<f64>().ok().map(J::Num)
    }
    fn hex4(&mut self) -> Option<u32> {
        let h = self.s.get(self.i..self.i + 4)?;
        if !h.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        self.i += 4;
        u32::from_str_radix(h, 16).ok()
    }
    fn string(&mut self) -> Option<String> {
        self.i += 1; // opening quote
        let mut out = String::new();
        loop {
            let c = self.s[self.i..].chars().next()?;
            self.i += c.len_utf8();
            match c {
                '"' => return Some(out),
                '\\' => {
                    let e = *self.b.get(self.i)?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hi = self.hex4()?;
                            if (0xD800..0xDC00).contains(&hi) && self.s[self.i..].starts_with("\\u") {
                                let save = self.i;
                                self.i += 2;
                                match self.hex4() {
                                    Some(lo) if (0xDC00..0xE000).contains(&lo) => {
                                        let cp = 0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00);
                                        out.push(char::from_u32(cp)?);
                                        continue;
                                    }
                                    _ => self.i = save,
                                }
                            }
                            out.push(char::from_u32(hi).unwrap_or('\u{fffd}')); // lone surrogate: gap
                        }
                        _ => return None,
                    }
                }
                c if (c as u32) < 0x20 => return None,
                c => out.push(c),
            }
        }
    }
}

/// JS object key order: array-index keys ascending first, then insertion order.
fn order_keys(v: Vec<(String, J)>) -> Vec<(String, J)> {
    let idx = |k: &str| -> Option<u64> {
        let ok = !k.is_empty() && k.bytes().all(|c| c.is_ascii_digit()) && (k == "0" || !k.starts_with('0'));
        k.parse::<u64>().ok().filter(|n| ok && *n < 4_294_967_295)
    };
    let (mut ints, rest): (Vec<_>, Vec<_>) = v.into_iter().partition(|(k, _)| idx(k).is_some());
    ints.sort_by_key(|(k, _)| idx(k).unwrap());
    ints.extend(rest);
    ints
}

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

/// JSON.stringify(v, null, 2)
fn pretty(j: &J, level: usize, out: &mut String) {
    match j {
        J::Null => out.push_str("null"),
        J::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        J::Num(n) => out.push_str(&if n.is_finite() { num_to_js(*n) } else { "null".into() }),
        J::Str(s) => out.push_str(&json_str(s)),
        J::Arr(v) if v.is_empty() => out.push_str("[]"),
        J::Obj(v) if v.is_empty() => out.push_str("{}"),
        J::Arr(v) => {
            out.push_str("[\n");
            for (n, x) in v.iter().enumerate() {
                out.push_str(&"  ".repeat(level + 1));
                pretty(x, level + 1, out);
                out.push_str(if n + 1 < v.len() { ",\n" } else { "\n" });
            }
            out.push_str(&"  ".repeat(level));
            out.push(']');
        }
        J::Obj(v) => {
            out.push_str("{\n");
            for (n, (k, x)) in v.iter().enumerate() {
                out.push_str(&"  ".repeat(level + 1));
                out.push_str(&json_str(k));
                out.push_str(": ");
                pretty(x, level + 1, out);
                out.push_str(if n + 1 < v.len() { ",\n" } else { "\n" });
            }
            out.push_str(&"  ".repeat(level));
            out.push('}');
        }
    }
}

fn parse_j(text: &str) -> Option<J> {
    let mut p = JParser { b: text.as_bytes(), s: text, i: 0 };
    let v = p.value(0)?;
    p.ws();
    if p.i == text.len() { Some(v) } else { None }
}

// ── Command checks ───────────────────────────────────────────────────────────

#[derive(Debug, PartialEq)]
struct Finding {
    decision: &'static str,
    id: String,
    reason: String,
}

struct Compiled {
    spec: &'static Spec,
    re: Regex,
    unless: Option<Regex>,
}

fn compile_rules() -> Vec<Compiled> {
    RULES
        .iter()
        .map(|s| Compiled {
            spec: s,
            re: Regex::new(s.re, s.icase),
            unless: s.unless.map(|u| Regex::new(u, false)),
        })
        .collect()
}

fn unquote(tok: &str) -> &str {
    tok.trim_start_matches(['"', '\'']).trim_end_matches(['"', '\''])
}

fn split_segments(cmd: &str) -> Vec<&str> {
    // JS: command.split(/&&|\|\||[;\n|&]/)
    let b = cmd.as_bytes();
    let mut out = Vec::new();
    let (mut start, mut i) = (0, 0);
    while i < b.len() {
        let two = i + 1 < b.len() && ((b[i] == b'&' && b[i + 1] == b'&') || (b[i] == b'|' && b[i + 1] == b'|'));
        if two {
            out.push(&cmd[start..i]);
            i += 2;
            start = i;
        } else if matches!(b[i], b';' | b'\n' | b'|' | b'&') {
            out.push(&cmd[start..i]);
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    out.push(&cmd[start..]);
    out
}

fn is_assignment(t: &str) -> bool {
    let mut it = t.chars();
    match it.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    for c in it {
        if c == '=' {
            return true;
        }
        if !(c.is_ascii_alphanumeric() || c == '_') {
            return false;
        }
    }
    false
}

/// `/^-[a-zA-Z]*[rR]/`
fn short_recursive(t: &str) -> bool {
    let Some(rest) = t.strip_prefix('-') else { return false };
    for c in rest.chars() {
        if c == 'r' || c == 'R' {
            return true;
        }
        if !c.is_ascii_alphabetic() {
            return false;
        }
    }
    false
}

fn check_rm(command: &str) -> Vec<Finding> {
    let mut findings = Vec::new();
    for seg in split_segments(command) {
        let toks: Vec<&str> = seg.split(is_space).filter(|s| !s.is_empty()).map(unquote).collect();
        let mut i = 0;
        while i < toks.len() && (WRAPPERS.contains(&toks[i]) || is_assignment(toks[i])) {
            i += 1;
        }
        if i >= toks.len() {
            continue;
        }
        let tok = toks[i];
        let bin = basename(tok.strip_prefix('\\').unwrap_or(tok));
        if bin != "rm" {
            continue;
        }
        let mut recursive = false;
        let mut targets: Vec<&str> = Vec::new();
        let mut end_of_opts = false;
        for t in &toks[i + 1..] {
            if !end_of_opts && *t == "--" {
                end_of_opts = true;
            } else if !end_of_opts && t.starts_with('-') {
                if *t == "--recursive" || short_recursive(t) {
                    recursive = true;
                }
            } else {
                targets.push(t);
            }
        }
        if !recursive {
            continue;
        }
        if targets.iter().any(|t| CATASTROPHIC_TARGETS.contains(t)) {
            findings.push(Finding {
                decision: "deny",
                id: "rm-catastrophic".into(),
                reason: "recursive rm of / or home directory".into(),
            });
            continue;
        }
        let all_artifacts = !targets.is_empty()
            && targets.iter().all(|t| {
                if t.contains(['*', '$', '`', '?', '[']) {
                    return false;
                }
                let stripped = t.trim_end_matches('/');
                let base = stripped.rsplit('/').next().unwrap_or("");
                ARTIFACT_DIRS.contains(&base) && stripped != format!("/{base}")
            });
        if !all_artifacts {
            let shown = targets.join(" ");
            findings.push(Finding {
                decision: "ask",
                id: "rm-recursive".into(),
                reason: format!("recursive rm of {}", if shown.is_empty() { "(no target parsed)" } else { &shown }),
            });
        }
    }
    findings
}

/// The hook timeout is 5s and a timed-out hook is non-blocking, so scanning must
/// finish well inside it. The JS engine (V8) is ~8x faster on pathological
/// commands; when ours runs out of budget it fails CLOSED (ask) rather than
/// letting the command through unexamined. Findings made before that stay.
/// Debug builds (tests only, never shipped) are ~20x slower, so they get a budget
/// that never trips and parity with the JS oracle stays exact.
const SCAN_BUDGET: std::time::Duration = if cfg!(debug_assertions) {
    std::time::Duration::from_secs(120)
} else {
    std::time::Duration::from_millis(3500)
};

fn check_command(command: &str) -> Vec<Finding> {
    check_command_within(command, SCAN_BUDGET)
}

fn check_command_within(command: &str, budget: std::time::Duration) -> Vec<Finding> {
    let chars: Vec<char> = command.chars().collect();
    let mut findings = Vec::new();
    rx::set_deadline(Some(std::time::Instant::now() + budget));
    for r in compile_rules() {
        if r.re.is_match(&chars) && !r.unless.as_ref().is_some_and(|u| u.is_match(&chars)) {
            findings.push(Finding { decision: r.spec.decision, id: r.spec.id.into(), reason: r.spec.reason.into() });
        }
    }
    let expired = rx::expired();
    rx::set_deadline(None);
    if expired {
        findings.push(Finding {
            decision: "ask",
            id: "scan-budget-exceeded".into(),
            reason: "command too large or complex to scan in time; review it before running".into(),
        });
    }
    findings.extend(check_rm(command));
    findings
}

// ── Config loosening ─────────────────────────────────────────────────────────

fn norm_lines(text: &str) -> Vec<String> {
    text.split('\n')
        .map(|x| {
            let t = x.trim_matches(is_space);
            t.strip_suffix(',').unwrap_or(t).to_string()
        })
        .collect()
}

fn changed_lines(prev: &str, next: &str) -> Vec<String> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for l in norm_lines(prev) {
        *counts.entry(l).or_insert(0) += 1;
    }
    let mut out = Vec::new();
    for l in norm_lines(next) {
        let n = counts.get(&l).copied().unwrap_or(0);
        if n > 0 {
            counts.insert(l, n - 1);
        } else if !l.is_empty() {
            out.push(l);
        }
    }
    out
}

fn loosen_signals(fam: &Family, prev: &str, next: &str) -> Vec<&'static str> {
    let mut found: Vec<&'static str> = Vec::new();
    let mut add = |label: &'static str| {
        if !found.contains(&label) {
            found.push(label);
        }
    };
    let added = changed_lines(prev, next);
    for sig in fam.added {
        let re = Regex::new(sig.re, sig.icase);
        if added.iter().any(|l| re.test(l)) {
            add(sig.label);
        }
    }
    if !fam.removed.is_empty() {
        let removed = changed_lines(next, prev);
        for sig in fam.removed {
            let re = Regex::new(sig.re, sig.icase);
            if removed.iter().any(|l| re.test(l)) {
                add(sig.label);
            }
        }
    }
    found
}

struct Decision {
    decision: &'static str,
    reason: String,
    rules: Vec<String>,
}

fn input_cwd(input: &Value) -> Option<String> {
    match nonempty_str(get(input, "cwd")) {
        Some(c) => Some(c.to_string()),
        None => process_cwd(),
    }
}

fn check_config_loosening(input: &Value) -> Option<Decision> {
    let raw = nonempty_str(ti_get(input, "file_path"))?;
    let base = basename(raw);
    let fam = FAMILIES.iter().find(|f| Regex::new(f.file, true).test(&base))?;
    let tool = as_str(get(input, "tool_name"));
    let mut pairs: Vec<(String, String)> = Vec::new();
    match tool {
        Some("Edit") => {
            if let Some(n) = as_str(ti_get(input, "new_string")) {
                pairs.push((or_empty_js(ti_get(input, "old_string")), n.to_string()));
            }
        }
        Some("MultiEdit") => {
            if let Some(Value::Array(edits)) = ti_get(input, "edits") {
                for e in edits {
                    if let Some(n) = as_str(get(e, "new_string")) {
                        pairs.push((or_empty_js(get(e, "old_string")), n.to_string()));
                    }
                }
            }
        }
        Some("Write") => {
            let content = as_str(ti_get(input, "content"))?;
            let cwd = input_cwd(input)?;
            let file = resolve2(&cwd, raw)?;
            let md = fs::metadata(&file).ok()?; // missing file: first write allowed
            if !md.is_file() || md.len() > MAX_CONFIG_BYTES {
                return None;
            }
            let prev = String::from_utf8_lossy(&fs::read(&file).ok()?).into_owned();
            pairs.push((prev, content.to_string()));
        }
        _ => {}
    }
    let mut labels: Vec<&'static str> = Vec::new();
    for (prev, next) in &pairs {
        for l in loosen_signals(fam, prev, next) {
            if !labels.contains(&l) {
                labels.push(l);
            }
        }
    }
    if labels.is_empty() {
        return None;
    }
    Some(Decision {
        decision: "ask",
        reason: format!(
            "{base}: {}. A failing check means fix the code, not the config. Confirm only if the user asked to loosen it",
            labels.join(", ")
        ),
        rules: vec![format!("config-loosen-{}", fam.id)],
    })
}

// ── Paths / freeze ───────────────────────────────────────────────────────────

fn realpath_best_effort(p: &str) -> String {
    let mut cur = p.to_string();
    let mut tail: Vec<String> = Vec::new();
    for _ in 0..64 {
        match fs::canonicalize(&cur) {
            Ok(real) => {
                let real = real.to_string_lossy().into_owned();
                if tail.is_empty() {
                    return real;
                }
                tail.reverse();
                return join2(&real, &tail.join("/"));
            }
            Err(_) => {
                let parent = dirname(&cur);
                if parent == cur {
                    break;
                }
                tail.push(basename(&cur));
                cur = parent;
            }
        }
    }
    p.to_string()
}

fn inside_dir(target: &str, dir: &str) -> bool {
    if target == dir {
        return true;
    }
    let prefix = if dir.ends_with('/') { dir.to_string() } else { format!("{dir}/") };
    target.starts_with(&prefix)
}

fn check_freeze(input: &Value, freeze: &str) -> Option<Decision> {
    let raw = ["file_path", "notebook_path", "path"]
        .iter()
        .map(|k| ti_get(input, k))
        .find(|v| truthy(*v))
        .flatten();
    let raw = nonempty_str(raw)?;
    let cwd = input_cwd(input)?;
    let target = realpath_best_effort(&resolve2(&cwd, raw)?);
    let frozen = realpath_best_effort(&resolve1(freeze)?);
    if inside_dir(&target, &frozen) {
        return None;
    }
    Some(Decision {
        decision: "deny",
        reason: format!("edit blocked, {target} is outside frozen dir {frozen} (/apex-guard off to lift)"),
        rules: vec!["freeze".into()],
    })
}

// ── State ────────────────────────────────────────────────────────────────────

struct Env {
    project_dir: Option<String>,
    guard: String,
    apex_guard: String,
    metrics_on: bool,
}

impl Env {
    fn from_process() -> Env {
        let var = |k: &str| std::env::var(k).ok();
        Env {
            project_dir: var("CLAUDE_PROJECT_DIR").filter(|s| !s.is_empty()),
            guard: var("TONONE_GUARD").unwrap_or_default(),
            apex_guard: var("TONONE_APEX_GUARD").unwrap_or_default(),
            metrics_on: var("TONONE_METRICS").as_deref() == Some("on"),
        }
    }
}

fn guard_disabled(env: &Env) -> bool {
    [&env.guard, &env.apex_guard]
        .iter()
        .any(|v| ["off", "0", "false", "no"].iter().any(|w| v.eq_ignore_ascii_case(w)))
}

fn exists(p: &str) -> bool {
    std::path::Path::new(p).exists()
}

fn find_state_file(input: &Value, env: &Env) -> Option<String> {
    if let Some(dir) = &env.project_dir {
        let f = join2(dir, STATE_REL);
        return if exists(&f) { Some(f) } else { None };
    }
    let mut dir = resolve1(&input_cwd(input)?)?;
    for _ in 0..MAX_WALK {
        let f = join2(&dir, STATE_REL);
        if exists(&f) {
            return Some(f);
        }
        let parent = dirname(&dir);
        if parent == dir {
            break;
        }
        dir = parent;
    }
    None
}

/// (state object, raw text)
fn read_state(file: &str) -> Option<(Value, String)> {
    let md = fs::metadata(file).ok()?;
    if !md.is_file() || md.len() > MAX_STATE_BYTES {
        return None;
    }
    let text = String::from_utf8_lossy(&fs::read(file).ok()?).into_owned();
    let v: Value = serde_json::from_str(&text).ok()?;
    if v.is_object() { Some((v, text)) } else { None }
}

fn bind_session(file: &str, text: &str, sid: &str) {
    let Some(J::Obj(mut entries)) = parse_j(text) else { return };
    match entries.iter_mut().find(|(k, _)| k == "session_id") {
        Some(slot) => slot.1 = J::Str(sid.to_string()),
        None => entries.push(("session_id".into(), J::Str(sid.to_string()))),
    }
    let mut out = String::new();
    pretty(&J::Obj(entries), 0, &mut out);
    out.push('\n');
    let tmp = format!("{file}.{}.tmp", std::process::id());
    if fs::write(&tmp, out).is_ok() {
        let _ = fs::rename(&tmp, file);
    }
}

/// Live state, or None if absent/stale/expired/invalid. Side effects as in JS:
/// unlink on expiry or foreign session, bind when unbound.
fn load_live_state(input: &Value, env: &Env, now: i64) -> Option<Value> {
    let file = find_state_file(input, env)?;
    let (state, text) = read_state(&file)?;
    let armed = match state.get("armed_at") {
        None => None,
        Some(v) => parse_iso_ms(&js_to_string(v)),
    };
    match armed {
        None => return None,
        Some(a) if now - a > MAX_AGE_MS => {
            let _ = fs::remove_file(&file);
            return None;
        }
        Some(_) => {}
    }
    let sid = as_str(get(input, "session_id"));
    match state.get("session_id") {
        None | Some(Value::Null) => {
            if let Some(s) = sid.filter(|s| !s.is_empty()) {
                bind_session(&file, &text, s);
            }
        }
        Some(Value::String(x)) if Some(x.as_str()) == sid => {}
        Some(_) => {
            let _ = fs::remove_file(&file);
            return None;
        }
    }
    Some(state)
}

// ── Decision ─────────────────────────────────────────────────────────────────

fn is_write_tool(t: &str) -> bool {
    matches!(t, "Edit" | "MultiEdit" | "Write" | "NotebookEdit")
}

fn dedup_first3(items: Vec<&str>) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for i in items {
        if !seen.iter().any(|s| s == i) {
            seen.push(i.to_string());
        }
    }
    seen.truncate(3);
    seen
}

fn evaluate(input: &Value, env: &Env, now: i64) -> Option<Decision> {
    if !matches!(input, Value::Object(_) | Value::Array(_)) {
        return None;
    }
    if guard_disabled(env) {
        return None;
    }
    let state = load_live_state(input, env, now)?;
    let tool = as_str(get(input, "tool_name"));
    let careful = state.get("careful") == Some(&Value::Bool(true));

    if tool == Some("Bash") && careful {
        let cmd = nonempty_str(ti_get(input, "command"))?;
        let findings = check_command(cmd);
        if findings.is_empty() {
            return None;
        }
        let deny: Vec<&Finding> = findings.iter().filter(|f| f.decision == "deny").collect();
        let pick: Vec<&Finding> = if deny.is_empty() { findings.iter().collect() } else { deny.clone() };
        return Some(Decision {
            decision: if deny.is_empty() { "ask" } else { "deny" },
            reason: dedup_first3(pick.iter().map(|f| f.reason.as_str()).collect()).join("; "),
            rules: dedup_first3(pick.iter().map(|f| f.id.as_str()).collect()),
        });
    }

    if tool.is_some_and(is_write_tool) {
        if let Some(freeze) = nonempty_str(state.get("freeze"))
            && let Some(d) = check_freeze(input, freeze)
        {
            return Some(d);
        }
        if careful {
            return check_config_loosening(input);
        }
    }
    None
}

fn render(d: &Decision) -> String {
    format!(
        "{{\"hookSpecificOutput\":{{\"hookEventName\":\"PreToolUse\",\"permissionDecision\":{},\"permissionDecisionReason\":{}}}}}\n",
        json_str(d.decision),
        json_str(&format!("apex-guard: {}", d.reason))
    )
}

/// Opt-in counter (TONONE_METRICS=on): ids only, never command text.
fn metric(input: &Value, env: &Env, d: &Decision) {
    if !env.metrics_on {
        return;
    }
    let root = env
        .project_dir
        .clone()
        .or_else(|| nonempty_str(get(input, "cwd")).map(str::to_string))
        .or_else(process_cwd);
    let Some(root) = root else { return };
    let dir = join2(&root, ".tonone");
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let rules = d.rules.iter().map(|r| json_str(r)).collect::<Vec<_>>().join(",");
    let line = format!(
        "{{\"ts\":\"{}\",\"tool\":\"apex-guard\",\"event\":{},\"rules\":[{rules}]}}\n",
        iso_now(now_ms()),
        json_str(d.decision)
    );
    if let Ok(mut f) = fs::OpenOptions::new().append(true).create(true).open(join2(&dir, "metrics.jsonl")) {
        let _ = f.write_all(line.as_bytes());
    }
}

pub fn run(event: &Value) {
    let env = Env::from_process();
    if let Some(d) = evaluate(event, &env, now_ms()) {
        metric(event, &env, &d);
        emit(&render(&d), 0);
    }
}

// ── Tests: differential against the JS module (one node spawn per corpus) ────

#[cfg(test)]
mod tests {
    #[test]
    fn scan_budget_fails_closed_and_keeps_earlier_findings() {
        // Pathological for a backtracking matcher: thousands of "(git commit " then a real hit.
        let cmd = format!("{}\ngit reset --hard", "(git commit ".repeat(4000));
        let f = check_command_within(&cmd, std::time::Duration::from_millis(5));
        assert!(f.iter().any(|x| x.id == "scan-budget-exceeded" && x.decision == "ask"), "{:?}", f.iter().map(|x| &x.id).collect::<Vec<_>>());
        // the deadline must not leak into the next call
        let g = check_command_within("git reset --hard", std::time::Duration::from_secs(5));
        assert!(g.iter().any(|x| x.id == "git-reset-hard"));
        assert!(!g.iter().any(|x| x.id == "scan-budget-exceeded"));
    }

    use super::*;
    use std::process::{Command, Stdio};

    const JS_DRIVER: &str = r#"
const a = require(process.argv[1]);
const path = require("path");
const inp = JSON.parse(require("fs").readFileSync(0, "utf8"));
const out = {
  cmds: inp.cmds.map((c) => a.checkCommand(c).map((f) => f.decision + "|" + f.id + "|" + f.reason).join("\n")),
  cfg: inp.cfg.map(([f, o, n]) => {
    const r = a.checkConfigLoosening({ tool_name: "Edit", tool_input: { file_path: f, old_string: o, new_string: n }, cwd: "/nonexistent" });
    return r ? r.decision + "|" + r.reason + "|" + r.rules.join(",") : "";
  }),
  cfgv: inp.cfgv.map((i) => { const r = a.checkConfigLoosening(i); return r ? r.decision + "|" + r.reason + "|" + r.rules.join(",") : ""; }),
  paths: inp.paths.map(([c, p]) => [path.resolve(c, p), path.basename(p), path.join(c, p), path.dirname(path.resolve(c, p))].join("\u0000")),
  dates: inp.dates.map((s) => String(Date.parse(s))),
  nums: inp.nums.map((s) => String(Number(s))),
  strs: inp.strs.map((s) => String(JSON.parse(s))),
  json: inp.json.map((s) => { try { return JSON.stringify(JSON.parse(s), null, 2); } catch { return "ERR"; } }),
};
console.log(JSON.stringify(out));
"#;

    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            self.0 >> 33
        }
        fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
            &v[(self.next() as usize) % v.len()]
        }
    }

    fn js_path() -> String {
        format!("{}/../../team/apex/hooks/apex-guard.js", env!("CARGO_MANIFEST_DIR"))
    }

    fn run_js(inp: &Value) -> Value {
        let mut c = Command::new("node")
            .args(["-e", JS_DRIVER, &js_path()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("node");
        let mut sin = c.stdin.take().unwrap();
        let data = inp.to_string();
        let w = std::thread::spawn(move || {
            let _ = sin.write_all(data.as_bytes());
        });
        let out = c.wait_with_output().unwrap();
        w.join().unwrap();
        serde_json::from_slice(&out.stdout).expect("node output")
    }

    fn find_str(fs: Vec<Finding>) -> String {
        fs.iter().map(|f| format!("{}|{}|{}", f.decision, f.id, f.reason)).collect::<Vec<_>>().join("\n")
    }

    const SEEDS: &[&str] = &[
        "rm -rf src", "rm -fr ./data", "rm -r build/../important", "sudo rm -rf /var/lib/foo",
        "git push --force origin main", "git push -f", "git push origin main --force",
        "git reset --hard HEAD~3", "git clean -fd", "git clean -n", "git checkout -- .", "git checkout .",
        "git restore .", "git restore --staged .", "git restore --staged --worktree .", "git branch -D feature",
        "psql -c \"DROP TABLE users\"", "mysql -e \"TRUNCATE users\"", "psql -c \"DELETE FROM users;\"",
        "psql -c \"DELETE FROM users WHERE id = 1\"", "kubectl -n prod delete deployment api", "terraform destroy",
        "docker system prune -af", "docker volume rm pgdata", "chmod -R 777 /srv", "chmod 777 -R x",
        "dd if=x.img of=/dev/loop0", "dd if=/dev/zero of=/dev/null", "dd of=/dev/sda", "mkfs.ext4 /dev/loop0",
        "mkfs.ext4 /dev/sda1", "echo hi && rm -rf src", "rm -rf node_modules dist", "rm -rf /node_modules",
        "rm -rf ~", "rm -rf \"$HOME\"", "rm -rf ${HOME}/", ":(){ :|:& };:", "echo ok; rm -rf /",
        "git commit --no-verify -m x", "git commit -m x --no-verify", "git commit -m \"a b\" --no-verify",
        "git push --no-verify origin main", "git -C sub commit --no-verify", "npm test && git commit --no-verify -m x",
        "git commit -n -m x", "git commit -am \"x\" -n", "git commit -nm x", "git commit -mn",
        "git -c core.hooksPath=/dev/null commit -m x", "git config core.hooksPath .nohooks",
        "git config --get core.hooksPath", "HUSKY=0 git commit -m x", "HUSKY_SKIP_HOOKS=1 git push",
        "SKIP=eslint git commit -m x", "export HUSKY=0", "SKIP= git commit -m x", "HUSKY=0 npm install",
        "git commit -m \"fix --no-verify docs\"", "git commit -m 'document -n and --no-verify'",
        "git commit -m \"x; git push --no-verify\"", "echo \"git commit --no-verify\"",
        "git commit -m \"$(cat <<'EOF'\nfix --no-verify handling\nEOF\n)\"", "git commit -m \"unbalanced",
        "env FOO=1 sudo git commit --no-verify", "git commit -m x \\\n --no-verify", "(git commit --no-verify)",
        "time nohup git push --no-verify", "git push -fu origin x", "git push origin +main", "FOO=1 git reset --hard",
        "kubectl get pods", "ls -la", "git status", "TRUNCATE TABLE x", "truncate -s 0 app.log", "drop schema x",
        "delete from \"users\"", "delete from users where x", "tofu -chdir=x destroy", "rm -rf -- -weird",
        "rm -- -rf x", "\\rm -rf x", "/bin/rm -rf x", "rm/ -rf x", "command rm -r \"a b\"", "rm -R dir", "rm --recursive d",
        "rm -rf '' x", "rm -rf \"\"", "rm -rf /*", "rm -rf ~/*", "rm -rf $HOME/*", "rm -f1r x", "rm -fr1 x",
    ];
    const FRAGS: &[&str] = &[
        "git", "commit", "push", "pull", "rebase", "merge", "am", "--no-verify", "-n", "-nm", "-am", "-c", "-C", "-p", "-fu",
        "\"", "'", ";", "&&", "||", "|", "&", "\n", " ", "  ", "\t", "(", ")", "$(", "`", "\\", "HUSKY=0", "HUSKY_SKIP_HOOKS=1",
        "SKIP=x", "SKIP=", "export", "env", "sudo", "command", "nohup", "time", "FOO=bar", "rm", "-rf", "-r", "-R", "-f", "--",
        "/", "~", "$HOME", "${HOME}", "node_modules", "dist", "./dist/", "*", "?", "[", "dd", "of=/dev/sda", "of=/dev/null",
        "if=x", "mkfs", "mkfs.ext4", "/dev/sda1", "/sbin/mkfs.xfs", "DROP TABLE x", "drop database", "delete from t",
        "DELETE FROM u;", "where", "TRUNCATE", "truncate table", "kubectl", "delete", "terraform", "tofu", "destroy",
        "chmod", "-R", "777", "0777", "--recursive", "reset", "--hard", "clean", "-fd", "-nfd", "--dry-run", "checkout",
        "restore", "--staged", "--worktree", "-W", ".", "branch", "-D", "-d", "config", "core.hooksPath", "CORE.HOOKSPATH",
        "--get", "--unset", "--list", "docker", "system", "prune", "volume", "--force", "--force-with-lease", "-f",
        ":(){ :|:& };:", "é", "😀", "\u{a0}", "\u{3000}", "\r", "x", "a b", "=", "-", "--foo=bar", "-c core.x=1",
    ];

    fn mutate(r: &mut Lcg, s: &str) -> String {
        let mut chars: Vec<char> = s.chars().collect();
        for _ in 0..(1 + r.next() % 3) {
            let pos = if chars.is_empty() { 0 } else { (r.next() as usize) % (chars.len() + 1) };
            match r.next() % 4 {
                0 | 1 => {
                    let f: Vec<char> = r.pick(FRAGS).chars().collect();
                    for (k, c) in f.into_iter().enumerate() {
                        chars.insert((pos + k).min(chars.len()), c);
                    }
                }
                2 if pos < chars.len() => {
                    chars.remove(pos);
                }
                _ if pos < chars.len() => {
                    let c = chars[pos];
                    chars.insert(pos, c);
                }
                _ => {}
            }
        }
        chars.into_iter().collect()
    }

    fn command_corpus() -> Vec<String> {
        let mut r = Lcg(0xA9E5);
        let mut v: Vec<String> = SEEDS.iter().map(|s| s.to_string()).collect();
        v.push(String::new());
        for _ in 0..9000 {
            let base = r.pick(SEEDS).to_string();
            v.push(mutate(&mut r, &base));
        }
        for _ in 0..2500 {
            let n = 1 + r.next() % 9;
            let sp = r.next().is_multiple_of(2);
            let s: Vec<&str> = (0..n).map(|_| *r.pick(FRAGS)).collect();
            v.push(s.join(if sp { " " } else { "" }));
        }
        v
    }

    const CFG_FILES: &[&str] = &[
        "eslint.config.js", ".eslintrc", ".eslintrc.json", "ESLINT.CONFIG.MJS", "eslint.config.flat.ts", ".eslintignore",
        "tsconfig.json", "tsconfig.app.json", "TSCONFIG.base.json", "biome.json", ".biome.jsonc", "ruff.toml", ".ruff.toml",
        "pyproject.toml", "src/app.ts", "prettier.config.js", "/a/b/tsconfig.json", "dir/", "x/.eslintrc.cjs", "tsconfig.json/",
    ];
    const CFG_LINES: &[&str] = &[
        "\"no-undef\": \"off\"", "\"no-undef\": \"error\"", "'@x/y-z': 0,", "\"a\": [\"off\"]", "\"a\": [0, 1]", "\"rule\": 0.5",
        "ignores: [\"x\"]", "\"ignorePatterns\": []", "reportUnusedDisableDirectives: false", "\"strict\": false", "\"strict\": true,",
        "\"noImplicitAny\": false,", "\"target\": \"es5\"", "\"level\": \"off\"", "\"ignore\": [\"a\"]", "\"!src/x\"",
        "ignore = [\"E501\"]", "extend-ignore = []", "per-file-ignores = {}", "[tool.ruff.lint.per-file-ignores]",
        "[per-file-ignores]", "ignore_missing_imports = true", "strict = FALSE", "disallow_untyped_defs = false",
        "dist", "# comment", "  ", "", "src/legacy", "\t\"x\": \"OFF\"", "  \"strict\": false  ", "x: \"off\"", "a, ,", "}", "{",
    ];

    fn cfg_corpus() -> Vec<(String, String, String)> {
        let mut r = Lcg(0xC0F1);
        let mut v = Vec::new();
        for _ in 0..6000 {
            let f = r.pick(CFG_FILES).to_string();
            let mk = |r: &mut Lcg| {
                let n = r.next() % 4;
                let sep = if r.next().is_multiple_of(5) { "\r\n" } else { "\n" };
                (0..n).map(|_| *r.pick(CFG_LINES)).collect::<Vec<_>>().join(sep)
            };
            let (o, n) = (mk(&mut r), mk(&mut r));
            v.push((f, o, n));
        }
        v
    }

    fn path_corpus() -> Vec<(String, String)> {
        let segs = ["", ".", "..", "a", "b", "dir.x", "..x", "é 😀", "a b", "//", "/", "x/", "/.", "/..", "..//", "./", "~", "$HOME", "\\"];
        let mut r = Lcg(0x9A7);
        let mut v = Vec::new();
        for _ in 0..4000 {
            let mk = |r: &mut Lcg, abs: bool| {
                let n = 1 + r.next() % 5;
                let s: Vec<&str> = (0..n).map(|_| *r.pick(&segs)).collect();
                let j = s.join("/");
                if abs { format!("/{j}") } else { j }
            };
            let c = mk(&mut r, true);
            let abs = r.next().is_multiple_of(3);
            let p = mk(&mut r, abs);
            v.push((c, p));
        }
        v
    }

    fn date_corpus() -> Vec<String> {
        let mut r = Lcg(0xDA7E);
        let mut v: Vec<String> = [
            "2026", "2026-12", "2026-12-12", "2026-12-12T10:00Z", "2026-12-12T10:00:00Z", "2026-12-12T10:00:00.5Z",
            "2026-12-12T10:00:00.123456Z", "2026-12-12T24:00:00Z", "2026-12-12T24:00:01Z", "2026-02-30T00:00:00Z",
            "2026-12-12T10:00:00+01:00", "2026-12-12T10:00:00-05:30", "+002026-01-01T00:00:00Z", "-000001-01-01T00:00:00Z",
            "1999-12-31T23:59:59.999Z", "2026-13-01", "2026-00-10", "2026-12-32", "", "garbage", "2026-12-12T10:00:00Zjunk",
            "2026-12-12T25:00:00Z",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        for _ in 0..1500 {
            let zone = if r.next().is_multiple_of(3) { format!("+{:02}:{:02}", r.next() % 14, r.next() % 60) } else { "Z".into() };
            v.push(format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}{zone}",
                1971 + r.next() % 120, 1 + r.next() % 12, 1 + r.next() % 28, r.next() % 24, r.next() % 60, r.next() % 60,
                r.next() % 1000
            ));
        }
        v
    }

    fn num_corpus() -> Vec<String> {
        let mut r = Lcg(0x17);
        let mut v: Vec<String> = [
            "0", "-0", "1", "-1", "1.5", "0.1", "0.000001", "0.0000001", "1e21", "1e20", "123456789012345680000", "1e-7",
            "5e-324", "1.7976931348623157e308", "100", "1e2", "12345.6789", "-1.5e-10", "4.35", "1e300", "2e-6", "0.5e-6",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        for _ in 0..1500 {
            let m = r.next() % 100000;
            let e = (r.next() % 60) as i32 - 30;
            v.push(format!("{m}e{e}"));
        }
        v
    }

    fn json_corpus() -> Vec<String> {
        [
            r#"{"version":1,"careful":true,"freeze":null,"session_id":null,"armed_at":"2026-12-12T10:00:00Z"}"#,
            r#"{"b":1,"a":2,"2":"x","1":"y","01":3,"b":9}"#, r#"{}"#, r#"[]"#, r#"{"a":[],"b":{},"c":[1,[2,{}]]}"#,
            r#"{"n":1.0,"m":1e2,"k":-0,"j":1E+2,"i":0.1e-7,"h":123456789012345678901234567890}"#,
            r#"{"s":"aé\n\t\"\\\/\u0001😀  "}"#, r#"  {"a" : 1 }  "#, r#"{"a":1,}"#, r#"{"a":01}"#,
            r#"{'a':1}"#, r#"{"a":"\x"}"#, "{\"a\":\"tab\there\"}", r#"{"4294967295":1,"4294967294":2,"x":3,"10":4,"9":5}"#,
            r#"nul"#, r#"{"a":1} x"#, r#"{"__proto__":{"x":1},"a":2}"#, r#"{"a":-}"#, r#"{"a":.5}"#, r#"{"a":5.}"#,
            r#"[1,2,3]"#, r#""str""#, "1e999",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }

    #[test]
    fn differential_vs_js() {
        let cmds = command_corpus();
        let cfg = cfg_corpus();
        let paths = path_corpus();
        let dates = date_corpus();
        let nums = num_corpus();
        let strs: Vec<String> = [
            "1", "1.5", "0", "-0", "true", "false", "null", "\"s\"", "[]", "[1,2]", "[null,1,[2,3],\"x\"]", "[[]]", "{}",
            "{\"a\":1}", "[{}]", "1e21", "123456789012345678", "[1.50,2e3]", "[true,null,false]",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let json = json_corpus();
        let cfgv = vec![
            serde_json::json!({}),
            serde_json::json!({"tool_name":"Edit"}),
            serde_json::json!({"tool_name":"Edit","tool_input":{"file_path":5}}),
            serde_json::json!({"tool_name":"Write","tool_input":{"file_path":"tsconfig.json"}}),
            serde_json::json!({"tool_name":"MultiEdit","tool_input":{"file_path":"tsconfig.json","edits":"x"}}),
            serde_json::json!({"tool_name":"MultiEdit","tool_input":{"file_path":"tsconfig.json","edits":[null,5,"s",{"new_string":"\"strict\": false"},{"old_string":3,"new_string":"\"noImplicitAny\": false"}]}}),
            serde_json::json!({"tool_name":"Edit","tool_input":{"file_path":"tsconfig.json","old_string":5,"new_string":"\"strict\": false"}}),
            serde_json::json!({"tool_name":"Edit","tool_input":{"file_path":"tsconfig.json","old_string":[1,["\"strict\": false"]],"new_string":"\"strict\": false"}}),
            serde_json::json!({"tool_name":"Edit","tool_input":{"file_path":"tsconfig.json","old_string":{"a":1},"new_string":"\"strict\": false"}}),
            serde_json::json!({"tool_name":"Edit","tool_input":{"file_path":"tsconfig.json","old_string":true,"new_string":"\"strict\": false"}}),
            serde_json::json!({"tool_name":"Edit","tool_input":{"file_path":"tsconfig.json","old_string":false,"new_string":"\"strict\": false"}}),
            serde_json::json!({"tool_name":"NotebookEdit","tool_input":{"file_path":"tsconfig.json","new_string":"\"strict\": false"}}),
            serde_json::json!({"tool_name":"Edit","tool_input":"str"}),
            serde_json::json!({"tool_name":"Edit","tool_input":{"file_path":"","new_string":"\"strict\": false"}}),
        ];
        let inp = serde_json::json!({
            "cmds": cmds, "cfg": cfg, "cfgv": cfgv, "paths": paths, "dates": dates, "nums": nums, "strs": strs, "json": json,
        });
        let js = run_js(&inp);
        let arr = |k: &str| js[k].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<_>>();

        let (mut hits, mut ask, mut deny) = (0, 0, 0);
        for (c, j) in cmds.iter().zip(arr("cmds")) {
            let rs = find_str(check_command(c));
            assert_eq!(rs, j, "command {c:?}");
            if !rs.is_empty() {
                hits += 1;
                if rs.contains("deny|") {
                    deny += 1
                } else {
                    ask += 1
                }
            }
        }
        assert!(hits > 2000 && ask > 1000 && deny > 100, "corpus too weak: {hits} {ask} {deny}");

        let fmt = |d: Option<Decision>| d.map(|d| format!("{}|{}|{}", d.decision, d.reason, d.rules.join(","))).unwrap_or_default();
        let mut cfg_hits = 0;
        for ((f, o, n), j) in cfg.iter().zip(arr("cfg")) {
            let input = serde_json::json!({"tool_name":"Edit","tool_input":{"file_path":f,"old_string":o,"new_string":n},"cwd":"/nonexistent"});
            let rs = fmt(check_config_loosening(&input));
            assert_eq!(rs, j, "cfg {f:?} {o:?} {n:?}");
            cfg_hits += !rs.is_empty() as u32;
        }
        assert!(cfg_hits > 300, "cfg corpus too weak: {cfg_hits}");
        for (i, j) in cfgv.iter().zip(arr("cfgv")) {
            assert_eq!(fmt(check_config_loosening(i)), j, "cfgv {i}");
        }

        for ((c, p), j) in paths.iter().zip(arr("paths")) {
            let r = resolve2(c, p).unwrap();
            let rs = [r.clone(), basename(p), join2(c, p), dirname(&r)].join("\0");
            assert_eq!(rs, j, "path {c:?} {p:?}");
        }
        for (d, j) in dates.iter().zip(arr("dates")) {
            let rs = parse_iso_ms(d).map_or("NaN".to_string(), |t| t.to_string());
            assert_eq!(rs, j, "date {d:?}");
        }
        for (n, j) in nums.iter().zip(arr("nums")) {
            assert_eq!(num_to_js(n.parse::<f64>().unwrap()), j, "num {n}");
        }
        for (s, j) in strs.iter().zip(arr("strs")) {
            let v: Value = serde_json::from_str(s).unwrap();
            assert_eq!(js_to_string(&v), j, "str {s}");
        }
        for (s, j) in json.iter().zip(arr("json")) {
            let rs = match parse_j(s) {
                Some(v) => {
                    let mut o = String::new();
                    pretty(&v, 0, &mut o);
                    o
                }
                None => "ERR".into(),
            };
            assert_eq!(rs, j, "json {s}");
        }
    }

    #[test]
    fn iso_now_format() {
        assert_eq!(iso_now(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_now(1_797_069_600_123), "2026-12-12T10:00:00.123Z");
    }

    #[test]
    fn regex_basics() {
        let t = |p: &str, s: &str| Regex::new(p, false).test(s);
        assert!(t(r"^a(?:b|c)*?d$", "abcbd"));
        assert!(!t(r"^a$", "a\n"));
        assert!(t(r"\bfoo\b", "a foo."));
        assert!(!t(r"\bfoo\b", "afoo"));
        assert!(t(r"a(?=b)b", "ab"));
        assert!(!t(r"a(?!b)b", "ab"));
        assert!(Regex::new("DROP", true).test("drop"));
        assert!(!t(r"a.c", "a\nc"));
    }
}
