use crate::error::{AppError, AppResult};
use crate::models::{WsConnectArgs, WsEvent, WsMessageData};
use base64::Engine;
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use http::header::{HeaderName, HeaderValue, SEC_WEBSOCKET_PROTOCOL};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::ipc::Channel;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_util::sync::CancellationToken;

const OUTBOUND_QUEUE: usize = 256;
const OUTBOUND_MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;
const MAX_INBOUND_MESSAGES: usize = 1000;
const MAX_INBOUND_BYTES: usize = 8 * 1024 * 1024;
const BATCH_MESSAGES: usize = 200;
const BATCH_BYTES: usize = 256 * 1024;
const BATCH_FLUSH: Duration = Duration::from_millis(50);

fn web_socket_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .read_buffer_size(64 * 1024)
        .write_buffer_size(64 * 1024)
        .max_write_buffer_size(8 * 1024 * 1024)
        .max_message_size(Some(MAX_MESSAGE_BYTES))
        .max_frame_size(Some(MAX_MESSAGE_BYTES))
}

struct WsConn {
    generation: u64,
    token: CancellationToken,
    sender: mpsc::Sender<Message>,
    queued: Arc<AtomicUsize>,
}

/// Per-connection state returned by [`WsManager::begin`].
///
/// `generation` identifies a connection attempt. Task cleanup and scoped
/// closes only touch the manager entry while `(id, generation)` still match,
/// so a finished older task can never remove a newer connection that reused
/// the same id.
pub struct WsSession {
    pub generation: u64,
    queued: Arc<AtomicUsize>,
}

#[derive(Clone, Default)]
pub struct WsManager {
    conns: Arc<Mutex<HashMap<String, WsConn>>>,
    next_generation: Arc<AtomicU64>,
}

impl WsManager {
    pub fn new() -> Self {
        Self::default()
    }

    fn next_generation(&self) -> u64 {
        self.next_generation.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn begin(
        &self,
        id: &str,
        token: &CancellationToken,
    ) -> (mpsc::Receiver<Message>, WsSession) {
        let generation = self.next_generation();
        let (sender, receiver) = mpsc::channel::<Message>(OUTBOUND_QUEUE);
        let queued = Arc::new(AtomicUsize::new(0));
        if let Ok(mut map) = self.conns.lock() {
            if let Some(old) = map.remove(id) {
                old.token.cancel();
            }
            map.insert(
                id.to_string(),
                WsConn {
                    generation,
                    token: token.clone(),
                    sender,
                    queued: queued.clone(),
                },
            );
        }
        (receiver, WsSession { generation, queued })
    }

    /// Cleanup for a task that owns `(id, generation)`. Never removes an entry
    /// created by a newer `begin` that reused `id`.
    fn remove(&self, id: &str, generation: u64) {
        if let Ok(mut map) = self.conns.lock() {
            if matches!(map.get(id), Some(conn) if conn.generation == generation) {
                map.remove(id);
            }
        }
    }

    #[cfg(test)]
    fn insert(&self, id: &str, token: CancellationToken, sender: mpsc::Sender<Message>) -> u64 {
        let generation = self.next_generation();
        if let Ok(mut map) = self.conns.lock() {
            map.insert(
                id.to_string(),
                WsConn {
                    generation,
                    token,
                    sender,
                    queued: Arc::new(AtomicUsize::new(0)),
                },
            );
        }
        generation
    }

    pub fn send(&self, id: &str, kind: &str, data: &str) -> AppResult<()> {
        let map = self
            .conns
            .lock()
            .map_err(|_| AppError::msg("WebSocket 状态不可用"))?;
        let conn = map
            .get(id)
            .ok_or_else(|| AppError::msg("WebSocket 未连接"))?;
        let (message, size) = match kind {
            "binary" => {
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(data)
                    .map_err(|_| AppError::msg("二进制消息不是有效 base64"))?;
                if bytes.len() > MAX_MESSAGE_BYTES {
                    return Err(AppError::msg(format!(
                        "WebSocket 单条消息不能超过 {} MiB",
                        MAX_MESSAGE_BYTES / 1024 / 1024
                    )));
                }
                let size = bytes.len();
                (Message::Binary(Bytes::from(bytes)), size)
            }
            "ping" => (Message::Ping(Bytes::new()), 0),
            _ => {
                if data.len() > MAX_MESSAGE_BYTES {
                    return Err(AppError::msg(format!(
                        "WebSocket 单条消息不能超过 {} MiB",
                        MAX_MESSAGE_BYTES / 1024 / 1024
                    )));
                }
                (Message::Text(data.to_string().into()), data.len())
            }
        };
        let reserved = conn
            .queued
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                let next = current.saturating_add(size);
                (next <= OUTBOUND_MAX_BYTES).then_some(next)
            });
        if reserved.is_err() {
            return Err(AppError::msg(format!(
                "WebSocket 待发送数据已超过 {} MiB 预算，请稍后再试",
                OUTBOUND_MAX_BYTES / 1024 / 1024
            )));
        }
        conn.sender.try_send(message).map_err(|err| match err {
            mpsc::error::TrySendError::Full(_) => {
                conn.queued.fetch_sub(size, Ordering::AcqRel);
                AppError::msg("WebSocket 发送队列已满，请稍后再试")
            }
            mpsc::error::TrySendError::Closed(_) => {
                conn.queued.fetch_sub(size, Ordering::AcqRel);
                AppError::msg("WebSocket 已关闭")
            }
        })?;
        Ok(())
    }

    pub fn close(&self, id: &str) {
        self.close_scoped(id, None);
    }

    /// Close `id`; when `generation` is `Some`, only close the entry if it is
    /// still the connection with that generation.
    fn close_scoped(&self, id: &str, generation: Option<u64>) {
        if let Ok(mut map) = self.conns.lock() {
            let matches = matches!(
                map.get(id),
                Some(conn) if generation.is_none_or(|g| conn.generation == g)
            );
            if matches {
                if let Some(conn) = map.remove(id) {
                    let _ = conn.sender.try_send(Message::Close(None));
                    conn.token.cancel();
                }
            }
        }
    }

    pub fn cancel_all(&self) {
        if let Ok(map) = self.conns.lock() {
            for conn in map.values() {
                conn.token.cancel();
            }
        }
    }
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn inbound_budget_exceeded(count: usize, bytes: usize, next: usize) -> bool {
    count >= MAX_INBOUND_MESSAGES || bytes.saturating_add(next) > MAX_INBOUND_BYTES
}

