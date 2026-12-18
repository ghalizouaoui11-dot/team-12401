mod common;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::body::Body;
use axum::http::Request;
use common::{get, get_with, post_form, test_state, test_state_with, valid_fields};
use http_body_util::BodyExt;
use team12401::form::{ContactForm, Field};
use team12401::lang::Lang;
use team12401::mailer::RecordingMailer;
use team12401::spam::sign_token;
use team12401::views::{FormView, MessageKind, message_page, now_unix, sponsors_page};
use team12401::{AppState, app};
use tower::ServiceExt;

const CSP: &str = "default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self'; font-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'self'; object-src 'none'";

/// What Askama makes of `s` inside HTML text or an attribute.
fn esc(s: &str) -> String {
    s.replace('&', "&#38;")
        .replace('<', "&#60;")
        .replace('>', "&#62;")
        .replace('"', "&#34;")
        .replace('\'', "&#39;")
}

fn state_with_base(base: &str) -> AppState {
    let mut state = test_state();
    let mut config = (*state.config).clone();
    config.base_url = base.into();
    state.config = std::sync::Arc::new(config);
    state
}

#[tokio::test]
async fn healthz_ok() {
    let (status, headers, body) = get(app(test_state()), "/healthz").await;
    assert_eq!(status, 200);
    assert_eq!(body, "ok");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(headers["content-security-policy"], CSP);
    assert_eq!(
        headers["referrer-policy"],
        "strict-origin-when-cross-origin"
    );
}

#[tokio::test]
async fn root_redirects_by_accept_language() {
    let (status, headers, _) = get_with(app(test_state()), "/", &[("accept-language", "en")]).await;
    assert_eq!(status, 302);
    assert_eq!(headers["location"], "/en/");
    assert_eq!(headers["vary"], "Accept-Language");

    let (status, headers, _) = get(app(test_state()), "/").await;
    assert_eq!(status, 302);
    assert_eq!(headers["location"], "/fr/");
}

#[tokio::test]
async fn lang_without_slash_redirects() {
    let (status, headers, _) = get(app(test_state()), "/en").await;
    assert_eq!(status, 308);
    assert_eq!(headers["location"], "/en/");
    let (status, headers, _) = get(app(test_state()), "/fr").await;
    assert_eq!(status, 308);
    assert_eq!(headers["location"], "/fr/");
}

#[tokio::test]
async fn pages_render_in_both_languages() {
    let state = test_state();
    let cases = [
        ("/fr/", Lang::Fr, "home_title"),
        ("/en/", Lang::En, "home_title"),
        ("/fr/team", Lang::Fr, "team_title"),
        ("/en/team", Lang::En, "team_title"),
        ("/fr/sponsors", Lang::Fr, "sponsors_title"),
        ("/en/sponsors", Lang::En, "sponsors_title"),
        ("/fr/sponsors/thanks", Lang::Fr, "thanks_title"),
        ("/en/sponsors/thanks", Lang::En, "thanks_title"),
    ];
    for (path, lang, key) in cases {
        let (status, _, body) = get(app(state.clone()), path).await;
        assert_eq!(status, 200, "{path}");
        assert!(
            body.contains(&format!("<html lang=\"{}\">", lang.code())),
            "{path}: html lang"
        );
        let meta = &state.content.strings(lang).meta;
        let title = match key {
            "home_title" => &meta.home_title,
            "team_title" => &meta.team_title,
            "sponsors_title" => &meta.sponsors_title,
            _ => &meta.thanks_title,
        };
        assert!(
            body.contains(&esc(title)),
            "{path}: missing title {title:?}"
        );
        assert!(
            body.contains(&state.content.site.instagram_url),
            "{path}: instagram url"
        );
    }
}

#[tokio::test]
async fn language_switch_keeps_page() {
    let (_, _, body) = get(app(test_state()), "/en/team").await;
    assert!(body.contains("href=\"/fr/team\""));
    let (_, _, body) = get(app(test_state()), "/fr/").await;
    assert!(body.contains("href=\"/en/\""));
}

