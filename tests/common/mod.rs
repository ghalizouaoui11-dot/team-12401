#![allow(dead_code)]

use std::sync::Arc;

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
    AppState {
        config: Arc::new(Config::for_tests()),
        content: Arc::new(Content),
        mailer: Arc::new(LogMailer),
        limiter: Arc::new(RateLimiter),
        asset_version: String::new(),
    }
}

pub async fn get(app: Router, uri: &str) -> (StatusCode, HeaderMap, String) {
    let res = app
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}
