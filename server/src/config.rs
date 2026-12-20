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
    pub storage: StorageConfig,
    pub safety: SafetyConfig,
    pub embeds: EmbedsConfig,
    pub voice: VoiceConfig,
    pub transcription: TranscriptionConfig,
    pub gifs: GifsConfig,
    pub cluster: ClusterConfig,
    pub cdn: CdnConfig,
    /// Connected accounts: `[connections.github] client_id = "..." client_secret = "..."`.
    /// A service shows up in settings once it has a client id (Steam: `enabled = true`).
    pub connections: std::collections::HashMap<String, ConnectionProvider>,
    pub developers: DevelopersConfig,
    pub payments: PaymentsConfig,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct ConnectionProvider {
    pub client_id: String,
    pub client_secret: String,
    /// Steam only: turn it on (it needs no client id). `api_key` fetches the Steam display name.
    pub enabled: bool,
    pub api_key: String,
}

/// Running more than one Phoenix node behind a load balancer. See docs/scaling.md.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct ClusterConfig {
    /// Valkey (or Redis) URL, e.g. `redis://127.0.0.1:6379`. Empty means this is the only node.
    pub valkey_url: String,
    /// This node's id (0-1023), used in message ids. Leave unset to have one assigned from Valkey.
    pub node_id: Option<u16>,
}

/// Serve uploaded files and media through a CDN. See docs/scaling.md.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct CdnConfig {
    /// Origin of a pull-through CDN in front of this server, e.g. `https://cdn.example.com`.
    /// Attachment and media-proxy links point there instead of at the API. Empty means no CDN.
    pub url: String,
}

/// Bots, apps, and outgoing requests to developers' servers.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct DevelopersConfig {
    /// Let interactions endpoints and outgoing webhooks point at private addresses (localhost, LAN).
    /// Handy when your bots run on the same machine; leave off on a public instance.
    pub allow_private_endpoints: bool,
    /// Where the Discord importer reads servers from. Leave empty for https://discord.com/api/v10.
    pub discord_api_url: String,
    /// Where it downloads emoji, icons, avatars and files from. Empty means https://cdn.discordapp.com.
    pub discord_cdn_url: String,
}

/// Phoenix Plus, Flares, the Phoenix Shop, donations, and the creator and app marketplace.
/// Off by default: a self-hosted instance runs fine without taking any money.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct PaymentsConfig {
    pub enabled: bool,
    /// "stripe" for real payments, or "test" to try everything with no money moving
    /// (purchases go through instantly and subscriptions renew on their own).
    pub provider: String,
    /// Three-letter currency code, lower case.
    pub currency: String,
    /// Secret key from https://dashboard.stripe.com/apikeys (starts with sk_live_ or sk_test_).
    pub stripe_secret_key: String,
    /// Signing secret of the webhook endpoint you add in Stripe (starts with whsec_).
    pub stripe_webhook_secret: String,
    pub plus_monthly_cents: u32,
    pub plus_yearly_cents: u32,
    pub flare_monthly_cents: u32,
    /// Phoenix Plus members pay this much less for Flares.
    pub plus_flare_discount_percent: u32,
    /// Phoenix's share of creator and app sales.
    pub platform_cut_percent: u32,
    pub min_donation_cents: u32,
    /// Biggest file a Phoenix Plus member can upload, in megabytes.
    pub plus_upload_mb: u64,
    /// Plus uploads bigger than the normal limit are deleted after this many days.
    pub plus_large_file_days: u32,
    pub plus_message_length: usize,
    pub plus_max_servers: i64,
    /// Days a seller's earnings wait before they can be paid out (covers refunds and chargebacks).
    pub payout_hold_days: u32,
    pub min_payout_cents: u32,
}

