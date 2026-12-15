use base64::Engine;
use serde_json::Value;

/// Collect the literal and common encoded representations of a secret.
fn variants(secret: &str) -> Vec<String> {
    let mut out = Vec::new();
    if secret.len() < 2 {
        return out;
    }
    out.push(secret.to_string());
    let encoded = url::form_urlencoded::byte_serialize(secret.as_bytes()).collect::<String>();
    if encoded != secret {
        out.push(encoded);
    }
    let b64 = base64::engine::general_purpose::STANDARD.encode(secret.as_bytes());
    if !b64.is_empty() {
        out.push(b64);
    }
    // JSON-escaped form (without the surrounding quotes).
    if let Ok(json) = serde_json::to_string(secret) {
        if json.len() >= 2 {
            let inner = &json[1..json.len() - 1];
            if inner != secret {
                out.push(inner.to_string());
            }
        }
    }
    out.sort_by_key(|value| std::cmp::Reverse(value.len()));
    out.dedup();
    out
}

fn scrub_string(text: &mut String, replacements: &[String]) {
    for value in replacements {
        if text.contains(value.as_str()) {
            *text = text.replace(value.as_str(), "[REDACTED]");
        }
    }
}

fn scrub_value(value: &mut Value, replacements: &[String]) {
    match value {
        Value::String(text) => scrub_string(text, replacements),
        Value::Array(items) => {
            for item in items {
                scrub_value(item, replacements);
            }
        }
        Value::Object(map) => {
            for item in map.values_mut() {
                scrub_value(item, replacements);
            }
        }
        _ => {}
    }
}

/// Authoritative final pass before a history row reaches SQLite.
///
/// The structural redactor handles known sensitive names and bodies. This pass
/// additionally removes every user-marked secret value (and common encodings)
/// from whatever remains, including values introduced by scripts, URLs or
/// echoed responses. Unknown detail levels use the stricter metadata tier.
pub fn finalize_history(entry: &mut Value, detail_level: &str, secret_values: &[String]) {
    crate::redact::redact_history(entry, detail_level);
    let mut replacements = Vec::new();
    for secret in secret_values {
        replacements.extend(variants(secret));
    }
    if !replacements.is_empty() {
        scrub_value(entry, &replacements);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scrubs_literal_url_encoded_base64_and_json_escaped_secrets() {
        let secret = "s3cr3t \"value\"/x";
        let encoded = url::form_urlencoded::byte_serialize(secret.as_bytes()).collect::<String>();
        let b64 = base64::engine::general_purpose::STANDARD.encode(secret.as_bytes());
        let mut entry = json!({
            "name": "x",
            "request": {
                "method": "GET",
                "url": format!("https://example.test/?q={encoded}"),
                "headers": [{"key": "X-Test", "value": secret}],
                "body": {"mode": "json", "content": serde_json::json!({"v": b64}).to_string()}
            },
            "response": {"headers": [], "bodyPreview": secret},
            "tests": []
        });
        finalize_history(&mut entry, "redacted", &[secret.to_string()]);
        let text = entry.to_string();
        assert!(!text.contains(secret));
        assert!(!text.contains("s3cr3t"));
        assert!(!text.contains(&encoded));
        assert!(!text.contains(&b64));
    }

    #[test]
    fn metadata_removes_query_fragment_name_and_tests() {
        let mut entry = json!({
            "name": "secret name",
            "method": "GET",
            "url": "https://user:pass@example.test/path?token=abc#frag",
            "request": {
                "method": "GET",
                "url": "https://user:pass@example.test/path?token=abc#frag",
                "body": {"mode": "json", "content": "{\"token\":\"abc\"}"}
            },
            "response": {"headers": [], "bodyPreview": "token=abc"},
            "tests": [{"name": "t", "passed": true}]
        });
        finalize_history(&mut entry, "anything-else", &[]);
        assert_eq!(entry["request"]["url"], "https://example.test/path");
        assert!(entry.get("name").is_none());
        assert!(entry.get("tests").is_none());
        assert!(entry.get("response").is_none());
        assert!(!entry.to_string().contains("token"));
    }
}
