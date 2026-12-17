//! `robots.txt`, `sitemap.xml` and the health check.

use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};

use crate::lang::Lang;
use crate::state::AppState;
use crate::views::trim_base;

/// Path suffixes of the indexable pages (the thanks page is left out).
const PAGES: [&str; 3] = ["", "team", "sponsors"];

pub async fn healthz() -> &'static str {
    "ok"
}

fn text(content_type: &'static str, body: String) -> Response {
    (
        [(header::CONTENT_TYPE, HeaderValue::from_static(content_type))],
        body,
    )
        .into_response()
}

pub async fn robots(State(state): State<AppState>) -> Response {
    let base = trim_base(&state.config.base_url);
    text(
        "text/plain; charset=utf-8",
        format!("User-agent: *\nAllow: /\n\nSitemap: {base}/sitemap.xml\n"),
    )
}

fn loc(base: &str, lang: Lang, suffix: &str) -> String {
    if suffix.is_empty() {
        format!("{base}/{}/", lang.code())
    } else {
        format!("{base}/{}/{suffix}", lang.code())
    }
}

pub async fn sitemap(State(state): State<AppState>) -> Response {
    let base = trim_base(&state.config.base_url);
    let default_lang = state.default_lang();
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\" xmlns:xhtml=\"http://www.w3.org/1999/xhtml\">\n",
    );
    for suffix in PAGES {
        for lang in Lang::ALL {
            xml.push_str("<url>\n");
            xml.push_str(&format!("<loc>{}</loc>\n", loc(base, lang, suffix)));
            for alt in Lang::ALL {
                xml.push_str(&format!(
                    "<xhtml:link rel=\"alternate\" hreflang=\"{}\" href=\"{}\"/>\n",
                    alt.code(),
                    loc(base, alt, suffix)
                ));
            }
            xml.push_str(&format!(
                "<xhtml:link rel=\"alternate\" hreflang=\"x-default\" href=\"{}\"/>\n",
                loc(base, default_lang, suffix)
            ));
            xml.push_str("</url>\n");
        }
    }
    xml.push_str("</urlset>\n");
    text("application/xml; charset=utf-8", xml)
}
