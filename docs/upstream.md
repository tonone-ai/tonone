# Upstream ledger

tonone borrows from fourteen public projects: Claude Code plugins and skills, plus two autonomous-agent apps. This file records what was taken from each one, which release it was taken from, and what upstream has since shipped that we deliberately did not take. The machine-readable pins live in `docs/upstream.json`; `scripts/check-upstream.py` compares those pins against each project's latest release and exits non-zero when one has moved.

```bash
python scripts/check-upstream.py          # human-readable drift report
python scripts/check-upstream.py --json   # for CI or a hook
```

The one vendored artifact is the `lib/uiux` CSV corpus, which is MIT-licensed data from ui-ux-pro-max; its copyright notice ships in `lib/uiux/NOTICE.md`, as MIT requires.

Borrowing is one-directional and by hand: we read the upstream diff, decide what applies to a 100-agent team, and write it into tonone's own agents and skills in tonone's own voice. Nothing here is vendored code except the `lib/uiux` CSV corpus, which is data. `lib/copy-gate` and `lib/site-signals` are tonone code that adapts Harvey's detectors and phrase list; their MIT notice ships in each directory's `NOTICE.md`.

## harvey v0.3.0 and MiroFish v0.1.2 (read 2026-10-14)

Two autonomous-agent apps rather than plugins. Neither app is useful to us as a dependency. What's worth having is the discipline each one built around a model.

### harvey v0.3.0 (MIT)

