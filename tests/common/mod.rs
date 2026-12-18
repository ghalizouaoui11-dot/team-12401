#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Extension;
use axum::Router;
use axum::body::Body;
use axum::extract::connect_info::ConnectInfo;
use axum::http::{HeaderMap, Request, StatusCode};
use http_body_util::BodyExt;
use team12401::AppState;
use team12401::config::Config;
use team12401::content::Content;
use team12401::mailer::{LogMailer, RecordingMailer};
use team12401::spam::{RateLimiter, SpentTokens, TOKEN_MAX_AGE_SECS};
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
        spent_tokens: Arc::new(SpentTokens::new(
            Duration::from_secs(TOKEN_MAX_AGE_SECS),
            10_000,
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
        ("extra_info", String::new()),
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

/// The default test client address.
pub const CLIENT: ([u8; 4], u16) = ([127, 0, 0, 1], 9999);

/// POST an urlencoded form as client 127.0.0.1:9999.
///
/// The peer is supplied as the `Extension<ConnectInfo<SocketAddr>>` the contact handler reads
/// (what `into_make_service_with_connect_info` provides in production). axum's
/// `MockConnectInfo` would NOT work here: it only feeds the `ConnectInfo` extractor, so the
/// handler would see no peer at all.
pub async fn post_form(
    app: Router,
    uri: &str,
    fields: &[(&str, &str)],
    forwarded_for: Option<&str>,
) -> (StatusCode, HeaderMap, String) {
    post_form_inner(
        app,
        uri,
        fields,
        forwarded_for,
        Some(SocketAddr::from(CLIENT)),
    )
    .await
}

/// POST as an arbitrary client address.
pub async fn post_form_from(
    app: Router,
    uri: &str,
    fields: &[(&str, &str)],
    peer: SocketAddr,
) -> (StatusCode, HeaderMap, String) {
    post_form_inner(app, uri, fields, None, Some(peer)).await
}

/// POST as an arbitrary client address with an explicit `X-Forwarded-For` header.
pub async fn post_form_from_with_xff(
    app: Router,
    uri: &str,
    fields: &[(&str, &str)],
    peer: SocketAddr,
    forwarded_for: &str,
) -> (StatusCode, HeaderMap, String) {
    post_form_inner(app, uri, fields, Some(forwarded_for), Some(peer)).await
}

/// Like [`post_form`] but without any `ConnectInfo`, as if the peer address were unknown.
pub async fn post_form_no_peer(
    app: Router,
    uri: &str,
    fields: &[(&str, &str)],
) -> (StatusCode, HeaderMap, String) {
    post_form_inner(app, uri, fields, None, None).await
}

async fn post_form_inner(
    app: Router,
    uri: &str,
    fields: &[(&str, &str)],
    forwarded_for: Option<&str>,
    peer: Option<SocketAddr>,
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
    let app = match peer {
        Some(addr) => app.layer(Extension(ConnectInfo(addr))),
        None => app,
    };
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

// ---- Tiny HTML scanners (plain string search; the templates are simple and well-formed) ----

/// Every value of the attribute `attr` (written as `attr="..."`) in `html`, in document order.
pub fn attr_values(html: &str, attr: &str) -> Vec<String> {
    let needle = format!(" {attr}=\"");
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(i) = rest.find(&needle) {
        rest = &rest[i + needle.len()..];
        if let Some(end) = rest.find('"') {
            out.push(rest[..end].to_owned());
            rest = &rest[end..];
        }
    }
    out
}

/// Site-internal link targets (`href` or `src` starting with a single `/`), without the
/// `#fragment`, de-duplicated, in document order.
pub fn internal_links(html: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in attr_values(html, "href")
        .into_iter()
        .chain(attr_values(html, "src"))
    {
        if v.starts_with('/') && !v.starts_with("//") {
            let path = v.split('#').next().unwrap().to_owned();
            if !path.is_empty() && !out.contains(&path) {
                out.push(path);
            }
        }
    }
    out
}

/// The signed token in the contact form's hidden input.
pub fn token_in(html: &str) -> String {
    let marker = "name=\"token\" value=\"";
    let start = html.find(marker).expect("token field on page") + marker.len();
    html[start..start + html[start..].find('"').unwrap()].to_owned()
}

/// `(value, label)` for every `<option>` of the `<select id="...">`.
pub fn select_options(html: &str, select_id: &str) -> Vec<(String, String)> {
    let start = html
        .find(&format!("<select id=\"{select_id}\""))
        .expect("select on page");
    let block = &html[start..start + html[start..].find("</select>").unwrap()];
    block
        .split("<option value=\"")
        .skip(1)
        .map(|opt| {
            let (value, rest) = opt.split_once('"').unwrap();
            let label = rest
                .split_once('>')
                .unwrap()
                .1
                .split("</option>")
                .next()
                .unwrap();
            (value.to_owned(), label.to_owned())
        })
        .collect()
}

/// `href` of the language switch link in the header.
pub fn lang_switch_href(html: &str) -> String {
    let marker = "class=\"lang-switch\" href=\"";
    let start = html.find(marker).expect("language switch") + marker.len();
    html[start..start + html[start..].find('"').unwrap()].to_owned()
}

/// The page's canonical URL.
pub fn canonical(html: &str) -> String {
    let marker = "<link rel=\"canonical\" href=\"";
    let start = html.find(marker).expect("canonical link") + marker.len();
    html[start..start + html[start..].find('"').unwrap()].to_owned()
}

/// Every `/static/...` asset path referenced inside `url(...)` in a stylesheet served under
/// `/static/css/`, stripping optional quotes, resolving `../` relative paths, and de-duplicating
/// in document order.
pub fn css_urls(css: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = css;
    while let Some(i) = rest.find("url(") {
        rest = &rest[i + 4..];
        let Some(end) = rest.find(')') else {
            break;
        };
        let raw = rest[..end].trim().trim_matches(|c| c == '"' || c == '\'');
        rest = &rest[end + 1..];
        let path = if let Some(rel) = raw.strip_prefix("../") {
            format!("/static/{rel}")
        } else if raw.starts_with("/static/") {
            raw.to_owned()
        } else {
            continue;
        };
        let path = path.split('#').next().unwrap().to_owned();
        if !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

/// The `/static/...` path from `<meta property="og:image" content="...">`, if present.
pub fn og_image_path(html: &str) -> Option<String> {
    let marker = "<meta property=\"og:image\" content=\"";
    let start = html.find(marker)? + marker.len();
    let end = html[start..].find('"')?;
    let content = &html[start..start + end];
    let static_idx = content.find("/static/")?;
    Some(content[static_idx..].to_owned())
}
