//! Event input and hook output.

use serde::Deserialize;
use serde_json::Value;
use std::io::{self, Read, Write};
use std::sync::mpsc;
use std::time::Duration;

/// Read all of stdin and parse it as JSON. Unparseable or unreadable input
/// yields `Value::Null`; each hook decides what that means (the JS hook's
/// malformed-input fixture is the spec).
pub fn read_event() -> Value {
    // JS hooks give up (exit 0, silent) when stdin never closes; so do we, so a
    // hook without its own hooks.json timeout can never stall a session.
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let ok = io::stdin().lock().read_to_end(&mut buf).is_ok();
        let _ = tx.send(if ok { buf } else { Vec::new() });
    });
    match rx.recv_timeout(Duration::from_secs(3)) {
        Ok(buf) => parse_lenient(&buf),
        Err(_) => std::process::exit(0),
    }
}

#[cfg(test)]
pub fn read_event_from(mut r: impl Read) -> Value {
    let mut buf = Vec::new();
    if r.read_to_end(&mut buf).is_err() {
        return Value::Null;
    }
    parse_lenient(&buf)
}

/// Accept what `JSON.parse(buf.toString())` accepts, so a guard never goes
/// silent on input the JS guard would have inspected: invalid UTF-8 becomes
/// U+FFFD, lone `\uD800`-`\uDFFF` escapes become `\uFFFD` (JSON.stringify emits
/// them for lone surrogates in a command string), and nesting depth is unbounded
/// (callers run on a big stack, see main.rs).
fn parse_lenient(buf: &[u8]) -> Value {
    let text = String::from_utf8_lossy(buf);
    let fixed = fix_lone_surrogates(&text);
    let mut de = serde_json::Deserializer::from_str(&fixed);
    de.disable_recursion_limit();
    match Value::deserialize(&mut de) {
        Ok(v) if de.end().is_ok() => v,
        _ => Value::Null,
    }
}

fn hex4(b: &[u8]) -> Option<u32> {
    if b.len() < 4 {
        return None;
    }
    let mut n = 0u32;
    for &c in &b[..4] {
        n = n * 16 + (c as char).to_digit(16)?;
    }
    Some(n)
}

fn fix_lone_surrogates(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' || i + 1 >= b.len() {
            out.push(b[i]);
            i += 1;
            continue;
        }
        if b[i + 1] != b'u' {
            out.extend_from_slice(&b[i..i + 2]);
            i += 2;
            continue;
        }
        match hex4(&b[i + 2..]) {
            Some(hi @ 0xD800..=0xDBFF) => {
                let paired = b.get(i + 6..i + 8) == Some(b"\\u")
                    && matches!(hex4(&b[i + 8..]), Some(0xDC00..=0xDFFF));
                if paired {
                    out.extend_from_slice(&b[i..i + 12]);
                    i += 12;
                } else {
                    let _ = hi;
                    out.extend_from_slice(b"\\uFFFD");
                    i += 6;
                }
            }
            Some(0xDC00..=0xDFFF) => {
                out.extend_from_slice(b"\\uFFFD");
                i += 6;
            }
            _ => {
                out.extend_from_slice(&b[i..i + 2]);
                i += 2;
            }
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Write `stdout` verbatim (no added newline), flush, exit with `code`.
/// Write errors (closed pipe) are ignored; the exit code still goes out.
pub fn emit(stdout: &str, code: i32) -> ! {
    let mut out = io::stdout().lock();
    let _ = out.write_all(stdout.as_bytes());
    let _ = out.flush();
    std::process::exit(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_object() {
        assert_eq!(read_event_from(&b"{\"a\":1}"[..])["a"], 1);
    }

    #[test]
    fn bad_input_is_null() {
        assert!(read_event_from(&b"{nope"[..]).is_null());
        assert!(read_event_from(&b""[..]).is_null());
        assert!(read_event_from(&[0xff, 0xfe][..]).is_null());
        assert!(read_event_from(&b"{} x"[..]).is_null());
    }

    fn cmd(raw: &[u8]) -> Value {
        read_event_from(raw)["c"].clone()
    }

    #[test]
    fn lone_surrogates_are_replaced_not_dropped() {
        assert_eq!(cmd(br#"{"c":"a\ud800b"}"#), "a\u{fffd}b");
        assert_eq!(cmd(br#"{"c":"a\uDC00b"}"#), "a\u{fffd}b");
        assert_eq!(cmd(br#"{"c":"a\ud800\u0041"}"#), "a\u{fffd}A");
        assert_eq!(cmd(br#"{"c":"\ud800\ud800\udc00"}"#), "\u{fffd}\u{10000}");
    }

    #[test]
    fn valid_pair_and_escaped_backslash_untouched() {
        assert_eq!(cmd(br#"{"c":"\ud83d\ude00"}"#), "\u{1f600}");
        assert_eq!(cmd(br#"{"c":"\\ud800"}"#), "\\ud800");
        assert_eq!(cmd(br#"{"c":"\u00e9"}"#), "\u{e9}");
    }

    #[test]
    fn invalid_utf8_is_lossy() {
        assert_eq!(cmd(b"{\"c\":\"a\xffb\"}"), "a\u{fffd}b");
    }

    #[test]
    fn deep_nesting_parses() {
        let n = 5000;
        let raw = format!("{}1{}", "[".repeat(n), "]".repeat(n));
        let h = std::thread::Builder::new()
            .stack_size(256 << 20)
            .spawn(move || {
                let v = parse_lenient(raw.as_bytes());
                assert!(v.is_array());
                std::mem::forget(v);
            })
            .unwrap();
        h.join().unwrap();
    }
}
