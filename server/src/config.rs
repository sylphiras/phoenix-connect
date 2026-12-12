//! Loads `/etc/phoenix/phoenix.toml` (or the path in `PHOENIX_CONFIG`).
//! Environment variables override the file so development needs no config file.

use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    pub server: ServerConfig,
    pub database: DatabaseConfig,
    pub limits: LimitsConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    /// Address the API and gateway listen on.
    pub bind: String,
    /// Public URL of the instance, e.g. https://chat.example.com
    pub public_url: String,
    /// Display name of this Phoenix instance.
    pub instance_name: String,
    /// "open" lets anyone sign up, "closed" turns sign-up off.
    pub registration: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct DatabaseConfig {
    pub url: String,
    pub max_connections: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LimitsConfig {
    pub message_length: usize,
    pub max_servers_per_user: i64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server: ServerConfig::default(),
            database: DatabaseConfig::default(),
            limits: LimitsConfig::default(),
        }
    }
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1:8080".into(),
            public_url: "http://localhost:3000".into(),
            instance_name: "Phoenix Connect".into(),
            registration: "open".into(),
        }
    }
}

impl Default for DatabaseConfig {
    fn default() -> Self {
        Self {
            url: "mysql://phoenix:phoenix@localhost:3306/phoenix".into(),
            max_connections: 20,
        }
    }
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            message_length: 2000,
            max_servers_per_user: 100,
        }
    }
}

impl Config {
    pub fn load(path: Option<&str>) -> anyhow::Result<Self> {
        let path = path
            .map(str::to_owned)
            .or_else(|| std::env::var("PHOENIX_CONFIG").ok())
            .unwrap_or_else(|| "/etc/phoenix/phoenix.toml".into());
        let mut cfg = if Path::new(&path).exists() {
            let text = std::fs::read_to_string(&path)?;
            toml::from_str(&text).map_err(|e| anyhow::anyhow!("{path}: {e}"))?
        } else {
            Config::default()
        };
        if let Ok(v) =
            std::env::var("PHOENIX_DATABASE_URL").or_else(|_| std::env::var("DATABASE_URL"))
        {
            cfg.database.url = v;
        }
        if let Ok(v) = std::env::var("PHOENIX_BIND") {
            cfg.server.bind = v;
        }
        if let Ok(v) = std::env::var("PHOENIX_PUBLIC_URL") {
            cfg.server.public_url = v;
        }
        Ok(cfg)
    }

    pub fn registration_open(&self) -> bool {
        self.server.registration != "closed"
    }
}