fn flush_messages(channel: &Channel<WsEvent>, pending: &mut Vec<WsMessageData>) {
    if pending.is_empty() {
        return;
    }
    let messages = std::mem::take(pending);
    let _ = channel.send(WsEvent::Messages { messages });
}

fn request_from_args(args: &WsConnectArgs) -> AppResult<http::Request<()>> {
    let url = url::Url::parse(args.url.trim())?;
    if !matches!(url.scheme(), "ws" | "wss") {
        return Err(AppError::msg("WebSocket 地址必须以 ws:// 或 wss:// 开头"));
    }
    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|err| AppError::msg(format!("无效的 WebSocket 地址: {err}")))?;
    {
        let headers = request.headers_mut();
        for pair in &args.headers {
            if pair.key.trim().is_empty() {
                continue;
            }
            let key = pair.key.trim().to_ascii_lowercase();
            if key.starts_with("sec-websocket-") || key == "host" {
                continue;
            }
            let name = HeaderName::from_bytes(key.as_bytes())
                .map_err(|_| AppError::msg(format!("无效的请求头: {}", pair.key)))?;
            let value = HeaderValue::from_str(&pair.value)
                .map_err(|_| AppError::msg(format!("无效的请求头值: {}", pair.key)))?;
            headers.insert(name, value);
        }
        if !args.protocols.is_empty() {
            let joined = args.protocols.join(", ");
            let value = HeaderValue::from_str(&joined)
                .map_err(|_| AppError::msg("无效的 WebSocket 子协议"))?;
            headers.insert(SEC_WEBSOCKET_PROTOCOL, value);
        }
    }
    Ok(request)
}

