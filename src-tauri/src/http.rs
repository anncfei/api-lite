use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::models::*;
use crate::paths::DataPaths;
use crate::scripts;
use base64::Engine;
use futures_util::StreamExt;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use reqwest::{Client, Method, Proxy};
use std::collections::HashMap;
use std::io::BufReader;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::ipc::Channel;
use tokio_util::sync::CancellationToken;

const DISPLAY_LIMIT: usize = 10 * 1024 * 1024;
const HARD_LIMIT: u64 = 300 * 1024 * 1024;

pub struct HttpManager {
    tokens: std::sync::Mutex<HashMap<String, CancellationToken>>,
}

impl HttpManager {
    pub fn new() -> Self {
        Self {
            tokens: std::sync::Mutex::new(HashMap::new()),
        }
    }

    pub fn start(&self, id: &str, token: CancellationToken) {
        if let Ok(mut map) = self.tokens.lock() {
            map.insert(id.to_string(), token);
        }
    }

    pub fn cancel(&self, id: &str) {
        if let Ok(map) = self.tokens.lock() {
            if let Some(token) = map.get(id) {
                token.cancel();
            }
        }
    }

    pub fn finish(&self, id: &str) {
        if let Ok(mut map) = self.tokens.lock() {
            map.remove(id);
        }
    }

    pub fn cancel_all(&self) {
        if let Ok(map) = self.tokens.lock() {
            for token in map.values() {
                token.cancel();
            }
        }
    }
}

impl Default for HttpManager {
    fn default() -> Self {
        Self::new()
    }
}

fn header_pairs(headers: &HeaderMap) -> Vec<HeaderPair> {
    headers
        .iter()
        .map(|(k, v)| HeaderPair {
            key: k.as_str().to_string(),
            value: v.to_str().unwrap_or("").to_string(),
        })
        .collect()
}

fn parse_headers(headers: &[HeaderPair]) -> AppResult<HeaderMap> {
    let mut map = HeaderMap::new();
    for pair in headers {
        if pair.key.trim().is_empty() {
            continue;
        }
        let key = pair.key.trim().to_ascii_lowercase();
        if key == "host" || key == "content-length" {
            continue;
        }
        let name = HeaderName::from_bytes(key.as_bytes())
            .map_err(|_| AppError::msg(format!("无效的请求头: {}", pair.key)))?;
        let value = HeaderValue::from_str(&pair.value)
            .map_err(|_| AppError::msg(format!("无效的请求头值: {}", pair.key)))?;
        map.append(name, value);
    }
    Ok(map)
}

fn content_type_for(body: &BodySpec) -> String {
    if let Some(ct) = body.content_type.as_ref().filter(|v| !v.trim().is_empty()) {
        return ct.clone();
    }
    match body.language.as_deref().unwrap_or("json") {
        "json" => "application/json".to_string(),
        "xml" => "application/xml".to_string(),
        "html" => "text/html".to_string(),
        "text" => "text/plain".to_string(),
        _ => "text/plain".to_string(),
    }
}