#[tokio::test]
async fn hreflang_alternates_present() {
    let state = test_state();
    let base = state.config.base_url.clone();
    let (_, _, body) = get(app(state), "/fr/sponsors").await;
    assert!(body.contains(&format!(
        "rel=\"alternate\" hreflang=\"en\" href=\"{base}/en/sponsors\""
    )));
    assert!(body.contains(&format!(
        "rel=\"alternate\" hreflang=\"x-default\" href=\"{base}/fr/sponsors\""
    )));
    assert!(body.contains(&format!("rel=\"canonical\" href=\"{base}/fr/sponsors\"")));
}

#[tokio::test]
async fn unknown_lang_is_french_404() {
    let state = test_state();
    let (status, _, body) = get(app(state.clone()), "/de/").await;
    assert_eq!(status, 404);
    assert!(body.contains("<html lang=\"fr\">"));
    assert!(body.contains(&esc(&state.content.fr.errors.not_found_title)));
    let (status, _, _) = get(app(state), "/de").await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn unknown_path_404_uses_prefix_lang() {
    let state = test_state();
    let (status, _, body) = get(app(state.clone()), "/en/nope").await;
    assert_eq!(status, 404);
    assert!(body.contains("<html lang=\"en\">"));
    assert!(body.contains(&esc(&state.content.en.errors.not_found_title)));

    let (status, headers, _) = get(app(state.clone()), "/en/team/").await;
    assert_eq!(status, 308);
    assert_eq!(headers["location"], "/en/team");

    let (status, _, body) = get(app(state), "/zzz").await;
    assert_eq!(status, 404);
    assert!(body.contains("<html lang=\"fr\">"));
}

#[tokio::test]
async fn sponsors_page_lists_tiers_and_brochure() {
    let state = test_state();
    let (_, _, body) = get(app(state.clone()), "/en/sponsors").await;
    for tier in &state.content.sponsors.tiers {
        assert!(body.contains(&esc(&tier.name_en)), "tier {}", tier.id);
        assert!(
            body.contains(&format!("value=\"{}\"", tier.id)),
            "option {}",
            tier.id
        );
    }
    assert!(body.contains("href=\"/static/docs/sponsorship-en.pdf\""));
    let (_, _, body) = get(app(state), "/fr/sponsors").await;
    assert!(body.contains("href=\"/static/docs/sponsorship-fr.pdf\""));
}

#[tokio::test]
async fn sponsors_form_is_labelled_and_has_token_and_honeypot() {
    let (_, _, body) = get(app(test_state()), "/en/sponsors").await;
    assert!(body.contains("action=\"/en/sponsors/contact#contact\""));
    assert!(body.contains("method=\"post\""));
    for id in [
        "name",
        "organisation",
        "email",
        "phone",
        "interest",
        "message",
    ] {
        assert!(body.contains(&format!("<label for=\"{id}\"")), "label {id}");
        assert!(body.contains(&format!("id=\"{id}\"")), "input {id}");
    }
    assert!(body.contains("name=\"extra_info\""));
    assert!(body.contains("name=\"token\" value=\""));
    assert!(!body.contains("<script"));
    assert!(!body.contains("style=\""));
}

#[tokio::test]
async fn static_files_served_with_cache() {
    let (status, headers, _) = get(app(test_state()), "/static/css/site.css").await;
    assert_eq!(status, 200);
    let cc = headers["cache-control"].to_str().unwrap();
    assert!(
        cc.contains("max-age=31536000") && cc.contains("immutable"),
        "{cc}"
    );
    let (status, headers, _) = get(app(test_state()), "/static/img/og.png").await;
    assert_eq!(status, 200);
    let cc = headers["cache-control"].to_str().unwrap();
    assert!(
        cc.contains("max-age=86400") && !cc.contains("immutable"),
        "{cc}"
    );
    let (status, headers, _) = get(app(test_state()), "/static/nope.txt").await;
    assert_eq!(status, 404);
    assert!(headers.get("cache-control").is_none());
}

#[tokio::test]
async fn asset_version_is_in_stylesheet_link() {
    let state = test_state();
    assert_eq!(state.asset_version.len(), 10);
    let (_, _, body) = get(app(state.clone()), "/fr/").await;
    assert!(body.contains(&format!(
        "href=\"/static/css/site.css?v={}\"",
        state.asset_version
    )));
}

#[tokio::test]
async fn robots_and_sitemap() {
    let state = test_state();
    let base = state.config.base_url.clone();
    let (status, _, robots) = get(app(state.clone()), "/robots.txt").await;
    assert_eq!(status, 200);
    assert!(robots.contains(&format!("Sitemap: {base}/sitemap.xml")));

    let (status, headers, sitemap) = get(app(state), "/sitemap.xml").await;
    assert_eq!(status, 200);
    assert!(headers["content-type"].to_str().unwrap().contains("xml"));
    assert_eq!(sitemap.matches("<url>").count(), 6);
    for path in [
        "/fr/",
        "/en/",
        "/fr/team",
        "/en/team",
        "/fr/sponsors",
        "/en/sponsors",
    ] {
        assert!(
            sitemap.contains(&format!("<loc>{base}{path}</loc>")),
            "{path}"
        );
    }
    assert!(!sitemap.contains("thanks"));
}

#[tokio::test]
async fn trailing_slash_in_base_url_never_doubles() {
    let state = state_with_base("http://example.test/");
    let (_, _, sitemap) = get(app(state.clone()), "/sitemap.xml").await;
    assert!(sitemap.contains("http://example.test/fr/"));
    assert!(!sitemap.contains("test//"), "{sitemap}");
    let (_, _, robots) = get(app(state.clone()), "/robots.txt").await;
    assert!(!robots.contains("test//"), "{robots}");
    let (_, _, page) = get(app(state), "/en/team").await;
    assert!(!page.contains("test//"));
    assert!(page.contains("http://example.test/fr/team"));
}

#[tokio::test]
async fn sponsors_page_rerenders_errors_accessibly() {
    let state = test_state();
    let errors = &state.content.en.errors;
    let mut map = BTreeMap::new();
    map.insert(Field::Email, errors.invalid_email.as_str());
    let form = FormView {
        values: ContactForm {
            name: "Hélène <b>".into(),
            email: "nope".into(),
            ..ContactForm::default()
        },
        errors: map,
        banner: Some(errors.expired.as_str()),
        token: "tok".into(),
    };
    let res = sponsors_page(
        &state,
        Lang::En,
        form,
        axum::http::StatusCode::UNPROCESSABLE_ENTITY,
    );
    assert_eq!(res.status(), 422);
    let body = res.into_body().collect().await.unwrap().to_bytes();
    let body = String::from_utf8(body.to_vec()).unwrap();
    assert!(body.contains("aria-invalid=\"true\""));
    assert!(body.contains("aria-describedby=\"email-error\""));
    assert!(body.contains("id=\"email-error\""));
    assert!(body.contains(&esc(&errors.invalid_email)));
    assert!(body.contains(&esc(&errors.expired)));
    assert!(
        body.contains("value=\"Hélène &#60;b&#62;\""),
        "values are escaped"
    );
    assert!(body.contains("value=\"tok\""));
    assert!(body.contains(&esc(&state.content.en.form.errors_summary)));
}

#[tokio::test]
async fn message_pages_have_statuses() {
    let state = test_state();
    for (kind, status, shows_email) in [
        (MessageKind::NotFound, 404, false),
        (MessageKind::RateLimited, 429, true),
        (MessageKind::SendFailed, 503, true),
    ] {
        let res = message_page(&state, Lang::Fr, kind);
        assert_eq!(res.status(), status);
        let body = res.into_body().collect().await.unwrap().to_bytes();
        let body = String::from_utf8(body.to_vec()).unwrap();
        assert_eq!(
            body.contains(&format!("mailto:{}", state.content.site.contact_email))
                && body.contains("class=\"message-email\""),
            shows_email
        );
    }
}

#[tokio::test]
async fn post_to_pages_is_rejected_not_500() {
    let res = app(test_state())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/en/team")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), 405);
}

#[tokio::test]
async fn site_default_lang_drives_root_404_and_x_default() {
    let mut state = test_state();
    std::sync::Arc::get_mut(&mut state.content)
        .expect("fresh state owns its content")
        .site
        .default_lang = "en".into();

    let (status, headers, _) = get(app(state.clone()), "/").await;
    assert_eq!(status, 302);
    assert_eq!(headers["location"], "/en/");
    let (_, headers, _) = get_with(app(state.clone()), "/", &[("accept-language", "de-DE")]).await;
    assert_eq!(headers["location"], "/en/");
    let (_, headers, _) = get_with(app(state.clone()), "/", &[("accept-language", "fr")]).await;
    assert_eq!(headers["location"], "/fr/");

    let (status, _, body) = get(app(state.clone()), "/xx/team").await;
    assert_eq!(status, 404);
    assert!(body.contains("<html lang=\"en\">"));

    let base = state.config.base_url.clone();
    let (_, _, body) = get(app(state.clone()), "/fr/sponsors").await;
    assert!(body.contains(&format!(
        "rel=\"alternate\" hreflang=\"x-default\" href=\"{base}/en/sponsors\""
    )));
    let (_, _, sitemap) = get(app(state), "/sitemap.xml").await;
    assert!(sitemap.contains(&format!("hreflang=\"x-default\" href=\"{base}/en/team\"")));
}

#[tokio::test]
async fn no_page_has_inline_script_or_style_in_either_language() {
    fn assert_no_inline(label: &str, headers: &axum::http::HeaderMap, body: &str) {
        assert_eq!(headers["content-security-policy"], CSP, "{label}");
        let lower = body.to_ascii_lowercase();
        assert!(!lower.contains("<script"), "{label}: <script>");
        assert!(!lower.contains("<style"), "{label}: <style>");
        assert!(!lower.contains("style="), "{label}: inline style attribute");
        assert!(!lower.contains("javascript:"), "{label}: javascript: URL");
        for handler in [" onclick=", " onload=", " onerror=", " onsubmit="] {
            assert!(!lower.contains(handler), "{label}: {handler}");
        }
    }

    let state = test_state();
    let paths = [
        "/fr/",
        "/en/",
        "/fr/team",
        "/en/team",
        "/fr/sponsors",
        "/en/sponsors",
        "/fr/sponsors/thanks",
        "/en/sponsors/thanks",
        "/fr/does-not-exist",
        "/en/does-not-exist",
    ];
    for path in paths {
        let (status, headers, body) = get(app(state.clone()), path).await;
        assert!(status == 200 || status == 404, "{path}: {status}");
        assert_no_inline(path, &headers, &body);
    }

    // Also verify 422, 503, and 429 responses in both languages.
    for lang in ["fr", "en"] {
        let mailer = Arc::new(RecordingMailer::default());
        let state = test_state_with(mailer.clone());
        let post_uri = format!("/{lang}/sponsors/contact");

        // 422 validation error
        let tok = sign_token(&state.config.form_secret, now_unix() - 10);
        let mut invalid = valid_fields(&tok);
        invalid.iter_mut().find(|(k, _)| *k == "email").unwrap().1 = String::new();
        let refs: Vec<(&str, &str)> = invalid.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let (status, headers, body) = post_form(app(state.clone()), &post_uri, &refs, None).await;
        assert_eq!(status, 422, "{lang} 422");
        assert_no_inline(&format!("{lang} 422"), &headers, &body);

        // 503 send failure
        mailer.fail.store(true, Ordering::SeqCst);
        let tok = sign_token(&state.config.form_secret, now_unix() - 10);
        let fields = valid_fields(&tok);
        let refs: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let (status, headers, body) = post_form(app(state.clone()), &post_uri, &refs, None).await;
        assert_eq!(status, 503, "{lang} 503");
        assert_no_inline(&format!("{lang} 503"), &headers, &body);
        mailer.fail.store(false, Ordering::SeqCst);

        // 429 rate limited
        for _ in 0..state.config.rate_limit_per_hour {
            let tok = sign_token(&state.config.form_secret, now_unix() - 10);
            let fields = valid_fields(&tok);
            let refs: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
            let (status, _, _) = post_form(app(state.clone()), &post_uri, &refs, None).await;
            assert_eq!(status, 303);
        }
        let tok = sign_token(&state.config.form_secret, now_unix() - 10);
        let fields = valid_fields(&tok);
        let refs: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let (status, headers, body) = post_form(app(state.clone()), &post_uri, &refs, None).await;
        assert_eq!(status, 429, "{lang} 429");
        assert_no_inline(&format!("{lang} 429"), &headers, &body);
    }
}

#[tokio::test]
async fn static_path_traversal_is_blocked() {
    let state = test_state();
    for path in ["/static/../Cargo.toml", "/static/%2e%2e/content/site.toml"] {
        let (status, _, body) = get(app(state.clone()), path).await;
        assert!(
            status == 404 || status == 400,
            "{path}: expected 404 or 400, got {status}"
        );
        assert!(!body.contains("[package]"), "{path}: leaked Cargo.toml");
        assert!(!body.contains("team_number"), "{path}: leaked site.toml");
    }
}

#[tokio::test]
async fn head_requests_and_gzip_compression_work() {
    let state = test_state();
    let res = app(state.clone())
        .oneshot(
            Request::builder()
                .method("HEAD")
                .uri("/fr/")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), 200);

    let (status, headers, _) = get_with(app(state), "/fr/", &[("accept-encoding", "gzip")]).await;
    assert_eq!(status, 200);
    assert_eq!(headers["content-encoding"], "gzip");
}

