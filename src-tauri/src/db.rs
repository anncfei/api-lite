use crate::crypto;
use crate::error::{AppError, AppResult};
use crate::paths::DataPaths;
use chrono::Utc;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

fn now() -> String {
    Utc::now().to_rfc3339()
}

fn new_id() -> String {
    Uuid::new_v4().to_string()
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
        let mut stored = data.clone();
        encrypt_environment(&mut stored)?;
        let conn = self.lock()?;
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
        let mut stored = data.clone();
        encrypt_environment(&mut stored)?;
        let conn = self.lock()?;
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

    pub fn history_add(&self, data: Value, detail_level: &str) -> AppResult<String> {
        let mut data = data;
        crate::redact::redact_history(&mut data, detail_level);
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
        let conn = self.lock()?;
        let mut out = Vec::new();
        match query.map(str::trim).filter(|q| !q.is_empty()) {
            Some(q) => {
                let pattern = format!("%{}%", q);
                let mut stmt = conn.prepare(
                    "SELECT data FROM history WHERE data LIKE ?1 ORDER BY created_at DESC LIMIT ?2 OFFSET ?3",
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
            items.push(json!({
                "name": name,
                "path": path.to_string_lossy(),
                "size": meta.len(),
                "isMigration": name.starts_with("pre-v3-"),
                "modified": meta.modified().ok().map(|t| {
                    chrono::DateTime::<Utc>::from(t).to_rfc3339()
                }),
            }));
        }
        items.sort_by(|a, b| b["name"].as_str().cmp(&a["name"].as_str()));
        Ok(items)
    }

    pub fn schedule_restore(&self, paths: &DataPaths, backup: &Path) -> AppResult<()> {
        if !backup.exists() {
            return Err(AppError::msg("备份文件不存在"));
        }
        std::fs::write(&paths.restore_marker, backup.to_string_lossy().as_bytes())?;
        Ok(())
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
        )
        .unwrap();
        db.history_add(
            json!({"method": "POST", "url": "https://example.com/two"}),
            "redacted",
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
        let list = db.history_list(10, 0, None).unwrap();
        assert_eq!(list.len(), 1);
        let stored = list[0].to_string();
        assert!(!stored.contains("secret-value"), "{stored}");
        assert!(!stored.contains("top-secret"), "{stored}");
        assert!(!stored.contains("hunter2"), "{stored}");
        let version: i64 = db
            .lock()
            .unwrap()
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 3);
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
}
