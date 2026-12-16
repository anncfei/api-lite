use serde_json::{json, Value};

/// Header names whose values must never be written to history.
const SENSITIVE_HEADERS: &[&str] = &[
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
    "x-api-key",
    "api-key",
    "x-auth-token",
    "x-access-token",
    "x-client-secret",
    "x-csrf-token",
    "x-xsrf-token",
];

fn normalized_key(key: &str) -> String {
    key.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Keys that are redacted anywhere in a JSON object.
///
/// Matching is intentionally suffix-based so vendor aliases such as
/// `X-Amz-Signature`, `apiToken`, or `clientSecret` cannot slip through.
const SENSITIVE_SUFFIXES: &[&str] = &[
    "password",
    "passwordhash",
    "passwd",
    "pwd",
    "secret",
    "token",
    "signature",
    "sig",
    "apikey",
    "accesskey",
    "secretkey",
    "privatekey",
    "credential",
    "subscriptionkey",
    "sessionid",
];

pub fn is_sensitive_key(key: &str) -> bool {
    let normalized = normalized_key(key);
    matches!(normalized.as_str(), "key" | "session" | "sign" | "sas")
        || SENSITIVE_SUFFIXES
            .iter()
            .any(|suffix| normalized.ends_with(suffix))
}

fn is_sensitive_header(key: &str) -> bool {
    SENSITIVE_HEADERS.contains(&key.to_ascii_lowercase().as_str()) || is_sensitive_key(key)
}

fn redacted() -> Value {
    json!("[REDACTED]")
}

/// Recursively replace sensitive object values; object keys and array shape are kept.
pub fn redact_value(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, child) in map.iter_mut() {
                if is_sensitive_key(key) {
                    *child = redacted();
                } else {
                    redact_value(child);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                redact_value(item);
            }
        }
        _ => {}
    }
}

fn redact_headers(headers: &mut Value) {
    let Some(items) = headers.as_array_mut() else {
        return;
    };
    for item in items {
        if item
            .get("key")
            .and_then(Value::as_str)
            .map(is_sensitive_header)
            .unwrap_or(false)
        {
            item["value"] = redacted();
        }
    }
}

/// Redact URL credentials and sensitive query parameters while preserving shape.
///
/// Fragments are dropped unconditionally: they are never sent to the server and
/// frequently hold tokens or user data (`#access_token=...`).
pub fn redact_url(raw: &str) -> String {
    let Ok(mut url) = url::Url::parse(raw) else {
        // Unparseable input (for example an unresolved `{{baseUrl}}/path`).
        // Still make a best effort to drop a fragment.
        return raw.split('#').next().unwrap_or("").to_string();
    };
    let had_userinfo = !url.username().is_empty() || url.password().is_some();
    if had_userinfo {
        let _ = url.set_username("");
        let _ = url.set_password(None);
    }
    let had_fragment = url.fragment().is_some();
    if had_fragment {
        url.set_fragment(None);
    }
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    if !pairs.iter().any(|(key, _)| is_sensitive_key(key)) {
        return if had_userinfo || had_fragment {
            url.to_string()
        } else {
            raw.to_string()
        };
    }
    {
        let mut query = url.query_pairs_mut();
        query.clear();
        for (key, value) in pairs {
            if is_sensitive_key(&key) {
                query.append_pair(&key, "[REDACTED]");
            } else {
                query.append_pair(&key, &value);
            }
        }
    }
    url.to_string()
}

/// Keep only scheme, host, port and path. Used where a URL is retained but the
/// query string and fragment may contain user data.
pub fn origin_path_url(raw: &str) -> String {
    let Ok(mut url) = url::Url::parse(raw) else {
        return String::new();
    };
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_query(None);
    url.set_fragment(None);
    url.to_string()
}