async fn build_body(body: &BodySpec, headers: &mut HeaderMap) -> AppResult<Option<reqwest::Body>> {
    let mode = body.mode.as_str();
    match mode {
        "" | "none" => Ok(None),
        "raw" => {
            if !headers.contains_key(reqwest::header::CONTENT_TYPE) {
                let ct = content_type_for(body);
                let value = HeaderValue::from_str(&ct)
                    .map_err(|_| AppError::msg(format!("无效的 Content-Type: {ct}")))?;
                headers.insert(reqwest::header::CONTENT_TYPE, value);
            }
            Ok(Some(reqwest::Body::from(body.content.clone().unwrap_or_default())))
        }
        "json" | "xml" | "html" => {
            let ct = match mode {
                "json" => "application/json",
                "xml" => "application/xml",
                _ => "text/html",
            };
            if !headers.contains_key(reqwest::header::CONTENT_TYPE) {
                headers.insert(reqwest::header::CONTENT_TYPE, HeaderValue::from_static(ct));
            }
            Ok(Some(reqwest::Body::from(body.content.clone().unwrap_or_default())))
        }
        "urlencoded" => {
            let mut ser = url::form_urlencoded::Serializer::new(String::new());
            for field in body.fields.iter().filter(|f| f.enabled) {
                ser.append_pair(&field.key, &field.value);
            }
            let encoded = ser.finish();
            headers.insert(
                reqwest::header::CONTENT_TYPE,
                HeaderValue::from_static("application/x-www-form-urlencoded"),
            );
            Ok(Some(reqwest::Body::from(encoded)))
        }
        "formdata" => {
            let mut form = reqwest::multipart::Form::new();
            for field in body.form.iter().filter(|f| f.enabled) {
                if field.kind == "file" {
                    let path = field.value.trim();
                    if path.is_empty() {
                        continue;
                    }
                    let file = tokio::fs::File::open(path).await?;
                    let file_name = field
                        .file_name
                        .clone()
                        .or_else(|| {
                            std::path::Path::new(path)
                                .file_name()
                                .and_then(|v| v.to_str())
                                .map(str::to_string)
                        })
                        .unwrap_or_else(|| "file".to_string());
                    let part = reqwest::multipart::Part::stream(reqwest::Body::wrap_stream(
                        tokio_util::io::ReaderStream::new(file),
                    ))
                    .file_name(file_name);
                    form = form.part(field.key.clone(), part);
                } else {
                    form = form.text(field.key.clone(), field.value.clone());
                }
            }
            let boundary = form.boundary().to_string();
            headers.insert(
                reqwest::header::CONTENT_TYPE,
                HeaderValue::from_str(&format!("multipart/form-data; boundary={boundary}"))
                    .map_err(|_| AppError::msg("无效的 multipart boundary"))?,
            );
            Ok(Some(reqwest::Body::wrap_stream(form.into_stream())))
        }
        "binary" => {
            if !headers.contains_key(reqwest::header::CONTENT_TYPE) {
                headers.insert(
                    reqwest::header::CONTENT_TYPE,
                    HeaderValue::from_static("application/octet-stream"),
                );
            }
            let path = body.path.clone().unwrap_or_default();
            let file = tokio::fs::File::open(&path).await?;
            let stream = tokio_util::io::ReaderStream::new(file);
            Ok(Some(reqwest::Body::wrap_stream(stream)))
        }
        "graphql" => {
            let variables = body
                .variables
                .as_deref()
                .filter(|v| !v.trim().is_empty())
                .and_then(|v| serde_json::from_str::<serde_json::Value>(v).ok())
                .unwrap_or_else(|| serde_json::json!({}));
            let payload = serde_json::json!({
                "query": body.query.clone().unwrap_or_default(),
                "variables": variables,
            });
            headers.insert(
                reqwest::header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            Ok(Some(reqwest::Body::from(payload.to_string())))
        }
        _ => Ok(None),
    }
}

fn apply_script_request(request: &mut serde_json::Value, outcome: &ScriptOutcome) {
    if outcome.error.is_some() {
        return;
    }
    let Some(updated) = outcome.request.as_ref() else {
        return;
    };
    if let Some(method) = updated.get("method").and_then(|v| v.as_str()) {
        if !method.trim().is_empty() {
            request["method"] = serde_json::json!(method);
        }
    }
    if let Some(url) = updated.get("url").and_then(|v| v.as_str()) {
        if !url.trim().is_empty() {
            request["url"] = serde_json::json!(url);
        }
    }
    if let Some(headers) = updated.get("headers").and_then(|v| v.as_array()) {
        request["headers"] = serde_json::Value::Array(headers.clone());
    }
}

pub async fn execute(
    mut args: SendArgs,
    channel: Channel<HttpEvent>,
    paths: DataPaths,
    token: CancellationToken,
    db: Db,
) -> AppResult<()> {
    let started = Instant::now();

    if let Some(scripts) = args.scripts.clone() {
        if scripts.enabled && !scripts.pre_request.trim().is_empty() {
            let outcome = scripts::execute(
                "pre",
                &scripts.pre_request,
                &args.request_snapshot,
                &serde_json::json!({}),
                &args.variables,
                &args.env_vars,
                &args.collection_vars,
                &args.global_vars,
            );
            if let Some(err) = outcome.error.as_ref() {
                let _ = channel.send(HttpEvent::Error {
                    message: format!("预请求脚本错误: {err}"),
                    cancelled: false,
                });
                return Ok(());
            }
            let mut snapshot = args.request_snapshot.clone();
            apply_script_request(&mut snapshot, &outcome);
            if let Some(url) = snapshot.get("url").and_then(|v| v.as_str()) {
                args.url = url.to_string();
            }
            if let Some(method) = snapshot.get("method").and_then(|v| v.as_str()) {
                args.method = method.to_string();
            }
            if let Some(headers) = snapshot.get("headers").and_then(|v| v.as_array()) {
                args.headers = headers
                    .iter()
                    .filter_map(|h| {
                        let key = h.get("key").and_then(|v| v.as_str())?;
                        let enabled = h.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true);
                        if !enabled {
                            return None;
                        }
                        Some(HeaderPair {
                            key: key.to_string(),
                            value: h.get("value").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                        })
                    })
                    .collect();
            }
            args.variables = outcome.variables.clone();
            args.env_vars = outcome.env_vars.clone();
            args.collection_vars = outcome.collection_vars.clone();
            args.global_vars = outcome.global_vars.clone();
        }
    }

    let method = Method::from_bytes(args.method.trim().to_ascii_uppercase().as_bytes())
        .map_err(|_| AppError::msg(format!("无效的 HTTP 方法: {}", args.method)))?;
    let url = url::Url::parse(args.url.trim())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::msg("只支持 http/https 请求"));
    }

    let mut headers = parse_headers(&args.headers)?;
    let cookie_store = load_cookies(&paths.cookies_path);
    let cookie_provider = Arc::new(reqwest_cookie_store::CookieStoreMutex::new(cookie_store));

    let mut builder = Client::builder()
        .timeout(Duration::from_millis(args.options.timeout_ms.max(1000)))
        .connect_timeout(Duration::from_millis(args.options.connect_timeout_ms.max(500)))
        .danger_accept_invalid_certs(!args.options.verify_tls)
        .redirect(if args.options.follow_redirects {
            Policy::limited(args.options.max_redirects.max(1))
        } else {
            Policy::none()
        })
        .cookie_provider(cookie_provider.clone());
    if !args.options.http2 {
        builder = builder.http1_only();
    }
    if let Some(ua) = args
        .options
        .user_agent
        .clone()
        .filter(|value| !value.trim().is_empty())
    {
        builder = builder.user_agent(ua);
    } else {
        builder = builder.user_agent("ApiLite/0.1 (+https://github.com/apilite)");
    }
    if let Some(proxy_url) = args.options.proxy.clone().filter(|value| !value.trim().is_empty()) {
        let mut proxy = Proxy::all(proxy_url)?;
        if let (Some(user), Some(pass)) = (
            args.options.proxy_username.clone(),
            args.options.proxy_password.clone(),
        ) {
            proxy = proxy.basic_auth(&user, &pass);
        }
        builder = builder.proxy(proxy);
    }
    let client = builder.build()?;

    let body = build_body(&args.body, &mut headers).await?;
    let mut request = client.request(method.clone(), url.clone()).headers(headers);
    if let Some(body) = body {
        request = request.body(body);
    }

    let response = match request.send().await {
        Ok(response) => response,
        Err(err) => {
            let _ = channel.send(HttpEvent::Error {
                message: format!("请求失败: {err}"),
                cancelled: token.is_cancelled(),
            });
            return Ok(());
        }
    };

    let status = response.status();
    let status_text = status.canonical_reason().unwrap_or("").to_string();
    let response_headers = header_pairs(response.headers());
    let final_url = response.url().to_string();
    let version = match response.version() {
        reqwest::Version::HTTP_2 => "HTTP/2",
        reqwest::Version::HTTP_3 => "HTTP/3",
        _ => "HTTP/1.1",
    };
    let _ = channel.send(HttpEvent::Started {
        status: status.as_u16(),
        status_text: status_text.clone(),
        headers: response_headers.clone(),
        url: final_url.clone(),
        http_version: version.to_string(),
        request_url: url.to_string(),
        method: method.to_string(),
    });

    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let temp_path = paths.temp_dir.join(format!("response-{}.bin", args.id));
    let mut file = tokio::fs::File::create(&temp_path).await?;
    let mut stream = response.bytes_stream();
    let mut total: u64 = 0;
    let mut display_sent: usize = 0;
    let mut truncated = false;
    let mut preview = Vec::new();
    let mut cancelled = false;

    loop {
        tokio::select! {
            _ = token.cancelled() => {
                cancelled = true;
                break;
            }
            item = stream.next() => {
                match item {
                    Some(Ok(bytes)) => {
                        total += bytes.len() as u64;
                        if total > HARD_LIMIT {
                            let _ = channel.send(HttpEvent::Error {
                                message: "响应体超过 300MB，已中止".to_string(),
                                cancelled: false,
                            });
                            break;
                        }
                        use tokio::io::AsyncWriteExt;
                        file.write_all(&bytes).await?;
                        if preview.len() < DISPLAY_LIMIT {
                            let remaining = DISPLAY_LIMIT - preview.len();
                            preview.extend_from_slice(&bytes[..bytes.len().min(remaining)]);
                        }
                        if display_sent < DISPLAY_LIMIT {
                            let remaining = DISPLAY_LIMIT - display_sent;
                            let send_len = bytes.len().min(remaining);
                            if send_len > 0 {
                                let data = base64::engine::general_purpose::STANDARD
                                    .encode(&bytes[..send_len]);
                                let _ = channel.send(HttpEvent::Chunk { data });
                                display_sent += send_len;
                            }
                            if send_len < bytes.len() {
                                truncated = true;
                            }
                        } else {
                            truncated = true;
                        }
                    }
                    Some(Err(err)) => {
                        let _ = channel.send(HttpEvent::Error {
                            message: format!("读取响应失败: {err}"),
                            cancelled: token.is_cancelled(),
                        });
                        break;
                    }
                    None => break,
                }
            }
        }
    }

    use tokio::io::AsyncWriteExt;
    let _ = file.flush().await;
    drop(file);

    if cancelled {
        let _ = tokio::fs::remove_file(&temp_path).await;
        save_cookies(&cookie_provider, &paths.cookies_path);
        let _ = channel.send(HttpEvent::Error {
            message: "请求已取消".to_string(),
            cancelled: true,
        });
        return Ok(());
    }

    if total > HARD_LIMIT {
        let _ = tokio::fs::remove_file(&temp_path).await;
        return Ok(());
    }

    let mut tests = Vec::new();
    if let Some(scripts) = args.scripts.clone() {
        if scripts.enabled && !scripts.tests.trim().is_empty() {
            let text = decode_preview(&preview, &content_type);
            let json_body = serde_json::from_str::<serde_json::Value>(&text).unwrap_or(serde_json::Value::Null);
            let response_ctx = serde_json::json!({
                "code": status.as_u16(),
                "status": status_text.clone(),
                "headers": response_headers.clone(),
                "responseTime": started.elapsed().as_millis() as u64,
                "responseSize": total,
                "text": text,
                "json": json_body,
            });
            let outcome = scripts::execute(
                "test",
                &scripts.tests,
                &args.request_snapshot,
                &response_ctx,
                &args.variables,
                &args.env_vars,
                &args.collection_vars,
                &args.global_vars,
            );
            tests = outcome.tests;
            if let Some(err) = outcome.error.as_ref() {
                tests.push(TestResult {
                    name: "脚本执行".to_string(),
                    passed: false,
                    error: Some(err.clone()),
                });
            }
            args.variables = outcome.variables;
            args.env_vars = outcome.env_vars;
            args.collection_vars = outcome.collection_vars;
            args.global_vars = outcome.global_vars;
        }
    }

    save_cookies(&cookie_provider, &paths.cookies_path);

    let history_id = if args.save_history {
        let preview_text = decode_preview(&preview, &content_type);
        let history = serde_json::json!({
            "name": args.request_snapshot.get("name").and_then(|v| v.as_str()).unwrap_or("请求"),
            "method": method.to_string(),
            "url": final_url,
            "status": status.as_u16(),
            "statusText": status_text,
            "durationMs": started.elapsed().as_millis() as u64,
            "size": total,
            "contentType": content_type,
            "request": args.request_snapshot,
            "response": {
                "headers": response_headers,
                "bodyPreview": preview_text.chars().take(12000).collect::<String>(),
            },
            "tests": tests.clone(),
        });
        db.history_add(history).ok()
    } else {
        None
    };

    let _ = channel.send(HttpEvent::Done {
        duration_ms: started.elapsed().as_millis() as u64,
        size: total,
        truncated,
        temp_path: Some(temp_path.to_string_lossy().to_string()),
        history_id,
        tests,
        variables: args.variables,
        env_vars: args.env_vars,
        collection_vars: args.collection_vars,
        global_vars: args.global_vars,
    });
    Ok(())
}

