//! `robots.txt`, `sitemap.xml` and the health check.

use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};

use crate::lang::Lang;
use crate::routes::contact::no_store;
use crate::state::AppState;
use crate::views::trim_base;

/// Path suffixes of the indexable pages (the thanks page is left out).
const PAGES: [&str; 3] = ["", "team", "sponsors"];

pub async fn healthz() -> Response {
    no_store("ok".into_response())
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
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
    let raw = if suffix.is_empty() {
        format!("{base}/{}/", lang.code())
    } else {
        format!("{base}/{}/{suffix}", lang.code())
    };
    xml_escape(&raw)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::test_state;
    use axum::body::to_bytes;

    async fn body_of(res: Response) -> String {
        let bytes = to_bytes(res.into_body(), 1 << 20).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    #[tokio::test]
    async fn healthz_is_no_store() {
        let res = healthz().await.into_response();
        assert_eq!(res.status(), axum::http::StatusCode::OK);
        assert_eq!(
            res.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        assert_eq!(body_of(res).await, "ok");
    }

    #[tokio::test]
    async fn sitemap_xml_escapes_special_chars() {
        let mut state = test_state();
        let mut config = (*state.config).clone();
        config.base_url = "https://example.test/a&b<c>\"d'e".into();
        state.config = std::sync::Arc::new(config);
        let xml = body_of(sitemap(State(state)).await).await;
        assert!(
            xml.contains("https://example.test/a&amp;b&lt;c&gt;&quot;d&apos;e/fr/"),
            "{xml}"
        );
        assert!(!xml.contains("a&b"), "{xml}");
        assert!(!xml.contains("<c>"), "{xml}");
    }

    #[tokio::test]
    async fn robots_points_at_the_sitemap() {
        let res = robots(State(test_state())).await;
        assert_eq!(
            res.headers()[header::CONTENT_TYPE],
            "text/plain; charset=utf-8"
        );
        assert_eq!(
            body_of(res).await,
            "User-agent: *\nAllow: /\n\nSitemap: http://localhost:8080/sitemap.xml\n"
        );
    }

    #[tokio::test]
    async fn sitemap_lists_exactly_the_six_indexable_urls_with_alternates() {
        let res = sitemap(State(test_state())).await;
        assert_eq!(
            res.headers()[header::CONTENT_TYPE],
            "application/xml; charset=utf-8"
        );
        let xml = body_of(res).await;
        let locs: Vec<&str> = xml
            .lines()
            .filter_map(|l| l.strip_prefix("<loc>")?.strip_suffix("</loc>"))
            .collect();
        assert_eq!(
            locs,
            [
                "http://localhost:8080/fr/",
                "http://localhost:8080/en/",
                "http://localhost:8080/fr/team",
                "http://localhost:8080/en/team",
                "http://localhost:8080/fr/sponsors",
                "http://localhost:8080/en/sponsors",
            ]
        );
        // fr + en + x-default for each of the 6 URLs.
        assert_eq!(xml.matches("<xhtml:link").count(), 6 * 3);
        assert_eq!(
            xml.matches("hreflang=\"x-default\" href=\"http://localhost:8080/fr/")
                .count(),
            6
        );
        assert!(!xml.contains("thanks"), "thanks page must not be indexed");
    }

    #[tokio::test]
    async fn sitemap_x_default_follows_the_site_default_language() {
        let mut state = test_state();
        let mut content = (*state.content).clone();
        content.site.default_lang = "en".into();
        state.content = std::sync::Arc::new(content);
        let xml = body_of(sitemap(State(state)).await).await;
        assert!(xml.contains("hreflang=\"x-default\" href=\"http://localhost:8080/en/team\""));
        assert!(!xml.contains("hreflang=\"x-default\" href=\"http://localhost:8080/fr/"));
    }
}
