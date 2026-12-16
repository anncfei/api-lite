use crate::crypto;
use crate::error::{AppError, AppResult};
use crate::paths::DataPaths;
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VariableApplyResult {
    pub applied: bool,
    pub revision: Option<u64>,
}

fn now() -> String {
    Utc::now().to_rfc3339()
}

fn revision_of(data: &Value) -> u64 {
    data.get("revision").and_then(Value::as_u64).unwrap_or(1)
}

fn bump_revision(data: &mut Value) {
    data["revision"] = json!(revision_of(data) + 1);
}

fn new_id() -> String {
    Uuid::new_v4().to_string()
}

fn escape_like(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

fn for_each_secret_var(
    data: &mut Value,
    f: &mut impl FnMut(&mut Value) -> AppResult<()>,
) -> AppResult<()> {
    if let Some(vars) = data.get_mut("variables").and_then(Value::as_array_mut) {
        for var in vars {
            if var.get("secret").and_then(Value::as_bool).unwrap_or(false) {
                f(var)?;
            }
        }
    }
    if let Some(folders) = data.get_mut("folders").and_then(Value::as_array_mut) {
        for folder in folders {
            for_each_secret_var(folder, f)?;
        }
    }
    Ok(())
}

fn encrypt_environment(data: &mut Value) -> AppResult<()> {
    for_each_secret_var(data, &mut |var| {
        if let Some(value) = var.get("value").and_then(Value::as_str) {
            let sealed = crypto::seal_string(value)?;
            var["value"] = json!(sealed);
        }
        Ok(())
    })
}

fn decrypt_environment(data: &mut Value) -> AppResult<()> {
    for_each_secret_var(data, &mut |var| {
        if let Some(value) = var.get("value").and_then(Value::as_str) {
            match crypto::open_string(value) {
                Ok(plain) => var["value"] = json!(plain),
                Err(err) => {
                    log::warn!("环境变量解密失败: {err}");
                    var["value"] = json!("");
                }
            }
        }
        Ok(())
    })
}

fn apply_variable_delta_to_array(
    items: &mut Vec<Value>,
    set: &HashMap<String, String>,
    removed: &[String],
    secret_keys: &[String],
) -> bool {
    let removed_keys: HashSet<&str> = removed.iter().map(String::as_str).collect();
    let secret: HashSet<&str> = secret_keys.iter().map(String::as_str).collect();
    let mut changed = false;
    if !removed_keys.is_empty() {
        let before = items.len();
        items.retain(|item| {
            item.get("key")
                .and_then(Value::as_str)
                .map(|key| !removed_keys.contains(key))
                .unwrap_or(true)
        });
        changed |= items.len() != before;
    }
    for (key, value) in set {
        if removed_keys.contains(key.as_str()) {
            continue;
        }
        if let Some(item) = items
            .iter_mut()
            .find(|item| item.get("key").and_then(Value::as_str) == Some(key.as_str()))
        {
            if item.get("value").and_then(Value::as_str) != Some(value.as_str()) {
                item["value"] = json!(value);
                changed = true;
            }
            if item.get("enabled").and_then(Value::as_bool) != Some(true) {
                item["enabled"] = json!(true);
                changed = true;
            }
            if secret.contains(key.as_str())
                && item.get("secret").and_then(Value::as_bool) != Some(true)
            {
                item["secret"] = json!(true);
                changed = true;
            }
            continue;
        }
        items.push(json!({
            "id": new_id(),
            "key": key,
            "value": value,
            "enabled": true,
            "secret": secret.contains(key.as_str())
        }));
        changed = true;
    }
    changed
}

fn apply_variable_delta(
    data: &mut Value,
    set: &HashMap<String, String>,
    removed: &[String],
    secret_keys: &[String],
) -> bool {
    if !data.is_object() {
        *data = json!({});
    }
    if data.get("variables").and_then(Value::as_array).is_none() {
        data["variables"] = json!([]);
    }
    let items = data
        .get_mut("variables")
        .and_then(Value::as_array_mut)
        .expect("variables array was just initialized");
    apply_variable_delta_to_array(items, set, removed, secret_keys)
}

impl Db {
    pub fn open(path: &Path, paths: &DataPaths) -> AppResult<Self> {
        paths.apply_pending_restore()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "secure_delete", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.check_integrity()?;
        db.backup_before_migration(paths)?;
        db.migrate()?;
        db.seed()?;
        Ok(db)
    }

    fn check_integrity(&self) -> AppResult<()> {
        let result: String = self
            .lock()?
            .query_row("PRAGMA quick_check", [], |row| row.get(0))?;
        if result != "ok" {
            return Err(AppError::msg(format!(
                "数据库完整性检查失败：{result}。请从备份目录恢复后再启动"
            )));
        }
        Ok(())
    }

    fn backup_before_migration(&self, paths: &DataPaths) -> AppResult<()> {
        let conn = self.lock()?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version >= 3 || !paths.db_path.exists() {
            return Ok(());
        }
        let has_tables: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('collections','history')",
            [],
            |row| row.get(0),
        )?;
        if version == 0 && has_tables == 0 {
            return Ok(());
        }
        // Never make an implicit copy of legacy history: it contains plaintext
        // secrets. The v0.2.5 migration asks the user explicitly instead.
        let history_rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM history", [], |row| row.get(0))
            .unwrap_or(0);
        if history_rows > 0 {
            log::info!("跳过自动升级备份：旧历史包含敏感数据，将交由用户显式处置");
            return Ok(());
        }
        drop(conn);
        self.lock()?
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                row.get::<_, i64>(0)
            })?;
        let stamp = Utc::now().format("%Y%m%d-%H%M%S");
        let target = paths.backups_dir.join(format!("pre-v3-{stamp}.db"));
        std::fs::copy(&paths.db_path, &target)?;
        log::info!("升级前已备份数据库到 {}", target.display());
        Ok(())
    }

    fn lock(&self) -> AppResult<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| AppError::msg("数据库锁不可用"))
    }

    /// Run a synchronous SQLite operation on Tokio's blocking pool.
    ///
    /// All commands should use this instead of calling SQLite directly from an
    /// async task, otherwise a slow query can block an async worker.
    pub async fn blocking<T, F>(&self, f: F) -> AppResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&Db) -> AppResult<T> + Send + 'static,
    {
        let db = self.clone();
        tokio::task::spawn_blocking(move || f(&db))
            .await
            .map_err(|err| AppError::msg(format!("数据库任务异常: {err}")))?
    }

    fn migrate(&self) -> AppResult<()> {
        let mut conn = self.lock()?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version < 1 {
            conn.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS collections (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    data TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS requests (
                    id TEXT PRIMARY KEY,
                    collection_id TEXT,
                    folder_id TEXT,
                    name TEXT NOT NULL,
                    data TEXT NOT NULL,
                    sort_order INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS environments (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    data TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS history (
                    id TEXT PRIMARY KEY,
                    data TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS settings (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_requests_collection ON requests(collection_id);
                CREATE INDEX IF NOT EXISTS idx_history_created ON history(created_at DESC);
                PRAGMA user_version = 1;
                "#,
            )?;
        }
        if version < 2 {
            let tx = conn.transaction()?;
            let rows: Vec<(String, String)> = {
                let mut stmt = tx.prepare("SELECT id, data FROM collections")?;
                let mapped = stmt.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                mapped.collect::<Result<Vec<_>, _>>()?
            };
            for (id, raw) in rows {
                let mut data: Value = serde_json::from_str(&raw).unwrap_or_else(|_| json!({}));
                encrypt_environment(&mut data)?;
                tx.execute(
                    "UPDATE collections SET data = ?1 WHERE id = ?2",
                    params![serde_json::to_string(&data)?, id],
                )?;
            }
            tx.pragma_update(None, "user_version", 2)?;
            tx.commit()?;
        }
        if version < 3 {
            let tx = conn.transaction()?;
            let rows: Vec<(String, String)> = {
                let mut stmt = tx.prepare("SELECT id, data FROM history")?;
                let mapped = stmt.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                mapped.collect::<Result<Vec<_>, _>>()?
            };
            for (id, raw) in rows {
                let mut data: Value = match serde_json::from_str(&raw) {
                    Ok(value) => value,
                    Err(err) => {
                        log::warn!("历史记录 {id} 无法解析，已替换为最小安全结构: {err}");
                        json!({
                            "id": id,
                            "name": "历史记录",
                            "method": "",
                            "url": "",
                            "status": 0,
                            "tests": [],
                        })
                    }
                };
                crate::redact::redact_history(&mut data, "redacted");
                tx.execute(
                    "UPDATE history SET data = ?1 WHERE id = ?2",
                    params![serde_json::to_string(&data)?, id],
                )?;
            }
            tx.pragma_update(None, "user_version", 3)?;
            tx.commit()?;
        }
        if version < 4 {
            let tx = conn.transaction()?;
            for table in ["collections", "environments"] {
                let rows: Vec<(String, String)> = {
                    let mut stmt = tx.prepare(&format!("SELECT id, data FROM {table}"))?;
                    let mapped = stmt.query_map([], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })?;
                    mapped.collect::<Result<Vec<_>, _>>()?
                };
                for (id, raw) in rows {
                    let mut data: Value = match serde_json::from_str(&raw) {
                        Ok(value) => value,
                        Err(_) => continue,
                    };
                    if data.get("revision").and_then(Value::as_u64).is_none() {
                        data["revision"] = json!(1);
                        tx.execute(
                            &format!("UPDATE {table} SET data = ?1 WHERE id = ?2"),
                            params![serde_json::to_string(&data)?, id],
                        )?;
                    }
                }
            }
            let has_history: i64 =
                tx.query_row("SELECT COUNT(*) FROM history", [], |row| row.get(0))?;
            let pending = if has_history > 0 { "v3" } else { "resolved" };
            tx.execute(
                "INSERT OR IGNORE INTO settings(key, value) VALUES('globalVariablesRevision', '1')",
                [],
            )?;
            tx.execute(
                "INSERT OR REPLACE INTO settings(key, value) VALUES('historyPrivacyPending', ?1)",
                params![serde_json::to_string(&json!(pending))?],
            )?;
            tx.pragma_update(None, "user_version", 4)?;
            tx.commit()?;
        }
        Ok(())
    }

    fn seed(&self) -> AppResult<()> {
        let seeded: bool = self
            .lock()?
            .query_row(
                "SELECT value FROM settings WHERE key = 'seeded'",
                [],
                |row| row.get::<_, String>(0),
            )
            .ok()
            .and_then(|value| serde_json::from_str::<bool>(&value).ok())
            .unwrap_or(false);
        if seeded {
            return Ok(());
        }
        let count: i64 = self
            .lock()?
            .query_row("SELECT COUNT(*) FROM collections", [], |row| row.get(0))?;
        if count > 0 {
            self.lock()?.execute(
                "INSERT OR REPLACE INTO settings(key, value) VALUES('seeded', 'true')",
                [],
            )?;
            return Ok(());
        }
        let collection_id = new_id();
        let request_id = new_id();
        let env_id = new_id();
        let ts = now();
        let collection = json!({
            "id": collection_id.clone(),
            "name": "示例集合",
            "description": "ApiLite 示例请求与变量",
            "variables": [],
            "auth": {"type": "none"},
            "folders": [],
            "createdAt": ts.clone(),
            "updatedAt": ts.clone(),
        });
        let request = json!({
            "id": request_id.clone(),
            "collectionId": collection_id.clone(),
            "folderId": null,
            "name": "示例：HTTPBin",
            "method": "GET",
            "url": "{{baseUrl}}/get",
            "params": [],
            "headers": [{"id": new_id(), "key": "Accept", "value": "application/json", "enabled": true}],
            "body": {"mode": "none", "content": "", "contentType": "application/json"},
            "auth": {"type": "none"},
            "scripts": {"preRequest": "", "tests": "", "enabled": false},
            "settings": {"timeoutMs": 30000, "followRedirects": true, "maxRedirects": 10, "verifyTls": true},
            "sortOrder": 0,
            "createdAt": ts.clone(),
            "updatedAt": ts.clone(),
        });
        let environment = json!({
            "id": env_id.clone(),
            "name": "示例环境",
            "variables": [
                {"id": new_id(), "key": "baseUrl", "value": "https://httpbin.org", "enabled": true, "secret": false}
            ],
            "createdAt": ts.clone(),
            "updatedAt": ts.clone(),
        });
        {
            let conn = self.lock()?;
            conn.execute(
                "INSERT INTO collections(id, name, data, created_at, updated_at) VALUES(?1, ?2, ?3, ?4, ?5)",
                params![collection_id, "示例集合", serde_json::to_string(&collection)?, ts, ts],
            )?;
            conn.execute(
                "INSERT INTO requests(id, collection_id, folder_id, name, data, sort_order, created_at, updated_at) VALUES(?1, ?2, NULL, ?3, ?4, 0, ?5, ?6)",
                params![request_id, collection_id, "示例：HTTPBin", serde_json::to_string(&request)?, ts, ts],
            )?;
            conn.execute(
                "INSERT INTO environments(id, name, data, created_at, updated_at) VALUES(?1, ?2, ?3, ?4, ?5)",
                params![env_id, "示例环境", serde_json::to_string(&environment)?, ts, ts],
            )?;
            conn.execute(
                "INSERT OR IGNORE INTO settings(key, value) VALUES('activeEnvId', ?1)",
                params![serde_json::to_string(&env_id)?],
            )?;
            conn.execute(
                "INSERT OR REPLACE INTO settings(key, value) VALUES('seeded', 'true')",
                [],
            )?;
        }
        Ok(())
    }

    pub fn collections_list(&self) -> AppResult<Vec<Value>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare("SELECT data FROM collections ORDER BY name COLLATE NOCASE")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            let mut value: Value = serde_json::from_str(&row?)?;
            decrypt_environment(&mut value)?;
            out.push(value);
        }
        Ok(out)
    }

    pub fn collection_save(&self, mut data: Value) -> AppResult<Value> {
        validate_variables(&data)?;
        let id = data
            .get("id")
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .unwrap_or_else(new_id);
        let name = data
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("未命名集合")
            .to_string();
        data["id"] = json!(id);
        data["name"] = json!(name);
        data["updatedAt"] = json!(now());
        if data.get("createdAt").and_then(Value::as_str).is_none() {
            data["createdAt"] = json!(now());
        }
        let ts = now();
        let conn = self.lock()?;
        let existing: Option<String> = conn
            .query_row(
                "SELECT data FROM collections WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        let current_revision = existing
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .and_then(|value| value.get("revision").and_then(Value::as_u64))
            .unwrap_or(0);
        if let Some(expected) = data.get("revision").and_then(Value::as_u64) {
            if current_revision > 0 && expected != current_revision {
                return Err(AppError::msg(format!("CONFLICT:{}", current_revision)));
            }
        }
        data["revision"] = json!(if current_revision > 0 {
            current_revision + 1
        } else {
            1
        });
        let mut stored = data.clone();
        encrypt_environment(&mut stored)?;
        conn.execute(
            "INSERT INTO collections(id, name, data, created_at, updated_at) VALUES(?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, data=excluded.data, updated_at=excluded.updated_at",
            params![id, name, serde_json::to_string(&stored)?, ts, ts],
        )?;
        Ok(data)
    }

    pub fn collection_delete(&self, id: &str) -> AppResult<()> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM requests WHERE collection_id = ?1", params![id])?;
        tx.execute("DELETE FROM collections WHERE id = ?1", params![id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn requests_list(&self, collection_id: Option<&str>) -> AppResult<Vec<Value>> {
        let conn = self.lock()?;
        let mut out = Vec::new();
        match collection_id {
            Some(cid) => {
                let mut stmt = conn.prepare(
                    "SELECT data FROM requests WHERE collection_id = ?1 ORDER BY sort_order, name COLLATE NOCASE",
                )?;
                let rows = stmt.query_map(params![cid], |row| row.get::<_, String>(0))?;
                for row in rows {
                    out.push(serde_json::from_str(&row?)?);
                }
            }
            None => {
                let mut stmt = conn
                    .prepare("SELECT data FROM requests ORDER BY collection_id, sort_order, name COLLATE NOCASE")?;
                let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
                for row in rows {
                    out.push(serde_json::from_str(&row?)?);
                }
            }
        }
        Ok(out)
    }

    pub fn request_save(&self, mut data: Value) -> AppResult<Value> {
        let id = data
            .get("id")
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .unwrap_or_else(new_id);
        let name = data
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("未命名请求")
            .to_string();
        let collection_id = data
            .get("collectionId")
            .and_then(Value::as_str)
            .map(str::to_string);
        let folder_id = data
            .get("folderId")
            .and_then(Value::as_str)
            .map(str::to_string);
        let sort_order = data.get("sortOrder").and_then(Value::as_i64).unwrap_or(0);
        data["id"] = json!(id);
        data["name"] = json!(name);
        data["updatedAt"] = json!(now());
        if data.get("createdAt").and_then(Value::as_str).is_none() {
            data["createdAt"] = json!(now());
        }
        let ts = now();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO requests(id, collection_id, folder_id, name, data, sort_order, created_at, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET collection_id=excluded.collection_id, folder_id=excluded.folder_id,
               name=excluded.name, data=excluded.data, sort_order=excluded.sort_order, updated_at=excluded.updated_at",
            params![
                id,
                collection_id,
                folder_id,
                name,
                serde_json::to_string(&data)?,
                sort_order,
                ts,
                ts
            ],
        )?;
        Ok(data)
    }

    pub fn request_delete(&self, id: &str) -> AppResult<()> {
        self.lock()?
            .execute("DELETE FROM requests WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn environments_list(&self) -> AppResult<Vec<Value>> {
        let conn = self.lock()?;
        let mut stmt =
            conn.prepare("SELECT data FROM environments ORDER BY name COLLATE NOCASE")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            let mut value: Value = serde_json::from_str(&row?)?;
            decrypt_environment(&mut value)?;
            out.push(value);
        }
        Ok(out)
    }

    pub fn environment_save(&self, mut data: Value) -> AppResult<Value> {
        validate_variables(&data)?;
        let id = data
            .get("id")
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .unwrap_or_else(new_id);
        let name = data
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("未命名环境")
            .to_string();
        data["id"] = json!(id);
        data["name"] = json!(name);
        data["updatedAt"] = json!(now());
        if data.get("createdAt").and_then(Value::as_str).is_none() {
            data["createdAt"] = json!(now());
        }
        let ts = now();
        let conn = self.lock()?;
        let existing: Option<String> = conn
            .query_row(
                "SELECT data FROM environments WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        let current_revision = existing
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .and_then(|value| value.get("revision").and_then(Value::as_u64))
            .unwrap_or(0);
        if let Some(expected) = data.get("revision").and_then(Value::as_u64) {
            if current_revision > 0 && expected != current_revision {
                return Err(AppError::msg(format!("CONFLICT:{}", current_revision)));
            }
        }
        data["revision"] = json!(if current_revision > 0 {
            current_revision + 1
        } else {
            1
        });
        let mut stored = data.clone();
        encrypt_environment(&mut stored)?;
        conn.execute(
            "INSERT INTO environments(id, name, data, created_at, updated_at) VALUES(?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, data=excluded.data, updated_at=excluded.updated_at",
            params![id, name, serde_json::to_string(&stored)?, ts, ts],
        )?;
        Ok(data)
    }

    pub fn environment_delete(&self, id: &str) -> AppResult<()> {
        self.lock()?
            .execute("DELETE FROM environments WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Apply a script variable delta atomically against the persisted scope.
    ///
    /// The whole read-merge-encrypt-write sequence runs under the database
    /// mutex, so two concurrent requests cannot overwrite each other's keys.
    pub fn variables_apply(
        &self,
        scope: &str,
        id: Option<&str>,
        set: &HashMap<String, String>,
        removed: &[String],
        secret_keys: &[String],
    ) -> AppResult<VariableApplyResult> {
        match scope {
            "environment" => {
                let id = id.ok_or_else(|| AppError::msg("缺少环境 id"))?;
                let mut conn = self.lock()?;
                let tx = conn.transaction()?;
                let raw: Option<String> = tx
                    .query_row(
                        "SELECT data FROM environments WHERE id = ?1",
                        params![id],
                        |row| row.get(0),
                    )
                    .optional()?;
                let Some(raw) = raw else {
                    return Ok(VariableApplyResult {
                        applied: false,
                        revision: None,
                    });
                };
                let mut data: Value = serde_json::from_str(&raw)?;
                decrypt_environment(&mut data)?;
                if !apply_variable_delta(&mut data, set, removed, secret_keys) {
                    return Ok(VariableApplyResult {
                        applied: true,
                        revision: Some(revision_of(&data)),
                    });
                }
                validate_variables(&data)?;
                bump_revision(&mut data);
                let revision = revision_of(&data);
                data["updatedAt"] = json!(now());
                let mut stored = data;
                encrypt_environment(&mut stored)?;
                tx.execute(
                    "UPDATE environments SET data = ?1, updated_at = ?2 WHERE id = ?3",
                    params![serde_json::to_string(&stored)?, now(), id],
                )?;
                tx.commit()?;
                Ok(VariableApplyResult {
                    applied: true,
                    revision: Some(revision),
                })
            }
            "collection" => {
                let id = id.ok_or_else(|| AppError::msg("缺少集合 id"))?;
                let mut conn = self.lock()?;
                let tx = conn.transaction()?;
                let raw: Option<String> = tx
                    .query_row(
                        "SELECT data FROM collections WHERE id = ?1",
                        params![id],
                        |row| row.get(0),
                    )
                    .optional()?;
                let Some(raw) = raw else {
                    return Ok(VariableApplyResult {
                        applied: false,
                        revision: None,
                    });
                };
                let mut data: Value = serde_json::from_str(&raw)?;
                decrypt_environment(&mut data)?;
                if !apply_variable_delta(&mut data, set, removed, secret_keys) {
                    return Ok(VariableApplyResult {
                        applied: true,
                        revision: Some(revision_of(&data)),
                    });
                }
                validate_variables(&data)?;
                bump_revision(&mut data);
                let revision = revision_of(&data);
                data["updatedAt"] = json!(now());
                let mut stored = data;
                encrypt_environment(&mut stored)?;
                tx.execute(
                    "UPDATE collections SET data = ?1, updated_at = ?2 WHERE id = ?3",
                    params![serde_json::to_string(&stored)?, now(), id],
                )?;
                tx.commit()?;
                Ok(VariableApplyResult {
                    applied: true,
                    revision: Some(revision),
                })
            }
            "global" => {
                let mut conn = self.lock()?;
                let tx = conn.transaction()?;
                let raw: Option<String> = tx
                    .query_row(
                        "SELECT value FROM settings WHERE key = 'globalVariables'",
                        [],
                        |row| row.get(0),
                    )
                    .optional()?;
                let mut data = match raw {
                    Some(raw) => serde_json::from_str::<Value>(&raw)?,
                    None => json!([]),
                };
                if !data.is_array() {
                    data = json!([]);
                }
                let items = data
                    .as_array_mut()
                    .expect("global variables array was just initialized");
                let current_revision: u64 = tx
                    .query_row(
                        "SELECT value FROM settings WHERE key = 'globalVariablesRevision'",
                        [],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()?
                    .and_then(|raw| serde_json::from_str::<u64>(&raw).ok())
                    .unwrap_or(1);
                if !apply_variable_delta_to_array(items, set, removed, secret_keys) {
                    return Ok(VariableApplyResult {
                        applied: true,
                        revision: Some(current_revision),
                    });
                }
                validate_global_variables(items)?;
                tx.execute(
                    "INSERT INTO settings(key, value) VALUES('globalVariables', ?1)
                     ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                    params![serde_json::to_string(&data)?],
                )?;
                let revision = current_revision + 1;
                tx.execute(
                    "INSERT INTO settings(key, value) VALUES('globalVariablesRevision', ?1)
                     ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                    params![serde_json::to_string(&revision)?],
                )?;
                tx.commit()?;
                Ok(VariableApplyResult {
                    applied: true,
                    revision: Some(revision),
                })
            }
            _ => Err(AppError::msg(format!("未知的变量作用域: {scope}"))),
        }
    }

    pub fn settings_get(&self) -> AppResult<Value> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare("SELECT key, value FROM settings")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut map = serde_json::Map::new();
        for row in rows {
            let (key, value) = row?;
            let parsed = serde_json::from_str::<Value>(&value).unwrap_or(Value::String(value));
            map.insert(key, parsed);
        }
        Ok(Value::Object(map))
    }

    /// Save the global variable list as its own resource so a full settings
    /// save can never clobber it and concurrent script updates conflict.
    pub fn global_variables_save(
        &self,
        variables: Value,
        expected_revision: Option<u64>,
    ) -> AppResult<Value> {
        let items = variables
            .as_array()
            .ok_or_else(|| AppError::msg("全局变量必须是数组"))?;
        validate_global_variables(items)?;
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let current: u64 = tx
            .query_row(
                "SELECT value FROM settings WHERE key = 'globalVariablesRevision'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .and_then(|raw| serde_json::from_str::<u64>(&raw).ok())
            .unwrap_or(1);
        if let Some(expected) = expected_revision {
            if expected != current {
                return Err(AppError::msg(format!("CONFLICT:{current}")));
            }
        }
        let next = current + 1;
        tx.execute(
            "INSERT INTO settings(key, value) VALUES('globalVariables', ?1)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![serde_json::to_string(&variables)?],
        )?;
        tx.execute(
            "INSERT INTO settings(key, value) VALUES('globalVariablesRevision', ?1)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![serde_json::to_string(&next)?],
        )?;
        tx.commit()?;
        Ok(json!({ "variables": variables, "revision": next }))
    }

    pub fn settings_set(&self, patch: &Value) -> AppResult<Value> {
        if let Some(obj) = patch.as_object() {
            let mut conn = self.lock()?;
            let tx = conn.transaction()?;
            for (key, value) in obj {
                tx.execute(
                    "INSERT INTO settings(key, value) VALUES(?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                    params![key, serde_json::to_string(value)?],
                )?;
            }
            tx.commit()?;
        }
        self.settings_get()
    }

    pub fn history_add(
        &self,
        data: Value,
        detail_level: &str,
        secret_values: &[String],
    ) -> AppResult<String> {
        if self.legacy_history_pending()? {
            return Err(AppError::msg(
                "LEGACY_HISTORY_PENDING: 旧版历史尚未处置，需先选择清空或降级历史后才能写入新历史",
            ));
        }
        let mut data = data;
        crate::privacy::finalize_history(&mut data, detail_level, secret_values);
        let id = data
            .get("id")
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .unwrap_or_else(new_id);
        data["id"] = json!(id);
        let ts = now();
        data["createdAt"] = json!(ts);
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO history(id, data, created_at) VALUES(?1, ?2, ?3)",
            params![id, serde_json::to_string(&data)?, ts],
        )?;
        conn.execute(
            "DELETE FROM history WHERE id NOT IN (SELECT id FROM history ORDER BY created_at DESC LIMIT 2000)",
            [],
        )?;
        Ok(id)
    }

    pub fn history_list(
        &self,
        limit: i64,
        offset: i64,
        query: Option<&str>,
    ) -> AppResult<Vec<Value>> {
        if self.legacy_history_pending()? {
            return Ok(Vec::new());
        }
        let conn = self.lock()?;
        let mut out = Vec::new();
        match query.map(str::trim).filter(|q| !q.is_empty()) {
            Some(q) => {
                let pattern = format!("%{}%", escape_like(q));
                let mut stmt = conn.prepare(
                    "SELECT data FROM history WHERE data LIKE ?1 ESCAPE '\\' ORDER BY created_at DESC LIMIT ?2 OFFSET ?3",
                )?;
                let rows = stmt.query_map(params![pattern, limit, offset], |row| {
                    row.get::<_, String>(0)
                })?;
                for row in rows {
                    out.push(serde_json::from_str(&row?)?);
                }
            }
            None => {
                let mut stmt = conn.prepare(
                    "SELECT data FROM history ORDER BY created_at DESC LIMIT ?1 OFFSET ?2",
                )?;
                let rows = stmt.query_map(params![limit, offset], |row| row.get::<_, String>(0))?;
                for row in rows {
                    out.push(serde_json::from_str(&row?)?);
                }
            }
        }
        Ok(out)
    }

    pub fn history_delete(&self, id: &str) -> AppResult<()> {
        self.lock()?
            .execute("DELETE FROM history WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn history_clear(&self) -> AppResult<()> {
        self.lock()?.execute("DELETE FROM history", [])?;
        Ok(())
    }

    pub fn backup(&self, dir: &Path) -> AppResult<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let stamp = Utc::now().format("%Y%m%d-%H%M%S");
        let path = dir.join(format!("apilite-{stamp}.db"));
        let escaped = path.to_string_lossy().replace('\'', "''");
        let conn = self.lock()?;
        conn.execute_batch(&format!("VACUUM INTO '{escaped}'"))?;
        Self::prune_backups(dir, 8)?;
        Ok(path)
    }

    pub fn list_backups(dir: &Path) -> AppResult<Vec<Value>> {
        let mut items = Vec::new();
        if !dir.exists() {
            return Ok(items);
        }
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|v| v.to_str()) != Some("db") {
                continue;
            }
            let meta = entry.metadata()?;
            let name = path.file_name().and_then(|v| v.to_str()).unwrap_or("");
            let inspection = inspect_backup(&path);
            let contains_legacy = inspection
                .get("containsLegacyHistory")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let prefix_sensitive =
                name.starts_with("pre-v3-") || name.starts_with("pre-v4-sensitive-");
            items.push(json!({
                "name": name,
                "path": path.to_string_lossy(),
                "size": meta.len(),
                "isMigration": prefix_sensitive,
                "isSensitive": prefix_sensitive || contains_legacy,
                "containsLegacyHistory": contains_legacy || prefix_sensitive,
                "requiresConfirmation": backup_requires_confirmation(name, &inspection),
                "isRestoreSafety": name.starts_with("pre-restore-"),
                "unreadable": inspection.get("unreadable").and_then(Value::as_bool).unwrap_or(true),
                "userVersion": inspection.get("userVersion").cloned().unwrap_or(Value::Null),
                "historyCount": inspection.get("historyCount").cloned().unwrap_or(Value::Null),
                "modified": meta.modified().ok().map(|t| {
                    chrono::DateTime::<Utc>::from(t).to_rfc3339()
                }),
            }));
        }
        items.sort_by(|a, b| b["name"].as_str().cmp(&a["name"].as_str()));
        Ok(items)
    }

    /// Validate a restore target, make a consistency snapshot of the current
    /// database, and only then schedule the restore for the next launch.
    pub fn schedule_restore_checked(
        &self,
        paths: &DataPaths,
        backup: &Path,
        acknowledge_legacy: bool,
    ) -> AppResult<Value> {
        if !backup.is_file() {
            return Err(AppError::msg("备份文件不存在"));
        }
        let name = backup
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("");
        let inspection = inspect_backup(backup);
        if inspection
            .get("unreadable")
            .and_then(Value::as_bool)
            .unwrap_or(true)
        {
            return Err(AppError::msg("备份文件无法读取或已损坏"));
        }
        if backup_requires_confirmation(name, &inspection) && !acknowledge_legacy {
            return Err(AppError::msg(
                "RESTORE_CONFIRM: 该备份包含旧版历史记录或属于迁移前备份，可能含明文秘密，需要显式确认",
            ));
        }
        let snapshot = self.create_restore_safety_backup(&paths.backups_dir)?;
        if let Err(err) = std::fs::write(&paths.restore_marker, backup.to_string_lossy().as_bytes())
        {
            return Err(AppError::from(err));
        }
        Ok(json!({
            "backup": name,
            "preRestoreBackup": snapshot.file_name().and_then(|value| value.to_str()).unwrap_or(""),
        }))
    }

    fn create_restore_safety_backup(&self, dir: &Path) -> AppResult<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let path = unique_backup_path(dir, "pre-restore-");
        let escaped = path.to_string_lossy().replace('\'', "''");
        let conn = self.lock()?;
        conn.execute_batch(&format!("VACUUM INTO '{escaped}'"))?;
        drop(conn);
        let inspection = inspect_backup(&path);
        if inspection
            .get("unreadable")
            .and_then(Value::as_bool)
            .unwrap_or(true)
        {
            let _ = std::fs::remove_file(&path);
            return Err(AppError::msg("无法创建或验证恢复前数据库快照"));
        }
        Ok(path)
    }

    pub fn schedule_reset(&self, paths: &DataPaths) -> AppResult<()> {
        std::fs::write(&paths.reset_marker, b"reset")?;
        Ok(())
    }

    /// Delete one backup by file name. Migration backups are only removed when
    /// the user explicitly asks for it (this function is that explicit path).
    pub fn delete_backup(dir: &Path, name: &str) -> AppResult<()> {
        let candidate = Path::new(name);
        if candidate.file_name().and_then(|v| v.to_str()) != Some(name)
            || candidate.extension().and_then(|v| v.to_str()) != Some("db")
        {
            return Err(AppError::msg("无效的备份文件名"));
        }
        let path = dir.join(candidate);
        if !path.exists() {
            return Err(AppError::msg("备份文件不存在"));
        }
        std::fs::remove_file(path)?;
        Ok(())
    }

    fn prune_backups(dir: &Path, keep: usize) -> AppResult<()> {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|v| v.to_str())
                    .map(|name| name.starts_with("apilite-"))
                    .unwrap_or(false)
                    && p.extension().and_then(|v| v.to_str()) == Some("db")
            })
            .collect();
        files.sort();
        while files.len() > keep {
            if let Some(old) = files.first().cloned() {
                let _ = std::fs::remove_file(old);
                files.remove(0);
            } else {
                break;
            }
        }
        Ok(())
    }

    pub fn checkpoint(&self) {
        if let Ok(conn) = self.conn.lock() {
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        }
    }

    fn legacy_history_pending(&self) -> AppResult<bool> {
        let conn = self.lock()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'historyPrivacyPending'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(raw
            .and_then(|value| serde_json::from_str::<String>(&value).ok())
            .map(|value| value == "v3")
            .unwrap_or(false))
    }

    pub fn legacy_history_status(&self) -> AppResult<Value> {
        let count: i64 = self
            .lock()?
            .query_row("SELECT COUNT(*) FROM history", [], |row| row.get(0))?;
        Ok(json!({
            "pending": self.legacy_history_pending()?,
            "count": count,
        }))
    }

    pub fn resolve_legacy_history(&self, action: &str) -> AppResult<()> {
        if action != "clear" && action != "downgrade" {
            return Err(AppError::msg("未知的历史处置方式"));
        }
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        if action == "clear" {
            tx.execute("DELETE FROM history", [])?;
        } else {
            let rows: Vec<(String, String)> = {
                let mut stmt = tx.prepare("SELECT id, data FROM history")?;
                let mapped = stmt.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                mapped.collect::<Result<Vec<_>, _>>()?
            };
            for (id, raw) in rows {
                let old: Value = serde_json::from_str(&raw).unwrap_or_else(|_| json!({}));
                let method = old
                    .get("method")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let degraded = json!({
                    "id": id,
                    "method": method,
                    "status": old.get("status").cloned().unwrap_or(json!(0)),
                    "statusText": old.get("statusText").cloned().unwrap_or(json!("")),
                    "durationMs": old.get("durationMs").cloned().unwrap_or(json!(0)),
                    "size": old.get("size").cloned().unwrap_or(json!(0)),
                    "createdAt": old.get("createdAt").cloned().unwrap_or(Value::Null),
                    "degraded": true,
                    "request": {"id": id, "method": old.get("method").cloned().unwrap_or(json!("")), "headers": [], "body": {"mode": "none"}},
                    "tests": [],
                });
                tx.execute(
                    "UPDATE history SET data = ?1 WHERE id = ?2",
                    params![serde_json::to_string(&degraded)?, id],
                )?;
            }
        }
        tx.execute(
            "INSERT OR REPLACE INTO settings(key, value) VALUES('historyPrivacyPending', ?1)",
            params![serde_json::to_string(&json!("resolved"))?],
        )?;
        tx.commit()?;
        let _ = conn.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);");
        Ok(())
    }

    pub fn backup_sensitive(&self, dir: &Path) -> AppResult<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let stamp = Utc::now().format("%Y%m%d-%H%M%S");
        let path = dir.join(format!("pre-v4-sensitive-{stamp}.db"));
        let escaped = path.to_string_lossy().replace('\'', "''");
        let conn = self.lock()?;
        conn.execute_batch(&format!("VACUUM INTO '{escaped}'"))?;
        Ok(path)
    }
}