impl Default for PaymentsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: "stripe".into(),
            currency: "usd".into(),
            stripe_secret_key: String::new(),
            stripe_webhook_secret: String::new(),
            plus_monthly_cents: 299,
            plus_yearly_cents: 2999,
            flare_monthly_cents: 199,
            plus_flare_discount_percent: 20,
            platform_cut_percent: 15,
            min_donation_cents: 100,
            plus_upload_mb: 500,
            plus_large_file_days: 7,
            plus_message_length: 4000,
            plus_max_servers: 200,
            payout_hold_days: 7,
            min_payout_cents: 1000,
        }
    }
}

/// The GIF picker. KLIPY (what Discord uses since Tenor closed) and GIPHY both give free API keys.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct GifsConfig {
    /// "klipy", "giphy", or "off".
    pub provider: String,
    /// Free key from https://partner.klipy.com (KLIPY) or https://developers.giphy.com (GIPHY).
    /// The picker stays hidden until this is set.
    pub api_key: String,
    /// How strict the GIF search is: "off", "low", "medium" or "high".
    pub content_filter: String,
}

impl Default for GifsConfig {
    fn default() -> Self {
        Self {
            provider: "klipy".into(),
            api_key: String::new(),
            content_filter: "medium".into(),
        }
    }
}

/// Speech to text for voice messages and live captions, with a local whisper.cpp server.
/// Nothing leaves your machine, and it costs nothing.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct TranscriptionConfig {
    pub enabled: bool,
    /// whisper.cpp's `whisper-server` inference endpoint.
    pub url: String,
    /// A language code like "en", or "auto" to detect it.
    pub language: String,
    /// Live captions in voice channels (speech is sent in short clips while someone has captions on).
    pub live_captions: bool,
    /// Longest voice message to transcribe, in seconds.
    pub max_seconds: f32,
    /// How many clips to transcribe at once.
    pub workers: usize,
}

impl Default for TranscriptionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            url: "http://127.0.0.1:8178/inference".into(),
            language: "auto".into(),
            live_captions: true,
            max_seconds: 600.0,
            workers: 1,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct VoiceConfig {
    pub enabled: bool,
    /// LiveKit URL the browser connects to. A path like "/livekit" means "this site, over wss".
    pub url: String,
    pub api_key: String,
    pub api_secret: String,
    /// Where this server reaches LiveKit's API (to change speaker permissions on Stages).
    pub api_url: String,
}

