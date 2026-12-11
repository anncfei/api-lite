use crate::error::{AppError, AppResult};
use crate::models::{WsConnectArgs, WsEvent, WsMessageData};
use base64::Engine;
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use http::header::{HeaderName, HeaderValue, SEC_WEBSOCKET_PROTOCOL};
use std::collections::HashMap;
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
    token: CancellationToken,
    sender: mpsc::Sender<Message>,
}

#[derive(Clone, Default)]
pub struct WsManager {
    conns: Arc<Mutex<HashMap<String, WsConn>>>,
}

impl WsManager {
    pub fn new() -> Self {
        Self::default()
    }

    fn insert(&self, id: &str, token: CancellationToken, sender: mpsc::Sender<Message>) {
        if let Ok(mut map) = self.conns.lock() {
            if let Some(old) = map.remove(id) {
                old.token.cancel();
            }
            map.insert(id.to_string(), WsConn { token, sender });
        }
    }

    fn remove(&self, id: &str) {
        if let Ok(mut map) = self.conns.lock() {
            map.remove(id);
        }
    }

    pub fn send(&self, id: &str, kind: &str, data: &str) -> AppResult<()> {
        let map = self
            .conns
            .lock()
            .map_err(|_| AppError::msg("WebSocket 状态不可用"))?;
        let conn = map
            .get(id)
            .ok_or_else(|| AppError::msg("WebSocket 未连接"))?;
        let message = match kind {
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
                Message::Binary(Bytes::from(bytes))
            }
            "ping" => Message::Ping(Bytes::new()),
            _ => {
                if data.len() > MAX_MESSAGE_BYTES {
                    return Err(AppError::msg(format!(
                        "WebSocket 单条消息不能超过 {} MiB",
                        MAX_MESSAGE_BYTES / 1024 / 1024
                    )));
                }
                Message::Text(data.to_string().into())
            }
        };
        conn.sender.try_send(message).map_err(|err| match err {
            mpsc::error::TrySendError::Full(_) => {
                AppError::msg("WebSocket 发送队列已满，请稍后再试")
            }
            mpsc::error::TrySendError::Closed(_) => AppError::msg("WebSocket 已关闭"),
        })?;
        Ok(())
    }

    pub fn close(&self, id: &str) {
        if let Ok(mut map) = self.conns.lock() {
            if let Some(conn) = map.remove(id) {
                let _ = conn.sender.try_send(Message::Close(None));
                conn.token.cancel();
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
) -> AppResult<()> {
    let request = request_from_args(&args)?;
    let (sender, mut receiver) = mpsc::channel::<Message>(OUTBOUND_QUEUE);
    manager.insert(&args.id, token.clone(), sender);
    let id = args.id.clone();
    let _ = channel.send(WsEvent::Connecting);

    let connect_result = tokio::time::timeout(
        Duration::from_secs(20),
        tokio_tungstenite::connect_async_with_config(request, Some(web_socket_config()), false),
    )
    .await;
    let (ws, response) = match connect_result {
        Ok(Ok(value)) => value,
        Ok(Err(err)) => {
            manager.remove(&id);
            let _ = channel.send(WsEvent::Error {
                message: format!("WebSocket 连接失败: {err}"),
            });
            return Ok(());
        }
        Err(_) => {
            manager.remove(&id);
            let _ = channel.send(WsEvent::Error {
                message: "WebSocket 连接超时".to_string(),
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
                        if let Err(err) = sink.send(message).await {
                            flush_messages(&channel, &mut pending);
                            let _ = channel.send(WsEvent::Error { message: format!("发送失败: {err}") });
                            break;
                        }
                    }
                    None => break,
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
    manager.remove(&id);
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
}
