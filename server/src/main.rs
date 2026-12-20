//! Phoenix Connect server: REST API (`/api/v1`) and WebSocket gateway (`/gateway`)
//! in one binary, plus the admin commands the `phoenix` CLI calls.

mod activity;
mod admin;
mod audit;
mod auth;
mod automod;
mod cluster;
mod config;
mod connections;
mod creator_hooks;
mod embeds;
mod error;
mod flares;
mod gateway;
mod gifs;
mod i18n;
mod ids;
mod marketplace;
mod models;
mod discord;
mod outbound;
mod payments;
mod perms;
mod routes;
mod shop;
mod sign;
mod state;
mod transcribe;
mod voice;

use anyhow::Context;
use axum::routing::get;
use axum::Router;
use clap::{Parser, Subcommand};
use sqlx::mysql::MySqlPoolOptions;
use std::path::PathBuf;
use std::sync::Arc;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;

#[derive(Parser)]
#[command(
    name = "phoenix-server",
    version,
    about = "Phoenix Connect API and gateway"
)]
struct Cli {
    /// Path to phoenix.toml (default: $PHOENIX_CONFIG or /etc/phoenix/phoenix.toml)
    #[arg(long, global = true)]
    config: Option<String>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run the API and gateway (default)
    Serve,
    /// Apply database migrations and exit
    Migrate,
    /// Check the config file and database connection
    CheckConfig,
    /// Look up a user, or: ban, unban, reset-2fa
    User {
        name: String,
        action: Option<String>,
    },
    /// Manage platform staff ranks
    Staff {
        #[command(subcommand)]
        cmd: StaffCmd,
    },
    /// Give or remove badges
    Badge {
        #[command(subcommand)]
        cmd: BadgeCmd,
    },
    /// Translation tools
    I18n {
        #[command(subcommand)]
        cmd: I18nCmd,
    },
}

#[derive(Subcommand)]
enum StaffCmd {
    /// Give someone a staff rank (owner, admin, developer, moderator, support, community)
    Add { user: String, rank: String },
    /// Remove someone's staff rank
    Remove { user: String },
    /// List staff
    List,
}

#[derive(Subcommand)]
enum BadgeCmd {
    Give {
        user: String,
        badge: String,
        #[arg(long)]
        tier: Option<String>,
    },
    Remove {
        user: String,
        badge: String,
    },
}

#[derive(Subcommand)]
enum I18nCmd {
    /// Find missing or broken translations
    Check {
        #[arg(long, default_value = "locales")]
        dir: PathBuf,
    },
    /// Create a new language folder from English
    Add {
        lang: String,
        #[arg(long, default_value = "locales")]
        dir: PathBuf,
    },
}

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

async fn connect(cfg: &config::Config) -> anyhow::Result<sqlx::MySqlPool> {
    MySqlPoolOptions::new()
        .max_connections(cfg.database.max_connections)
        .connect(&cfg.database.url)
        .await
        .context("Can't connect to MariaDB. Check [database] url in phoenix.toml")
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "phoenix_server=info,tower_http=warn".into()),
        )
        .init();

    let cli = Cli::parse();

    // Commands that don't need the database.
    if let Some(Command::I18n { cmd }) = &cli.command {
        return match cmd {
            I18nCmd::Check { dir } => {
                if i18n::check(dir)? {
                    Ok(())
                } else {
                    std::process::exit(1)
                }
            }
            I18nCmd::Add { lang, dir } => i18n::add(dir, lang),
        };
    }

    let cfg = config::Config::load(cli.config.as_deref())?;
    let db = connect(&cfg).await?;
    let ids = ids::IdGen::new(cluster::node_id(&cfg).await? as u64);

    match cli.command.unwrap_or(Command::Serve) {
        Command::Serve => serve(cfg, db, ids).await,
        Command::Migrate => {
            MIGRATOR.run(&db).await?;
            println!("Database is up to date.");
            Ok(())
        }
        Command::CheckConfig => {
            sqlx::query("SELECT 1").execute(&db).await?;
            println!(
                "Config OK. Database reachable. Listening address: {}",
                cfg.server.bind
            );
            Ok(())
        }
        Command::User { name, action } => admin::user(&db, &ids, &name, action.as_deref()).await,
        Command::Staff { cmd } => match cmd {
            StaffCmd::Add { user, rank } => admin::staff_add(&db, &ids, &user, &rank).await,
            StaffCmd::Remove { user } => admin::staff_remove(&db, &ids, &user).await,
            StaffCmd::List => admin::staff_list(&db).await,
        },
        Command::Badge { cmd } => match cmd {
            BadgeCmd::Give { user, badge, tier } => {
                admin::badge_give(&db, &ids, &user, &badge, tier.as_deref()).await
            }
            BadgeCmd::Remove { user, badge } => admin::badge_remove(&db, &ids, &user, &badge).await,
        },
        Command::I18n { .. } => unreachable!(),
    }
}