#[tokio::test]
async fn error_and_thanks_pages_never_mark_nav_aria_current_or_emit_og_tags() {
    let state = test_state();
    for kind in [
        MessageKind::NotFound,
        MessageKind::RateLimited,
        MessageKind::SendFailed,
    ] {
        for lang in Lang::ALL {
            let res = message_page(&state, lang, kind);
            assert_eq!(
                res.headers()
                    .get("cache-control")
                    .and_then(|v| v.to_str().ok()),
                Some("no-store"),
                "{kind:?} {lang:?} must set Cache-Control: no-store"
            );
            let bytes = res.into_body().collect().await.unwrap().to_bytes();
            let body = String::from_utf8(bytes.to_vec()).unwrap();
            assert!(
                !body.contains("aria-current=\"page\""),
                "{kind:?} {lang:?} must not mark any nav item as current"
            );
            assert!(
                !body.contains("property=\"og:url\""),
                "{kind:?} {lang:?} must not emit og:url"
            );
        }
    }

    let (status, _, body) = get(app(state), "/fr/sponsors/thanks").await;
    assert_eq!(status, 200);
    assert!(
        !body.contains("aria-current=\"page\""),
        "thanks page must not mark any nav item as current"
    );
    assert!(
        !body.contains("property=\"og:url\""),
        "thanks page must not emit og:url"
    );
}