fn inspect_backup(path: &Path) -> Value {
    let unreadable = json!({
        "unreadable": true,
        "userVersion": Value::Null,
        "historyCount": Value::Null,
        "containsLegacyHistory": false,
    });
    let Ok(conn) = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return unreadable;
    };
    let Ok(user_version) = conn.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))
    else {
        return unreadable;
    };
    let Ok(history_count) = conn.query_row("SELECT COUNT(*) FROM history", [], |row| {
        row.get::<_, i64>(0)
    }) else {
        return unreadable;
    };
    json!({
        "unreadable": false,
        "userVersion": user_version,
        "historyCount": history_count,
        "containsLegacyHistory": user_version < 4 && history_count > 0,
    })
}

fn backup_requires_confirmation(name: &str, inspection: &Value) -> bool {
    name.starts_with("pre-v3-")
        || name.starts_with("pre-v4-sensitive-")
        || inspection
            .get("unreadable")
            .and_then(Value::as_bool)
            .unwrap_or(true)
        || inspection
            .get("containsLegacyHistory")
            .and_then(Value::as_bool)
            .unwrap_or(false)
}

fn unique_backup_path(dir: &Path, prefix: &str) -> PathBuf {
    let stamp = Utc::now().format("%Y%m%d-%H%M%S-%3f");
    let mut index = 0u32;
    loop {
        let suffix = if index == 0 {
            String::new()
        } else {
            format!("-{index}")
        };
        let path = dir.join(format!("{prefix}{stamp}{suffix}.db"));
        if !path.exists() {
            return path;
        }
        index += 1;
    }
}