pub async fn connect(
    args: WsConnectArgs,
    channel: Channel<WsEvent>,
    manager: WsManager,
    token: CancellationToken,
    mut receiver: mpsc::Receiver<Message>,
    session: WsSession,
) -> AppResult<()> {
    let WsSession { generation, queued } = session;
    let request = match request_from_args(&args) {
        Ok(request) => request,
        Err(err) => {
            manager.remove(&args.id, generation);
            let _ = channel.send(WsEvent::Error {
                message: err.to_string(),
            });
            let _ = channel.send(WsEvent::Closed {
                code: Some(1002),
                reason: "无效的连接参数".to_string(),
            });
            return Ok(());
        }
    };
    let id = args.id.clone();
    let _ = channel.send(WsEvent::Connecting);

    let connect_result = tokio::select! {
        _ = token.cancelled() => {
            manager.remove(&id, generation);
            let _ = channel.send(WsEvent::Closed {
                code: Some(1000),
                reason: "用户已断开".to_string(),
            });
            return Ok(());
        }
        result = tokio::time::timeout(
            Duration::from_secs(20),
            tokio_tungstenite::connect_async_with_config(request, Some(web_socket_config()), false),
        ) => result,
    };
    let (ws, response) = match connect_result {
        Ok(Ok(value)) => value,
        Ok(Err(err)) => {
            manager.remove(&id, generation);
            let _ = channel.send(WsEvent::Error {
                message: format!("WebSocket 连接失败: {err}"),
            });
            let _ = channel.send(WsEvent::Closed {
                code: None,
                reason: "连接失败".to_string(),
            });
            return Ok(());
        }
        Err(_) => {
            manager.remove(&id, generation);
            let _ = channel.send(WsEvent::Error {
                message: "WebSocket 连接超时".to_string(),
            });
            let _ = channel.send(WsEvent::Closed {
                code: None,
                reason: "连接超时".to_string(),
            });
            return Ok(());
        }
    };
    let protocol = response
        .headers()
        .get(SEC_WEBSOCKET_PROTOCOL)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let _ = channel.send(WsEvent::Connected {
        url: args.url.clone(),
        protocol,
    });

    let (mut sink, mut stream) = ws.split();
    let mut pending: Vec<WsMessageData> = Vec::new();
    let mut pending_bytes = 0usize;
    let mut inbound_count = 0usize;
    let mut inbound_bytes = 0usize;
    loop {
        tokio::select! {
            _ = token.cancelled() => {
                flush_messages(&channel, &mut pending);
                let _ = sink.send(Message::Close(None)).await;
                let _ = channel.send(WsEvent::Closed { code: None, reason: "已断开".to_string() });
                break;
            }
            outbound = receiver.recv() => {
                match outbound {
                    Some(message) => {
                        let size = match &message {
                            Message::Text(text) => text.len(),
                            Message::Binary(bytes) => bytes.len(),
                            _ => 0,
                        };
                        if let Err(err) = sink.send(message).await {
                            flush_messages(&channel, &mut pending);
                            let _ = channel.send(WsEvent::Error { message: format!("发送失败: {err}") });
                            let _ = channel.send(WsEvent::Closed {
                                code: None,
                                reason: "发送失败".to_string(),
                            });
                            break;
                        }
                        queued.fetch_sub(size, Ordering::AcqRel);
                    }
                    None => {
                        let _ = channel.send(WsEvent::Closed {
                            code: None,
                            reason: "连接已关闭".to_string(),
                        });
                        break;
                    }
                }
            }
            _ = tokio::time::sleep(BATCH_FLUSH), if !pending.is_empty() => {
                flush_messages(&channel, &mut pending);
                pending_bytes = 0;
            }
            inbound = stream.next() => {
                match inbound {
                    Some(Ok(Message::Text(text))) => {
                        if text.len() > MAX_MESSAGE_BYTES {
                            let _ = channel.send(WsEvent::Error {
                                message: format!(
                                    "收到超过 {} MiB 的 WebSocket 消息，已忽略",
                                    MAX_MESSAGE_BYTES / 1024 / 1024
                                ),
                            });
                            continue;
                        }
                        let data = text.to_string();
                        let size = data.len();
                        if inbound_budget_exceeded(inbound_count, inbound_bytes, size) {
                            flush_messages(&channel, &mut pending);
                            let reason = format!(
                                "入站预算超限（{MAX_INBOUND_MESSAGES} 条 / {} MiB），连接已关闭",
                                MAX_INBOUND_BYTES / 1024 / 1024
                            );
                            let _ = sink
                                .send(Message::Close(Some(CloseFrame {
                                    code: CloseCode::Size,
                                    reason: reason.clone().into(),
                                })))
                                .await;
                            let _ = channel.send(WsEvent::Error {
                                message: reason.clone(),
                            });
                            let _ = channel.send(WsEvent::Closed {
                                code: Some(1009),
                                reason,
                            });
                            break;
                        }
                        inbound_count += 1;
                        inbound_bytes += size;
                        pending_bytes += size;
                        pending.push(WsMessageData {
                            direction: "in".to_string(),
                            kind: "text".to_string(),
                            size,
                            data,
                            at: now(),
                        });
                        if pending.len() >= BATCH_MESSAGES || pending_bytes >= BATCH_BYTES {
                            flush_messages(&channel, &mut pending);
                            pending_bytes = 0;
                        }
                    }
                    Some(Ok(Message::Binary(bytes))) => {
                        if bytes.len() > MAX_MESSAGE_BYTES {
                            let _ = channel.send(WsEvent::Error {
                                message: format!(
                                    "收到超过 {} MiB 的 WebSocket 消息，已忽略",
                                    MAX_MESSAGE_BYTES / 1024 / 1024
                                ),
                            });
                            continue;
                        }
                        let size = bytes.len();
                        let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
                        if inbound_budget_exceeded(inbound_count, inbound_bytes, size) {
                            flush_messages(&channel, &mut pending);
                            let reason = format!(
                                "入站预算超限（{MAX_INBOUND_MESSAGES} 条 / {} MiB），连接已关闭",
                                MAX_INBOUND_BYTES / 1024 / 1024
                            );
                            let _ = sink
                                .send(Message::Close(Some(CloseFrame {
                                    code: CloseCode::Size,
                                    reason: reason.clone().into(),
                                })))
                                .await;
                            let _ = channel.send(WsEvent::Error {
                                message: reason.clone(),
                            });
                            let _ = channel.send(WsEvent::Closed {
                                code: Some(1009),
                                reason,
                            });
                            break;
                        }
                        inbound_count += 1;
                        inbound_bytes += size;
                        pending_bytes += size;
                        pending.push(WsMessageData {
                            direction: "in".to_string(),
                            kind: "binary".to_string(),
                            size,
                            data,
                            at: now(),
                        });
                        if pending.len() >= BATCH_MESSAGES || pending_bytes >= BATCH_BYTES {
                            flush_messages(&channel, &mut pending);
                            pending_bytes = 0;
                        }
                    }
                    Some(Ok(Message::Ping(_))) => {
                        let _ = channel.send(WsEvent::Ping);
                    }
                    Some(Ok(Message::Pong(_))) => {
                        let _ = channel.send(WsEvent::Pong);
                    }
                    Some(Ok(Message::Close(frame))) => {
                        flush_messages(&channel, &mut pending);
                        let _ = channel.send(WsEvent::Closed {
                            code: frame.as_ref().map(|f| f.code.into()),
                            reason: frame
                                .as_ref()
                                .map(|f| f.reason.to_string())
                                .unwrap_or_else(|| "远端关闭".to_string()),
                        });
                        break;
                    }
                    Some(Ok(Message::Frame(_))) => {}
                    Some(Err(err)) => {
                        flush_messages(&channel, &mut pending);
                        let (message, terminal) = match &err {
                            WsError::Capacity(reason) => (
                                format!(
                                    "WebSocket 消息超过 {} MiB 上限，连接已关闭: {reason}",
                                    MAX_MESSAGE_BYTES / 1024 / 1024
                                ),
                                true,
                            ),
                            other => (format!("WebSocket 错误: {other}"), false),
                        };
                        let _ = channel.send(WsEvent::Error {
                            message: message.clone(),
                        });
                        if terminal {
                            let _ = channel.send(WsEvent::Closed {
                                code: Some(1009),
                                reason: message,
                            });
                        }
                        if !terminal {
                            let _ = channel.send(WsEvent::Closed {
                                code: None,
                                reason: "连接已关闭".to_string(),
                            });
                        }
                        break;
                    }
                    None => {
                        flush_messages(&channel, &mut pending);
                        let _ = channel.send(WsEvent::Closed { code: None, reason: "连接已结束".to_string() });
                        break;
                    }
                }
            }
        }
    }
    flush_messages(&channel, &mut pending);
    manager.remove(&id, generation);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::HeaderPair;

    #[test]
    fn rejects_non_ws_scheme() {
        let args = WsConnectArgs {
            id: "x".into(),
            url: "https://example.com".into(),
            headers: Vec::<HeaderPair>::new(),
            protocols: Vec::new(),
        };
        assert!(request_from_args(&args).is_err());
    }

    #[test]
    fn inbound_budget_caps_messages_and_bytes() {
        assert!(!inbound_budget_exceeded(0, 0, MAX_INBOUND_BYTES));
        assert!(inbound_budget_exceeded(MAX_INBOUND_MESSAGES, 0, 1));
        assert!(inbound_budget_exceeded(
            MAX_INBOUND_MESSAGES - 1,
            MAX_INBOUND_BYTES - 1,
            2
        ));
    }

    #[test]
    fn websocket_config_enforces_four_mib_messages() {
        let config = web_socket_config();
        assert_eq!(config.max_message_size, Some(MAX_MESSAGE_BYTES));
        assert_eq!(config.max_frame_size, Some(MAX_MESSAGE_BYTES));
        assert_eq!(config.max_write_buffer_size, 8 * 1024 * 1024);
    }

    #[test]
    fn inbound_budget_allows_exact_limit_and_rejects_next_byte() {
        assert!(!inbound_budget_exceeded(
            MAX_INBOUND_MESSAGES - 1,
            MAX_INBOUND_BYTES - 1,
            1
        ));
        assert!(inbound_budget_exceeded(
            MAX_INBOUND_MESSAGES - 1,
            MAX_INBOUND_BYTES,
            1
        ));
        assert!(!inbound_budget_exceeded(0, 0, 0));
    }

    #[test]
    fn request_builder_adds_protocols_and_ignores_reserved_headers() {
        let args = WsConnectArgs {
            id: "x".into(),
            url: "wss://example.com/socket".into(),
            headers: vec![HeaderPair {
                key: "X-Trace".into(),
                value: "yes".into(),
            }],
            protocols: vec!["chat".into(), "v1".into()],
        };
        let request = request_from_args(&args).unwrap();
        assert_eq!(request.headers().get("x-trace").unwrap(), "yes");
        assert_eq!(
            request.headers().get("sec-websocket-protocol").unwrap(),
            "chat, v1"
        );
        let reserved = WsConnectArgs {
            headers: vec![HeaderPair {
                key: "Sec-WebSocket-Key".into(),
                value: "evil".into(),
            }],
            ..args
        };
        assert!(request_from_args(&reserved).is_ok());
    }

    #[test]
    fn rejects_invalid_binary_base64() {
        let manager = WsManager::new();
        let (sender, _receiver) = mpsc::channel(OUTBOUND_QUEUE);
        manager.insert("x", CancellationToken::new(), sender);
        let error = manager
            .send("x", "binary", "not-base64!!")
            .unwrap_err()
            .to_string();
        assert!(error.contains("base64"), "{error}");
    }

    #[test]
    fn accepts_binary_whose_base64_text_is_over_the_frame_limit() {
        let raw = vec![0u8; MAX_MESSAGE_BYTES * 3 / 4 + 1];
        let encoded = base64::engine::general_purpose::STANDARD.encode(&raw);
        assert!(encoded.len() > MAX_MESSAGE_BYTES);
        assert!(raw.len() < MAX_MESSAGE_BYTES);
        let manager = WsManager::new();
        let (sender, _receiver) = mpsc::channel(OUTBOUND_QUEUE);
        manager.insert("x", CancellationToken::new(), sender);
        manager.send("x", "binary", &encoded).unwrap();
    }

    #[test]
    fn rejects_oversized_outbound_message() {
        let manager = WsManager::new();
        let (sender, _receiver) = mpsc::channel(OUTBOUND_QUEUE);
        manager.insert("x", CancellationToken::new(), sender);
        let oversized = "a".repeat(MAX_MESSAGE_BYTES + 1);
        assert!(manager.send("x", "text", &oversized).is_err());
    }

    #[test]
    fn reports_full_outbound_queue() {
        let manager = WsManager::new();
        let (sender, _receiver) = mpsc::channel(1);
        manager.insert("x", CancellationToken::new(), sender);
        manager.send("x", "text", "first").unwrap();
        let error = manager.send("x", "text", "second").unwrap_err().to_string();
        assert!(error.contains("队列已满"), "{error}");
    }

    #[test]
    fn begin_returns_monotonic_generation_and_replaces_same_id() {
        let manager = WsManager::new();

        let token_a1 = CancellationToken::new();
        let (mut receiver_a1, session_a1) = manager.begin("a", &token_a1);
        let token_b = CancellationToken::new();
        let (_receiver_b, session_b) = manager.begin("b", &token_b);
        let token_a2 = CancellationToken::new();
        let (_receiver_a2, session_a2) = manager.begin("a", &token_a2);

        assert_eq!(session_a1.generation, 1);
        assert_eq!(session_b.generation, 2);
        assert_eq!(session_a2.generation, 3);
        assert_ne!(session_a1.generation, session_a2.generation);

        // Replacing the same id cancels the old attempt and closes its queue.
        assert!(token_a1.is_cancelled());
        assert!(!token_a2.is_cancelled());
        assert!(!token_b.is_cancelled());
        assert!(matches!(
            receiver_a1.try_recv(),
            Err(mpsc::error::TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn stale_cleanup_does_not_remove_new_connection() {
        let manager = WsManager::new();
        let token_old = CancellationToken::new();
        let (_receiver_old, session_old) = manager.begin("a", &token_old);
        let token_new = CancellationToken::new();
        let (mut receiver_new, session_new) = manager.begin("a", &token_new);

        manager.remove("a", session_old.generation);

        // The newer connection still owns the id and can receive sends.
        manager.send("a", "text", "still here").unwrap();
        assert!(matches!(
            receiver_new.try_recv(),
            Ok(Message::Text(text)) if text.as_str() == "still here"
        ));
        assert!(!token_new.is_cancelled());

        // The matching cleanup does remove it.
        manager.remove("a", session_new.generation);
        assert!(manager.send("a", "text", "gone").is_err());
    }

    #[test]
    fn send_still_targets_current_connection_after_old_cleanup() {
        let manager = WsManager::new();
        let token_old = CancellationToken::new();
        let (mut receiver_old, session_old) = manager.begin("a", &token_old);
        let token_new = CancellationToken::new();
        let (mut receiver_new, _session_new) = manager.begin("a", &token_new);

        // Neither a stale generation-scoped close nor cleanup may touch the new one.
        manager.close_scoped("a", Some(session_old.generation));
        manager.remove("a", session_old.generation);

        manager.send("a", "text", "hello").unwrap();
        assert!(matches!(
            receiver_new.try_recv(),
            Ok(Message::Text(text)) if text.as_str() == "hello"
        ));
        assert!(matches!(
            receiver_old.try_recv(),
            Err(mpsc::error::TryRecvError::Disconnected)
        ));
        assert!(!token_new.is_cancelled());
    }

    #[test]
    fn close_by_id_closes_current_connection_for_that_id() {
        let manager = WsManager::new();
        let token = CancellationToken::new();
        let (mut receiver, _session) = manager.begin("a", &token);
        let other_token = CancellationToken::new();
        let (_other_receiver, _other_session) = manager.begin("b", &other_token);

        manager.close("a");

        assert!(token.is_cancelled());
        assert!(matches!(receiver.try_recv(), Ok(Message::Close(None))));
        let error = manager
            .send("a", "text", "after close")
            .unwrap_err()
            .to_string();
        assert!(error.contains("未连接"), "{error}");
        assert!(!other_token.is_cancelled());
        manager.send("b", "text", "still open").unwrap();
    }

    #[test]
    fn close_scoped_only_matches_generation() {
        let manager = WsManager::new();
        let token_old = CancellationToken::new();
        let (_receiver_old, session_old) = manager.begin("a", &token_old);
        let token_new = CancellationToken::new();
        let (mut receiver_new, session_new) = manager.begin("a", &token_new);

        manager.close_scoped("a", Some(session_old.generation));
        assert!(!token_new.is_cancelled());
        manager.send("a", "text", "ok").unwrap();
        assert!(matches!(receiver_new.try_recv(), Ok(Message::Text(_))));

        manager.close_scoped("a", Some(session_new.generation));
        assert!(token_new.is_cancelled());
        assert!(matches!(receiver_new.try_recv(), Ok(Message::Close(None))));
        assert!(manager.send("a", "text", "closed").is_err());
    }

    #[test]
    fn old_task_cleanup_after_close_does_not_remove_newer_connection() {
        let manager = WsManager::new();
        let token_old = CancellationToken::new();
        let (_receiver_old, session_old) = manager.begin("a", &token_old);
        manager.close("a");
        assert!(token_old.is_cancelled());

        let token_new = CancellationToken::new();
        let (mut receiver_new, _session_new) = manager.begin("a", &token_new);
        // Old task wakes from cancellation and runs its cleanup with its generation.
        manager.remove("a", session_old.generation);

        manager.send("a", "text", "fresh").unwrap();
        assert!(matches!(
            receiver_new.try_recv(),
            Ok(Message::Text(text)) if text.as_str() == "fresh"
        ));
        assert!(!token_new.is_cancelled());
    }

    #[test]
    fn close_unknown_id_is_a_noop() {
        let manager = WsManager::new();
        manager.close("missing");
        manager.close_scoped("missing", Some(1));
        assert!(manager.send("missing", "text", "x").is_err());
    }
}
