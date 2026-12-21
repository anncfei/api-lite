use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeaderPair {
    pub key: String,
    #[serde(default)]
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Kv {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormField {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_text_kind")]
    pub kind: String,
    #[serde(default)]
    pub file_name: Option<String>,
}

fn default_text_kind() -> String {
    "text".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BodySpec {
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub fields: Vec<Kv>,
    #[serde(default)]
    pub form: Vec<FormField>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub variables: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scripts {
    #[serde(default)]
    pub pre_request: String,
    #[serde(default)]
    pub tests: String,
    #[serde(default)]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpOptions {
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
    #[serde(default = "default_connect_timeout")]
    pub connect_timeout_ms: u64,
    #[serde(default = "default_true")]
    pub follow_redirects: bool,
    #[serde(default = "default_redirects")]
    pub max_redirects: usize,
    #[serde(default = "default_true")]
    pub verify_tls: bool,
    #[serde(default)]
    pub proxy: Option<String>,
    #[serde(default)]
    pub proxy_username: Option<String>,
    #[serde(default)]
    pub proxy_password: Option<String>,
    #[serde(default = "default_true")]
    pub http2: bool,
    #[serde(default)]
    pub user_agent: Option<String>,
}

fn default_timeout() -> u64 {
    30_000
}

fn default_connect_timeout() -> u64 {
    10_000
}

fn default_redirects() -> usize {
    10
}

impl Default for HttpOptions {
    fn default() -> Self {
        Self {
            timeout_ms: default_timeout(),
            connect_timeout_ms: default_connect_timeout(),
            follow_redirects: true,
            max_redirects: default_redirects(),
            verify_tls: true,
            proxy: None,
            proxy_username: None,
            proxy_password: None,
            http2: true,
            user_agent: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendArgs {
    pub id: String,
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: Vec<HeaderPair>,
    #[serde(default)]
    pub body: BodySpec,
    #[serde(default)]
    pub options: HttpOptions,
    #[serde(default)]
    pub scripts: Option<Scripts>,
    #[serde(default)]
    pub variables: HashMap<String, String>,
    #[serde(default)]
    pub env_vars: HashMap<String, String>,
    #[serde(default)]
    pub collection_vars: HashMap<String, String>,
    #[serde(default)]
    pub global_vars: HashMap<String, String>,
    #[serde(default)]
    pub environment_id: Option<String>,
    /// Values derived from user-marked secret variables and authentication.
    /// They are never persisted themselves; history is scrubbed against them.
    #[serde(default)]
    pub secret_values: Vec<String>,
    /// Request snapshot already scrubbed on the client. The backend still
    /// applies its own redaction as the authoritative final pass.
    #[serde(default)]
    pub safe_request: Option<serde_json::Value>,
    #[serde(default)]
    pub request_snapshot: serde_json::Value,
    #[serde(default = "default_true")]
    pub save_history: bool,
    #[serde(default = "default_history_detail_level")]
    pub history_detail_level: String,
}

fn default_history_detail_level() -> String {
    "redacted".to_string()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestResult {
    pub name: String,
    pub passed: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[allow(clippy::large_enum_variant)]
pub enum HttpEvent {
    Started {
        status: u16,
        status_text: String,
        headers: Vec<HeaderPair>,
        url: String,
        http_version: String,
        request_url: String,
        method: String,
    },
    Chunk {
        data: String,
    },
    Done {
        duration_ms: u64,
        size: u64,
        truncated: bool,
        temp_path: Option<String>,
        history_id: Option<String>,
        tests: Vec<TestResult>,
        variables: HashMap<String, String>,
        env_vars: HashMap<String, String>,
        collection_vars: HashMap<String, String>,
        global_vars: HashMap<String, String>,
        removed_variables: Vec<String>,
        removed_env_vars: Vec<String>,
        removed_collection_vars: Vec<String>,
        removed_global_vars: Vec<String>,
        warnings: Vec<String>,
        history_error: Option<String>,
        environment_id: Option<String>,
        #[serde(default)]
        variable_secret_updates: Vec<String>,
    },
    Error {
        message: String,
        cancelled: bool,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WsMessageData {
    pub direction: String,
    pub kind: String,
    pub data: String,
    pub size: usize,
    pub at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WsEvent {
    Connecting,
    Connected {
        url: String,
        protocol: Option<String>,
    },
    Messages {
        messages: Vec<WsMessageData>,
    },
    Ping,
    Pong,
    Closed {
        code: Option<u16>,
        reason: String,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptOutcome {
    pub request: Option<serde_json::Value>,
    pub tests: Vec<TestResult>,
    pub logs: Vec<String>,
    pub variables: HashMap<String, String>,
    pub env_vars: HashMap<String, String>,
    pub collection_vars: HashMap<String, String>,
    pub global_vars: HashMap<String, String>,
    pub removed_variables: Vec<String>,
    pub removed_env_vars: Vec<String>,
    pub removed_collection_vars: Vec<String>,
    pub removed_global_vars: Vec<String>,
    pub warnings: Vec<String>,
    pub error: Option<String>,
    #[serde(default)]
    pub secret_read: bool,
    /// Internal runner hand-off. Kept out of the script result serialized to
    /// the existing interactive request UI, which does not implement execution
    /// flow control yet.
    #[serde(skip)]
    pub runner_control: Option<ScriptRunnerControl>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScriptRunnerControl {
    pub next_request_set: bool,
    pub next_request: Option<String>,
    pub legacy_postman_api: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WsConnectArgs {
    pub id: String,
    pub url: String,
    #[serde(default)]
    pub headers: Vec<HeaderPair>,
    #[serde(default)]
    pub protocols: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptRunArgs {
    pub mode: String,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub request: serde_json::Value,
    #[serde(default)]
    pub response: serde_json::Value,
    #[serde(default)]
    pub variables: HashMap<String, String>,
    #[serde(default)]
    pub env_vars: HashMap<String, String>,
    #[serde(default)]
    pub collection_vars: HashMap<String, String>,
    #[serde(default)]
    pub global_vars: HashMap<String, String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_event_done_serializes_fields_as_camel_case() {
        let event = HttpEvent::Done {
            duration_ms: 12,
            size: 42,
            truncated: false,
            temp_path: None,
            history_id: Some("history-1".into()),
            tests: Vec::new(),
            variables: HashMap::new(),
            env_vars: HashMap::from([("token".into(), "abc".into())]),
            collection_vars: HashMap::new(),
            global_vars: HashMap::new(),
            removed_variables: Vec::new(),
            removed_env_vars: Vec::new(),
            removed_collection_vars: Vec::new(),
            removed_global_vars: Vec::new(),
            warnings: Vec::new(),
            history_error: None,
            environment_id: Some("env-1".into()),
            variable_secret_updates: vec!["token".into()],
        };
        let value = serde_json::to_value(event).unwrap();
        assert!(value.get("durationMs").is_some());
        assert!(value.get("historyId").is_some());
        assert_eq!(value["envVars"]["token"], "abc");
        assert_eq!(value["environmentId"], "env-1");
        assert_eq!(value["variableSecretUpdates"][0], "token");
        assert!(value.get("env_vars").is_none());
    }
}
