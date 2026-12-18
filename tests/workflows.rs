//! End-to-end user journeys through the real router. Each test is a realistic sequence of
//! requests; links, tokens and tier options are read from the rendered HTML, not hard-coded.

mod common;

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

use common::{
    canonical, css_urls, get, get_with, internal_links, lang_switch_href, og_image_path, post_form,
    select_options, test_state, test_state_with, token_in, valid_fields,
};
use team12401::mailer::RecordingMailer;
use team12401::spam::sign_token;
use team12401::views::now_unix;
use team12401::{AppState, app};

const CONTENT_PAGES: [&str; 8] = [
    "/fr/",
    "/en/",
    "/fr/team",
    "/en/team",
    "/fr/sponsors",
    "/en/sponsors",
    "/fr/sponsors/thanks",
    "/en/sponsors/thanks",
];

fn setup() -> (AppState, Arc<RecordingMailer>) {
    let mailer = Arc::new(RecordingMailer::default());
    (test_state_with(mailer.clone()), mailer)
}

/// A token that is old enough to pass the minimum-fill check, as if the visitor took a while.
fn aged_token(state: &AppState) -> String {
    sign_token(&state.config.form_secret, now_unix() - 10)
}

fn as_refs<'a>(fields: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
    fields.iter().map(|(k, v)| (*k, v.as_str())).collect()
}

fn set(fields: &mut [(&'static str, String)], key: &str, value: &str) {
    for (k, v) in fields.iter_mut() {
        if *k == key {
            *v = value.to_owned();
        }
    }
}

fn sent(mailer: &RecordingMailer) -> usize {
    mailer.sent.lock().unwrap().len()
}

#[tokio::test]
async fn french_visitor_lands_on_french_site_and_every_nav_link_works() {
    let state = test_state();
    let (status, headers, _) = get_with(
        app(state.clone()),
        "/",
        &[("accept-language", "fr-MA,fr;q=0.9,en;q=0.5")],
    )
    .await;
    assert_eq!(status, 302);
    let home = headers["location"].to_str().unwrap().to_owned();
    assert_eq!(home, "/fr/");

    let (status, _, body) = get(app(state.clone()), &home).await;
    assert_eq!(status, 200);
    assert!(body.contains("<html lang=\"fr\">"));

    // Follow the French navigation found in the HTML.
    let nav: Vec<String> = internal_links(&body)
        .into_iter()
        .filter(|l| l.starts_with("/fr/"))
        .collect();
    assert!(nav.contains(&"/fr/team".to_owned()), "{nav:?}");
    assert!(nav.contains(&"/fr/sponsors".to_owned()), "{nav:?}");
    for link in &nav {
        let (status, _, page) = get(app(state.clone()), link).await;
        assert_eq!(status, 200, "{link}");
        assert!(page.contains("<html lang=\"fr\">"), "{link} stays French");
    }
}

#[tokio::test]
async fn english_visitor_is_sent_to_english_and_stays_there() {
    let state = test_state();
    let (_, headers, _) =
        get_with(app(state.clone()), "/", &[("accept-language", "en-US,en")]).await;
    assert_eq!(headers["location"], "/en/");
    let (_, _, body) = get(app(state.clone()), "/en/").await;
    for link in internal_links(&body)
        .iter()
        .filter(|l| l.starts_with("/en/"))
    {
        let (status, _, page) = get(app(state.clone()), link).await;
        assert_eq!(status, 200, "{link}");
        assert!(page.contains("<html lang=\"en\">"), "{link} stays English");
    }
}

#[tokio::test]
async fn language_switch_leads_to_the_same_page_in_the_other_language_and_back() {
    let state = test_state();
    for path in CONTENT_PAGES {
        let (status, _, body) = get(app(state.clone()), path).await;
        assert_eq!(status, 200, "{path}");
        let other = lang_switch_href(&body);
        let (from, to) = if path.starts_with("/fr/") {
            ("/fr/", "/en/")
        } else {
            ("/en/", "/fr/")
        };
        assert_eq!(other, path.replacen(from, to, 1), "switch target of {path}");

        let (status, _, other_body) = get(app(state.clone()), &other).await;
        assert_eq!(status, 200, "{other}");
        assert_eq!(
            lang_switch_href(&other_body),
            path,
            "switch back from {other}"
        );
    }
}

#[tokio::test]
async fn sponsor_happy_path_from_form_to_email() {
    let (state, mailer) = setup();
    let (status, _, page) = get(app(state.clone()), "/en/sponsors").await;
    assert_eq!(status, 200);

    // Read everything the browser would read from the page.
    let rendered_token = token_in(&page);
    assert!(!rendered_token.is_empty(), "page carries a token");
    let options = select_options(&page, "interest");
    let (tier_id, tier_label) = options
        .iter()
        .find(|(value, _)| !value.is_empty() && value != "other")
        .cloned()
        .expect("at least one tier");
    assert!(options.iter().any(|(v, _)| v == "other"), "{options:?}");

    // Submit the exact token rendered on the GET page (end-to-end HMAC round-trip).
    let mut fields = valid_fields(&rendered_token);
    set(&mut fields, "interest", &tier_id);
    let (status, headers, _) = post_form(
        app(state.clone()),
        "/en/sponsors/contact",
        &as_refs(&fields),
        None,
    )
    .await;
    assert_eq!(status, 303);
    let thanks = headers["location"].to_str().unwrap().to_owned();
    assert_eq!(thanks, "/en/sponsors/thanks");

    let (status, _, body) = get(app(state.clone()), &thanks).await;
    assert_eq!(status, 200);
    assert!(body.contains("<html lang=\"en\">"));

    let sent = mailer.sent.lock().unwrap();
    assert_eq!(sent.len(), 1, "exactly one email");
    let mail = &sent[0];
    assert_eq!(mail.to, state.config.contact_to);
    assert_eq!(mail.reply_to, "helene@example.ma");
    assert!(mail.subject.contains("Atlas Robotics"), "{}", mail.subject);
    assert!(mail.subject.contains(&tier_label), "{}", mail.subject);
}

#[tokio::test]
async fn french_sponsor_submission_is_delivered_with_the_french_tier_name() {
    let (state, mailer) = setup();
    let (_, _, page) = get(app(state.clone()), "/fr/sponsors").await;
    let (tier_id, tier_label) = select_options(&page, "interest")
        .into_iter()
        .find(|(value, _)| !value.is_empty() && value != "other")
        .unwrap();
    let mut fields = valid_fields(&aged_token(&state));
    set(&mut fields, "interest", &tier_id);
    let (status, headers, _) = post_form(
        app(state.clone()),
        "/fr/sponsors/contact",
        &as_refs(&fields),
        None,
    )
    .await;
    assert_eq!(status, 303);
    assert_eq!(headers["location"], "/fr/sponsors/thanks");
    let sent = mailer.sent.lock().unwrap();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].subject.contains(&tier_label), "{}", sent[0].subject);
}

