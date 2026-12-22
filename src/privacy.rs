// Keeps passwords and keys out of text going to a model. It cannot recognize
// every one. Names, addresses and the like are what the user asks LoRA about.
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

static SENSITIVE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)\b(?:bearer\s+|(?:password|access[_-]?token|api[_-]?key|authorization)\s*[:=]\s*)[^\r\n]+",
        r"|\b(?:gh[pousr]_|github_pat_|sk-)[a-z0-9_-]{15,}",
        r"|https?://[^\s/?#]+[^\s?#]*[?#]\S+",
        r"|(?s:-----BEGIN [^-]*PRIVATE KEY-----.*)",
    )).expect("sensitive text pattern")
});

pub fn for_model(text: &str) -> String {
    SENSITIVE.replace_all(text, "[private]").into_owned()
}

pub fn filter(value: &mut Value) {
    match value {
        Value::String(text) => *text = for_model(text),
        Value::Array(items) => items.iter_mut().for_each(filter),
        Value::Object(map) => map.values_mut().for_each(filter),
        _ => {}
    }
}

#[test]
fn filter_only_changes_sensitive_values() {
    let mut result = serde_json::json!({"page":["Build 205 failed", "Authorization: example", "https://example.org/test?code=sample"]});
    filter(&mut result);
    assert_eq!(
        result["page"],
        serde_json::json!(["Build 205 failed", "[private]", "[private]"])
    );
}
