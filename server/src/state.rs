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
    /// Key for signed attachment and media-proxy URLs.
    pub secret: Arc<Vec<u8>>,
    /// Known abuse-material hashes (SHA-256 and MD5) that uploads are checked against.
    /// Message rate limits, automatic slowmode, and empty-call tracking.
    pub antispam: Arc<crate::antispam::AntiSpam>,
    pub blocked_hashes: Arc<std::collections::HashSet<Vec<u8>>>,
}

impl AppState {
    pub fn id(&self) -> u64 {
        self.ids.next()
    }
}