impl Default for VoiceConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            url: "/livekit".into(),
            api_key: String::new(),
            api_secret: String::new(),
            api_url: "http://127.0.0.1:7880".into(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct StorageConfig {
    /// "disk" for now; "s3" is planned.
    pub kind: String,
    /// Where uploaded files are kept.
    pub path: String,
    /// Upload size limit in megabytes.
    pub max_upload_mb: u64,
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            kind: "disk".into(),
            path: "./data/uploads".into(),
            max_upload_mb: 25,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct SafetyConfig {
    /// Files of known abuse-material hashes, one hex SHA-256 or MD5 per line
    /// (for example the lists NCMEC shares with providers). Matching uploads are blocked and reported.
    pub hash_lists: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct EmbedsConfig {
    /// Fetch link previews for URLs in messages.
    pub enabled: bool,
    /// Load preview images through this server so users' IP addresses aren't shown to other sites.
    pub proxy_images: bool,
}

impl Default for EmbedsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            proxy_images: true,
        }
    }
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
    /// Read-only replicas. Heavy reads (search, discovery, dashboards) are spread across them;
    /// everything else uses `url`. Empty means all reads go to the primary.
    pub replica_urls: Vec<String>,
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
            storage: StorageConfig::default(),
            safety: SafetyConfig::default(),
            embeds: EmbedsConfig::default(),
            voice: VoiceConfig::default(),
            transcription: TranscriptionConfig::default(),
            gifs: GifsConfig::default(),
            developers: DevelopersConfig::default(),
            cluster: ClusterConfig::default(),
            cdn: CdnConfig::default(),
            connections: Default::default(),
            payments: PaymentsConfig::default(),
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
            replica_urls: Vec::new(),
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
        if let (Ok(k), Ok(s)) = (
            std::env::var("LIVEKIT_API_KEY"),
            std::env::var("LIVEKIT_API_SECRET"),
        ) {
            cfg.voice.enabled = true;
            cfg.voice.api_key = k;
            cfg.voice.api_secret = s;
            if let Ok(u) = std::env::var("LIVEKIT_URL") {
                if let Some(rest) = u.strip_prefix("ws://") {
                    cfg.voice.api_url = format!("http://{rest}");
                } else if let Some(rest) = u.strip_prefix("wss://") {
                    cfg.voice.api_url = format!("https://{rest}");
                }
                cfg.voice.url = u;
            }
            if let Ok(u) = std::env::var("LIVEKIT_API_URL") {
                cfg.voice.api_url = u;
            }
        }
        if let Ok(v) = std::env::var("PHOENIX_WHISPER_URL") {
            cfg.transcription.enabled = !v.is_empty();
            cfg.transcription.url = v;
        }
        if let Ok(v) = std::env::var("PHOENIX_GIF_API_KEY") {
            cfg.gifs.api_key = v;
        }
        if let Ok(v) = std::env::var("PHOENIX_GIF_PROVIDER") {
            cfg.gifs.provider = v.to_lowercase();
        }
        if let Ok(v) = std::env::var("PHOENIX_UPLOADS") {
            cfg.storage.path = v;
        }
        if let Ok(v) = std::env::var("PHOENIX_DISCORD_API_URL") {
            cfg.developers.discord_api_url = v;
        }
        if let Ok(v) = std::env::var("PHOENIX_DISCORD_CDN_URL") {
            cfg.developers.discord_cdn_url = v;
        }
        if let Ok(v) = std::env::var("PHOENIX_ALLOW_PRIVATE_ENDPOINTS") {
            cfg.developers.allow_private_endpoints = matches!(v.as_str(), "1" | "true" | "yes");
        }
        if let Ok(v) = std::env::var("PHOENIX_VALKEY_URL") {
            cfg.cluster.valkey_url = v;
        }
        if let Ok(v) = std::env::var("PHOENIX_NODE_ID") {
            cfg.cluster.node_id = v.parse().ok();
        }
        if let Ok(v) = std::env::var("PHOENIX_DATABASE_REPLICAS") {
            cfg.database.replica_urls = v
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
        }
        if let Ok(v) = std::env::var("PHOENIX_CDN_URL") {
            cfg.cdn.url = v.trim_end_matches('/').to_owned();
        }
        // PHOENIX_CONNECT_GITHUB_ID / PHOENIX_CONNECT_GITHUB_SECRET, PHOENIX_CONNECT_STEAM_KEY ...
        for (k, v) in std::env::vars() {
            let Some(rest) = k.strip_prefix("PHOENIX_CONNECT_") else {
                continue;
            };
            let Some((name, field)) = rest.rsplit_once('_') else {
                continue;
            };
            let p = cfg.connections.entry(name.to_lowercase()).or_default();
            match field {
                "ID" => p.client_id = v,
                "SECRET" => p.client_secret = v,
                "KEY" => {
                    p.api_key = v;
                    p.enabled = true;
                }
                "ENABLED" => p.enabled = v == "1" || v.eq_ignore_ascii_case("true"),
                _ => {}
            }
        }
        // PHOENIX_PAYMENTS=stripe|test|off
        if let Ok(v) = std::env::var("PHOENIX_PAYMENTS") {
            let v = v.to_lowercase();
            cfg.payments.enabled = v != "off" && !v.is_empty();
            if cfg.payments.enabled {
                cfg.payments.provider = v;
            }
        }
        if let Ok(v) = std::env::var("PHOENIX_STRIPE_SECRET_KEY") {
            cfg.payments.stripe_secret_key = v;
        }
        if let Ok(v) = std::env::var("PHOENIX_STRIPE_WEBHOOK_SECRET") {
            cfg.payments.stripe_webhook_secret = v;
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
