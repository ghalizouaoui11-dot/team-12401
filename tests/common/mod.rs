#![allow(dead_code)]

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use http_body_util::BodyExt;
use team12401::AppState;
use team12401::config::Config;
use team12401::content::Content;
use team12401::mailer::LogMailer;
use team12401::spam::RateLimiter;
use tower::ServiceExt;

pub fn test_state() -> AppState {
    let config = Config::for_tests();
    AppState {
        config: Arc::new(config.clone()),
        content: Arc::new(
            Content::load(&config.content_dir, &config.static_dir)
                .expect("shipped content must load"),
        ),
        mailer: Arc::new(LogMailer),
        limiter: Arc::new(RateLimiter::new(
            config.rate_limit_per_hour,
            Duration::from_secs(3600),
        )),
        asset_version: team12401::views::asset_version(&config.static_dir),
    }
}

pub async fn get(app: Router, uri: &str) -> (StatusCode, HeaderMap, String) {
    get_with(app, uri, &[]).await
}

pub async fn get_with(
    app: Router,
    uri: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, String) {
    let mut req = Request::builder().uri(uri);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let res = app.oneshot(req.body(Body::empty()).unwrap()).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}
