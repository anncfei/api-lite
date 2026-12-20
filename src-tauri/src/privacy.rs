use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde_json::Value;

/// Minimum character length for a secret value to take part in value-level
/// scrubbing. Shorter or empty values are skipped: replacing a 1-3 character
/// string would corrupt unrelated history fields (and a tiny value is not a
/// meaningful secret).
///
/// Keep this threshold consistent with the frontend secret scrubber.
pub const MIN_SECRET_SCRUB_LEN: usize = 4;

/// ASCII bytes left unescaped by `encodeURIComponent`, which is how the
/// frontend encodes secret values placed into URLs/query parameters.
const PERCENT_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

/// Collect the literal, percent-encoded, base64, base64url and JSON-escaped
/// representations of a secret. Variants are sorted longest-first and
/// deduplicated so longer encodings are replaced before any shorter substring.
fn variants(secret: &str) -> Vec<String> {
    let mut out = Vec::new();
    if secret.chars().count() < MIN_SECRET_SCRUB_LEN || secret.trim().is_empty() {
        return out;
    }
    // Literal value.
    out.push(secret.to_string());
    // Unified percent-encoding (`%20` for spaces, matching encodeURIComponent).
    out.push(utf8_percent_encode(secret, PERCENT_ENCODE_SET).to_string());
    // Standard base64 with padding.
    out.push(STANDARD.encode(secret.as_bytes()));
    // URL-safe base64 without padding.
    out.push(URL_SAFE_NO_PAD.encode(secret.as_bytes()));
    // JSON-escaped string content (without the surrounding quotes).
    if let Ok(json) = serde_json::to_string(secret) {
        if json.len() >= 2 {
            out.push(json[1..json.len() - 1].to_string());
        }
    }
    out.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    out.dedup();
    out
}

