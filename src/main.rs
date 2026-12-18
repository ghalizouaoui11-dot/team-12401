use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use team12401::config::{Config, MailMode};
use team12401::content::Content;
use team12401::mailer::{LogMailer, Mailer, SmtpMailer};
use team12401::spam::{RateLimiter, SpentTokens, TOKEN_MAX_AGE_SECS};
use team12401::{AppState, app};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let config = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("configuration error: {e}");
            std::process::exit(1);
        }
    };

    if !cfg!(debug_assertions) && config.mail_mode == MailMode::Log {
        tracing::warn!(
            "MAIL_MODE=log in a release build: sponsor messages will NOT be emailed, only written to the log"
        );
    }

    let content = match Content::load(&config.content_dir, &config.static_dir) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("content error: {e}");
            std::process::exit(1);
        }
    };
    for todo in content.todo_placeholders() {
        tracing::warn!("content placeholder still to fill in: {todo}");
    }

    let port = config.port;
    let asset_version = team12401::views::asset_version(&config.static_dir);
    let mailer: Arc<dyn Mailer> = match (config.mail_mode, config.smtp.as_ref()) {
        (MailMode::Log, _) => Arc::new(LogMailer),
        (MailMode::Smtp, Some(smtp)) => match SmtpMailer::new(smtp) {
            Ok(m) => Arc::new(m),
            Err(e) => {
                eprintln!("cannot set up SMTP: {e}");
                std::process::exit(1);
            }
        },
        (MailMode::Smtp, None) => {
            eprintln!("configuration error: MAIL_MODE=smtp but no SMTP settings were loaded");
            std::process::exit(1);
        }
    };
    let limiter = RateLimiter::new(config.rate_limit_per_hour, Duration::from_secs(3600));
    let spent_tokens = SpentTokens::new(Duration::from_secs(TOKEN_MAX_AGE_SECS), 10_000);
    let state = AppState {
        config: Arc::new(config),
        content: Arc::new(content),
        mailer,
        limiter: Arc::new(limiter),
        spent_tokens: Arc::new(spent_tokens),
        asset_version,
    };

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("cannot bind {addr}: {e}");
            std::process::exit(1);
        }
    };
    let bound = listener.local_addr().unwrap_or(addr);
    tracing::info!("listening on {bound}");

    if let Err(e) = axum::serve(
        listener,
        app(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    {
        tracing::error!("server error: {e}");
        std::process::exit(1);
    }
}

/// Resolves on Ctrl-C, or on SIGTERM (what `docker stop` sends) on Unix.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("shutdown signal received");
}