#[tokio::test]
async fn indexable_pages_include_og_locale_alternate() {
    let state = test_state();
    let (status, _, fr_body) = get(app(state.clone()), "/fr/").await;
    assert_eq!(status, 200);
    assert!(
        fr_body.contains("<meta property=\"og:locale:alternate\" content=\"en_US\">"),
        "French home must include en_US og:locale:alternate"
    );

    let (status, _, en_body) = get(app(state), "/en/").await;
    assert_eq!(status, 200);
    assert!(
        en_body.contains("<meta property=\"og:locale:alternate\" content=\"fr_MA\">"),
        "English home must include fr_MA og:locale:alternate"
    );
}

#[tokio::test]
async fn error_summary_includes_field_labels_heading_and_title_prefix() {
    let state = test_state();
    let token = sign_token(&state.config.form_secret, now_unix() - 10);
    let fields = [
        ("name", ""),
        ("organisation", ""),
        ("email", ""),
        ("phone", ""),
        ("interest", ""),
        ("message", ""),
        ("extra_info", ""),
        ("token", token.as_str()),
    ];
    let (status, _, body) = post_form(app(state), "/en/sponsors/contact", &fields, None).await;
    assert_eq!(status, 422);
    assert!(
        body.contains("<title>Error: "),
        "title must have Error: prefix"
    );
    assert!(
        body.contains("<h3 id=\"error-summary-title\">"),
        "error summary must use h3 heading"
    );
    assert!(
        body.contains("aria-labelledby=\"error-summary-title\""),
        "error summary must be labelled by its heading"
    );
    for (id, label) in [
        ("name", "Your name:"),
        ("organisation", "Organisation:"),
        ("email", "Email address:"),
        ("interest", "I am interested in:"),
        ("message", "Message:"),
    ] {
        let needle = format!("<a href=\"#{id}\">{label} ");
        assert!(
            body.contains(&needle),
            "error summary missing link for {id}: expected {needle:?}"
        );
    }
}