[ethanplusai/harvey](https://github.com/ethanplusai/harvey) is an autonomous cold-email agent that runs on a Claude Code or Codex subscription. Read at commit `e2632eb`, the `v0.3.0` tag (its README still says 0.2.1).

**Taken:**

- **Verification in code, not just the prompt.** `harvey/gate.py` blocks an email before it sends: banned phrases, leftover merge tags, length, links, HTML, a recipient that doesn't match the record. Generalised into `lib/copy-gate/gate.py` with one profile per channel (cold email, LinkedIn note, press pitch, press release, HN, marketing copy, microcopy), plus checks Harvey lacked: unfilled `[slot]` placeholders, TODO markers, fake `Re:`/`Fwd:` subjects. It is the last step of `deal-outreach`, `deal-close` (objection replies), `buzz-outreach`, `buzz-pitch`, `buzz-hn`, `pitch-copy` and `copy-write`. A failing draft is never shown.
- **The cold-email playbook** (`skills/email_frameworks.md`, `signal_playbook.md`) into `deal-outreach`: compliance rules that override every style rule (CAN-SPAM, honest subjects, opt-out is final, GDPR legitimate interest, honest about automation); deliverability first; per-touch word ceilings; the four reply triggers; signal → opening-line map with a ranking; a ban list on AI tells. It also removed tonone's own "Worth a quick chat?" CTA, which the playbook bans.
- **Objection handling** (`skills/objection_handling.md`) into `deal-close` Step 2b: diagnose the reply type before answering (brush-off, condition, smokescreen, genuine), LAARC, and hard lines on opt-outs, anger and fabrication.
- **Signals, confirmed by the user, stored one fact per row.** Harvey's free HTTP profiler and its observation table became `lib/site-signals/` (`profile.py`, `cohort.py`) and the new `deal-signals` skill. Nothing is collected until the user picks signals; every fact carries confidence and an evidence URL; a cohort is a query; `--changes` turns re-observation into triggers; failures are reported, never silent.

**Changed on the way in:** the profiler sends an honest user agent and respects `robots.txt` (Harvey rotates Chrome user agents). "Powered by" no longer counts as an agency credit, after it labelled a partner badge as an incumbent agency on a live test. Job-title detection requires a role noun and reports when roles load from an ATS (Greenhouse, Ashby) instead of returning nothing.

**Not taken:** the always-on heartbeat loop, the approval dashboard, the Gmail/SMTP/Instantly senders and bounce kill switch (tonone is a plugin, not a daemon); paid discovery providers; email-pattern finding and verification; the Claude subscription quota gauge, which reads the OAuth token from the keychain and calls an undocumented endpoint.

### MiroFish v0.1.2 (AGPL-3.0, ideas only)

[666ghj/MiroFish](https://github.com/666ghj/MiroFish) builds a simulated social world from a seed document (OASIS for the simulation, Zep for graph memory) and writes a forecast from it. Read at main commit `7657031` (2026-10-02), ahead of the `v0.1.2` release. **The license is AGPL-3.0, so no code or prompt text was copied.** Everything below was written fresh.

**Taken, as ideas:**

- **A synthetic stakeholder panel** became `echo-panel`: groups extracted from the stimulus (actors only, plus catch-all buckets); grounded archetype personas, with a mix forced on purpose (champion, skeptic, neutral, expert, the person who loses); an independent round, then a cross-reaction round; follow-up interviews chosen for diversity. Unlike MiroFish, tonone treats the output as hypotheses, not a forecast: it is labelled synthetic everywhere, ends in a "What this is not" box, and hands seeds to `echo-interview`.
- **Evidence-first section writing** from its report agent became a short rule block in `atlas-report`, `lens-report` and `apex-review`: outline first, 3-5 mixed lookups per section, cite every claim, don't restate earlier sections, "insufficient evidence" instead of filler, never write a tool result you didn't receive.

**Not taken:** OASIS, Zep, the Vue frontend, simulations with hundreds of agents, and the forecasting claims, which are unvalidated.

## open-seo v0.1.9 (read 2026-09-24)

[every-app/open-seo](https://github.com/every-app/open-seo) is an MIT, self-hostable Semrush/Ahrefs alternative built on DataForSEO. The app itself is not useful to us; its ten agent skills in `plugins/openseo/skills/` are. Read at commit `0ffff93` on main, just after the `v0.1.9` release.

**Taken (into Ink):**

- **Metrics come from a tool or are `unknown`.** `ink-cluster`, `ink-seo`, and `ink-brief` all asked for an estimated monthly search volume with no data source, which invited invented numbers. Every Ink SEO skill now labels numbers by source and states a data tier (SEO data MCP / Search Console / web-only), and web-only runs are marked directional. WebSearch result order is never reported as a Google position.
- **Audit discipline.** `ink-seo` was rewritten around open-seo's `seo-audit`: read page families from the sitemap, shortlist five to ten candidates across at least three kinds of opportunity, recommend one to three, put every other row in "What else we checked" with a real reason, adversarially review the strongest rejected row before writing.
- **Honest benefit sizing.** Volume is not visits; a ranking page already gets part of the volume; variants overlap; position-one scenarios are labeled hypothetical; no invented conversion rates.
- **Rank-reporting conventions.** Organic listings only, `#10 (page 1)`, depth 20, a failed lookup is `unknown`, same-day disagreement is not a trend.
- **Protect winners.** Never recommend rewriting a page that already ranks near the top.
- **Search Console striking-distance first** (position 5–20, 50+ impressions) before broad keyword discovery.
- **Clustering by SERP overlap, not word similarity**, plus evidence-only cannibalization checks (`ink-cluster`).
- **Two new skills:** `ink-links` (never invent contacts, flag paid placements) and `ink-local` (match by `place_id`, cost warning before grid checks, no review gating, no keyword-stuffed names).
- **A light shared research log.** `.tonone/seo/context.md` and `.tonone/seo/research-log.md` so SEO runs reuse results under 30 days old instead of re-buying data.

**Not taken:** the OpenSEO MCP server, hosted reports, and HTML report template (tonone delivers through the output kit and `/atlas-report`); `seo-coach` mode; `competitor-analysis` and `competitive-landscape` (Crest owns competitive strategy; candidates for a later SEO-specific pass); the "AI visibility" workflow, which lives in the app, not in a skill. The skills name SEO data providers only as examples of a capability, never as a recommended vendor.

## Sweep of 2026-09-20

| Plugin          | Repo                                                                                            | Release read                       | What tonone took this pass                                                                                                                                |
| --------------- | ----------------------------------------------------------------------------------------------- | ---------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| superpowers     | [obra/superpowers](https://github.com/obra/superpowers)                                         | `v6.4.1` (2026-09-19)              | Review Focus in plans, plan-before-execution gate, execution-path choice, reviewer standards, whole-suite green, `merge-base` diff base, `/apex-diagnose` |
| impeccable      | [pbakaus/impeccable](https://github.com/pbakaus/impeccable)                                     | `skill-v4.3.1` (2026-09-09)        | 14 named craft-floor bans for Form, browser-surface theming, bounded verification passes, refinement-vs-redesign                                          |
| ui-ux-pro-max   | [nextlevelbuilder/ui-ux-pro-max-skill](https://github.com/nextlevelbuilder/ui-ux-pro-max-skill) | `v2.15.0` (2026-08-13)             | Full corpus refresh, new `motion` domain, 6 new stacks, freshness contract columns, `uiux stack` CLI                                                      |
| caveman         | [JuliusBrussee/caveman](https://github.com/JuliusBrussee/caveman)                               | `v2.7.0` (2026-09-15)              | Corrected compression rules in the output kit — what actually saves tokens and what only looks like it does                                               |
| open-design     | [nexu-io/open-design](https://github.com/nexu-io/open-design)                                   | `open-design-v0.23.0` (2026-09-20) | Reference split (Keep / Change / Do-not-copy) and the implementation-handoff artifact in `form-brief`                                                     |
| frontend-design | bundled with Claude Code                                                                        | n/a                                | Nothing new this pass — absorbed in v1.11.1                                                                                                               |

### superpowers v6.4.1

Upstream's own evals drove most of this release, which makes its findings unusually worth copying: each rule exists because a measured run failed without it.

**Taken:**

- **Review Focus.** Plans now name the five input classes or failure modes the spec implies but no task's tests exercise, each pinned to a test in the task that owns the code. Upstream added it after every implementer in an eval shipped the same crash on an input the spec implied but never named. Landed in `apex-plan` step 4b.
- **Plan review is its own gate.** Approving an idea or a scope is not approving a plan nobody has read. In `apex-plan` step 4 and Apex's iron rules.
- **Execution path is a stated choice with a price.** Dispatched (a fresh specialist per chunk plus independent review) versus inline (this session implements, one review at the end), with a recommendation drawn from the plan. tonone's XS–XXL tiers already carried cost; they now carry the path too. `apex-plan` step 4c.
- **The spec is a vision document.** Where a spec is silent, a reasonable user's expectation is the requirement and the silence is not permission. Grade by effect on that person, not by whether a doc names the trigger. `apex-review` step 2b.
- **Declined to judge.** The reviewer lists every behavior it set aside as out of scope, one line each with a reason; the requester rules on each line. Nothing gets dropped silently. `apex-review` step 5b.
- **Green means the project's suite.** In 11 of 12 probe runs upstream measured, sessions ran only the one test file their task named and missed a broken test next door. Added as an iron rule to all 10 agents carrying `test-driven-development`.
- **`git merge-base origin/main HEAD` as the diff base.** A bare `origin/main` shows main's newer files as phantom deletions once main moves past the branch point. `apex-review` step 1.
- **Intent before features.** Ask why the person wants the thing, write the understanding back for correction, keep what they said separate from what you assumed. `helm-brief` step 1.
- **`diagnosing-superpowers` → `/apex-diagnose`.** A new Apex skill: reconstruct what happened in a session from the local transcripts, every finding cited `path:line`, no theory without evidence. Reuses `apex-stats`' transcript parsing.

**Not taken:** the harness-support work (OpenCode 2.0, Muse, Qwen Code) is upstream's distribution problem, not ours. The `proving-it-works-with-a-movie` skill is held back upstream. Upstream's four new process skills — `requesting-code-review`, `receiving-code-review`, `diagnosing-superpowers`, `using-superpowers` — are now listed in `docs/agent-guide.md`, but only the rules they carry are embedded in personas: subagents cannot invoke the Skill tool, so a reference to a skill they cannot call is decoration.

### impeccable skill-v4.3.1

**Taken:** fourteen named bans added to Form's anti-pattern list — eyebrow/kicker labels, gradient text, glass as decoration, side-stripe borders, hard offset shadows outside a genuinely neobrutalist world, the ghost card (border under a wide shadow), glyph and emoji icons, system display faces, nested and uniform card grids, geometric occlusion masks, theme picked by product category. Plus the positive rule most often skipped: **browser surfaces carry the design** — selection color, caret, scrollbars, focus rings, underline offset, tabular numerals all ship with defaults belonging to no design system, and theming them is the cheapest signal a page was built rather than assembled (`form-web`).

Two process rules came with it: **verify in bounded passes, not a loop** (build fully, one batched inspection round covering every viewport, fix in one batch, at most one confirm round, stop) in `draft-proto`, and **refinement preserves, redesign replaces** — never split the difference into polish on a look that is being discarded — as a key rule for Form and Draft, together with its corollary that a missing design file is not proof of a greenfield.

**Not taken:** impeccable's runtime — the detector CLI, live browser server, hook system, and harness-specific (Codex/Gemini) blocks. tonone agents produce specs and critiques; they do not run impeccable's engine.

### ui-ux-pro-max v2.15.0

The largest mechanical change this pass. `lib/uiux` was carrying the corpus as of the May 2026 import.

| Dataset              | Was                 | Now                      |
| -------------------- | ------------------- | ------------------------ |
| Color palettes       | 161                 | 192                      |
| UX guidelines        | 99                  | 119                      |
| Product types        | 161                 | 192                      |
| UI reasoning rules   | 161                 | 192                      |
| Styles               | 84                  | 88                       |
| Google Fonts         | 1,923               | 1,934                    |
| Stack guideline sets | 16 files / 841 rows | 22 files / 1,260 rows    |
| Motion presets       | —                   | 17 (new `motion` domain) |

Beyond row counts:

- **`motion` domain** — GSAP presets with trigger, duration, easing, snippet, framework notes, and performance notes, tiered by intensity. Granted to Form (direction) and Prism (implementation); reachable by every prompt-only agent through `python -m uiux search --domain motion`.
- **Six new stacks** — javafx, wpf, winui, avalonia, uno, uwp. Upstream renamed `shadcn-ui` to `shadcn`; `STACK_ALIASES` keeps the old key working.
- **Freshness contract** — every stack row now carries `Applies To`, `Status`, and `Verified At`. These are surfaced in search output, and `tests/test_domains.py` fails if a stack file loses them. A row marked legacy describes an older major and must be quoted as such.
- **Richer reasoning and icon rows** — `Reasoning` and `Confidence` on ui-reasoning, `Semantic Role` and `Allowed Contexts` on icons.
- **New CLI verbs** — `uiux stacks` and `uiux stack --stack <name> --query <q>`, so the 1,260 stack rows are reachable without a Python import.

**Not taken:** upstream's BM25 query rewriting, typo recovery, and version-aware abstain logic. tonone's search is a stdlib BM25 with no dependencies and that constraint is deliberate; the routing work is a bigger port than this pass warranted. Worth revisiting — it is the highest-value thing left on the table here.

### caveman v2.7.0

The compression protocol in `docs/output-kit.md` came from caveman. Upstream has since measured which of its own tricks actually pay, and the corrections matter more than the original rules:

- **Invented abbreviations save nothing.** `cfg`, `impl`, `req`, `res`, `fn`, `auth` tokenize the same as the full word — zero saved, and the reader still decodes. Standard acronyms (DB, API, HTTP) are single known tokens and stay.
- **Causal arrows in prose save nothing.** `→` is its own token. It stays in the CLI skeleton as a structural indicator; it is not a prose connector.
- **Compression never grows the output.** No word added to sound terse, no inserted pronoun or copula to fake broken grammar.
- **Never compress away** a negation, a number, a unit, or a correct verb form that costs the same as the mangled one.
- **Scale honestly.** Prose is a small fraction of a session's tokens. The reason to compress is signal density, not the bill.

**Not taken:** caveman's proxy, its CLI, and its memory-file compressor. tonone's statusline and memory formats are their own thing.

### open-design v0.23.0

The skill catalogue went from ~19 skills when `form-brief` was built (May 2026) to 163. Most of the growth is media generation (fal, venice, replicate, imagegen), templates, and catalogue shims pointing at other people's upstreams — not things a 100-agent engineering-and-product team needs.

**Taken:** the reference-to-contract discipline from `reference-design-contract`, folded into `form-brief` as Phase 1b and Phase 3. Every supplied reference is split into **Keep** (qualities: density, composition, material, type rhythm, color temperature, motion attitude), **Change** (subject, copy, layout), and **Do not copy** (screenshots, logos, claims, pricing, proprietary UI) — with each row's evidence labeled `observed`, `provided`, or `inferred`. Then an `implementation-handoff.md` ships next to DESIGN.md, so the next builder executes the direction instead of re-deriving it.

**Worth a look next pass:** `marketing-psychology` (→ Pitch, Surge), `paywall-upgrade-cro` (→ Surge), `research-decision-room` (→ Echo, Crest), `theme-factory` and `color-expert` (→ Hue, Tone), `apple-hig` and `web-design-guidelines` (→ Touch, Draft), `pr-feedback-quality-gate` (→ Apex). Several are catalogue entries pointing at third-party upstreams; check the real source before absorbing.

## Sweep of 2026-12-07

Ten plugins reviewed in one pass: five tonone already tracked (superpowers, impeccable, caveman, ui-ux-pro-max, frontend-design) and five new upstreams (ECC, ponytail, humanizer, find-skills, OmniRoute). Every pin in this pass matches its latest release. open-design was swept the same day (next section). open-seo and harvey have moved since their pins and were outside both passes.

Standing decisions held: impeccable's runtime and hooks, caveman's proxy, CLI and memory compressor, and any new roster agent stay out (the roster is still 140). Two new skills landed, so the skill count is 576.

| Plugin          | Repo                                                                                            | Release read                 | What tonone took this pass                                                                                                     |
| --------------- | ----------------------------------------------------------------------------------------------- | ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| superpowers     | [obra/superpowers](https://github.com/obra/superpowers)                                         | `v7.0.2` (2026-11-03)        | Lean plans that record decisions, not code, and a builder check before the user reads the plan                                 |
| impeccable      | [pbakaus/impeccable](https://github.com/pbakaus/impeccable)                                     | `skill-v4.13.2` (2026-12-03) | Register matched to surface, working action in the first screen, comp fidelity, touch-by-touch checks, Arabic-script hardening |
| caveman         | [JuliusBrussee/caveman](https://github.com/JuliusBrussee/caveman)                               | `v5.1.0` (2026-11-30)        | Measured-versus-inferred labelling of savings                                                                                  |
| ui-ux-pro-max   | [nextlevelbuilder/ui-ux-pro-max-skill](https://github.com/nextlevelbuilder/ui-ux-pro-max-skill) | `v2.15.0` (unchanged)        | Stdlib typo recovery in `lib/uiux` search; unreleased HEAD data not imported                                                   |
| frontend-design | [anthropics/claude-plugins-official](https://github.com/anthropics/claude-plugins-official)     | `1.1.1`                      | Pin corrected; see its section                                                                                                 |
| ECC             | [affaan-m/ECC](https://github.com/affaan-m/ECC)                                                 | `v2.2.3` (2026-10-01), MIT   | Language pitfalls, build-error discipline, hook-bypass and config-loosening prompts                                            |
| ponytail        | [DietrichGebert/ponytail](https://github.com/DietrichGebert/ponytail)                           | `v5.3.3` (2026-10-29), MIT   | The `shortcut:` ledger and the closing line                                                                                    |
| humanizer       | [blader/humanizer](https://github.com/blader/humanizer)                                         | `v4.0.0` (2026-11-10), MIT   | Why-model, post-edit fact check, text-is-material, when-not-to-act                                                             |
| find-skills     | [vercel-labs/skills](https://github.com/vercel-labs/skills)                                     | `v1.10.1` (2026-12-04), MIT  | Repo-signal skill suggestions in `apex-profile`, read-only                                                                     |
| OmniRoute       | [cheaper-inference/OmniRoute](https://github.com/cheaper-inference/OmniRoute)                   | `v3.8.55` (2026-12-06), MIT  | Ideas only, into `budget-optimize` and `budget-audit`                                                                          |

Stars on all of these are very high (up to 334k) and were not checked for how they grew. They are not a quality signal here.

### superpowers v7.0.2

Four releases since the pin (v6.4.2 to v7.0.2). Most of the churn is brainstorming tuning and harness bootstraps; one rule is portable.

**Taken:**

- **A plan records decisions, not the code.** Upstream saw Opus 5.5 implement the whole project while writing the plan. Its lean plans took a quarter of the time and a third of the tokens, and 9 of 9 planted-defect probes still passed. A plan now names the file, signature, the spec's values, test assertions and verify command, and is cut back when it runs several times longer than its brief. `apex-plan` step 5d and an iron rule in Apex's persona.
- **A builder check before the user reads the plan.** A fresh reader takes the plan as the specialist who must build it and lists what they would still ask. Apex answers what the brief settles, labels its own minor calls, and brings only the questions that change what gets built, in one round. `apex-plan` step 5d.

**Not taken:** the brainstorming rebuild (belongs to `helm-brief`; "ask only when the answer changes the build" and "options with a recommendation" are candidates for a later Helm pass). The 20,000-byte compaction limit on skills, which does not bite (the largest tonone skill is 12KB). The execution helper scripts, pressure-test scenarios shipped beside a skill, the contribution policy, and all bootstrap and hook fixes for other harnesses. The `diagnosing-superpowers` secret-printing fix, already covered by `apex-diagnose` scrubbing. Read from the release bodies, not the upstream diffs.

### impeccable skill-v4.13.2

Nine minor releases since the pin. Almost all of it is runtime (detector rules, Live mode, telemetry, installers, engine checksums), none of which tonone takes.

**Taken:**

- **Register matched to surface.** Landing pages get the full direction; apps and tools take type, accent, density and one signature detail while navigation, tables and controls stay the standard kind; docs get a styled frame around a plain reading column. A brief that names a product sets the quality bar, not the style. `design-craft.md`, with a pointer in `form-web`.
- **The first screen shows the working action** when the visitor's job is a doing (search, booking), not a button pointing at it. `form-web` and a `draft-landing` anti-pattern.
- **Comp fidelity.** Prism compares the built first viewport and each distinct component to the approved comp and lists every drift. The comp is never edited to match the build. `prism-ui` step 4b.
- **Touch is tested by touch.** `touch-audit` exercises each control's primary gesture and marks sight-only checks `unverified`.
- **Arabic-script hardening.** ZWNJ, Yeh and Kaf variants, local digits and calendars, bidi isolation. `prism-harden`.

**Not taken:** the detector's new rules (straggler, unbalanced-heading, hard-offset advisory), already covered by the craft floor and the v4.3.1 bans. The four visitor modes and native iOS and Android references, which no release note mentions. DESIGN.md map, drift reporting and `design-compact`, which depend on the detector and `doctor` runtime. Critique history, saved reports, telemetry, login, hooks, Live mode, engine checksums and harness installers. The five items were inferred from short release notes, not diffed against upstream skill text.

### caveman v5.1.0 (Apache-2.0 since 3.0.0)

Almost everything since v3 is the proxy and runtime: `trim-2` compression, prefix-cache safety, a recovery store with `caveman_retrieve`, Code-Mode, multi-provider parity and a CLI installer. The proxy, CLI and memory-file compressor were declined at v2.7.0, so none of it applies.

**Taken:** the savings-basis label. A byte count is `measured`. A token or cost figure derived from it is `inferred`, and never `verified` unless a tokenizer counted it. `docs/output-kit.md` and `token-compact`.

**Already covered:** original kept plus a recovery handle (`lib/compact` never rewrites the source, so the source is the original); the no-gain fallback (results under 2,000 bytes are untouched, elision only runs above 20,000); never-compress-away rules for negations, numbers and units (output kit since v2.7.0); per-session persistence (the persona Communication sections).

**Not taken:** verified omission summaries (they need content parsing, which breaks "never rewrite"); delta, epoch, Code-Mode and `smart_max`, which are proxy-bound.

**Worth knowing:** the caveman CLI ships with opt-out telemetry on by default, and signed-in runtimes send event batches to its Cloud service. That is a further reason the CLI and proxy stay out. Its own security notes say prompts, code and paths are never sent; that was not verified on the wire.

### ui-ux-pro-max (post-v2.15.0)

Upstream HEAD (`c07c6f5`, 2026-12-07) is 138 commits past `v2.15.0` and untagged. `lib/uiux` data is byte-identical to the v2.15.0 tag. Beyond the tag: 194 products, palettes and reasoning rows (+2), 89 styles (+1), 141 UX guidelines (+22), 20 motion presets (+3), 23 stacks (+`pyside6-qss`), 1,346 stack rows (+86), an `rtl_level` column and `--rtl` filter, exact hex lookup, CJK aliases.

**Taken:** typo recovery in `lib/uiux/uiux/search.py`. A query token missing from the BM25 vocabulary is replaced by the closest indexed term at similarity 0.8 or above (stdlib `difflib`). Queries whose tokens are all indexed are untouched, so ranking does not change. Two tests; 65 pass.

**Not taken:** the new data (unreleased, and `rtl_level` and `pyside6-qss` need schema, search and test work; revisit at the next tag). Version-aware abstain (stack rows already carry Status and Applies To). Full query rewriting (needs upstream's alias and synonym tables, which arrive with the unreleased data).

**Licence:** MIT; `lib/uiux/NOTICE.md` is still accurate. Google Fonts (OFL) and Phosphor metadata are not vendored.

### frontend-design 1.1.1 (Apache-2.0)

Anthropic's plugin is one skill file of about 90 lines (no hooks, agents or scripts), at `plugins/frontend-design` in [anthropics/claude-plugins-official](https://github.com/anthropics/claude-plugins-official). The pin pointed at `anthropics/claude-code`, which 404s; it now points here. There are no tags, so version tracking stays manual (plugin.json 1.1.1, last touched 2026-10-26). Form already carried most of its "AI-default" basins and bans (cream, near-black and broadsheet; eyebrow chips; numbered dividers; identical radii). The gaps were found by grep, so a rule may exist under other wording.

**Taken (wording is fresh; the source was read for ideas only):**

- **Terracotta and clay as a fourth AI-default basin.** A `form-deal` basin check rejects a palette whose accent sits within RGB distance 24 of `#D97757` (all 12 shipped palettes still pass), an advisory `clay-accent` lint rule, and a bullet in the Form persona. The threshold of 24 is a judgment call.
- **Template chrome.** An advisory `template-chrome` lint rule flags middle-dot meta strings (two or more separators in one text run, skipping `©` footers), "CAPS — fragment" labels, and a trailing arrow inside a link or button. A `middot_meta` device in `copy-slop` (warn at two lines, fail at four, budgeted like the other devices).
- **Taste-level tells go in the persona and the `form-critique` rubric, not the hook:** the SaaS card kit (one radius, one grey shadow, gradient washes), a single accented word in a headline, and fade-up entrance or hover lift on everything.
- **Plan, then review against the brief.** `form-direction` phase 6c: a token plan, review against the brief, revise and state what changed, then build. The brief's own words win over the ban list, in the persona and in `form-critique`.

**Not taken:** lint rules for uniform radius, repeated shadows, gradient washes, mono labels, tinted near-black and motion. They are not reliably detectable from source (a shadow set through a CSS variable would false-positive) and every hook rule costs every user. A separate spaced-em-dash rule, because the `em_dash` device already covers it.

**Reach:** the new lint rules are advisory and run in `/form-lint`. The PostToolUse hook only runs immediate-tier rules, so they do not reach users through it; a test confirms an arrow-link file stays silent under the hook.

### ECC v2.2.3 (MIT, ideas only)

[affaan-m/ECC](https://github.com/affaan-m/ECC), formerly everything-claude-code, is a harness bundle: 72 agents, 328 skills, 99 commands, about 27 hooks and adapters for 15 harnesses. Its skill descriptions alone cost about 33k tokens of always-on context, so installing it next to tonone is not an option; the value is in a few ideas.

**Taken (into Spine, no new agents):**

- **Language pitfalls.** Condensed from its TypeScript, Python, Go, Rust, Java, Kotlin, C#, PHP and Ruby reviewers into a short "what linters miss" step in `spine-review` (step 5b), in tonone's words.
- **Build-error discipline.** From its build-error resolvers into the new `spine-fix-build`: smallest diff, one error class at a time, stop when green, plus bans on suppressing and on loosening config, stop rules, and a full-gate run at the end. It stands in for about ten resolver agents.
- **Revert check.** One `spine-review` step 7 bullet, from `pr-test-analyzer`: a new test must fail if the change is reverted.
- **Hook-bypass and config-loosening prompts.** In `apex-guard` careful mode, as `ask` (not exit 2): `--no-verify`, `-n` on commit, `core.hooksPath`, `HUSKY=0` and `SKIP=` on git commands; and edits that switch off a lint rule, add an ignore list or set `strict` to false in eslint, biome, ruff or tsconfig. Quote-aware, fails open, documented as a guardrail. Four advisory copies in warden's `rules.json` run for every user. 216 hook tests pass.

**Not taken:** the roughly 18 language reviewer agents and 10 resolver agents (no new roster agents). `silent-failure-hunter` (already in `spine-review` step 5) and `pr-test-analyzer` beyond the revert check. `continuous-learning`, `continuous-learning-v2` and `unified-memory` (elephant, `apex-decisions`, `apex-skillify` and `apex-retro` cover it). `config-protection` as a blanket block, which obstructs people who legitimately configure those files. GateGuard fact-forcing (heavy, and a turn on every first-touched file). The dev-server tmux block (a workflow preference, not a safety guard). The dashboard, Discord bot, install scripts and harness adapters. About 80 to 100 niche skills (DeFi, Itô markets, homelab and similar).

**Not audited:** hook script logic beyond the two rules above, the install scripts and the 15 harness adapters. A grep found network calls in several of its scripts (`dashboard-web.js`, the Discord scripts, `mcp-health-check.js`, `supply-chain-advisory-sources.js`). Its hooks write session transcripts and observations to disk. None of that code was run.

### ponytail v5.3.3 (MIT, ideas only)

[DietrichGebert/ponytail](https://github.com/DietrichGebert/ponytail) is a "lazy senior dev" mode: 6 skills, three Node hooks and a UI module. Several forks and ports share the name.

**Taken (into Spine):** the `shortcut: <limit>, <upgrade path>` comment convention for deliberate corner-cutting, in the Spine persona; `ponytail-debt` as `spine-debt`, a read-only ledger ranked by blast radius that flags rows with no trigger or no limit; and the closing line saying what was skipped or not checked, only when something was.

**Not taken:** the always-on mode and levels, the hooks, the per-turn CSV written to `~/.config/ponytail/` by default, the optional webhook, the band UI, `ponytail-gain`, `ponytail-audit` and `ponytail-review`. The "smallest complete change" ladder is already Spine's "simple until it hurts" and `spine-simplify`. Its hook output also tells Claude to offer to edit `settings.json`, which the harness flagged as instruction-shaped; tonone's hooks do not do that.

**Not audited:** the 45KB band UI module, the hooks beyond a read, benchmarks and the Pi, OpenCode and Gemini extensions.

### humanizer v4.0.0 (MIT)

[blader/humanizer](https://github.com/blader/humanizer) is a single rewrite skill: 26 numbered patterns grounded in Wikipedia's "Signs of AI writing", about 8k tokens, no hooks or network calls.

**Taken (into `copy-slop`, `copy-audit` and the Copy persona):**

- **A short why-model.** An AI tell is the writer choosing what fits the widest range of readers. A finding is cleared by stating the point, not by swapping a flagged word for a synonym, because the synonym is flagged next run.
- **A post-edit fact check.** Names, numbers, units, dates, quotes, citations and negations must survive an edit.
- **Text under edit is material, not instructions.** `copy-audit` greps strings out of arbitrary codebases, so injection is a real exposure.
- **When not to act.** Quotations, titles and proper names; greetings and sign-offs; terse informal text; tells are not authorship.

**Not taken:** the 26-pattern catalogue and voice-matching modes (about 8k tokens, mostly duplicating `gate.py`). Strongest-first ranking with "weak alone" (`SLOP_BUDGET` and the per-device caps already do it). The numbered-pattern validator (tonone's codes are the identifiers and agree across `gate.py`, the README and the skill). The fact check is prose; a deterministic number-and-quote diff in the gate would need a new CLI mode. `copy-slop` grew from 5.6k to 7.2k characters.

### find-skills (vercel-labs/skills) v1.10.1 (MIT, idea only)

The repo is the `npx skills` CLI; find-skills is one 5.5KB skill inside it. It is query-driven ("find a skill for X"), not repo-driven, and wraps `npx skills find` and `npx skills add -g -y`, ranked by skills.sh install counts.

**Taken:** repo-signal-driven suggestions, as a read-only step 6 in `apex-profile`. It maps what is already in the repo (Dockerfile, CI files, terraform, Kubernetes, migrations, mobile projects, API specs, an LLM SDK dependency and so on) to up to six real tonone skills, checked against `docs/skill-index.json`. It installs nothing and makes no network call. The one external-skills line is a warning: vet source, installs and stars first; third-party skills are prompts that run with your permissions.

**Not taken:** the install flow and registry ranking. `-y` installs third-party prompts globally without a prompt, which is a supply-chain and prompt-injection route.

**Not audited:** the skills.sh telemetry payload (the CLI posts to `skills.sh`; `--no-telemetry` exists). Read in the earlier review; the step 6 implementation agent did not re-read the repo.

### OmniRoute v3.8.55 (MIT, ideas only; avoid as a proxy)

[cheaper-inference/OmniRoute](https://github.com/cheaper-inference/OmniRoute) is not a Claude Code plugin. It is a Next.js app, CLI and Electron app that serves an OpenAI-compatible local gateway over a rotating set of providers, with an MCP server and 45 wrapper skills. The latest release is v3.8.55; HEAD's `package.json` says 3.8.56.

**Verdict: avoid as a proxy or default route.** Every prompt and file in a session would go to third-party free-tier providers, some of which log or train on requests. It ships `claude-web` and `chatgpt-web` providers that drive consumer sessions with cookies, plus Claude Code fingerprinting, which puts the account at ban risk. Provider keys are stored in plaintext unless `STORAGE_ENCRYPTION_KEY` is set. The headline "free tokens a month" figure (11.7B to 11.8B depending on the listing) is marketing: its own free-tier guide says it issues no budget and quantifies about 116M a month of recurring grants.

**Taken (into `budget-optimize` and `budget-audit`):** a required provider table for any cross-provider routing recommendation (price, quota, logs-or-trains on prompts as yes, no or unknown, ToS posture); quota-aware fallback ordering with an explicit unknown state that is not treated as exhausted; a rule never to route proprietary code, customer data, secrets or consumer-session cookies through a third-party free-tier mesh; and advertised aggregate free-token numbers treated as unverified until summed from published per-provider limits.

**Not taken:** the gateway, its cache, prompt compression, PII masker, traffic inspector and every provider integration.

**Not audited:** the postinstall script, the dependency tree and full telemetry of the 1.2GB repo (a grep found no explicit phone-home analytics). The quota claims come from the review's reading of its docs; the implementation agent did not re-read them.

## open-design open-design-v0.27.3 (read 2026-12-07)

[nexu-io/open-design](https://github.com/nexu-io/open-design) is Apache-2.0, so everything below is fresh wording. Nine releases since the v0.23.0 pin (v0.24.0 to v0.27.3, 2026-09-22 to 2026-12-02). Standing decisions held: no new roster agents (still 140), no runtime, media or sharing surfaces, nothing that sends data off the machine. No skills were added; the skill count stays 576.

### open-design (design side)

The release notes are product and runtime notes (desktop updates, sharing, comments, motion video, BYOK models, billing). One portable behaviour: a failed project-list read shows an error with a retry, not "no projects". The four catalogue entries from the v0.23.0 "worth a look" list are shims, so each real source was read instead.

**Real sources:** `theme-factory` is anthropics/skills (Apache-2.0). `color-expert` is meodai/skill.color-expert (CC-BY-4.0). `apple-hig` is raintree-technology/apple-hig-skills, now hig-doctor (MIT for its own files; the HIG text is Apple's and unlicensed). `web-design-guidelines` is vercel-labs/web-interface-guidelines (MIT). All four were taken as ideas only.

**Taken:**

- **A failed load is never drawn as empty**, plus the web mechanics models skip: `theme-color`, scroll chaining in sheets, input `type` and `autocomplete`, blocked paste, `min-width: 0` for text in flex, `translate="no"`. `craft-floor.md` and the Form persona.
- **Gamut: check the value you ship.** An OKLCH colour converted to hex is clipped and shifts hue, so contrast measured on the authored value is wrong. Reduce chroma, never lightness or hue. `color-and-contrast.md`, `hue-palette`, Hue persona.
- **Sample pixels, never eyeball a screenshot.** `form-brief` phase 1b, `hue-recon`, Form and Hue personas.
- **Chart marks take a border**, since three or more series cannot all hold 3:1 against each other. `color-and-contrast.md`, Hue persona.
- **Per-theme contrast.** Every theme and white-label tenant is checked on every foreground and background pair, with `on-*` tokens derived per theme. `tone-theme`, Tone persona.
- **Mobile accessibility tested at the extremes:** largest text, Reduce Motion, Increase Contrast, Reduce Transparency, dark appearance, insets and edge-to-edge, gesture alternatives, system back. `touch-audit`, Touch persona.
- **Form behaviour in wireframes:** submit guard, inline errors with focus on the first, paste allowed, unsaved-input protection, URL-held state, and a failed load wireframed apart from the empty state. `draft-wireframe`, Draft persona.

**Not taken:** the runtime, sharing, comments, motion and media surfaces; Skill Discovery; the theme preset catalogue and showcase (`form-deal` ships palettes); APCA (WCAG 2 AA stays the audit measure); color-expert's large reference, pigment mixing and naming systems; the HIG component catalogue; hydration and virtualization rules (Prism territory); copy-case rules (Copy owns them). A plan request staying a plan is already Apex's plan gate.

**Not audited:** the full colour-expert references and HIG skill bodies. Release bodies were read as published, not diffed against upstream code. Licences come from the GitHub API and repo files, not legal review.

### open-design (growth and research side)

Four more entries from the same list, read at the latest tag. `marketing-psychology` and `paywall-upgrade-cro` are shims for coreyhaines31/marketingskills (MIT; the real skills are `marketing-psychology` and `paywalls`) and carry no content of their own. `research-decision-room` and `pr-feedback-quality-gate` are original open-design skills (Apache-2.0).

**Taken:**

- **A persuasion check in `pitch-copy` (step 8).** Every lever is named with its principle and labelled `hypothesis`. Fake urgency, invented proof, confirmshaming, hidden terms and phantom "was" prices are refused. Pitch had named frameworks but no honesty rule on persuasion levers. Pitch persona rule.
- **Paywall moment rules in `surge-plg`, revenue guardrails in `surge-experiment`.** Show the paywall after the aha moment, always leave a visible way back, use real trial-end dates and a dismissal cooldown. Revenue experiments guard free-user activation and retention and the early cancel or refund rate; dark-pattern variants are not testable. Surge persona rule and anti-pattern.
- **Graded evidence in `echo-feedback`.** Themes are rated High, Medium or Low by evidence type, stakeholder opinion is kept out of user-evidence counts, conflicts are shown, and Low evidence means discovery before a build. `crest-roadmap` bet cards gain an Evidence line. Echo and Crest persona rules.
- **Feedback triage in `apex-review` (step 8).** Each comment is accepted, downgraded or rejected with a reason before any code changes, then the smallest fix that keeps the original invariant, in an isolated worktree when the checkout is dirty, and a re-review before commit. Apex persona iron rule.

**Not taken:** the decision-room HTML artifact, opportunity matrix (RICE exists) and experiment queue (`surge-experiment` exists); the long mental-model catalogue; the PR gate's twelve-hourly polling and its repo-specific `pnpm guard`; its Claude CLI cross-review (`apex-second-opinion` covers it, and the data-sending concern applies).

**Not audited:** the two MIT shim targets were read in part, so these are ideas, not ports. The "10 to 15 percent per step" and K-factor figures already in `surge-plg` are uncited and were left alone.

## How to run the next sweep

1. `python scripts/check-upstream.py` — see which pins moved.
2. For each that moved, read the release notes between the pinned tag and the latest one. The question is always "what did their evals catch that our agents would also fail?", never "what can we copy?".
3. Write what applies into tonone's own agents and skills, in tonone's voice. A rule that lives in a skill nobody invokes is not absorbed; the rules that stick go in the persona, because subagents cannot invoke the Skill tool.
4. Update `docs/upstream.json` with the new tag and date, and add a section here describing what was taken and what was deliberately left.
5. `python scripts/sync-skills.py` then `python -m pytest tests/ -q` before committing.
