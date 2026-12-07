use crate::db::Db;
use crate::http::HttpManager;
use crate::paths::DataPaths;
use crate::ws::WsManager;

pub struct AppState {
    pub paths: DataPaths,
    pub db: Db,
    pub http: HttpManager,
    pub ws: WsManager,
    pub version: String,
}

impl AppState {
    pub fn new(paths: DataPaths, db: Db, version: impl Into<String>) -> Self {
        Self {
            paths,
            db,
            http: HttpManager::new(),
            ws: WsManager::new(),
            version: version.into(),
        }
    }
}
