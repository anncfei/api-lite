use crate::error::{AppError, AppResult};
use crate::models::{WsConnectArgs, WsEvent};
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
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

struct WsConn {
    token: CancellationToken,
    sender: mpsc::UnboundedSender<Message>,
}

#[derive(Clone, Default)]
pub struct WsManager {
    conns: Arc<Mutex<HashMap<String, WsConn>>>,
}

impl WsManager {
    pub fn new() -> Self {
        Self::default()
    }

    fn insert(&self, id: &str, token: CancellationToken, sender: mpsc::UnboundedSender<Message>) {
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
                Message::Binary(Bytes::from(bytes))
            }
            "ping" => Message::Ping(Bytes::new()),
            _ => Message::Text(data.to_string().into()),
        };
        conn.sender
            .send(message)
            .map_err(|_| AppError::msg("WebSocket 已关闭"))?;
        Ok(())
    }

    pub fn close(&self, id: &str) {
        if let Ok(mut map) = self.conns.lock() {
            if let Some(conn) = map.remove(id) {
                let _ = conn.sender.send(Message::Close(None));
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
    let (sender, mut receiver) = mpsc::unbounded_channel::<Message>();
    manager.insert(&args.id, token.clone(), sender);
    let id = args.id.clone();
    let _ = channel.send(WsEvent::Connecting);

    let connect_result = tokio::time::timeout(
        Duration::from_secs(20),
        tokio_tungstenite::connect_async(request),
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
    loop {
        tokio::select! {
            _ = token.cancelled() => {
                let _ = sink.send(Message::Close(None)).await;
                let _ = channel.send(WsEvent::Closed { code: None, reason: "已断开".to_string() });
                break;
            }
            outbound = receiver.recv() => {
                match outbound {
                    Some(message) => {
                        if let Err(err) = sink.send(message).await {
                            let _ = channel.send(WsEvent::Error { message: format!("发送失败: {err}") });
                            break;
                        }
                    }
                    None => break,
                }
            }
            inbound = stream.next() => {
                match inbound {
                    Some(Ok(Message::Text(text))) => {
                        let data = text.to_string();
                        let _ = channel.send(WsEvent::Message {
                            direction: "in".to_string(),
                            kind: "text".to_string(),
                            size: data.len(),
                            data,
                            at: now(),
                        });
                    }
                    Some(Ok(Message::Binary(bytes))) => {
                        let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
                        let _ = channel.send(WsEvent::Message {
                            direction: "in".to_string(),
                            kind: "binary".to_string(),
                            size: bytes.len(),
                            data,
                            at: now(),
                        });
                    }
                    Some(Ok(Message::Ping(_))) => {
                        let _ = channel.send(WsEvent::Ping);
                    }
                    Some(Ok(Message::Pong(_))) => {
                        let _ = channel.send(WsEvent::Pong);
                    }
                    Some(Ok(Message::Close(frame))) => {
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
                        let _ = channel.send(WsEvent::Error { message: format!("WebSocket 错误: {err}") });
                        break;
                    }
                    None => {
                        let _ = channel.send(WsEvent::Closed { code: None, reason: "连接已结束".to_string() });
                        break;
                    }
                }
            }
        }
    }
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
}