fn redact_body(body: &mut Value) {
    let mode = body
        .get("mode")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    match mode.as_str() {
        "" | "none" => {}
        "json" | "graphql" => {
            let content = body
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            match serde_json::from_str::<Value>(&content) {
                Ok(mut parsed) => {
                    redact_value(&mut parsed);
                    body["content"] = json!(parsed.to_string());
                }
                Err(_) => body["content"] = json!("[REDACTED]"),
            }
            body["query"] = json!("");
            body["variables"] = json!("");
        }
        "urlencoded" => {
            if let Some(fields) = body.get_mut("fields").and_then(Value::as_array_mut) {
                for field in fields {
                    if field
                        .get("key")
                        .and_then(Value::as_str)
                        .map(is_sensitive_key)
                        .unwrap_or(false)
                    {
                        field["value"] = redacted();
                    }
                }
            }
        }
        "formdata" => {
            if let Some(form) = body.get_mut("form").and_then(Value::as_array_mut) {
                for field in form {
                    if field
                        .get("key")
                        .and_then(Value::as_str)
                        .map(is_sensitive_key)
                        .unwrap_or(false)
                    {
                        field["value"] = redacted();
                    }
                    if field.get("kind").and_then(Value::as_str) == Some("file") {
                        field["value"] = json!("[FILE]");
                        if field.get("fileName").is_some() {
                            field["fileName"] = json!("[FILE]");
                        }
                    }
                }
            }
        }
        "raw" | "xml" | "html" => {
            body["content"] = json!("[REDACTED: 非结构化请求体]");
        }
        "binary" => {
            body["path"] = json!("[FILE]");
        }
        _ => {
            body["content"] = json!("[REDACTED]");
        }
    }
}

fn redact_auth(auth: &mut Value) {
    for key in ["password", "token", "value", "clientSecret"] {
        if auth.get(key).is_some() {
            auth[key] = redacted();
        }
    }
    redact_value(auth);
}

fn redact_request(request: &mut Value) {
    if let Some(url) = request.get("url").and_then(Value::as_str) {
        let redacted_url = redact_url(url);
        request["url"] = json!(redacted_url);
    }
    if let Some(headers) = request.get_mut("headers") {
        redact_headers(headers);
    }
    if let Some(auth) = request.get_mut("auth") {
        redact_auth(auth);
    }
    if let Some(settings) = request.get_mut("settings") {
        for key in ["proxyUsername", "proxyPassword"] {
            if settings.get(key).is_some() {
                settings[key] = redacted();
            }
        }
        if let Some(proxy) = settings.get("proxy").and_then(Value::as_str) {
            settings["proxy"] = json!(redact_url(proxy));
        }
    }
    if let Some(body) = request.get_mut("body") {
        redact_body(body);
    }
    // Scripts can contain credentials baked into code, so history never stores them.
    if let Some(object) = request.as_object_mut() {
        for key in ["cookies", "cookieJar", "scripts"] {
            object.remove(key);
        }
    }
}

fn redact_response(response: &mut Value) {
    if let Some(headers) = response.get_mut("headers") {
        redact_headers(headers);
    }
    let preview = response
        .get("bodyPreview")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    match serde_json::from_str::<Value>(&preview) {
        Ok(mut parsed) => {
            redact_value(&mut parsed);
            response["bodyPreview"] = json!(parsed.to_string());
        }
        Err(_) => response["bodyPreview"] = json!(""),
    }
}

fn metadata_request(request: &Value) -> Value {
    // The metadata tier keeps only stable identifiers for correlation. URL
    // (host/path/query/fragment), name, headers, body, auth, scripts and cookies
    // are all user data and must never be persisted.
    json!({
        "id": request.get("id").cloned().unwrap_or(Value::Null),
        "method": request.get("method").cloned().unwrap_or(Value::Null),
    })
}

fn sanitize_tests(value: &mut Value) {
    let Some(items) = value.as_array_mut() else {
        return;
    };
    for (index, item) in items.iter_mut().enumerate() {
        let passed = item.get("passed").cloned().unwrap_or(json!(false));
        // Dynamic test names often embed secrets (`"token=" + value`). Keep
        // only a stable ordinal so a serialized history row can be proven
        // free of user data.
        *item = json!({ "name": format!("测试 {}", index + 1), "passed": passed });
    }
}

