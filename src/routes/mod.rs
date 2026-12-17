pub mod contact;
pub mod pages;
pub mod seo;

use axum::Router;
use axum::extract::Request;
use axum::http::{HeaderName, HeaderValue, header};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{get, post};
use tower_http::compression::CompressionLayer;
use tower_http::services::ServeDir;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;

use crate::state::AppState;

const CSP: &str = "default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self'; font-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'self'";

const CACHE_IMMUTABLE: &str = "public, max-age=31536000, immutable";
const CACHE_DAY: &str = "public, max-age=86400";

/// CSS and fonts are versioned or never replaced, so they cache for a year.
/// Images and PDFs keep their names when the team replaces them, so they only
/// cache for a day. Error responses get no cache header.
async fn static_cache(req: Request, next: Next) -> Response {
    let immutable = req.uri().path().starts_with("/static/css/")
        || req.uri().path().starts_with("/static/fonts/");
    let mut res = next.run(req).await;
    if res.status().is_success() || res.status() == axum::http::StatusCode::NOT_MODIFIED {
        let value = if immutable {
            CACHE_IMMUTABLE
        } else {
            CACHE_DAY
        };
        res.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static(value));
    }
    res
}

pub fn app(state: AppState) -> Router {
    let static_files = Router::new()
        .nest_service("/static", ServeDir::new(&state.config.static_dir))
        .layer(middleware::from_fn(static_cache));

    Router::new()
        .route("/", get(pages::root))
        .route("/healthz", get(seo::healthz))
        .route("/robots.txt", get(seo::robots))
        .route("/sitemap.xml", get(seo::sitemap))
        .route("/{lang}", get(pages::bare_lang))
        .route("/{lang}/", get(pages::home))
        .route("/{lang}/team", get(pages::team))
        .route("/{lang}/sponsors", get(pages::sponsors))
        .route("/{lang}/sponsors/thanks", get(pages::thanks))
        .route(
            "/{lang}/sponsors/contact",
            post(contact::submit).get(pages::contact_get),
        )
        .fallback(pages::fallback)
        .with_state(state)
        .merge(static_files)
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("content-security-policy"),
            HeaderValue::from_static(CSP),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("x-content-type-options"),
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("referrer-policy"),
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
        .layer(CompressionLayer::new())
        .layer(TraceLayer::new_for_http())
}
