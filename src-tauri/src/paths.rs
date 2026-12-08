use crate::error::{AppError, AppResult};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Clone, Debug)]
pub struct DataPaths {
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub temp_dir: PathBuf,
    pub cookies_path: PathBuf,
    pub logs_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub restore_marker: PathBuf,
    pub reset_marker: PathBuf,
}

impl DataPaths {
    pub fn new() -> AppResult<Self> {
        let base = dirs::data_dir()
            .ok_or_else(|| AppError::msg("无法定位用户数据目录"))?
            .join(if cfg!(debug_assertions) {
                "ApiLite-dev"
            } else {
                "ApiLite"
            });
        Self::from_base(base)
    }

    pub fn from_base(base: PathBuf) -> AppResult<Self> {
        let paths = Self {
            db_path: base.join("apilite.db"),
            temp_dir: base.join("temp"),
            cookies_path: base.join("cookies.json"),
            logs_dir: base.join("logs"),
            backups_dir: base.join("backups"),
            restore_marker: base.join("restore.pending"),
            reset_marker: base.join("reset.pending"),
            data_dir: base,
        };
        for dir in [
            &paths.data_dir,
            &paths.temp_dir,
            &paths.logs_dir,
            &paths.backups_dir,
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(paths)
    }

    pub fn temp_path(&self, id: &str) -> PathBuf {
        let safe: String = id
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_')
            .collect();
        let safe = if safe.is_empty() { "unknown" } else { &safe };
        self.temp_dir.join(format!("response-{safe}.bin"))
    }

    pub fn delete_temp(&self, id: &str) -> AppResult<()> {
        match std::fs::remove_file(self.temp_path(id)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    pub fn clear_temp(&self) -> usize {
        self.prune_temp(None)
    }

    pub fn cleanup_temp(&self, older_than: Duration) -> usize {
        self.prune_temp(Some(older_than))
    }

    fn prune_temp(&self, older_than: Option<Duration>) -> usize {
        let Ok(entries) = std::fs::read_dir(&self.temp_dir) else {
            return 0;
        };
        let mut removed = 0;
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if let Some(age) = older_than {
                let fresh = entry
                    .metadata()
                    .and_then(|meta| meta.modified())
                    .map(|modified| {
                        SystemTime::now()
                            .duration_since(modified)
                            .map(|elapsed| elapsed < age)
                            .unwrap_or(false)
                    })
                    .unwrap_or(false);
                if fresh {
                    continue;
                }
            }
            if std::fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
        removed
    }

    pub fn is_allowed_path(&self, path: &Path) -> bool {
        let Ok(target) = path.canonicalize() else {
            return false;
        };
        [
            &self.data_dir,
            &self.temp_dir,
            &self.logs_dir,
            &self.backups_dir,
        ]
        .iter()
        .filter_map(|root| root.canonicalize().ok())
        .any(|root| target.starts_with(root))
    }

    pub fn backup_file(&self, name: &str) -> AppResult<PathBuf> {
        if name.is_empty()
            || name.contains('/')
            || name.contains('\\')
            || name.contains("..")
            || !name.ends_with(".db")
        {
            return Err(AppError::msg("备份文件名不合法"));
        }
        let path = self.backups_dir.join(name);
        let canonical = path
            .canonicalize()
            .map_err(|_| AppError::msg("备份文件不存在"))?;
        let root = self
            .backups_dir
            .canonicalize()
            .map_err(|_| AppError::msg("备份目录不可用"))?;
        if !canonical.starts_with(&root) {
            return Err(AppError::msg("备份文件不在备份目录内"));
        }
        Ok(canonical)
    }

    pub fn apply_pending_restore(&self) -> AppResult<()> {
        if self.restore_marker.exists() {
            let target = std::fs::read_to_string(&self.restore_marker)?;
            let target = PathBuf::from(target.trim());
            let allowed = target
                .canonicalize()
                .ok()
                .zip(self.backups_dir.canonicalize().ok())
                .map(|(target, root)| {
                    target.starts_with(root) && target.extension().is_some_and(|ext| ext == "db")
                })
                .unwrap_or(false);
            if allowed && target.exists() {
                let _ = std::fs::remove_file(self.db_path.with_extension("db-wal"));
                let _ = std::fs::remove_file(self.db_path.with_extension("db-shm"));
                std::fs::copy(&target, &self.db_path)?;
            } else if target.exists() {
                eprintln!(
                    "[apilite] 拒绝恢复非备份目录内的数据库: {}",
                    target.display()
                );
            }
            let _ = std::fs::remove_file(&self.restore_marker);
        }
        if self.reset_marker.exists() {
            let _ = std::fs::remove_file(&self.db_path);
            let _ = std::fs::remove_file(self.db_path.with_extension("db-wal"));
            let _ = std::fs::remove_file(self.db_path.with_extension("db-shm"));
            let _ = std::fs::remove_file(&self.cookies_path);
            let _ = std::fs::remove_file(&self.reset_marker);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_paths(tag: &str) -> (DataPaths, PathBuf) {
        let base = std::env::temp_dir().join(format!("apilite-paths-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let paths = DataPaths::from_base(base.clone()).unwrap();
        (paths, base)
    }

    #[test]
    fn sanitizes_temp_ids_and_deletes() {
        let (paths, base) = temp_paths("temp");
        let file = paths.temp_path("../../evil");
        assert!(file.starts_with(&paths.temp_dir));
        std::fs::write(&file, b"x").unwrap();
        paths.delete_temp("../../evil").unwrap();
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn cleans_up_stale_files() {
        let (paths, base) = temp_paths("cleanup");
        let file = paths.temp_path("old");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(paths.cleanup_temp(Duration::ZERO), 1);
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn clears_all_temp_files() {
        let (paths, base) = temp_paths("clear");
        std::fs::write(paths.temp_path("a"), b"1").unwrap();
        std::fs::write(paths.temp_path("b"), b"2").unwrap();
        assert_eq!(paths.clear_temp(), 2);
        assert_eq!(paths.clear_temp(), 0);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn rejects_outside_backup_names() {
        let (paths, base) = temp_paths("backup");
        assert!(paths.backup_file("../evil.db").is_err());
        assert!(paths.backup_file("C:\\evil.db").is_err());
        assert!(paths.backup_file("missing.db").is_err());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn only_allows_data_directories() {
        let (paths, base) = temp_paths("allow");
        let inside = paths.temp_dir.join("ok.txt");
        std::fs::write(&inside, b"x").unwrap();
        assert!(paths.is_allowed_path(&inside));
        let outside =
            std::env::temp_dir().join(format!("apilite-outside-{}.txt", std::process::id()));
        std::fs::write(&outside, b"x").unwrap();
        assert!(!paths.is_allowed_path(&outside));
        let _ = std::fs::remove_file(outside);
        let _ = std::fs::remove_dir_all(base);
    }
}