/// Redact one history row according to the user's detail level.
///
/// Unknown levels fall back to the stricter metadata tier.
pub fn redact_history(entry: &mut Value, detail_level: &str) {
    let level = detail_level.to_ascii_lowercase();
    if level != "metadata" && level != "redacted" {
        return redact_history(entry, "metadata");
    }
    entry["detailLevel"] = json!(level);
    if level == "metadata" {
        let request = entry.get("request").cloned().unwrap_or(Value::Null);
        entry["request"] = metadata_request(&request);
        if let Some(object) = entry.as_object_mut() {
            // Only scalar metadata (method/status/duration/size/time/id and
            // similar non-sensitive scalars) survives; all free-form user data
            // including the URL is removed.
            for key in [
                "url",
                "name",
                "response",
                "tests",
                "headers",
                "body",
                "auth",
                "scripts",
                "cookies",
                "cookieJar",
            ] {
                object.remove(key);
            }
        }
        return;
    }
    if let Some(url) = entry.get("url").and_then(Value::as_str) {
        let redacted_url = redact_url(url);
        entry["url"] = json!(redacted_url);
    }
    if let Some(tests) = entry.get_mut("tests") {
        sanitize_tests(tests);
    }
    if let Some(request) = entry.get_mut("request") {
        redact_request(request);
    }
    if let Some(response) = entry.get_mut("response") {
        redact_response(response);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_sensitive_headers_auth_and_url() {
        let mut request = json!({
            "url": "https://example.com/api?token=abc&q=hello",
            "headers": [
                {"key": "Authorization", "value": "Bearer secret"},
                {"key": "Accept", "value": "application/json"}
            ],
            "auth": {"type": "basic", "password": "p@ss", "username": "demo"}
        });
        redact_request(&mut request);
        assert_eq!(request["headers"][0]["value"], "[REDACTED]");
        assert_eq!(request["headers"][1]["value"], "application/json");
        assert_eq!(request["auth"]["password"], "[REDACTED]");
        assert!(request["url"].as_str().unwrap().contains("q=hello"));
        assert!(!request["url"].as_str().unwrap().contains("abc"));
    }

    #[test]
    fn redacts_json_body_and_response() {
        let mut request = json!({
            "body": {
                "mode": "json",
                "content": "{\"password\":\"x\",\"nested\":{\"token\":\"y\",\"keep\":1}}"
            }
        });
        redact_request(&mut request);
        let parsed: Value =
            serde_json::from_str(request["body"]["content"].as_str().unwrap()).unwrap();
        assert_eq!(parsed["password"], "[REDACTED]");
        assert_eq!(parsed["nested"]["token"], "[REDACTED]");
        assert_eq!(parsed["nested"]["keep"], 1);

        let mut response = json!({"bodyPreview": "{\"access_token\":\"abc\",\"ok\":true}"});
        redact_response(&mut response);
        let parsed: Value =
            serde_json::from_str(response["bodyPreview"].as_str().unwrap()).unwrap();
        assert_eq!(parsed["access_token"], "[REDACTED]");
        assert_eq!(parsed["ok"], true);
    }

    #[test]
    fn strips_url_userinfo_and_extended_headers() {
        assert_eq!(
            redact_url("https://alice:p@ss@example.com/api?q=1"),
            "https://example.com/api?q=1"
        );
        assert_eq!(
            redact_url("https://alice:p@ss@example.com/api?token=x&q=1"),
            "https://example.com/api?token=%5BREDACTED%5D&q=1"
        );
        let mut request = json!({
            "headers": [
                {"key": "X-Access-Token", "value": "a"},
                {"key": "X-Client-Secret", "value": "b"},
                {"key": "Accept", "value": "application/json"}
            ],
            "settings": {
                "proxy": "http://proxy-user:proxy-pass@127.0.0.1:8080",
                "proxyUsername": "proxy-user",
                "proxyPassword": "proxy-pass"
            },
            "scripts": {"enabled": true, "preRequest": "pm.environment.set('x','secret')", "tests": ""}
        });
        redact_request(&mut request);
        assert_eq!(request["headers"][0]["value"], "[REDACTED]");
        assert_eq!(request["headers"][1]["value"], "[REDACTED]");
        assert_eq!(request["headers"][2]["value"], "application/json");
        assert_eq!(request["settings"]["proxyUsername"], "[REDACTED]");
        assert_eq!(request["settings"]["proxyPassword"], "[REDACTED]");
        assert!(!request["settings"]["proxy"]
            .as_str()
            .unwrap()
            .contains("proxy-pass"));
        assert!(request.get("scripts").is_none());
    }

    #[test]
    fn history_tests_keep_only_ordinal_and_result() {
        let mut entry = json!({
            "url": "https://example.com",
            "tests": [
                {"name": "ok", "passed": true, "error": null},
                {"name": "bad", "passed": false, "error": "expected secret-token"}
            ]
        });
        redact_history(&mut entry, "redacted");
        assert_eq!(entry["tests"][0]["name"], "测试 1");
        assert_eq!(entry["tests"][1]["name"], "测试 2");
        assert_eq!(entry["tests"][1]["passed"], false);
        assert!(entry.to_string().find("secret-token").is_none());
    }

    #[test]
    fn metadata_still_sanitizes_test_errors() {
        let mut entry = json!({
            "url": "https://alice:secret@example.com/x",
            "request": {"method": "GET", "url": "https://alice:secret@example.com/x"},
            "tests": [{"name": "bad", "passed": false, "error": "token=secret"}]
        });
        redact_history(&mut entry, "metadata");
        let text = entry.to_string();
        assert!(!text.contains("alice"), "{text}");
        assert!(!text.contains("token=secret"), "{text}");
        assert!(entry.get("tests").is_none(), "{text}");
    }

    #[test]
    fn redacts_vendor_aliases_and_keeps_non_secrets() {
        let sentinels = [
            "SIG_AWS_QUERY",
            "SIG_AWS_HEADER",
            "SIG_GOOG_HEADER",
            "SIG_JSON_TOKEN",
            "SIG_JSON_AUTH",
            "SIG_JSON_CLIENT",
            "SIG_PROXY",
            "SIG_RESPONSE",
            "SIG_TEST_NAME",
        ];
        let mut entry = json!({
            "url": "https://example.com/x?X-Amz-Signature=SIG_AWS_QUERY&X-Amz-Date=20261211T000000Z",
            "request": {
                "url": "https://example.com/x?X-Amz-Credential=SIG_AWS_QUERY",
                "headers": [
                    {"key": "X-Amz-Security-Token", "value": "SIG_AWS_HEADER"},
                    {"key": "X-Goog-Signature", "value": "SIG_GOOG_HEADER"},
                    {"key": "X-Amz-Date", "value": "20261211T000000Z"},
                    {"key": "X-Amz-Content-Sha256", "value": "ABC123"}
                ],
                "body": {
                    "mode": "json",
                    "content": "{\"apiToken\":\"SIG_JSON_TOKEN\",\"auth_token\":\"SIG_JSON_AUTH\",\"clientSecret\":\"SIG_JSON_CLIENT\",\"tokenCount\":3,\"keep\":true}"
                },
                "settings": {"proxy": "http://user:SIG_PROXY@127.0.0.1:8080"}
            },
            "response": {"bodyPreview": "{\"accessToken\":\"SIG_RESPONSE\",\"ok\":true}"},
            "tests": [{"name": "token=SIG_TEST_NAME", "passed": false, "error": "SIG_TEST_NAME"}]
        });
        redact_history(&mut entry, "redacted");
        let text = entry.to_string();
        for sentinel in sentinels {
            assert!(!text.contains(sentinel), "{sentinel} leaked: {text}");
        }
        assert!(text.contains("20261211T000000Z"), "{text}");
        assert!(text.contains("ABC123"), "{text}");
        assert!(text.contains("tokenCount"), "{text}");
        assert_eq!(entry["tests"][0]["name"], "测试 1");
    }

    #[test]
    fn metadata_redacts_vendor_aliases_and_dynamic_names() {
        let mut entry = json!({
            "url": "https://example.com/x?X-Amz-Signature=SIG_META_QUERY&X-Amz-Security-Token=SIG_META_TOKEN",
            "request": {
                "name": "req",
                "method": "GET",
                "url": "https://example.com/x?X-Amz-Signature=SIG_META_QUERY",
                "body": {"mode": "json", "content": "{\"apiToken\":\"SIG_META_BODY\"}"}
            },
            "tests": [{"name": "SIG_META_TEST", "passed": true}]
        });
        redact_history(&mut entry, "metadata");
        let text = entry.to_string();
        for sentinel in [
            "SIG_META_QUERY",
            "SIG_META_TOKEN",
            "SIG_META_BODY",
            "SIG_META_TEST",
        ] {
            assert!(!text.contains(sentinel), "{sentinel} leaked: {text}");
        }
        assert!(entry.get("tests").is_none(), "{text}");
    }

    #[test]
    fn leaves_non_sensitive_urls_and_headers_unchanged() {
        assert_eq!(
            redact_url("https://example.com/path?q=hello&page=2"),
            "https://example.com/path?q=hello&page=2"
        );
        let mut request = json!({
            "url": "https://example.com/path",
            "headers": [{"key": "Accept", "value": "application/json"}]
        });
        redact_request(&mut request);
        assert_eq!(request["url"], "https://example.com/path");
        assert_eq!(request["headers"][0]["value"], "application/json");
    }

    #[test]
    fn metadata_drops_detail() {
        let mut entry = json!({
            "id": "h-meta",
            "url": "https://example.com/?api_key=abc",
            "status": 200,
            "durationMs": 12,
            "size": 34,
            "createdAt": "2026-12-16T00:00:00Z",
            "request": {
                "id": "req-meta",
                "name": "req",
                "method": "POST",
                "url": "https://example.com/?api_key=abc",
                "headers": [{"key": "Authorization", "value": "x"}],
                "auth": {"type": "bearer", "token": "abc"},
                "body": {"mode": "json", "content": "{\"a\":1}"},
                "scripts": {"enabled": true, "preRequest": "secret"}
            },
            "response": {"headers": [], "bodyPreview": "{\"ok\":true}"}
        });
        redact_history(&mut entry, "metadata");
        let text = entry.to_string();
        assert!(!text.contains("example.com"), "{text}");
        assert!(!text.contains("api_key"), "{text}");
        assert!(!text.contains("\"name\""), "{text}");
        assert!(!text.contains("secret"), "{text}");
        assert!(entry.get("url").is_none(), "{text}");
        assert!(entry.get("name").is_none(), "{text}");
        assert!(entry.get("response").is_none());
        assert!(entry.get("tests").is_none());
        assert_eq!(
            entry["request"],
            json!({"id": "req-meta", "method": "POST"})
        );
        assert!(entry["request"].get("url").is_none());
        assert!(entry["request"].get("name").is_none());
        assert!(entry["request"].get("headers").is_none());
        assert!(entry["request"].get("body").is_none());
        assert!(entry["request"].get("auth").is_none());
        assert!(entry["request"].get("scripts").is_none());
        assert_eq!(entry["id"], "h-meta");
        assert_eq!(entry["status"], 200);
        assert_eq!(entry["durationMs"], 12);
        assert_eq!(entry["size"], 34);
        assert_eq!(entry["createdAt"], "2026-12-16T00:00:00Z");
    }

    #[test]
    fn raw_and_binary_bodies_are_not_stored() {
        let mut request = json!({
            "body": {"mode": "raw", "content": "token=abc"},
            "auth": {"type": "bearer", "token": "abc"}
        });
        redact_request(&mut request);
        assert_eq!(request["body"]["content"], "[REDACTED: 非结构化请求体]");
        assert_eq!(request["auth"]["token"], "[REDACTED]");

        let mut request = json!({"body": {"mode": "binary", "path": "C:/secret.bin"}});
        redact_request(&mut request);
        assert_eq!(request["body"]["path"], "[FILE]");
    }

    #[test]
    fn redacts_form_fields_and_hides_files() {
        let mut request = json!({
            "body": {
                "mode": "formdata",
                "form": [
                    {"key": "password", "value": "p", "kind": "text"},
                    {"key": "note", "value": "kept", "kind": "text"},
                    {"key": "avatar", "value": "x", "fileName": "secret.png", "kind": "file"}
                ]
            }
        });
        redact_request(&mut request);
        assert_eq!(request["body"]["form"][0]["value"], "[REDACTED]");
        assert_eq!(request["body"]["form"][1]["value"], "kept");
        assert_eq!(request["body"]["form"][2]["value"], "[FILE]");
        assert_eq!(request["body"]["form"][2]["fileName"], "[FILE]");
    }

    #[test]
    fn origin_path_drops_userinfo_query_and_fragment() {
        assert_eq!(
            origin_path_url("https://user:pw@example.com/a/b?token=x#frag"),
            "https://example.com/a/b"
        );
        assert_eq!(origin_path_url("not a url"), "");
    }

    #[test]
    fn sensitive_key_matching_normalizes_vendor_names() {
        for key in [
            "X-Amz-Signature",
            "apiToken",
            "client_secret",
            "X-Api-Key",
            "passwordHash",
            "sessionId",
        ] {
            assert!(is_sensitive_key(key), "{key}");
        }
        for key in ["tokenCount", "keyword", "path", "Accept", "monkey"] {
            assert!(!is_sensitive_key(key), "{key}");
        }
    }

    #[test]
    fn redacts_sensitive_query_but_keeps_normal_params() {
        assert_eq!(
            redact_url("https://example.com/p?api_key={{SECRET_zr8tdc5w}}&page=2#frag"),
            "https://example.com/p?api_key=%5BREDACTED%5D&page=2"
        );
        assert_eq!(
            redact_url("https://example.com/p?api_key=secret"),
            "https://example.com/p?api_key=%5BREDACTED%5D"
        );
        assert_eq!(
            redact_url("https://example.com/p?q=hello"),
            "https://example.com/p?q=hello"
        );
    }

    #[test]
    fn redact_url_always_strips_fragment() {
        assert_eq!(
            redact_url("https://example.com/path?q=hello&page=2#frag"),
            "https://example.com/path?q=hello&page=2"
        );
        assert_eq!(
            redact_url("https://example.com/path#access_token=secret"),
            "https://example.com/path"
        );
        assert_eq!(
            redact_url("https://alice:p@ss@example.com/api?q=1#frag"),
            "https://example.com/api?q=1"
        );
        // Unparseable templates still lose their fragment.
        assert_eq!(
            redact_url("{{baseUrl}}/path?q=1#frag"),
            "{{baseUrl}}/path?q=1"
        );
        let mut request = json!({
            "url": "https://example.com/path?q=hello#frag",
            "headers": [{"key": "Accept", "value": "application/json"}]
        });
        redact_request(&mut request);
        assert_eq!(request["url"], "https://example.com/path?q=hello");
    }

    #[test]
    fn metadata_omits_url_and_every_free_form_field() {
        let mut entry = json!({
            "id": "h1",
            "name": "name-sentinel",
            "method": "PUT",
            "url": "https://host-sentinel.example/path-sentinel?token=query-sentinel#fragment-sentinel",
            "status": 202,
            "statusText": "Accepted",
            "durationMs": 45,
            "size": 67,
            "contentType": "application/json",
            "createdAt": "2026-12-16T09:00:00Z",
            "request": {
                "id": "req1",
                "name": "request-name-sentinel",
                "method": "PUT",
                "url": "https://host-sentinel.example/path-sentinel?token=query-sentinel#fragment-sentinel",
                "headers": [{"key": "X-Test", "value": "header-sentinel"}],
                "body": {"mode": "json", "content": "{\"v\":\"body-sentinel\"}"},
                "auth": {"type": "bearer", "token": "auth-sentinel"},
                "scripts": {
                    "enabled": true,
                    "preRequest": "script-sentinel",
                    "tests": "script-sentinel"
                },
                "cookies": ["cookie-sentinel"]
            },
            "response": {
                "headers": [{"key": "X-Resp", "value": "response-sentinel"}],
                "bodyPreview": "response-sentinel"
            },
            "tests": [{"name": "test-sentinel", "passed": false, "error": "test-sentinel"}],
            "headers": [{"key": "X-Top", "value": "top-header-sentinel"}],
            "body": {"mode": "raw", "content": "top-body-sentinel"},
            "auth": {"type": "bearer", "token": "top-auth-sentinel"},
            "scripts": {"enabled": true, "preRequest": "top-script-sentinel"}
        });
        redact_history(&mut entry, "metadata");
        let text = entry.to_string();
        for sentinel in [
            "host-sentinel",
            "path-sentinel",
            "query-sentinel",
            "fragment-sentinel",
            "name-sentinel",
            "request-name-sentinel",
            "header-sentinel",
            "body-sentinel",
            "auth-sentinel",
            "script-sentinel",
            "cookie-sentinel",
            "response-sentinel",
            "test-sentinel",
            "top-header-sentinel",
            "top-body-sentinel",
            "top-auth-sentinel",
            "top-script-sentinel",
        ] {
            assert!(!text.contains(sentinel), "{sentinel} leaked: {text}");
        }
        assert!(entry.get("url").is_none(), "{text}");
        assert!(entry.get("name").is_none(), "{text}");
        assert!(entry.get("response").is_none(), "{text}");
        assert!(entry.get("tests").is_none(), "{text}");
        for key in ["headers", "body", "auth", "scripts", "cookies", "cookieJar"] {
            assert!(entry.get(key).is_none(), "{key} leaked: {text}");
        }
        assert_eq!(entry["request"], json!({"id": "req1", "method": "PUT"}));
        assert_eq!(entry["id"], "h1");
        assert_eq!(entry["method"], "PUT");
        assert_eq!(entry["status"], 202);
        assert_eq!(entry["statusText"], "Accepted");
        assert_eq!(entry["durationMs"], 45);
        assert_eq!(entry["size"], 67);
        assert_eq!(entry["createdAt"], "2026-12-16T09:00:00Z");
    }
}