fn validate_global_variables(items: &[Value]) -> AppResult<()> {
    let mut seen = std::collections::HashSet::new();
    for (index, item) in items.iter().enumerate() {
        let enabled = item.get("enabled").and_then(Value::as_bool).unwrap_or(true);
        let key = item.get("key").and_then(Value::as_str).unwrap_or("").trim();
        if !enabled {
            continue;
        }
        if key.is_empty() {
            return Err(AppError::msg(format!("变量第 {} 行缺少名称", index + 1)));
        }
        if !seen.insert(key.to_string()) {
            return Err(AppError::msg(format!("变量名重复：{key}")));
        }
        if item.get("secret").and_then(Value::as_bool) == Some(true) {
            let value = item.get("value").and_then(Value::as_str).unwrap_or("");
            if value.trim().is_empty() {
                return Err(AppError::msg(format!(
                    "加密变量第 {} 行值不能为空",
                    index + 1
                )));
            }
            if value.chars().count() < 4 {
                return Err(AppError::msg(format!(
                    "加密变量第 {} 行至少需要 4 个字符",
                    index + 1
                )));
            }
        }
    }
    Ok(())
}

fn validate_variables(data: &Value) -> AppResult<()> {
    if let Some(items) = data.get("variables").and_then(Value::as_array) {
        validate_global_variables(items)?;
    }
    if let Some(folders) = data.get("folders").and_then(Value::as_array) {
        for folder in folders {
            if let Some(items) = folder.get("variables").and_then(Value::as_array) {
                validate_global_variables(items)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};

    fn temp_db(tag: &str) -> (Db, DataPaths, PathBuf) {
        let base = std::env::temp_dir().join(format!("apilite-db-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let paths = DataPaths::from_base(base.clone()).unwrap();
        let db = Db::open(&paths.db_path, &paths).unwrap();
        (db, paths, base)
    }

    #[test]
    fn seeds_only_once() {
        let (db, paths, base) = temp_db("seed");
        let collections = db.collections_list().unwrap();
        assert_eq!(collections.len(), 1);
        let id = collections[0]["id"].as_str().unwrap().to_string();
        db.collection_delete(&id).unwrap();
        drop(db);

        let db = Db::open(&paths.db_path, &paths).unwrap();
        assert!(db.collections_list().unwrap().is_empty());
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn encrypts_collection_secrets_at_rest() {
        let (db, _paths, base) = temp_db("secret");
        let data = json!({
            "id": "",
            "name": "带密钥",
            "variables": [{"id": "v1", "key": "token", "value": "supersecret", "secret": true, "enabled": true}],
            "folders": [{"id": "f1", "name": "子目录", "variables": [{"id": "v2", "key": "key2", "value": "nested", "secret": true}]}]
        });
        let saved = db.collection_save(data).unwrap();
        let id = saved["id"].as_str().unwrap();
        let raw: String = db
            .lock()
            .unwrap()
            .query_row(
                "SELECT data FROM collections WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(raw.contains("dpapi:"));
        assert!(!raw.contains("supersecret"));
        assert!(!raw.contains("nested"));
        let list = db.collections_list().unwrap();
        let item = list.iter().find(|item| item["id"] == id).unwrap();
        assert_eq!(item["variables"][0]["value"], "supersecret");
        assert_eq!(item["folders"][0]["variables"][0]["value"], "nested");
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn creates_backup_file() {
        let (db, paths, base) = temp_db("backup");
        let backup = db.backup(&paths.backups_dir).unwrap();
        assert!(backup.exists());
        let list = Db::list_backups(&paths.backups_dir).unwrap();
        assert_eq!(list.len(), 1);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn prune_keeps_migration_backups() {
        let (db, paths, base) = temp_db("prune");
        drop(db);
        std::fs::create_dir_all(&paths.backups_dir).unwrap();
        for index in 0..10 {
            std::fs::write(
                paths
                    .backups_dir
                    .join(format!("apilite-2026010{index}-000000.db")),
                b"x",
            )
            .unwrap();
        }
        std::fs::write(paths.backups_dir.join("pre-v3-20260101-000000.db"), b"x").unwrap();
        Db::prune_backups(&paths.backups_dir, 8).unwrap();
        let names: Vec<String> = std::fs::read_dir(&paths.backups_dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect();
        assert!(names.iter().any(|name| name.starts_with("pre-v3-")));
        assert_eq!(
            names
                .iter()
                .filter(|name| name.starts_with("apilite-"))
                .count(),
            8
        );
        let list = Db::list_backups(&paths.backups_dir).unwrap();
        assert!(list.iter().any(|item| item["isMigration"] == true));
        Db::delete_backup(&paths.backups_dir, "pre-v3-20260101-000000.db").unwrap();
        assert!(!paths.backups_dir.join("pre-v3-20260101-000000.db").exists());
        assert!(Db::delete_backup(&paths.backups_dir, "../escape.db").is_err());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn stores_and_searches_history() {
        let (db, _paths, base) = temp_db("history");
        db.history_add(
            json!({"method": "GET", "url": "https://example.com/one"}),
            "redacted",
            &[],
        )
        .unwrap();
        db.history_add(
            json!({"method": "POST", "url": "https://example.com/two"}),
            "redacted",
            &[],
        )
        .unwrap();
        let all = db.history_list(10, 0, None).unwrap();
        assert_eq!(all.len(), 2);
        let found = db.history_list(10, 0, Some("two")).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0]["method"], "POST");
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn backs_up_before_v2_migration() {
        let base = std::env::temp_dir().join(format!("apilite-db-migrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let paths = DataPaths::from_base(base.clone()).unwrap();
        {
            let conn = Connection::open(&paths.db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE collections(id TEXT PRIMARY KEY, name TEXT, data TEXT, created_at TEXT, updated_at TEXT);
                 CREATE TABLE requests(id TEXT PRIMARY KEY, collection_id TEXT, folder_id TEXT, name TEXT, data TEXT, sort_order INTEGER, created_at TEXT, updated_at TEXT);
                 CREATE TABLE environments(id TEXT PRIMARY KEY, name TEXT, data TEXT, created_at TEXT, updated_at TEXT);
                 CREATE TABLE history(id TEXT PRIMARY KEY, data TEXT, created_at TEXT);
                 CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 PRAGMA user_version = 1;",
            )
            .unwrap();
            let data = json!({
                "id": "c1",
                "name": "旧集合",
                "variables": [{"id": "v1", "key": "token", "value": "migrate-secret", "secret": true}]
            });
            conn.execute(
                "INSERT INTO collections(id, name, data, created_at, updated_at) VALUES(?1, ?2, ?3, ?4, ?5)",
                params!["c1", "旧集合", data.to_string(), "2026-01-01", "2026-01-01"],
            )
            .unwrap();
        }
        let db = Db::open(&paths.db_path, &paths).unwrap();
        let collections = db.collections_list().unwrap();
        assert_eq!(collections[0]["variables"][0]["value"], "migrate-secret");
        drop(db);
        let backups: Vec<_> = std::fs::read_dir(&paths.backups_dir)
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("pre-v"))
            .collect();
        assert!(!backups.is_empty());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn migrates_history_to_v3_with_redaction() {
        let base = std::env::temp_dir().join(format!("apilite-db-v3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let paths = DataPaths::from_base(base.clone()).unwrap();
        {
            let conn = Connection::open(&paths.db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE collections(id TEXT PRIMARY KEY, name TEXT, data TEXT, created_at TEXT, updated_at TEXT);
                 CREATE TABLE requests(id TEXT PRIMARY KEY, collection_id TEXT, folder_id TEXT, name TEXT, data TEXT, sort_order INTEGER, created_at TEXT, updated_at TEXT);
                 CREATE TABLE environments(id TEXT PRIMARY KEY, name TEXT, data TEXT, created_at TEXT, updated_at TEXT);
                 CREATE TABLE history(id TEXT PRIMARY KEY, data TEXT, created_at TEXT);
                 CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 PRAGMA user_version = 2;",
            )
            .unwrap();
            let history = json!({
                "id": "h1",
                "name": "旧历史",
                "method": "POST",
                "url": "https://example.com/path?token=secret-value",
                "request": {
                    "method": "POST",
                    "url": "https://example.com/path?token=secret-value",
                    "headers": [{"key": "Authorization", "value": "Bearer top-secret", "enabled": true}],
                    "body": {"mode": "json", "content": "{\"password\":\"hunter2\"}"}
                },
                "status": 200
            });
            conn.execute(
                "INSERT INTO history(id, data, created_at) VALUES(?1, ?2, ?3)",
                params!["h1", history.to_string(), "2026-01-01"],
            )
            .unwrap();
        }
        let db = Db::open(&paths.db_path, &paths).unwrap();
        let status = db.legacy_history_status().unwrap();
        assert_eq!(status["pending"], true);
        assert_eq!(status["count"], 1);
        assert!(db.history_list(10, 0, None).unwrap().is_empty());
        db.resolve_legacy_history("downgrade").unwrap();
        let list = db.history_list(10, 0, None).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["degraded"], true);
        assert!(list[0].get("url").is_none());
        assert!(list[0].get("name").is_none());
        assert!(list[0]["request"].get("url").is_none());
        let stored = list[0].to_string();
        assert!(!stored.contains("example.com"), "{stored}");
        assert!(!stored.contains("/path"), "{stored}");
        assert!(!stored.contains("secret-value"), "{stored}");
        assert!(!stored.contains("top-secret"), "{stored}");
        assert!(!stored.contains("hunter2"), "{stored}");
        let version: i64 = db
            .lock()
            .unwrap()
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 4);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn handles_concurrent_blocking_db_access() {
        let (db, _paths, base) = temp_db("blocking");
        let mut tasks = Vec::new();
        for index in 0..32 {
            let db = db.clone();
            tasks.push(tokio::spawn(async move {
                db.blocking(move |db| {
                    db.history_add(
                        json!({"method": "GET", "url": format!("https://example.com/{index}")}),
                        "redacted",
                        &[],
                    )
                })
                .await
            }));
        }
        for task in tasks {
            task.await.unwrap().unwrap();
        }
        assert_eq!(db.history_list(100, 0, None).unwrap().len(), 32);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn concurrent_environment_deltas_keep_both_keys() {
        let (db, _paths, base) = temp_db("env-vars-concurrent");
        let saved = db
            .environment_save(json!({"name": "并发环境", "variables": []}))
            .unwrap();
        let id = saved["id"].as_str().unwrap().to_string();
        let barrier = Arc::new(Barrier::new(3));
        let mut handles = Vec::new();
        for (key, value) in [("alpha", "1"), ("beta", "2")] {
            let db = db.clone();
            let id = id.clone();
            let barrier = barrier.clone();
            handles.push(std::thread::spawn(move || {
                let mut set = HashMap::new();
                set.insert(key.to_string(), value.to_string());
                barrier.wait();
                db.variables_apply("environment", Some(&id), &set, &[], &[])
                    .unwrap();
            }));
        }
        barrier.wait();
        for handle in handles {
            handle.join().unwrap();
        }
        let environments = db.environments_list().unwrap();
        let environment = environments.iter().find(|item| item["id"] == id).unwrap();
        let variables = environment["variables"].as_array().unwrap();
        let keys: Vec<&str> = variables
            .iter()
            .filter_map(|item| item["key"].as_str())
            .collect();
        assert!(keys.contains(&"alpha"), "{keys:?}");
        assert!(keys.contains(&"beta"), "{keys:?}");
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn collection_and_global_deltas_preserve_secret_flags() {
        let (db, _paths, base) = temp_db("vars-scopes");
        let collection = db
            .collection_save(json!({
                "name": "集合",
                "variables": [{"id": "v1", "key": "token", "value": "oldvalue", "secret": true, "enabled": true}]
            }))
            .unwrap();
        let collection_id = collection["id"].as_str().unwrap().to_string();
        let mut set = HashMap::new();
        set.insert("token".to_string(), "newvalue".to_string());
        set.insert("added".to_string(), "x".to_string());
        let result = db
            .variables_apply(
                "collection",
                Some(&collection_id),
                &set,
                &["removed".to_string()],
                &[],
            )
            .unwrap();
        assert!(result.applied);
        assert_eq!(result.revision, Some(2));
        let collections = db.collections_list().unwrap();
        let item = collections
            .iter()
            .find(|item| item["id"] == collection_id)
            .unwrap();
        let variables = item["variables"].as_array().unwrap();
        let token = variables
            .iter()
            .find(|item| item["key"] == "token")
            .unwrap();
        assert_eq!(token["value"], "newvalue");
        assert_eq!(token["secret"], true);
        assert!(variables.iter().any(|item| item["key"] == "added"));

        let result = db
            .variables_apply(
                "global",
                None,
                &HashMap::from([("globalKey".to_string(), "globalValue".to_string())]),
                &[],
                &[],
            )
            .unwrap();
        assert!(result.applied);
        assert_eq!(result.revision, Some(2));
        let settings = db.settings_get().unwrap();
        let globals = settings["globalVariables"].as_array().unwrap();
        assert!(globals.iter().any(|item| item["key"] == "globalKey"));
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn missing_scope_returns_false() {
        let (db, _paths, base) = temp_db("vars-missing");
        let mut set = HashMap::new();
        set.insert("a".to_string(), "1".to_string());
        let missing_env = db
            .variables_apply("environment", Some("missing"), &set, &[], &[])
            .unwrap();
        assert!(!missing_env.applied);
        assert_eq!(missing_env.revision, None);
        let missing_collection = db
            .variables_apply("collection", Some("missing"), &set, &[], &[])
            .unwrap();
        assert!(!missing_collection.applied);
        assert_eq!(missing_collection.revision, None);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn history_search_treats_like_wildcards_literally() {
        let (db, _paths, base) = temp_db("history-like");
        for url in [
            "https://example.com/100%",
            "https://example.com/100x",
            "https://example.com/100_",
            "https://example.com/back\\slash",
        ] {
            db.history_add(json!({"method": "GET", "url": url}), "redacted", &[])
                .unwrap();
        }
        let percent = db.history_list(20, 0, Some("100%")).unwrap();
        assert_eq!(percent.len(), 1);
        assert_eq!(percent[0]["url"], "https://example.com/100%");
        let underscore = db.history_list(20, 0, Some("100_")).unwrap();
        assert_eq!(underscore.len(), 1);
        assert_eq!(underscore[0]["url"], "https://example.com/100_");
        let backslash = db.history_list(20, 0, Some("back\\slash")).unwrap();
        assert!(backslash.len() <= 1);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn secret_updates_mark_variables_in_all_scopes() {
        let (db, _paths, base) = temp_db("secret-updates");
        let env = db
            .environment_save(json!({"name": "环境", "variables": []}))
            .unwrap();
        let env_id = env["id"].as_str().unwrap().to_string();
        db.variables_apply(
            "environment",
            Some(&env_id),
            &HashMap::from([("token".to_string(), "value".to_string())]),
            &[],
            &["token".to_string()],
        )
        .unwrap();
        let envs = db.environments_list().unwrap();
        let env_item = envs.iter().find(|item| item["id"] == env_id).unwrap();
        assert_eq!(env_item["variables"][0]["secret"], true);

        let collection = db
            .collection_save(json!({"name": "集合", "variables": []}))
            .unwrap();
        let collection_id = collection["id"].as_str().unwrap().to_string();
        db.variables_apply(
            "collection",
            Some(&collection_id),
            &HashMap::from([("key".to_string(), "value".to_string())]),
            &[],
            &["key".to_string()],
        )
        .unwrap();
        let collections = db.collections_list().unwrap();
        let c_item = collections
            .iter()
            .find(|item| item["id"] == collection_id)
            .unwrap();
        assert_eq!(c_item["variables"][0]["secret"], true);

        db.variables_apply(
            "global",
            None,
            &HashMap::from([("globalSecret".to_string(), "value".to_string())]),
            &[],
            &["globalSecret".to_string()],
        )
        .unwrap();
        let settings = db.settings_get().unwrap();
        let global = settings["globalVariables"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["key"] == "globalSecret")
            .unwrap();
        assert_eq!(global["secret"], true);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn collection_save_rejects_stale_revision() {
        let (db, _paths, base) = temp_db("collection-conflict");
        let saved = db
            .collection_save(json!({"name": "c", "variables": []}))
            .unwrap();
        let mut stale = saved.clone();
        stale["revision"] = json!(saved["revision"].as_u64().unwrap() + 5);
        let err = db.collection_save(stale).unwrap_err().to_string();
        assert!(err.starts_with("CONFLICT:"), "{err}");
        let next = db.collection_save(saved).unwrap();
        assert_eq!(next["revision"], 2);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn environment_save_rejects_stale_revision() {
        let (db, _paths, base) = temp_db("env-conflict");
        let saved = db
            .environment_save(json!({"name": "e", "variables": []}))
            .unwrap();
        let mut stale = saved.clone();
        stale["revision"] = json!(saved["revision"].as_u64().unwrap() + 5);
        let err = db.environment_save(stale).unwrap_err().to_string();
        assert!(err.starts_with("CONFLICT:"), "{err}");
        let next = db.environment_save(saved).unwrap();
        assert_eq!(next["revision"], 2);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn global_variables_save_rejects_stale_revision() {
        let (db, _paths, base) = temp_db("global-conflict");
        let first = db
            .global_variables_save(
                json!([{"id": "g1", "key": "a", "value": "1", "enabled": true, "secret": false}]),
                None,
            )
            .unwrap();
        let revision = first["revision"].as_u64().unwrap();
        let err = db
            .global_variables_save(json!([]), Some(revision + 5))
            .unwrap_err()
            .to_string();
        assert!(err.starts_with("CONFLICT:"), "{err}");
        let next = db.global_variables_save(json!([]), Some(revision)).unwrap();
        assert_eq!(next["revision"], revision + 1);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn validation_rejects_duplicate_enabled_keys() {
        let (db, _paths, base) = temp_db("dup-keys");
        let result = db.collection_save(json!({
            "name": "dup",
            "variables": [
                {"key": "same", "value": "1", "enabled": true},
                {"key": "same", "value": "2", "enabled": true}
            ]
        }));
        assert!(result.is_err());
        let enabled_empty =
            db.global_variables_save(json!([{"key": " ", "value": "1", "enabled": true}]), None);
        assert!(enabled_empty.is_err());
        let short_secret = db.global_variables_save(
            json!([{"key": "token", "value": "abc", "secret": true, "enabled": true}]),
            None,
        );
        assert!(short_secret.is_err());
        let empty_secret = db.environment_save(json!({
            "name": "bad secret",
            "variables": [{"key": "token", "value": "", "secret": true, "enabled": true}]
        }));
        assert!(empty_secret.is_err());
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn validation_allows_disabled_duplicates() {
        let (db, _paths, base) = temp_db("disabled-dup");
        let saved = db
            .collection_save(json!({
                "name": "ok",
                "variables": [
                    {"key": "same", "value": "1", "enabled": true},
                    {"key": "same", "value": "2", "enabled": false},
                    {"key": "", "value": "3", "enabled": false}
                ]
            }))
            .unwrap();
        assert_eq!(saved["variables"].as_array().unwrap().len(), 3);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn history_add_redacts_secret_values_before_insert() {
        let (db, _paths, base) = temp_db("history-redact");
        db.history_add(
            json!({
                "method": "GET",
                "url": "https://example.com/?token=topsecret",
                "request": {"headers": [{"key": "X-Trace", "value": "topsecret"}]},
                "response": {"headers": [], "body": "value=topsecret"}
            }),
            "redacted",
            &["topsecret".to_string()],
        )
        .unwrap();
        let rows = db.history_list(10, 0, None).unwrap();
        let text = serde_json::to_string(&rows).unwrap();
        assert!(!text.contains("topsecret"), "{text}");
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn delete_backup_rejects_paths_and_non_db_names() {
        let (db, paths, base) = temp_db("delete-backup");
        let backup = db.backup(&paths.backups_dir).unwrap();
        let name = backup.file_name().unwrap().to_str().unwrap().to_string();
        assert!(Db::delete_backup(&paths.backups_dir, "../evil.db").is_err());
        assert!(Db::delete_backup(&paths.backups_dir, "foo.txt").is_err());
        Db::delete_backup(&paths.backups_dir, &name).unwrap();
        assert!(!backup.exists());
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn unknown_scope_returns_error() {
        let (db, _paths, base) = temp_db("unknown-scope");
        let err = db
            .variables_apply("unknown", None, &HashMap::new(), &[], &[])
            .unwrap_err()
            .to_string();
        assert!(err.contains("未知的变量作用域"), "{err}");
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn backup_sensitive_is_listed_for_confirmation() {
        let (db, paths, base) = temp_db("sensitive-backup");
        let backup = db.backup_sensitive(&paths.backups_dir).unwrap();
        let listed = Db::list_backups(&paths.backups_dir).unwrap();
        let item = listed
            .iter()
            .find(|item| item["name"] == backup.file_name().unwrap().to_str().unwrap())
            .unwrap();
        assert_eq!(item["requiresConfirmation"], true);
        assert_eq!(item["isSensitive"], true);
        assert_eq!(item["userVersion"], 4);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn variables_apply_reports_current_revision_without_changes() {
        let (db, _paths, base) = temp_db("vars-revision");
        let env = db
            .environment_save(json!({"name": "e", "variables": []}))
            .unwrap();
        let id = env["id"].as_str().unwrap();
        let result = db
            .variables_apply("environment", Some(id), &HashMap::new(), &[], &[])
            .unwrap();
        assert!(result.applied);
        assert_eq!(result.revision, Some(1));
        let result = db
            .variables_apply(
                "environment",
                Some(id),
                &HashMap::from([("a".to_string(), "1".to_string())]),
                &[],
                &[],
            )
            .unwrap();
        assert_eq!(result.revision, Some(2));
        let result = db
            .variables_apply(
                "environment",
                Some("missing"),
                &HashMap::from([("a".to_string(), "1".to_string())]),
                &[],
                &[],
            )
            .unwrap();
        assert!(!result.applied);
        assert_eq!(result.revision, None);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn history_add_rejects_while_legacy_history_pending() {
        let base = std::env::temp_dir().join(format!("apilite-db-pending-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let paths = DataPaths::from_base(base.clone()).unwrap();
        {
            let conn = Connection::open(&paths.db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE collections(id TEXT PRIMARY KEY, name TEXT, data TEXT, created_at TEXT, updated_at TEXT);
                 CREATE TABLE requests(id TEXT PRIMARY KEY, collection_id TEXT, folder_id TEXT, name TEXT, data TEXT, sort_order INTEGER, created_at TEXT, updated_at TEXT);
                 CREATE TABLE environments(id TEXT PRIMARY KEY, name TEXT, data TEXT, created_at TEXT, updated_at TEXT);
                 CREATE TABLE history(id TEXT PRIMARY KEY, data TEXT, created_at TEXT);
                 CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 INSERT INTO history(id, data, created_at) VALUES('h1', '{\"method\":\"GET\",\"url\":\"https://example.com\"}', '2026-01-01');
                 PRAGMA user_version = 2;",
            )
            .unwrap();
        }
        let db = Db::open(&paths.db_path, &paths).unwrap();
        assert!(db.legacy_history_pending().unwrap());
        let err = db
            .history_add(
                json!({"method": "GET", "url": "https://example.com/new"}),
                "redacted",
                &[],
            )
            .unwrap_err()
            .to_string();
        assert!(err.contains("LEGACY_HISTORY_PENDING"), "{err}");
        db.resolve_legacy_history("clear").unwrap();
        assert!(!db.legacy_history_pending().unwrap());
        db.history_add(
            json!({"method": "GET", "url": "https://example.com/new"}),
            "redacted",
            &[],
        )
        .unwrap();
        assert_eq!(db.history_list(10, 0, None).unwrap().len(), 1);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn restore_creates_safety_backup_and_requires_confirmation_for_sensitive() {
        let (db, paths, base) = temp_db("restore-safety");
        db.history_add(
            json!({"method": "GET", "url": "https://example.com/current"}),
            "redacted",
            &[],
        )
        .unwrap();
        let backup = db.backup_sensitive(&paths.backups_dir).unwrap();
        let name = backup.file_name().unwrap().to_str().unwrap().to_string();
        let error = db
            .schedule_restore_checked(&paths, &backup, false)
            .unwrap_err()
            .to_string();
        assert!(error.contains("RESTORE_CONFIRM"), "{error}");
        assert!(!paths.restore_marker.exists());
        let scheduled = db.schedule_restore_checked(&paths, &backup, true).unwrap();
        assert_eq!(scheduled["backup"], name);
        assert!(paths.restore_marker.exists());
        let safety = scheduled["preRestoreBackup"].as_str().unwrap().to_string();
        assert!(safety.starts_with("pre-restore-"));
        let safety_path = paths.backups_dir.join(&safety);
        assert!(safety_path.exists());
        let listed = Db::list_backups(&paths.backups_dir).unwrap();
        let item = listed.iter().find(|item| item["name"] == safety).unwrap();
        assert_eq!(item["isRestoreSafety"], true);
        assert_eq!(item["requiresConfirmation"], false);
        assert_eq!(item["unreadable"], false);
        // Normal pruning keeps pre-restore safety snapshots.
        for index in 0..12 {
            std::fs::write(
                paths
                    .backups_dir
                    .join(format!("apilite-20260101-0000{index:02}.db")),
                b"x",
            )
            .unwrap();
        }
        Db::prune_backups(&paths.backups_dir, 2).unwrap();
        assert!(safety_path.exists());
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn restore_rejects_corrupt_and_prefix_sensitive_backups() {
        let (db, paths, base) = temp_db("restore-corrupt");
        std::fs::create_dir_all(&paths.backups_dir).unwrap();
        let corrupt = paths.backups_dir.join("apilite-corrupt.db");
        std::fs::write(&corrupt, b"not a database").unwrap();
        let error = db
            .schedule_restore_checked(&paths, &corrupt, true)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("无法读取") || error.contains("损坏"),
            "{error}"
        );
        let seeded = db.backup_sensitive(&paths.backups_dir).unwrap();
        let error = db
            .schedule_restore_checked(&paths, &seeded, false)
            .unwrap_err()
            .to_string();
        assert!(error.contains("RESTORE_CONFIRM"), "{error}");
        assert!(!paths.restore_marker.exists());
        let listed = Db::list_backups(&paths.backups_dir).unwrap();
        let corrupted = listed
            .iter()
            .find(|item| item["name"] == "apilite-corrupt.db")
            .unwrap();
        assert_eq!(corrupted["unreadable"], true);
        assert_eq!(corrupted["requiresConfirmation"], true);
        assert_eq!(corrupted["isRestoreSafety"], false);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }
}
