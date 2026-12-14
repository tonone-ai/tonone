//! Smoke-test hook: consumes the event, prints nothing, exits 0.

use serde_json::Value;

pub fn run(_event: &Value) {}
