use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::models::*;
use crate::paths::DataPaths;
use crate::scripts;
use base64::Engine;
use bytes::Bytes;
use futures_util::StreamExt;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use reqwest::{Client, Method, Proxy};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::ipc::Channel;
use tokio::io::AsyncReadExt;
use tokio_util::sync::CancellationToken;

const DISPLAY_LIMIT: usize = 10 * 1024 * 1024;
const HARD_LIMIT: u64 = 300 * 1024 * 1024;
const CLIENT_CACHE_SIZE: usize = 8;

/// Accumulates script variable changes as deltas + tombstones. Script outcomes
/// are never full snapshots, so merging (not replacing) is required.
#[derive(Default, Clone, Debug)]
struct VarDelta {
    set: HashMap<String, String>,
    removed: HashSet<String>,
}

impl VarDelta {
    fn merge(&mut self, set: &HashMap<String, String>, removed: &[String]) {
        for key in removed {
            self.set.remove(key);
            self.removed.insert(key.clone());
        }
        for (key, value) in set {
            self.removed.remove(key);
            self.set.insert(key.clone(), value.clone());
        }
    }

    fn apply_to(&self, target: &mut HashMap<String, String>) {
        for key in &self.removed {
            target.remove(key);
        }
        for (key, value) in &self.set {
            target.insert(key.clone(), value.clone());
        }
    }

    fn removed_vec(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.removed.iter().cloned().collect();
        keys.sort();
        keys
    }
}

struct ClientCache {
    clients: HashMap<String, Client>,
    order: VecDeque<String>,
}

#[derive(Clone)]
pub struct HttpManager {
    tokens: Arc<std::sync::Mutex<HashMap<String, CancellationToken>>>,
    cookie_provider: Arc<reqwest_cookie_store::CookieStoreMutex>,
    cookie_path: Arc<PathBuf>,
    clients: Arc<std::sync::Mutex<ClientCache>>,
}

