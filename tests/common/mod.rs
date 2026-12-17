#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{HeaderMap, Request, StatusCode};
use http_body_util::BodyExt;
use team12401::AppState;
use team12401::config::Config;
use team12401::content::Content;
use team12401::mailer::{LogMailer, RecordingMailer};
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

pub fn test_state_with(mailer: Arc<RecordingMailer>) -> AppState {
    let mut state = test_state();
    state.mailer = mailer;
    state
}

/// Valid contact fields (English tier 'gold') carrying the given token.
pub fn valid_fields(token: &str) -> Vec<(&'static str, String)> {
    vec![
        ("name", "Hélène Aït-Benali".into()),
        ("organisation", "Atlas Robotics".into()),
        ("email", "helene@example.ma".into()),
        ("phone", "+212 600 000 000".into()),
        ("interest", "gold".into()),
        (
            "message",
            "We would love to support the team this season.".into(),
        ),
        ("website", String::new()),
        ("token", token.to_owned()),
    ]
}

fn form_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// POST an urlencoded form as client 127.0.0.1:9999 (via MockConnectInfo).
pub async fn post_form(
    app: Router,
    uri: &str,
    fields: &[(&str, &str)],
    forwarded_for: Option<&str>,
) -> (StatusCode, HeaderMap, String) {
    let body = fields
        .iter()
        .map(|(k, v)| format!("{}={}", form_encode(k), form_encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    let mut req = Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/x-www-form-urlencoded");
    if let Some(xff) = forwarded_for {
        req = req.header("x-forwarded-for", xff);
    }
    let app = app.layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 9999))));
    let res = app
        .oneshot(req.body(Body::from(body)).unwrap())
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
