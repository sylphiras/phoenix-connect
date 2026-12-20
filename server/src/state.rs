use crate::config::Config;
use crate::gateway::Gateway;
use crate::ids::IdGen;
use sqlx::MySqlPool;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub db: MySqlPool,
    /// Read replicas for heavy reads that can be a moment behind (search, discovery,
    /// dashboards). The primary when no replicas are configured.
    pub replicas: Arc<Vec<MySqlPool>>,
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

    /// A pool for reads that may lag the primary by a moment.
    pub fn read_db(&self) -> &MySqlPool {
        if self.replicas.is_empty() {
            return &self.db;
        }
        let i = rand::random::<usize>() % self.replicas.len();
        &self.replicas[i]
    }
}
