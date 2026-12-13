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
    pub antispam: AntiSpamConfig,
}

/// Instance-wide anti-spam (see `antispam.rs`). Servers can add their own AutoMod rules on top.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct AntiSpamConfig {
    pub enabled: bool,
    /// Each person may send this many messages...
    pub messages_per_window: u32,
    /// ...in this many seconds.
    pub message_window_seconds: u64,
    /// The same message this many times in `repeat_window_seconds` is blocked (0 turns it off).
    pub max_repeats: u32,
    pub repeat_window_seconds: u64,
    /// Running into a limit this many times in a minute starts a cooldown everywhere.
    pub strikes_for_cooldown: u32,
    pub cooldown_seconds: u64,
    /// When a channel gets this many messages in `channel_burst_seconds`, slowmode turns on by
    /// itself (0 turns it off)...
    pub channel_burst: u32,
    pub channel_burst_seconds: u64,
    /// ...at one message every this many seconds...
    pub auto_slowmode_seconds: u64,
    /// ...for this many minutes.
    pub auto_slowmode_minutes: u64,
    /// Count moderators' messages toward the channel burst.
    pub count_moderators: bool,
    /// Disconnect someone who has been alone in a call for this many minutes (0 turns it off).
    pub voice_alone_minutes: u64,
}

impl Default for AntiSpamConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            messages_per_window: 8,
            message_window_seconds: 5,
            max_repeats: 3,
            repeat_window_seconds: 30,
            strikes_for_cooldown: 4,
            cooldown_seconds: 60,
            channel_burst: 40,
            channel_burst_seconds: 10,
            auto_slowmode_seconds: 10,
            auto_slowmode_minutes: 5,
            count_moderators: false,
            voice_alone_minutes: 3,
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
    /// Passkeys belong to this domain. Defaults to public_url's host name; only change it on
    /// purpose, because passkeys made for one domain don't work on another.
    pub passkey_rp_id: String,
    /// More web addresses allowed to use passkeys, besides public_url (e.g. a desktop app).
    pub passkey_origins: Vec<String>,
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
            storage: StorageConfig::default(),
            safety: SafetyConfig::default(),
            embeds: EmbedsConfig::default(),
            voice: VoiceConfig::default(),
            transcription: TranscriptionConfig::default(),
            gifs: GifsConfig::default(),
            antispam: AntiSpamConfig::default(),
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
            passkey_rp_id: String::new(),
            passkey_origins: Vec::new(),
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
        if let Ok(v) = std::env::var("PHOENIX_PUBLIC_URL") {
            cfg.server.public_url = v;
        }
        Ok(cfg)
    }

    pub fn registration_open(&self) -> bool {
        self.server.registration != "closed"
    }
}
