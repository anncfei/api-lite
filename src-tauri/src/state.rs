use crate::db::Db;
use crate::http::HttpManager;
use crate::paths::DataPaths;
use crate::runner_service::RunnerService;
use crate::ws::WsManager;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub paths: DataPaths,
    pub db: Db,
    pub http: HttpManager,
    pub ws: WsManager,
    pub runner: Arc<RunnerService>,
    pub version: String,
}

impl AppState {
    pub fn new(paths: DataPaths, db: Db, version: impl Into<String>) -> Self {
        let http = HttpManager::new(&paths.cookies_path);
        Self {
            paths,
            db,
            http,
            ws: WsManager::new(),
            runner: Arc::new(RunnerService::new()),
            version: version.into(),
        }
    }
}