impl HttpManager {
    pub fn new(cookie_path: impl Into<PathBuf>) -> Self {
        let cookie_path = cookie_path.into();
        let store = load_cookies(&cookie_path);
        Self {
            tokens: Arc::new(std::sync::Mutex::new(HashMap::new())),
            cookie_provider: Arc::new(reqwest_cookie_store::CookieStoreMutex::new(store)),
            cookie_path: Arc::new(cookie_path),
            clients: Arc::new(std::sync::Mutex::new(ClientCache {
                clients: HashMap::new(),
                order: VecDeque::new(),
            })),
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

    fn client_for(&self, options: &HttpOptions) -> AppResult<Client> {
        let key = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            options.follow_redirects,
            options.max_redirects,
            options.verify_tls,
            options.http2,
            options.connect_timeout_ms,
            options.proxy.as_deref().unwrap_or(""),
            options.proxy_username.as_deref().unwrap_or(""),
            options.proxy_password.as_deref().unwrap_or(""),
            options.user_agent.as_deref().unwrap_or(""),
            "v2",
        );
        if let Ok(cache) = self.clients.lock() {
            if let Some(client) = cache.clients.get(&key) {
                return Ok(client.clone());
            }
        }

        let mut builder = Client::builder()
            .connect_timeout(Duration::from_millis(options.connect_timeout_ms.max(500)))
            .danger_accept_invalid_certs(!options.verify_tls)
            .redirect(if options.follow_redirects {
                Policy::limited(options.max_redirects.max(1))
            } else {
                Policy::none()
            })
            .cookie_provider(self.cookie_provider.clone());
        if !options.http2 {
            builder = builder.http1_only();
        }
        if let Some(ua) = options
            .user_agent
            .clone()
            .filter(|value| !value.trim().is_empty())
        {
            builder = builder.user_agent(ua);
        } else {
            builder = builder.user_agent("ApiLite/0.2 (+https://github.com/anncfei/api-lite)");
        }
        if let Some(proxy_url) = options
            .proxy
            .clone()
            .filter(|value| !value.trim().is_empty())
        {
            let mut proxy = Proxy::all(proxy_url)?;
            if let (Some(user), Some(pass)) = (
                options.proxy_username.clone(),
                options.proxy_password.clone(),
            ) {
                proxy = proxy.basic_auth(&user, &pass);
            }
            builder = builder.proxy(proxy);
        }
        let client = builder.build()?;
        if let Ok(mut cache) = self.clients.lock() {
            if cache.clients.len() >= CLIENT_CACHE_SIZE {
                if let Some(oldest) = cache.order.pop_front() {
                    cache.clients.remove(&oldest);
                }
            }
            cache.clients.insert(key.clone(), client.clone());
            cache.order.push_back(key);
        }
        Ok(client)
    }

    fn save_cookies(&self) {
        save_cookies(&self.cookie_provider, &self.cookie_path);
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

fn ensure_content_type(headers: &mut HeaderMap, value: &str) -> AppResult<()> {
    if headers.contains_key(reqwest::header::CONTENT_TYPE) {
        return Ok(());
    }
    let parsed = HeaderValue::from_str(value)
        .map_err(|_| AppError::msg(format!("无效的 Content-Type: {value}")))?;
    headers.insert(reqwest::header::CONTENT_TYPE, parsed);
    Ok(())
}

fn quote_multipart(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], " ")
}

fn multipart_boundary(content_type: &str) -> Option<String> {
    content_type.split(';').find_map(|part| {
        let part = part.trim();
        let value = part.strip_prefix("boundary=")?;
        Some(value.trim_matches('"').to_string())
    })
}

struct MultipartState {
    fields: Vec<FormField>,
    boundary: String,
    index: usize,
    pending: VecDeque<Bytes>,
    file: Option<tokio::fs::File>,
    finished: bool,
}

fn multipart_stream(
    fields: Vec<FormField>,
    boundary: String,
) -> impl futures_util::Stream<Item = Result<Bytes, std::io::Error>> {
    let state = MultipartState {
        fields,
        boundary,
        index: 0,
        pending: VecDeque::new(),
        file: None,
        finished: false,
    };
    futures_util::stream::try_unfold(state, |mut state| async move {
        loop {
            if let Some(chunk) = state.pending.pop_front() {
                return Ok(Some((chunk, state)));
            }
            if let Some(mut file) = state.file.take() {
                let mut buffer = vec![0u8; 64 * 1024];
                match file.read(&mut buffer).await {
                    Ok(0) => {
                        state.pending.push_back(Bytes::from_static(b"\r\n"));
                        continue;
                    }
                    Ok(n) => {
                        buffer.truncate(n);
                        state.file = Some(file);
                        return Ok(Some((Bytes::from(buffer), state)));
                    }
                    Err(err) => return Err(err),
                }
            }
            if state.index >= state.fields.len() {
                if !state.finished {
                    state.finished = true;
                    return Ok(Some((
                        Bytes::from(format!("--{}--\r\n", state.boundary)),
                        state,
                    )));
                }
                return Ok(None);
            }
            let field = state.fields[state.index].clone();
            state.index += 1;
            let name = quote_multipart(&field.key);
            if field.kind == "file" {
                let path = field.value.trim();
                if path.is_empty() {
                    continue;
                }
                let file_name = quote_multipart(
                    field
                        .file_name
                        .as_deref()
                        .filter(|name| !name.is_empty())
                        .unwrap_or_else(|| {
                            std::path::Path::new(path)
                                .file_name()
                                .and_then(|name| name.to_str())
                                .unwrap_or("file")
                        }),
                );
                let header = format!(
                    "--{}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: application/octet-stream\r\n\r\n",
                    state.boundary, name, file_name
                );
                state.pending.push_back(Bytes::from(header));
                state.file = Some(tokio::fs::File::open(path).await?);
            } else {
                let header = format!(
                    "--{}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n",
                    state.boundary, name
                );
                state.pending.push_back(Bytes::from(header));
                state.pending.push_back(Bytes::from(field.value));
                state.pending.push_back(Bytes::from_static(b"\r\n"));
            }
        }
    })
}

async fn build_body(body: &BodySpec, headers: &mut HeaderMap) -> AppResult<Option<reqwest::Body>> {
    let mode = body.mode.as_str();
    match mode {
        "" | "none" => Ok(None),
        "raw" => {
            ensure_content_type(headers, &content_type_for(body))?;
            Ok(Some(reqwest::Body::from(
                body.content.clone().unwrap_or_default(),
            )))
        }
        "json" | "xml" | "html" => {
            let ct = match mode {
                "json" => "application/json",
                "xml" => "application/xml",
                _ => "text/html",
            };
            ensure_content_type(headers, ct)?;
            Ok(Some(reqwest::Body::from(
                body.content.clone().unwrap_or_default(),
            )))
        }
        "urlencoded" => {
            let mut ser = url::form_urlencoded::Serializer::new(String::new());
            for field in body.fields.iter().filter(|f| f.enabled) {
                ser.append_pair(&field.key, &field.value);
            }
            let encoded = ser.finish();
            ensure_content_type(headers, "application/x-www-form-urlencoded")?;
            Ok(Some(reqwest::Body::from(encoded)))
        }
        "formdata" => {
            let explicit = headers
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string);
            if let Some(content_type) = explicit.as_deref() {
                if content_type
                    .to_ascii_lowercase()
                    .starts_with("multipart/form-data")
                {
                    if let Some(boundary) = multipart_boundary(content_type) {
                        let fields: Vec<FormField> = body
                            .form
                            .iter()
                            .filter(|field| field.enabled)
                            .cloned()
                            .collect();
                        return Ok(Some(reqwest::Body::wrap_stream(multipart_stream(
                            fields, boundary,
                        ))));
                    }
                }
            }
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
            let generated = format!("multipart/form-data; boundary={boundary}");
            match explicit.as_deref() {
                Some(content_type)
                    if content_type
                        .to_ascii_lowercase()
                        .starts_with("multipart/form-data") =>
                {
                    headers.insert(
                        reqwest::header::CONTENT_TYPE,
                        HeaderValue::from_str(&generated)
                            .map_err(|_| AppError::msg("无效的 multipart Content-Type"))?,
                    );
                }
                _ => ensure_content_type(headers, &generated)?,
            }
            Ok(Some(reqwest::Body::wrap_stream(form.into_stream())))
        }
        "binary" => {
            ensure_content_type(headers, "application/octet-stream")?;
            let path = body.path.clone().unwrap_or_default();
            let file = tokio::fs::File::open(&path).await?;
            let stream = tokio_util::io::ReaderStream::new(file);
            Ok(Some(reqwest::Body::wrap_stream(stream)))
        }
        "graphql" => {
            let payload = if let Some(content) =
                body.content.as_deref().filter(|v| !v.trim().is_empty())
            {
                content.to_string()
            } else {
                let variables = match body.variables.as_deref().map(str::trim) {
                    Some(raw) if !raw.is_empty() => serde_json::from_str::<serde_json::Value>(raw)
                        .map_err(|err| {
                            AppError::msg(format!("GraphQL Variables 不是有效 JSON: {err}"))
                        })?,
                    _ => serde_json::json!({}),
                };
                serde_json::json!({
                    "query": body.query.clone().unwrap_or_default(),
                    "variables": variables,
                })
                .to_string()
            };
            ensure_content_type(headers, "application/json")?;
            Ok(Some(reqwest::Body::from(payload)))
        }
        _ => Ok(None),
    }
}

fn apply_scripted_variables(
    outcome: &ScriptOutcome,
    variables: &mut VarDelta,
    env: &mut VarDelta,
    collection: &mut VarDelta,
    globals: &mut VarDelta,
    args: &mut SendArgs,
) -> bool {
    if outcome.error.is_some() {
        return false;
    }
    variables.merge(&outcome.variables, &outcome.removed_variables);
    env.merge(&outcome.env_vars, &outcome.removed_env_vars);
    collection.merge(&outcome.collection_vars, &outcome.removed_collection_vars);
    globals.merge(&outcome.global_vars, &outcome.removed_global_vars);
    variables.apply_to(&mut args.variables);
    env.apply_to(&mut args.env_vars);
    collection.apply_to(&mut args.collection_vars);
    globals.apply_to(&mut args.global_vars);
    true
}