#[tokio::test]
async fn sponsor_corrects_a_mistake_and_is_delivered_once() {
    let (mut state, mailer) = setup();
    let mut config = (*state.config).clone();
    config.min_fill_secs = 3;
    state.config = Arc::new(config);

    let (status, _, page) = get(app(state.clone()), "/en/sponsors").await;
    assert_eq!(status, 200);
    assert!(!token_in(&page).is_empty());

    // First attempt: typo in the email. The form was open long enough to pass the time check.
    let mut fields = valid_fields(&aged_token(&state));
    set(&mut fields, "email", "helene-at-example");
    let (status, headers, body) = post_form(
        app(state.clone()),
        "/en/sponsors/contact",
        &as_refs(&fields),
        None,
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(headers["cache-control"], "no-store");
    assert!(body.contains("Atlas Robotics"), "typed input is kept");
    assert!(
        body.contains("helene-at-example"),
        "bad email is shown for fixing"
    );
    assert!(body.contains("aria-invalid=\"true\""));
    assert_eq!(sent(&mailer), 0);

    // Immediately resubmit the corrected form with the token from the 422 page.
    let mut fixed = valid_fields(&token_in(&body));
    set(&mut fixed, "email", "helene@example.ma");
    let (status, headers, _) = post_form(
        app(state.clone()),
        "/en/sponsors/contact",
        &as_refs(&fixed),
        None,
    )
    .await;
    assert_eq!(status, 303);
    assert_eq!(headers["location"], "/en/sponsors/thanks");
    assert_eq!(sent(&mailer), 1);
    assert_eq!(mailer.sent.lock().unwrap()[0].reply_to, "helene@example.ma");
}

#[tokio::test]
async fn bot_is_silently_dropped_and_does_not_block_a_real_sponsor_on_the_same_ip() {
    let (state, mailer) = setup();
    let limit = state.config.rate_limit_per_hour;

    // More honeypot hits than the hourly allowance: each looks like a success to the bot.
    let mut bot = valid_fields(&aged_token(&state));
    set(&mut bot, "extra_info", "http://spam.example");
    for _ in 0..=limit {
        let (status, headers, _) = post_form(
            app(state.clone()),
            "/en/sponsors/contact",
            &as_refs(&bot),
            None,
        )
        .await;
        assert_eq!(status, 303);
        assert_eq!(headers["location"], "/en/sponsors/thanks");
    }
    let (status, _, _) = get(app(state.clone()), "/en/sponsors/thanks").await;
    assert_eq!(status, 200);
    assert_eq!(sent(&mailer), 0, "nothing delivered for the bot");

    // The real sponsor behind the same address still gets through.
    let real = valid_fields(&aged_token(&state));
    let (status, _, _) = post_form(
        app(state.clone()),
        "/en/sponsors/contact",
        &as_refs(&real),
        None,
    )
    .await;
    assert_eq!(status, 303);
    assert_eq!(sent(&mailer), 1);
}

#[tokio::test]
async fn crawling_from_both_home_pages_finds_no_broken_links() {
    let state = test_state();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut queue: VecDeque<String> = VecDeque::from(["/fr/".to_owned(), "/en/".to_owned()]);
    let mut pdfs = Vec::new();

    while let Some(path) = queue.pop_front() {
        if !seen.insert(path.clone()) {
            continue;
        }
        assert!(seen.len() <= 80, "crawl is bounded; runaway link set?");
        let (status, headers, body) = get(app(state.clone()), &path).await;
        assert_eq!(status, 200, "broken link: {path}");
        let content_type = headers["content-type"].to_str().unwrap().to_owned();
        if path.ends_with(".pdf") {
            pdfs.push((path.clone(), content_type));
        } else if content_type.starts_with("text/html") {
            queue.extend(
                internal_links(&body)
                    .into_iter()
                    .filter(|l| !seen.contains(l)),
            );
        }
    }

    // All three content pages and the stylesheet were reached in both languages.
    for page in [
        "/fr/",
        "/en/",
        "/fr/team",
        "/en/team",
        "/fr/sponsors",
        "/en/sponsors",
    ] {
        assert!(seen.contains(page), "{page} not reached; got {seen:?}");
    }
    assert!(seen.iter().any(|p| p.starts_with("/static/css/site.css")));
    assert!(seen.iter().any(|p| p.starts_with("/static/img/")));

    // Both brochures are linked and served as PDFs.
    assert_eq!(pdfs.len(), 2, "{pdfs:?}");
    for (path, content_type) in pdfs {
        assert_eq!(content_type, "application/pdf", "{path}");
    }

    // Stylesheet url(...) assets (all 6 woff2 fonts + pattern.svg) resolve cleanly.
    let (status, _, css) = get(app(state.clone()), "/static/css/site.css").await;
    assert_eq!(status, 200);
    let css_assets = css_urls(&css);
    assert_eq!(
        css_assets.iter().filter(|u| u.ends_with(".woff2")).count(),
        6,
        "expected 6 woff2 font assets in site.css, got {css_assets:?}"
    );
    assert!(
        css_assets.iter().any(|u| u.ends_with("/pattern.svg")),
        "expected pattern.svg in site.css, got {css_assets:?}"
    );
    for asset in &css_assets {
        let (status, _, _) = get(app(state.clone()), asset).await;
        assert_eq!(status, 200, "broken CSS asset: {asset}");
    }

    // Open Graph preview image referenced in the home page resolves cleanly.
    let (status, _, home_html) = get(app(state.clone()), "/fr/").await;
    assert_eq!(status, 200);
    let og_path = og_image_path(&home_html).expect("home page must declare og:image");
    let (status, _, _) = get(app(state), &og_path).await;
    assert_eq!(status, 200, "broken og:image asset: {og_path}");
}

#[tokio::test]
async fn sitemap_urls_all_resolve_and_match_their_canonical() {
    let state = test_state();
    let base = state.config.base_url.clone();
    let (status, _, xml) = get(app(state.clone()), "/sitemap.xml").await;
    assert_eq!(status, 200);
    let locs: Vec<&str> = xml
        .lines()
        .filter_map(|l| l.strip_prefix("<loc>")?.strip_suffix("</loc>"))
        .collect();
    assert!(!locs.is_empty());
    for loc in locs {
        let path = loc.strip_prefix(base.as_str()).expect("loc uses BASE_URL");
        let (status, _, body) = get(app(state.clone()), path).await;
        assert_eq!(status, 200, "{loc}");
        assert_eq!(canonical(&body), loc, "canonical of {path}");
    }
}
