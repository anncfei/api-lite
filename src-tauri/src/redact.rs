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
pub fn is_sensitive_key(key: &str) -> bool {
    matches!(
        normalized_key(key).as_str(),
        "password"
            | "passwd"
            | "pwd"
            | "secret"
            | "clientsecret"
            | "token"
            | "accesstoken"
            | "refreshtoken"
            | "idtoken"
            | "apikey"
            | "key"
            | "session"
            | "signature"
            | "sign"
    )
}

fn is_sensitive_header(key: &str) -> bool {
    SENSITIVE_HEADERS.contains(&key.to_ascii_lowercase().as_str())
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

/// Redact sensitive query parameters while preserving the URL shape.
pub fn redact_url(raw: &str) -> String {
    let Ok(mut url) = url::Url::parse(raw) else {
        return raw.to_string();
    };
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    if !pairs.iter().any(|(key, _)| is_sensitive_key(key)) {
        return raw.to_string();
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
    if let Some(body) = request.get_mut("body") {
        redact_body(body);
    }
    // Keep the request shape but drop fields that have no safe representation.
    for key in ["cookies", "cookieJar"] {
        if let Some(object) = request.as_object_mut() {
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
    let body_mode = request
        .get("body")
        .and_then(|body| body.get("mode"))
        .cloned()
        .unwrap_or_else(|| json!("none"));
    json!({
        "id": request.get("id").cloned().unwrap_or(Value::Null),
        "name": request.get("name").cloned().unwrap_or(Value::Null),
        "collectionId": request.get("collectionId").cloned().unwrap_or(Value::Null),
        "folderId": request.get("folderId").cloned().unwrap_or(Value::Null),
        "method": request.get("method").cloned().unwrap_or(Value::Null),
        "url": request
            .get("url")
            .and_then(Value::as_str)
            .map(redact_url)
            .unwrap_or_default(),
        "body": { "mode": body_mode },
    })
}

/// Redact one history row according to the user's detail level.
///
/// Unknown levels fall back to `redacted`, never to full detail.
pub fn redact_history(entry: &mut Value, detail_level: &str) {
    let level = detail_level.to_ascii_lowercase();
    if let Some(url) = entry.get("url").and_then(Value::as_str) {
        let redacted_url = redact_url(url);
        entry["url"] = json!(redacted_url);
    }
    if level == "metadata" {
        let request = entry.get("request").cloned().unwrap_or(Value::Null);
        entry["request"] = metadata_request(&request);
        if let Some(object) = entry.as_object_mut() {
            object.remove("response");
        }
        return;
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
    fn metadata_drops_detail() {
        let mut entry = json!({
            "url": "https://example.com/?api_key=abc",
            "request": {
                "name": "req",
                "method": "POST",
                "url": "https://example.com/?api_key=abc",
                "headers": [{"key": "Authorization", "value": "x"}],
                "body": {"mode": "json", "content": "{\"a\":1}"}
            },
            "response": {"headers": [], "bodyPreview": "{\"ok\":true}"}
        });
        redact_history(&mut entry, "metadata");
        assert!(entry.get("response").is_none());
        assert!(entry["request"].get("headers").is_none());
        assert!(entry["request"]
            .get("body")
            .unwrap()
            .get("content")
            .is_none());
        assert!(!entry["url"].as_str().unwrap().contains("abc"));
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
}