fn apply_script_request(args: &mut SendArgs, outcome: &ScriptOutcome) -> AppResult<bool> {
    if outcome.error.is_some() {
        return Ok(false);
    }
    let Some(updated) = outcome.request.as_ref() else {
        return Ok(false);
    };
    let mut changed = false;
    if let Some(method) = updated.get("method").and_then(|v| v.as_str()) {
        if !method.trim().is_empty() {
            args.method = method.to_string();
            args.request_snapshot["method"] = serde_json::json!(method);
            changed = true;
        }
    }
    if let Some(url) = updated.get("url").and_then(|v| v.as_str()) {
        if !url.trim().is_empty() {
            args.url = url.to_string();
            args.request_snapshot["url"] = serde_json::json!(url);
            changed = true;
        }
    }
    if let Some(headers) = updated.get("headers").and_then(|v| v.as_array()) {
        let pairs: Vec<HeaderPair> = headers
            .iter()
            .filter_map(|h| {
                let key = h.get("key").and_then(|v| v.as_str())?;
                let enabled = h.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true);
                if !enabled {
                    return None;
                }
                Some(HeaderPair {
                    key: key.to_string(),
                    value: h
                        .get("value")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                })
            })
            .collect();
        args.headers = pairs.clone();
        args.request_snapshot["headers"] = serde_json::json!(pairs
            .iter()
            .map(|pair| serde_json::json!({
                "key": pair.key,
                "value": pair.value,
                "enabled": true
            }))
            .collect::<Vec<_>>());
        changed = true;
    }
    if let Some(body) = updated.get("body").filter(|value| !value.is_null()) {
        let parsed: BodySpec = serde_json::from_value(body.clone())
            .map_err(|err| AppError::msg(format!("预请求脚本返回了不支持的请求体格式: {err}")))?;
        const ALLOWED: &[&str] = &[
            "",
            "none",
            "raw",
            "json",
            "xml",
            "html",
            "urlencoded",
            "formdata",
            "binary",
            "graphql",
        ];
        if !ALLOWED.contains(&parsed.mode.as_str()) {
            return Err(AppError::msg(format!(
                "预请求脚本返回了不支持的请求体格式: {}",
                parsed.mode
            )));
        }
        args.body = parsed;
        args.request_snapshot["body"] = body.clone();
        changed = true;
    }
    Ok(changed)
}

async fn send_failure(
    channel: &Channel<HttpEvent>,
    manager: &HttpManager,
    temp_path: &Path,
    message: impl Into<String>,
    cancelled: bool,
) {
    let _ = tokio::fs::remove_file(temp_path).await;
    manager.save_cookies();
    let _ = channel.send(HttpEvent::Error {
        message: message.into(),
        cancelled,
    });
}

/// Owns the single terminal transition for one HTTP execution. Any later
/// Started/Chunk/Done/Error is dropped, so callers can fail from many branches
/// without emitting duplicate terminal events.
struct Terminal {
    channel: Channel<HttpEvent>,
    manager: HttpManager,
    temp_path: PathBuf,
    finished: bool,
}

impl Terminal {
    fn new(channel: Channel<HttpEvent>, manager: &HttpManager, temp_path: PathBuf) -> Self {
        Self {
            channel,
            manager: manager.clone(),
            temp_path,
            finished: false,
        }
    }

    fn send(&self, event: HttpEvent) {
        if !self.finished {
            let _ = self.channel.send(event);
        }
    }

    async fn fail(&mut self, message: impl Into<String>, cancelled: bool) {
        if self.finished {
            return;
        }
        self.finished = true;
        send_failure(
            &self.channel,
            &self.manager,
            &self.temp_path,
            message,
            cancelled,
        )
        .await;
    }

    fn finish_done(&mut self, event: HttpEvent) {
        if self.finished {
            return;
        }
        self.finished = true;
        let _ = self.channel.send(event);
    }
}