fn replacements(secret_values: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for secret in secret_values {
        out.extend(variants(secret));
    }
    out.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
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

/// Scrub the literal/encoded variants of marked secret values from an
/// in-memory text (used by the Runner kernel before any preview is retained).
pub fn scrub_secret_text(text: &str, secret_values: &[String]) -> String {
    let mut out = text.to_string();
    scrub_string(&mut out, &replacements(secret_values));
    out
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
    let replacements = replacements(secret_values);
    if !replacements.is_empty() {
        scrub_value(entry, &replacements);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scrubs_literal_percent_base64_base64url_and_json_escaped_secrets() {
        let secret = "s3cr3t \"value\"/x";
        let encoded = utf8_percent_encode(secret, PERCENT_ENCODE_SET).to_string();
        let b64 = STANDARD.encode(secret.as_bytes());
        let b64url = URL_SAFE_NO_PAD.encode(secret.as_bytes());
        let json = serde_json::to_string(secret).unwrap();
        let json_inner = &json[1..json.len() - 1];
        let mut entry = json!({
            "name": "x",
            "request": {
                "method": "GET",
                "url": format!("https://example.test/?q={encoded}"),
                "headers": [
                    {"key": "X-Literal", "value": secret},
                    {"key": "X-B64", "value": b64},
                    {"key": "X-B64Url", "value": b64url},
                    {"key": "X-Json", "value": json_inner}
                ],
                "body": {"mode": "json", "content": serde_json::json!({"v": b64}).to_string()}
            },
            "response": {
                "headers": [{"key": "X-Resp", "value": b64url}],
                "bodyPreview": format!("{{\"v\":\"{}\"}}", json_inner)
            },
            "tests": []
        });
        finalize_history(&mut entry, "redacted", &[secret.to_string()]);
        let text = entry.to_string();
        assert!(!text.contains(secret));
        assert!(!text.contains("s3cr3t"));
        assert!(!text.contains(&encoded));
        assert!(!text.contains(&b64));
        assert!(!text.contains(&b64url));
        assert!(!text.contains(json_inner));
    }

    #[test]
    fn skips_short_empty_and_whitespace_secrets() {
        assert!(variants("").is_empty());
        assert!(variants("a").is_empty());
        assert!(variants("abc").is_empty());
        assert!(variants("   ").is_empty());
        assert!(variants("  ").is_empty());
        assert!(!variants("abcd").is_empty());

        let mut entry = json!({
            "name": "short",
            "request": {
                "method": "GET",
                "url": "https://example.test/?q=abc",
                "headers": [{"key": "X-Test", "value": "keep abc"}],
                "body": {"mode": "none"}
            }
        });
        finalize_history(
            &mut entry,
            "redacted",
            &["".to_string(), "abc".to_string(), "  ".to_string()],
        );
        assert_eq!(entry["request"]["headers"][0]["value"], "keep abc");
        assert_eq!(entry["request"]["url"], "https://example.test/?q=abc");
        assert_eq!(entry["request"]["method"], "GET");
    }

    #[test]
    fn secret_variants_match_unified_encodings_and_are_deduplicated() {
        let secret = "a?>\"";
        let found = variants(secret);
        assert_eq!(found.len(), 5, "{found:?}");
        for expected in [
            secret.to_string(),
            "a%3F%3E%22".to_string(),
            "YT8+Ig==".to_string(),
            "YT8-Ig".to_string(),
            "a?>\\\"".to_string(),
        ] {
            assert!(
                found.contains(&expected),
                "{expected:?} missing from {found:?}"
            );
        }
        // Spaces use %20 (encodeURIComponent style), not `+`.
        let spaced = variants("ab cd");
        assert!(spaced.contains(&"ab%20cd".to_string()), "{spaced:?}");
        assert!(!spaced.contains(&"ab+cd".to_string()), "{spaced:?}");

        // Literal-only secrets collide across encodings; dedupe must collapse them.
        let deduped = variants("abcdefgh");
        for (index, item) in deduped.iter().enumerate() {
            assert!(!deduped[..index].contains(item), "duplicate: {deduped:?}");
        }
        let combined = replacements(&["abcdefgh".to_string(), "abcdefgh".to_string()]);
        for (index, item) in combined.iter().enumerate() {
            assert!(
                !combined[..index].contains(item),
                "duplicate across secrets: {combined:?}"
            );
        }
    }

    #[test]
    fn metadata_removes_query_fragment_name_and_tests() {
        let mut entry = json!({
            "id": "h-meta",
            "name": "secret name",
            "method": "GET",
            "url": "https://user:pass@example.test/path?token=abc#frag",
            "status": 204,
            "durationMs": 7,
            "size": 0,
            "createdAt": "2026-12-16T09:30:00Z",
            "request": {
                "id": "req-meta",
                "name": "secret request name",
                "method": "GET",
                "url": "https://user:pass@example.test/path?token=abc#frag",
                "headers": [{"key": "X-Test", "value": "metadata-header-sentinel"}],
                "auth": {"type": "bearer", "token": "metadata-auth-sentinel"},
                "body": {"mode": "json", "content": "{\"token\":\"abc\"}"}
            },
            "response": {"headers": [], "bodyPreview": "metadata-response-sentinel"},
            "tests": [{"name": "metadata-test-sentinel", "passed": true}]
        });
        finalize_history(&mut entry, "anything-else", &[]);
        let text = entry.to_string();
        for sentinel in [
            "example.test",
            "/path",
            "token",
            "frag",
            "secret name",
            "secret request name",
            "metadata-header-sentinel",
            "metadata-auth-sentinel",
            "metadata-response-sentinel",
            "metadata-test-sentinel",
        ] {
            assert!(!text.contains(sentinel), "{sentinel} leaked: {text}");
        }
        assert!(entry.get("url").is_none(), "{text}");
        assert!(entry["request"].get("url").is_none(), "{text}");
        assert!(entry["request"].get("name").is_none(), "{text}");
        assert!(entry["request"].get("headers").is_none(), "{text}");
        assert!(entry["request"].get("body").is_none(), "{text}");
        assert!(entry["request"].get("auth").is_none(), "{text}");
        assert_eq!(entry["request"], json!({"id": "req-meta", "method": "GET"}));
        assert!(entry.get("name").is_none());
        assert!(entry.get("tests").is_none());
        assert!(entry.get("response").is_none());
        assert_eq!(entry["id"], "h-meta");
        assert_eq!(entry["detailLevel"], "metadata");
        assert_eq!(entry["method"], "GET");
        assert_eq!(entry["status"], 204);
        assert_eq!(entry["durationMs"], 7);
        assert_eq!(entry["size"], 0);
        assert_eq!(entry["createdAt"], "2026-12-16T09:30:00Z");
    }

    #[test]
    fn redacted_history_url_drops_fragment_and_scrubs_secret_variants() {
        let secret = "fragment-secret";
        let encoded = utf8_percent_encode(secret, PERCENT_ENCODE_SET).to_string();
        let b64 = STANDARD.encode(secret.as_bytes());
        let b64url = URL_SAFE_NO_PAD.encode(secret.as_bytes());
        let mut entry = json!({
            "url": format!("https://example.test/path?q={secret}#{secret}"),
            "request": {
                "method": "GET",
                "url": format!("https://example.test/path?q={encoded}#{b64}"),
                "headers": [{"key": "X-Test", "value": b64url}],
                "body": {"mode": "none"}
            }
        });
        finalize_history(&mut entry, "redacted", &["fragment-secret".to_string()]);
        assert_eq!(entry["detailLevel"], "redacted");
        assert_eq!(entry["url"], "https://example.test/path?q=[REDACTED]");
        assert_eq!(
            entry["request"]["url"],
            "https://example.test/path?q=[REDACTED]"
        );
        assert_eq!(entry["request"]["headers"][0]["value"], "[REDACTED]");
        let text = entry.to_string();
        assert!(!text.contains(secret), "{text}");
        assert!(!text.contains(&encoded), "{text}");
        assert!(!text.contains(&b64), "{text}");
        assert!(!text.contains(&b64url), "{text}");
    }
}
