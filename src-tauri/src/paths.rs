use crate::error::{AppError, AppResult};
use std::path::PathBuf;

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

    pub fn apply_pending_restore(&self) -> AppResult<()> {
        if self.restore_marker.exists() {
            let target = std::fs::read_to_string(&self.restore_marker)?;
            let target = PathBuf::from(target.trim());
            if target.exists() {
                let _ = std::fs::remove_file(self.db_path.with_extension("db-wal"));
                let _ = std::fs::remove_file(self.db_path.with_extension("db-shm"));
                std::fs::copy(&target, &self.db_path)?;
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