fn decode_preview(bytes: &[u8], content_type: &str) -> String {
    let charset = content_type
        .split(';')
        .find_map(|part| part.trim().strip_prefix("charset="))
        .map(|v| v.trim_matches('"').to_string());
    if let Some(charset) = charset {
        if let Some(encoding) = encoding_rs::Encoding::for_label(charset.as_bytes()) {
            let (text, _, _) = encoding.decode(bytes);
            return text.into_owned();
        }
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn load_cookies(path: &std::path::Path) -> cookie_store::CookieStore {
    if let Ok(file) = std::fs::File::open(path) {
        if let Ok(store) = cookie_store::serde::json::load(BufReader::new(file)) {
            return store;
        }
    }
    cookie_store::CookieStore::default()
}

fn save_cookies(
    provider: &Arc<reqwest_cookie_store::CookieStoreMutex>,
    path: &std::path::Path,
) {
    if let Ok(store) = provider.lock() {
        if let Ok(mut file) = std::fs::File::create(path) {
            let _ = cookie_store::serde::json::save(&store, &mut file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn parses_headers_and_rejects_host() {
        let headers = parse_headers(&[
            HeaderPair { key: "Host".into(), value: "evil".into() },
            HeaderPair { key: "X-Test".into(), value: "ok".into() },
        ])
        .unwrap();
        assert!(headers.get("host").is_none());
        assert_eq!(headers.get("x-test").unwrap(), "ok");
    }

    #[test]
    fn decodes_utf8_preview() {
        assert_eq!(decode_preview("你好".as_bytes(), "text/plain"), "你好");
    }
}