pub async fn execute(
    mut args: SendArgs,
    channel: Channel<HttpEvent>,
    paths: DataPaths,
    token: CancellationToken,
    db: Db,
    manager: &HttpManager,
) -> AppResult<()> {
    let started = Instant::now();
    let temp_path = paths.temp_path(&args.id);
    let mut variables_delta = VarDelta::default();
    let mut env_delta = VarDelta::default();
    let mut collection_delta = VarDelta::default();
    let mut global_delta = VarDelta::default();
    let mut warnings: Vec<String> = Vec::new();
    let mut script_secret_read = false;
    let mut script_request_changed = false;
    let mut terminal = Terminal::new(channel.clone(), manager, temp_path.clone());
    if token.is_cancelled() {
        terminal.fail("请求已取消", true).await;
        return Ok(());
    }
    if tokio::fs::metadata(&temp_path).await.is_ok() {
        let _ = tokio::fs::remove_file(&temp_path).await;
    }

    if let Some(scripts) = args.scripts.clone() {
        if scripts.enabled && !scripts.pre_request.trim().is_empty() {
            if token.is_cancelled() {
                terminal.fail("请求已取消", true).await;
                return Ok(());
            }
            let outcome = scripts::execute_with_secrets_cancellable(
                "pre",
                &scripts.pre_request,
                &args.request_snapshot,
                &serde_json::json!({}),
                &args.variables,
                &args.env_vars,
                &args.collection_vars,
                &args.global_vars,
                &args.secret_values,
                Some(&token),
            );
            if outcome.secret_read {
                script_secret_read = true;
            }
            if let Some(err) = outcome.error.as_ref() {
                if token.is_cancelled() || err == "脚本执行已取消" {
                    terminal.fail("请求已取消", true).await;
                } else {
                    terminal.fail(format!("预请求脚本错误: {err}"), false).await;
                }
                return Ok(());
            }
            if token.is_cancelled() {
                terminal.fail("请求已取消", true).await;
                return Ok(());
            }
            match apply_script_request(&mut args, &outcome) {
                Ok(changed) => script_request_changed = changed,
                Err(err) => {
                    terminal.fail(format!("预请求脚本错误: {err}"), false).await;
                    return Ok(());
                }
            }
            apply_scripted_variables(
                &outcome,
                &mut variables_delta,
                &mut env_delta,
                &mut collection_delta,
                &mut global_delta,
                &mut args,
            );
            warnings.extend(outcome.warnings.clone());
        }
    }

    if token.is_cancelled() {
        terminal.fail("请求已取消", true).await;
        return Ok(());
    }
    let method = match Method::from_bytes(args.method.trim().to_ascii_uppercase().as_bytes()) {
        Ok(method) => method,
        Err(_) => {
            terminal
                .fail(format!("无效的 HTTP 方法: {}", args.method), false)
                .await;
            return Ok(());
        }
    };
    let url = match url::Url::parse(args.url.trim()) {
        Ok(url) => url,
        Err(err) => {
            let error: AppError = err.into();
            terminal.fail(error.to_string(), false).await;
            return Ok(());
        }
    };
    if !matches!(url.scheme(), "http" | "https") {
        terminal.fail("只支持 http/https 请求", false).await;
        return Ok(());
    }

    let mut headers = match parse_headers(&args.headers) {
        Ok(headers) => headers,
        Err(err) => {
            terminal.fail(err.to_string(), false).await;
            return Ok(());
        }
    };
    let body = match build_body(&args.body, &mut headers).await {
        Ok(body) => body,
        Err(err) => {
            terminal.fail(err.to_string(), false).await;
            return Ok(());
        }
    };
    if token.is_cancelled() {
        terminal.fail("请求已取消", true).await;
        return Ok(());
    }
    let client = match manager.client_for(&args.options) {
        Ok(client) => client,
        Err(err) => {
            terminal.fail(err.to_string(), false).await;
            return Ok(());
        }
    };
    let mut request = client
        .request(method.clone(), url.clone())
        .timeout(Duration::from_millis(args.options.timeout_ms.max(1000)))
        .headers(headers);
    if let Some(body) = body {
        request = request.body(body);
    }

    let response = tokio::select! {
        _ = token.cancelled() => {
            terminal.fail("请求已取消", true).await;
            return Ok(());
        }
        result = request.send() => match result {
            Ok(response) => response,
            Err(err) => {
                if token.is_cancelled() {
                    terminal.fail("请求已取消", true).await;
                } else {
                    terminal.fail(format!("请求失败: {err}"), false).await;
                }
                return Ok(());
            }
        }
    };
    if token.is_cancelled() {
        terminal.fail("请求已取消", true).await;
        return Ok(());
    }

    let status = response.status();
    let status_text = status.canonical_reason().unwrap_or("").to_string();
    let response_headers = header_pairs(response.headers());
    let final_url = response.url().to_string();
    let version = match response.version() {
        reqwest::Version::HTTP_2 => "HTTP/2",
        reqwest::Version::HTTP_3 => "HTTP/3",
        _ => "HTTP/1.1",
    };
    terminal.send(HttpEvent::Started {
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
    let mut file = match tokio::fs::File::create(&temp_path).await {
        Ok(file) => file,
        Err(err) => {
            if token.is_cancelled() {
                terminal.fail("请求已取消", true).await;
            } else {
                terminal
                    .fail(format!("创建临时响应文件失败: {err}"), false)
                    .await;
            }
            return Ok(());
        }
    };
    let mut stream = response.bytes_stream();
    let mut total: u64 = 0;
    let mut display_sent: usize = 0;
    let mut truncated = false;
    let mut preview = Vec::new();
    let mut cancelled = false;
    let mut stream_error: Option<String> = None;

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
                            stream_error = Some("响应体超过 300MB，已中止".to_string());
                            break;
                        }
                        use tokio::io::AsyncWriteExt;
                        if let Err(err) = file.write_all(&bytes).await {
                            stream_error = Some(format!("写入临时响应文件失败: {err}"));
                            break;
                        }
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
                                terminal.send(HttpEvent::Chunk { data });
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
                        stream_error = Some(format!("读取响应失败: {err}"));
                        break;
                    }
                    None => break,
                }
            }
        }
    }

    use tokio::io::AsyncWriteExt;
    if let Err(err) = file.flush().await {
        if stream_error.is_none() {
            stream_error = Some(format!("刷新临时响应文件失败: {err}"));
        }
    }
    drop(file);

    if cancelled || token.is_cancelled() {
        terminal.fail("请求已取消", true).await;
        return Ok(());
    }

    if let Some(message) = stream_error {
        terminal.fail(message, false).await;
        return Ok(());
    }

    if total > HARD_LIMIT {
        terminal
            .fail("响应超过 300MB 上限，已停止下载", false)
            .await;
        return Ok(());
    }

    if token.is_cancelled() {
        terminal.fail("请求已取消", true).await;
        return Ok(());
    }
    let mut tests = Vec::new();
    if let Some(scripts) = args.scripts.clone() {
        if scripts.enabled && !scripts.tests.trim().is_empty() {
            let text = decode_preview(&preview, &content_type);
            let json_body =
                serde_json::from_str::<serde_json::Value>(&text).unwrap_or(serde_json::Value::Null);
            let response_ctx = serde_json::json!({
                "code": status.as_u16(),
                "status": status_text.clone(),
                "headers": response_headers.clone(),
                "responseTime": started.elapsed().as_millis() as u64,
                "responseSize": total,
                "text": text,
                "json": json_body,
            });
            let outcome = scripts::execute_with_secrets_cancellable(
                "test",
                &scripts.tests,
                &args.request_snapshot,
                &response_ctx,
                &args.variables,
                &args.env_vars,
                &args.collection_vars,
                &args.global_vars,
                &args.secret_values,
                Some(&token),
            );
            tests = outcome.tests.clone();
            if outcome.secret_read {
                script_secret_read = true;
            }
            if let Some(err) = outcome.error.as_ref() {
                if token.is_cancelled() || err == "脚本执行已取消" {
                    terminal.fail("请求已取消", true).await;
                    return Ok(());
                }
                tests.push(TestResult {
                    name: "脚本执行".to_string(),
                    passed: false,
                    error: Some(err.clone()),
                });
                warnings.push("测试脚本执行失败，脚本变量修改未保存".to_string());
            } else {
                if apply_scripted_variables(
                    &outcome,
                    &mut variables_delta,
                    &mut env_delta,
                    &mut collection_delta,
                    &mut global_delta,
                    &mut args,
                ) {
                    warnings.extend(outcome.warnings);
                }
            }
        }
    }

    if token.is_cancelled() {
        terminal.fail("请求已取消", true).await;
        return Ok(());
    }
    manager.save_cookies();
    if !args.save_history && token.is_cancelled() {
        terminal.fail("请求已取消", true).await;
        return Ok(());
    }

    let mut history_error: Option<String> = None;
    let history_id = if args.save_history {
        let preview_text = decode_preview(&preview, &content_type);
        let history_request = if script_secret_read {
            args.safe_request.clone().unwrap_or_else(|| {
                serde_json::json!({
                    "id": args.id,
                    "method": method.to_string(),
                    "url": crate::redact::origin_path_url(&args.url),
                    "headers": [],
                    "body": { "mode": "none" },
                })
            })
        } else if script_request_changed {
            args.request_snapshot.clone()
        } else {
            args.safe_request
                .clone()
                .unwrap_or_else(|| args.request_snapshot.clone())
        };
        let history = serde_json::json!({
            "name": args.request_snapshot.get("name").and_then(|v| v.as_str()).unwrap_or("请求"),
            "method": method.to_string(),
            "url": final_url,
            "status": status.as_u16(),
            "statusText": status_text,
            "durationMs": started.elapsed().as_millis() as u64,
            "size": total,
            "contentType": content_type,
            "request": history_request,
            "response": {
                "headers": response_headers,
                "bodyPreview": preview_text.chars().take(12000).collect::<String>(),
            },
            "tests": tests.clone(),
        });
        let level = args.history_detail_level.clone();
        let secrets = args.secret_values.clone();
        if token.is_cancelled() {
            terminal.fail("请求已取消", true).await;
            return Ok(());
        }
        match db
            .blocking(move |db| db.history_add(history, &level, &secrets))
            .await
        {
            Ok(id) => Some(id),
            Err(err) => {
                if token.is_cancelled() {
                    terminal.fail("请求已取消", true).await;
                    return Ok(());
                }
                let message = format!("历史记录写入失败: {err}");
                log::warn!("{message}");
                history_error = Some(message);
                None
            }
        }
    } else {
        None
    };

    let keep_temp = total > DISPLAY_LIMIT as u64 || !is_text_content(&content_type, &preview);
    let done_temp_path = if keep_temp {
        Some(temp_path.to_string_lossy().to_string())
    } else {
        let _ = tokio::fs::remove_file(&temp_path).await;
        None
    };

    terminal.finish_done(HttpEvent::Done {
        duration_ms: started.elapsed().as_millis() as u64,
        size: total,
        truncated,
        temp_path: done_temp_path,
        history_id,
        tests,
        variables: variables_delta.set.clone(),
        env_vars: env_delta.set.clone(),
        collection_vars: collection_delta.set.clone(),
        global_vars: global_delta.set.clone(),
        removed_variables: variables_delta.removed_vec(),
        removed_env_vars: env_delta.removed_vec(),
        removed_collection_vars: collection_delta.removed_vec(),
        removed_global_vars: global_delta.removed_vec(),
        warnings,
        history_error,
        environment_id: args.environment_id,
        variable_secret_updates: {
            if script_secret_read {
                let mut keys: Vec<String> = Vec::new();
                keys.extend(variables_delta.set.keys().cloned());
                keys.extend(env_delta.set.keys().cloned());
                keys.extend(collection_delta.set.keys().cloned());
                keys.extend(global_delta.set.keys().cloned());
                keys.sort();
                keys.dedup();
                keys
            } else {
                Vec::new()
            }
        },
    });
    Ok(())
}