#[tokio::test]
async fn contact_form_has_empty_select_option_minlength_and_safe_honeypot() {
    let (_, _, body) = get(app(test_state()), "/en/sponsors").await;
    assert!(
        body.contains("<option value=\"\""),
        "interest select must have empty placeholder option"
    );
    assert!(
        body.contains("minlength=\"20\""),
        "message textarea must have minlength=20"
    );
    assert!(
        body.contains("name=\"extra_info\""),
        "honeypot must use extra_info"
    );
    assert!(
        body.contains("autocomplete=\"one-time-code\""),
        "honeypot must use autocomplete=one-time-code"
    );
    assert!(
        body.contains("Leave this blank"),
        "honeypot must use localized label"
    );
    assert!(
        !body.contains("name=\"website\""),
        "honeypot must not use name=website"
    );
}

#[tokio::test]
async fn external_links_have_noreferrer_and_brochure_has_download() {
    let state = test_state();
    for (path, hint, brochure_file) in [
        ("/en/", "opens in a new tab", None),
        ("/fr/", "ouvre dans un nouvel onglet", None),
        (
            "/en/sponsors",
            "opens in a new tab",
            Some("/static/docs/sponsorship-en.pdf"),
        ),
        (
            "/fr/sponsors",
            "ouvre dans un nouvel onglet",
            Some("/static/docs/sponsorship-fr.pdf"),
        ),
    ] {
        let (status, _, body) = get(app(state.clone()), path).await;
        assert_eq!(status, 200, "{path}");
        assert!(
            !body.contains("rel=\"noopener\""),
            "{path}: target=_blank links must include noreferrer"
        );
        assert!(
            body.contains("rel=\"noopener noreferrer\""),
            "{path}: expected rel=\"noopener noreferrer\""
        );
        assert!(
            body.contains(&format!("<span class=\"sr-only\"> ({hint})</span>")),
            "{path}: missing new-tab screen-reader hint"
        );
        if let Some(brochure) = brochure_file {
            assert!(
                body.contains(&format!("href=\"{brochure}\" download")),
                "{path}: brochure link must have download attribute"
            );
        }
    }
}

#[tokio::test]
async fn home_and_footer_show_cas_affiliation_and_hero_stats() {
    let state = test_state();
    for path in ["/fr/", "/en/"] {
        let (status, _, body) = get(app(state.clone()), path).await;
        assert_eq!(status, 200, "{path}");
        assert!(
            body.contains("Casablanca American School"),
            "{path}: expected Casablanca American School affiliation"
        );
        assert!(
            body.contains("class=\"hero-stats\""),
            "{path}: expected hero stats strip"
        );
        assert_eq!(
            body.matches("class=\"hero-stat\"").count(),
            4,
            "{path}: expected 4 hero stat items"
        );
        assert!(
            body.contains("class=\"hero-backdrop\""),
            "{path}: expected animated zellige hero backdrop"
        );
        for cls in [
            "class=\"frc-robot\"",
            "bot-chassis",
            "bot-bumpers",
            "bot-elevator",
            "bot-arm",
            "bot-intake",
            "bot-callouts",
        ] {
            assert!(body.contains(cls), "{path}: expected robot SVG part {cls}");
        }
    }
}
