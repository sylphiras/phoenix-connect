use crate::config::Config;
use crate::gateway::Gateway;
use crate::ids::IdGen;
use sqlx::MySqlPool;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub db: MySqlPool,
    pub cfg: Arc<Config>,
    pub ids: Arc<IdGen>,
    pub gateway: Arc<Gateway>,
}

impl AppState {
    pub fn id(&self) -> u64 {
        self.ids.next()
    }
}