async fn serve(cfg: config::Config, db: sqlx::MySqlPool, ids: ids::IdGen) -> anyhow::Result<()> {
    // Several nodes may start at once; if another one is migrating, wait and check again.
    let mut tries = 0;
    while let Err(e) = MIGRATOR.run(&db).await {
        tries += 1;
        if tries >= 5 {
            return Err(e).context("running migrations");
        }
        tracing::warn!("migrations didn't apply ({e}); retrying (another node may be migrating)");
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
    routes::staff::mark_started();
    let bind = cfg.server.bind.clone();
    let secret = sign::load_secret(&db).await?;
    let blocked = routes::attachments::load_hash_lists(&cfg.safety.hash_lists)?;
    if !blocked.is_empty() {
        tracing::info!(
            "upload safety: {} known abuse-material hashes loaded",
            blocked.len()
        );
    }
    let mut replicas = Vec::new();
    for url in &cfg.database.replica_urls {
        replicas.push(
            MySqlPoolOptions::new()
                .max_connections(cfg.database.max_connections)
                .connect_lazy(url)
                .with_context(|| "Bad [database] replica_urls entry".to_string())?,
        );
    }
    if !replicas.is_empty() {
        tracing::info!("database: {} read replica(s)", replicas.len());
    }
    let upload_limit = (payments::max_body_mb(&cfg) as usize) * 1024 * 1024 + 64 * 1024;
    let state = state::AppState {
        db,
        replicas: Arc::new(replicas),
        cfg: Arc::new(cfg),
        ids: Arc::new(ids),
        gateway: Arc::new(gateway::Gateway::new()),
        secret: Arc::new(secret),
        blocked_hashes: Arc::new(blocked),
    };
    cluster::start(&state).await?;
    tokio::spawn(routes::attachments::cleanup_loop(state.clone()));
    tokio::spawn(routes::threads::archive_loop(state.clone()));
    tokio::spawn(routes::events::events_loop(state.clone()));
    tokio::spawn(routes::interactions::cleanup_loop(state.clone()));
    tokio::spawn(routes::outgoing::worker(state.clone()));
    routes::discord_import::recover(&state).await;
    tokio::spawn(connections::spotify_loop(state.clone()));
    tokio::spawn(payments::billing_loop(state.clone()));
    if payments::test_mode(&state) {
        tracing::warn!("payments are in TEST mode: purchases go through with no money changing hands");
    } else if state.cfg.payments.enabled && !payments::enabled(&state) {
        tracing::warn!("[payments] is on but not set up (provider {:?} needs stripe_secret_key); paid features stay hidden", state.cfg.payments.provider);
    }
    // The Discord-compatible API forwards to the same routes, run in-process.
    discord::rest::install(routes::api(upload_limit).with_state(state.clone()));
    let app = Router::new()
        .nest("/api/v1", routes::api(upload_limit))
        .nest("/api/v10", discord::router())
        .nest("/api/v9", discord::router())
        .route("/gateway", get(gateway::handler))
        .route("/discord-gateway", get(discord::gateway::handler))
        .layer(TraceLayer::new_for_http())
        // The web app is served from the same origin behind Caddy; this only matters in development.
        .layer(CorsLayer::permissive())
        .with_state(state);
    let listener = tokio::net::TcpListener::bind(&bind)
        .await
        .with_context(|| format!("binding {bind}"))?;
    tracing::info!(
        "Phoenix Connect {} listening on {bind}",
        env!("CARGO_PKG_VERSION")
    );
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}

async fn shutdown() {
    let ctrl_c = async { tokio::signal::ctrl_c().await.ok() };
    #[cfg(unix)]
    let term = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("signal handler")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
}