fn is_text_content(content_type: &str, preview: &[u8]) -> bool {
    let content_type = content_type.to_ascii_lowercase();
    if content_type.is_empty() {
        return std::str::from_utf8(preview).is_ok();
    }
    content_type.starts_with("text/")
        || content_type.contains("json")
        || content_type.contains("xml")
        || content_type.contains("javascript")
        || content_type.contains("x-www-form-urlencoded")
        || content_type.contains("graphql")
        || content_type.contains("yaml")
        || content_type.contains("csv")
}

fn decode_preview(bytes: &[u8], content_type: &str) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let (text, _, _) = encoding_rs::UTF_16LE.decode(rest);
        return text.into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let (text, _, _) = encoding_rs::UTF_16BE.decode(rest);
        return text.into_owned();
    }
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
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    let (text, _, had_errors) = encoding_rs::GB18030.decode(bytes);
    if !had_errors {
        return text.into_owned();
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

fn save_cookies(provider: &Arc<reqwest_cookie_store::CookieStoreMutex>, path: &std::path::Path) {
    if let Ok(store) = provider.lock() {
        if let Ok(mut file) = std::fs::File::create(path) {
            let _ = cookie_store::serde::json::save(&store, &mut file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn failure_helper_removes_temp_and_sends_one_error() {
        let base =
            std::env::temp_dir().join(format!("apilite-http-failure-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let paths = DataPaths::from_base(base.clone()).unwrap();
        let temp = paths.temp_path("fail");
        std::fs::write(&temp, b"partial").unwrap();
        let manager = HttpManager::new(&paths.cookies_path);
        let count = Arc::new(AtomicUsize::new(0));
        let counter = count.clone();
        let channel = Channel::new(move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });
        send_failure(&channel, &manager, &temp, "写入失败", false).await;
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert!(!temp.exists());
        let _ = std::fs::remove_dir_all(base);
    }

    fn script_args() -> SendArgs {
        serde_json::from_value(serde_json::json!({
            "id": "x",
            "method": "GET",
            "url": "https://example.com/old",
            "requestSnapshot": {"method": "GET", "url": "https://example.com/old", "body": {"mode": "none"}}
        }))
        .unwrap()
    }

    fn script_outcome(request: serde_json::Value) -> ScriptOutcome {
        ScriptOutcome {
            request: Some(request),
            tests: Vec::new(),
            logs: Vec::new(),
            variables: HashMap::new(),
            env_vars: HashMap::new(),
            collection_vars: HashMap::new(),
            global_vars: HashMap::new(),
            removed_variables: Vec::new(),
            removed_env_vars: Vec::new(),
            removed_collection_vars: Vec::new(),
            removed_global_vars: Vec::new(),
            warnings: Vec::new(),
            error: None,
            secret_read: false,
            runner_control: None,
        }
    }

    #[test]
    fn send_args_round_trip_environment_id() {
        let args: SendArgs = serde_json::from_value(serde_json::json!({
            "id": "x",
            "method": "GET",
            "url": "https://example.com",
            "environmentId": "env-1"
        }))
        .unwrap();
        assert_eq!(args.environment_id.as_deref(), Some("env-1"));
        let missing: SendArgs = serde_json::from_value(serde_json::json!({
            "id": "x",
            "method": "GET",
            "url": "https://example.com"
        }))
        .unwrap();
        assert!(missing.environment_id.is_none());
    }

    #[test]
    fn var_delta_merges_into_execution_scope_without_losing_baseline() {
        let mut scope = HashMap::from([
            ("base".to_string(), "keep".to_string()),
            ("token".to_string(), "old".to_string()),
        ]);
        let mut variables = VarDelta::default();
        variables.merge(
            &HashMap::from([("token".to_string(), "new".to_string())]),
            &[],
        );
        variables.apply_to(&mut scope);
        assert_eq!(scope.get("base").map(String::as_str), Some("keep"));
        assert_eq!(scope.get("token").map(String::as_str), Some("new"));
    }

    #[test]
    fn var_delta_removed_wins_and_survives_later_sets() {
        let mut delta = VarDelta::default();
        delta.merge(&HashMap::new(), &["gone".to_string()]);
        delta.merge(
            &HashMap::from([("gone".to_string(), "back".to_string())]),
            &[],
        );
        assert!(delta.removed.is_empty());
        assert_eq!(delta.set.get("gone").map(String::as_str), Some("back"));

        delta.merge(&HashMap::new(), &["gone".to_string()]);
        assert!(delta.set.is_empty());
        assert!(delta.removed.contains("gone"));
    }

    #[test]
    fn failed_script_outcome_never_applies_variable_side_effects() {
        let mut args = script_args();
        let mut variables = VarDelta::default();
        let mut env = VarDelta::default();
        let mut collection = VarDelta::default();
        let mut globals = VarDelta::default();
        let mut outcome = script_outcome(serde_json::json!({}));
        outcome.error = Some("boom".to_string());
        outcome
            .variables
            .insert("runtime".to_string(), "1".to_string());
        outcome.env_vars.insert("env".to_string(), "1".to_string());
        outcome.removed_global_vars = vec!["tenant".to_string()];
        assert!(!apply_scripted_variables(
            &outcome,
            &mut variables,
            &mut env,
            &mut collection,
            &mut globals,
            &mut args,
        ));
        assert!(variables.set.is_empty() && env.set.is_empty());
        assert!(globals.removed.is_empty());
        assert!(!args.variables.contains_key("runtime"));
        assert!(!args.env_vars.contains_key("env"));
    }

    #[test]
    fn applies_scripted_method_url_headers_and_body() {
        let mut args = script_args();
        let outcome = script_outcome(serde_json::json!({
            "method": "POST",
            "url": "https://example.com/new",
            "headers": [
                {"key": "X-Script", "value": "yes", "enabled": true},
                {"key": "X-Off", "value": "no", "enabled": false}
            ],
            "body": {"mode": "json", "content": "{\"ok\":true}"}
        }));
        apply_script_request(&mut args, &outcome).unwrap();
        assert_eq!(args.method, "POST");
        assert_eq!(args.url, "https://example.com/new");
        assert_eq!(args.body.mode, "json");
        assert_eq!(args.body.content.as_deref(), Some("{\"ok\":true}"));
        assert_eq!(args.request_snapshot["method"], "POST");
        assert_eq!(args.request_snapshot["url"], "https://example.com/new");
        assert!(args
            .headers
            .iter()
            .any(|pair| pair.key == "X-Script" && pair.value == "yes"));
        assert!(!args.headers.iter().any(|pair| pair.key == "X-Off"));
    }

    #[test]
    fn rejects_unsupported_scripted_body_mode() {
        let mut args = script_args();
        let outcome = script_outcome(serde_json::json!({
            "body": {"mode": "unknown-mode", "content": "x"}
        }));
        let error = apply_script_request(&mut args, &outcome)
            .unwrap_err()
            .to_string();
        assert!(error.contains("不支持的请求体格式"), "{error}");
    }

    #[tokio::test]
    async fn parses_headers_and_rejects_host() {
        let headers = parse_headers(&[
            HeaderPair {
                key: "Host".into(),
                value: "evil".into(),
            },
            HeaderPair {
                key: "X-Test".into(),
                value: "ok".into(),
            },
        ])
        .unwrap();
        assert!(headers.get("host").is_none());
        assert_eq!(headers.get("x-test").unwrap(), "ok");
    }

    #[test]
    fn decodes_utf8_preview() {
        assert_eq!(decode_preview("你好".as_bytes(), "text/plain"), "你好");
    }

    #[test]
    fn decodes_gb18030_and_bom() {
        let gbk = encoding_rs::GB18030.encode("中文测试").0;
        assert_eq!(decode_preview(&gbk, "text/plain"), "中文测试");
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice("你好".as_bytes());
        assert_eq!(decode_preview(&bom, "application/octet-stream"), "你好");
    }

    #[test]
    fn keeps_explicit_content_type() {
        let mut headers = HeaderMap::new();
        headers.insert(
            reqwest::header::CONTENT_TYPE,
            HeaderValue::from_static("application/vnd.custom+json"),
        );
        ensure_content_type(&mut headers, "application/json").unwrap();
        assert_eq!(
            headers.get(reqwest::header::CONTENT_TYPE).unwrap(),
            "application/vnd.custom+json"
        );
    }

    #[test]
    fn classifies_text_and_binary() {
        assert!(is_text_content("application/json; charset=utf-8", b"{}"));
        assert!(is_text_content("", b"hello"));
        assert!(!is_text_content("image/png", b"\x89PNG"));
        assert!(!is_text_content("", b"\xff\xfe\x00"));
    }

    #[test]
    fn adds_default_content_type_only_when_missing() {
        let mut headers = HeaderMap::new();
        ensure_content_type(&mut headers, "application/json").unwrap();
        assert_eq!(
            headers.get(reqwest::header::CONTENT_TYPE).unwrap(),
            "application/json"
        );
    }

    #[test]
    fn extracts_multipart_boundary() {
        assert_eq!(
            multipart_boundary("multipart/form-data; boundary=abc123").as_deref(),
            Some("abc123")
        );
        assert_eq!(
            multipart_boundary("multipart/form-data; boundary=\"quoted\"").as_deref(),
            Some("quoted")
        );
        assert!(multipart_boundary("multipart/form-data").is_none());
    }

    #[test]
    fn apply_scripted_variables_merges_successful_sets_and_removals() {
        let mut args = script_args();
        let mut variables = VarDelta::default();
        let mut env = VarDelta::default();
        let mut collection = VarDelta::default();
        let mut globals = VarDelta::default();
        let mut outcome = script_outcome(serde_json::json!({}));
        outcome.env_vars.insert("new".to_string(), "1".to_string());
        outcome.removed_global_vars = vec!["tenant".to_string()];
        outcome
            .variables
            .insert("runtime".to_string(), "r".to_string());
        assert!(apply_scripted_variables(
            &outcome,
            &mut variables,
            &mut env,
            &mut collection,
            &mut globals,
            &mut args,
        ));
        assert_eq!(env.set.get("new").map(String::as_str), Some("1"));
        assert_eq!(args.env_vars.get("new").map(String::as_str), Some("1"));
        assert!(globals.removed.contains("tenant"));
        assert_eq!(args.variables.get("runtime").map(String::as_str), Some("r"));
    }

    #[test]
    fn apply_script_request_ignores_empty_fields_and_failed_outcomes() {
        let mut args = script_args();
        let mut outcome = script_outcome(serde_json::json!({
            "method": "  ",
            "url": "",
            "headers": [{"key": "X-Keep", "value": "yes", "enabled": true}]
        }));
        apply_script_request(&mut args, &outcome).unwrap();
        assert_eq!(args.method, "GET");
        assert_eq!(args.url, "https://example.com/old");
        assert!(args.headers.iter().any(|pair| pair.key == "X-Keep"));

        outcome.error = Some("boom".to_string());
        let before = args.method.clone();
        let mut failed = script_outcome(serde_json::json!({"method": "DELETE"}));
        failed.error = Some("boom".to_string());
        assert!(!apply_script_request(&mut args, &failed).unwrap());
        assert_eq!(args.method, before);
    }

    #[test]
    fn var_delta_apply_removes_keys_only_when_absent_from_set() {
        let mut scope = HashMap::from([("a".to_string(), "1".to_string())]);
        let mut delta = VarDelta::default();
        delta.merge(&HashMap::new(), &["a".to_string()]);
        delta.apply_to(&mut scope);
        assert!(!scope.contains_key("a"));
        let mut delta = VarDelta::default();
        delta.merge(&HashMap::from([("a".to_string(), "2".to_string())]), &[]);
        delta.merge(&HashMap::new(), &["a".to_string()]);
        assert!(!delta.set.contains_key("a"));
        assert!(delta.removed.contains("a"));
    }

    use std::sync::Mutex;

    fn capturing_channel() -> (Channel<HttpEvent>, Arc<Mutex<Vec<serde_json::Value>>>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let channel = Channel::new(move |body: tauri::ipc::InvokeResponseBody| {
            let text = match body {
                tauri::ipc::InvokeResponseBody::Json(text) => text,
                tauri::ipc::InvokeResponseBody::Raw(bytes) => {
                    String::from_utf8_lossy(&bytes).into_owned()
                }
            };
            let value = serde_json::from_str::<serde_json::Value>(&text)
                .unwrap_or(serde_json::Value::String(text));
            if let Ok(mut list) = sink.lock() {
                list.push(value);
            }
            Ok(())
        });
        (channel, events)
    }

    fn event_types(events: &Arc<Mutex<Vec<serde_json::Value>>>) -> Vec<String> {
        events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|event| {
                event
                    .get("type")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            })
            .collect()
    }

    async fn wait_for_event(events: &Arc<Mutex<Vec<serde_json::Value>>>, kind: &str) {
        for _ in 0..200 {
            if events
                .lock()
                .unwrap()
                .iter()
                .any(|event| event.get("type").and_then(|v| v.as_str()) == Some(kind))
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("event {kind} was not observed");
    }

    fn setup_execution(label: &str) -> (DataPaths, Db, HttpManager, std::path::PathBuf) {
        let base =
            std::env::temp_dir().join(format!("apilite-http-exec-{}-{label}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let paths = DataPaths::from_base(base.clone()).unwrap();
        let db = Db::open(&base.join("test.db"), &paths).unwrap();
        let manager = HttpManager::new(&paths.cookies_path);
        (paths, db, manager, base)
    }

    fn exec_args(id: &str, url: &str) -> SendArgs {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "method": "GET",
            "url": url,
            "requestSnapshot": {"method": "GET", "url": url},
            "saveHistory": true
        }))
        .unwrap()
    }

    async fn spawn_http_server(body: &'static str) -> (String, tokio::task::JoinHandle<()>) {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let mut buffer = [0u8; 4096];
            let _ = socket.read(&mut buffer).await;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(response.as_bytes()).await;
            let _ = socket.shutdown().await;
        });
        (format!("http://{address}/"), handle)
    }

    async fn spawn_slow_stream_server() -> (String, tokio::task::JoinHandle<()>) {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let mut buffer = [0u8; 4096];
            let _ = socket.read(&mut buffer).await;
            let head = b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nhello\r\n";
            let _ = socket.write_all(head).await;
            let _ = socket.flush().await;
            tokio::time::sleep(Duration::from_secs(5)).await;
            let _ = socket.write_all(b"0\r\n\r\n").await;
        });
        (format!("http://{address}/"), handle)
    }

    #[tokio::test]
    async fn terminal_ignores_events_after_first_terminal() {
        let (paths, _db, manager, base) = setup_execution("terminal-once");
        let (channel, events) = capturing_channel();
        let mut terminal = Terminal::new(channel, &manager, paths.temp_path("x"));
        terminal.fail("first", true).await;
        terminal.send(HttpEvent::Chunk {
            data: "late".to_string(),
        });
        terminal.finish_done(HttpEvent::Done {
            duration_ms: 0,
            size: 0,
            truncated: false,
            temp_path: None,
            history_id: None,
            tests: Vec::new(),
            variables: HashMap::new(),
            env_vars: HashMap::new(),
            collection_vars: HashMap::new(),
            global_vars: HashMap::new(),
            removed_variables: Vec::new(),
            removed_env_vars: Vec::new(),
            removed_collection_vars: Vec::new(),
            removed_global_vars: Vec::new(),
            warnings: Vec::new(),
            history_error: None,
            environment_id: None,
            variable_secret_updates: Vec::new(),
        });
        terminal.fail("second", false).await;
        assert_eq!(event_types(&events), vec!["error"]);
        let locked = events.lock().unwrap();
        assert_eq!(locked[0]["message"], "first");
        assert_eq!(locked[0]["cancelled"], true);
        drop(locked);
        let _ = std::fs::remove_dir_all(base);
    }

    #[tokio::test]
    async fn cancelled_execution_emits_single_error_without_history_or_temp() {
        let (paths, db, manager, base) = setup_execution("cancel-before-start");
        let token = CancellationToken::new();
        token.cancel();
        let (channel, events) = capturing_channel();
        let mut args = exec_args("cancel-start", "https://example.com/");
        args.scripts = Some(Scripts {
            pre_request: "pm.environment.set('ran', 'yes');".to_string(),
            tests: String::new(),
            enabled: true,
        });
        execute(args, channel, paths.clone(), token, db.clone(), &manager)
            .await
            .unwrap();
        assert_eq!(event_types(&events), vec!["error"]);
        let locked = events.lock().unwrap();
        assert_eq!(locked[0]["cancelled"], true);
        drop(locked);
        assert!(!paths.temp_path("cancel-start").exists());
        assert!(db.history_list(10, 0, None).unwrap().is_empty());
        drop(manager);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[tokio::test]
    async fn cancelling_pre_request_script_skips_request_and_history() {
        let (paths, db, manager, base) = setup_execution("cancel-pre-script");
        let token = CancellationToken::new();
        let cancel = token.clone();
        let cancel_thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            cancel.cancel();
        });
        let (channel, events) = capturing_channel();
        let mut args = exec_args("cancel-pre", "https://example.com/");
        args.scripts = Some(Scripts {
            pre_request: "while (true) {}".to_string(),
            tests: String::new(),
            enabled: true,
        });
        let started = Instant::now();
        execute(args, channel, paths.clone(), token, db.clone(), &manager)
            .await
            .unwrap();
        cancel_thread.join().unwrap();
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(event_types(&events), vec!["error"]);
        let locked = events.lock().unwrap();
        assert_eq!(locked[0]["cancelled"], true);
        drop(locked);
        assert!(!paths.temp_path("cancel-pre").exists());
        assert!(db.history_list(10, 0, None).unwrap().is_empty());
        drop(manager);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[tokio::test]
    async fn cancelling_stream_emits_cancelled_error_and_cleans_temp() {
        let (url, server) = spawn_slow_stream_server().await;
        let (paths, db, manager, base) = setup_execution("cancel-stream");
        let token = CancellationToken::new();
        let (channel, events) = capturing_channel();
        let wait_events = events.clone();
        let cancel = token.clone();
        let cancel_task = tokio::spawn(async move {
            wait_for_event(&wait_events, "chunk").await;
            cancel.cancel();
        });
        execute(
            exec_args("cancel-stream", &url),
            channel,
            paths.clone(),
            token,
            db.clone(),
            &manager,
        )
        .await
        .unwrap();
        cancel_task.await.unwrap();
        let types = event_types(&events);
        assert!(types.contains(&"started".to_string()), "{types:?}");
        assert!(types.contains(&"chunk".to_string()), "{types:?}");
        assert_eq!(types.last().map(String::as_str), Some("error"));
        assert!(!types.contains(&"done".to_string()), "{types:?}");
        let locked = events.lock().unwrap();
        let last = locked.last().unwrap();
        assert_eq!(last["cancelled"], true);
        drop(locked);
        assert!(!paths.temp_path("cancel-stream").exists());
        assert!(db.history_list(10, 0, None).unwrap().is_empty());
        server.abort();
        drop(manager);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[tokio::test]
    async fn cancelling_test_script_skips_history_and_done() {
        let (url, server) = spawn_http_server("hello").await;
        let (paths, db, manager, base) = setup_execution("cancel-test-script");
        let token = CancellationToken::new();
        let (channel, events) = capturing_channel();
        let wait_events = events.clone();
        let cancel = token.clone();
        let cancel_thread = std::thread::spawn(move || {
            for _ in 0..200 {
                if wait_events
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|event| event.get("type").and_then(|v| v.as_str()) == Some("started"))
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            std::thread::sleep(Duration::from_millis(100));
            cancel.cancel();
        });
        let mut args = exec_args("cancel-test", &url);
        args.scripts = Some(Scripts {
            pre_request: String::new(),
            tests: "while (true) {}".to_string(),
            enabled: true,
        });
        let started = Instant::now();
        execute(args, channel, paths.clone(), token, db.clone(), &manager)
            .await
            .unwrap();
        cancel_thread.join().unwrap();
        assert!(started.elapsed() < Duration::from_secs(1));
        let types = event_types(&events);
        assert_eq!(types.last().map(String::as_str), Some("error"));
        assert!(!types.contains(&"done".to_string()), "{types:?}");
        let locked = events.lock().unwrap();
        assert_eq!(locked.last().unwrap()["cancelled"], true);
        drop(locked);
        assert!(!paths.temp_path("cancel-test").exists());
        assert!(db.history_list(10, 0, None).unwrap().is_empty());
        server.abort();
        drop(manager);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[tokio::test]
    async fn invalid_url_emits_single_error_instead_of_returning_err() {
        let (paths, db, manager, base) = setup_execution("invalid-url");
        let token = CancellationToken::new();
        let (channel, events) = capturing_channel();
        let mut args = exec_args("invalid-url", "ftp://example.com/");
        args.save_history = false;
        execute(args, channel, paths, token, db, &manager)
            .await
            .unwrap();
        assert_eq!(event_types(&events), vec!["error"]);
        let locked = events.lock().unwrap();
        assert_eq!(locked[0]["message"], "只支持 http/https 请求");
        drop(locked);
        drop(manager);
        let _ = std::fs::remove_dir_all(base);
    }

    #[tokio::test]
    async fn successful_history_commit_sends_done_with_history_id() {
        let (url, server) = spawn_http_server("hello").await;
        let (paths, db, manager, base) = setup_execution("history-done");
        let token = CancellationToken::new();
        let (channel, events) = capturing_channel();
        execute(
            exec_args("history-done", &url),
            channel,
            paths.clone(),
            token,
            db.clone(),
            &manager,
        )
        .await
        .unwrap();
        let types = event_types(&events);
        assert_eq!(types.last().map(String::as_str), Some("done"));
        assert!(!types.contains(&"error".to_string()), "{types:?}");
        let locked = events.lock().unwrap();
        let done = locked.last().unwrap();
        assert!(done["historyId"].is_string(), "{done}");
        drop(locked);
        assert_eq!(db.history_list(10, 0, None).unwrap().len(), 1);
        server.abort();
        drop(manager);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[tokio::test]
    async fn secret_read_taints_script_variable_updates_conservatively() {
        let (url, server) = spawn_http_server("hello").await;
        let (paths, db, manager, base) = setup_execution("secret-taint");
        let token = CancellationToken::new();
        let (channel, events) = capturing_channel();
        let mut args = exec_args("secret-taint", &url);
        args.save_history = false;
        args.env_vars
            .insert("apiToken".to_string(), "abc123".to_string());
        args.secret_values.push("abc123".to_string());
        args.scripts = Some(Scripts {
            pre_request: "pm.environment.set('copied', pm.environment.get('apiToken')); pm.globals.set('plain', 'value');".to_string(),
            tests: String::new(),
            enabled: true,
        });
        execute(args, channel, paths, token, db, &manager)
            .await
            .unwrap();
        let locked = events.lock().unwrap();
        let done = locked.last().unwrap();
        assert_eq!(done["type"], "done");
        let updates = done["variableSecretUpdates"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|value| value.as_str())
            .collect::<Vec<_>>();
        assert!(updates.contains(&"copied"), "{updates:?}");
        assert!(updates.contains(&"plain"), "{updates:?}");
        drop(locked);
        server.abort();
        drop(manager);
        let _ = std::fs::remove_dir_all(base);
    }
}
