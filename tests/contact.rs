mod common;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use common::{get, post_form, post_form_from, post_form_no_peer, test_state_with, valid_fields};
use team12401::mailer::RecordingMailer;
use team12401::spam::sign_token;
use team12401::views::now_unix;
use team12401::{AppState, app};

const POST: &str = "/en/sponsors/contact";

fn setup() -> (AppState, Arc<RecordingMailer>) {
    let mailer = Arc::new(RecordingMailer::default());
    (test_state_with(mailer.clone()), mailer)
}

fn token(state: &AppState) -> String {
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

fn sent_count(m: &RecordingMailer) -> usize {
    m.sent.lock().unwrap().len()
}

async fn post(
    state: &AppState,
    fields: &[(&'static str, String)],
    xff: Option<&str>,
) -> (axum::http::StatusCode, axum::http::HeaderMap, String) {
    post_form(app(state.clone()), POST, &as_refs(fields), xff).await
}

#[tokio::test]
async fn valid_submission_sends_and_redirects() {
    let (state, mailer) = setup();
    let fields = valid_fields(&token(&state));
    let (status, headers, _) = post(&state, &fields, None).await;
    assert_eq!(status, 303);
    assert_eq!(headers["location"], "/en/sponsors/thanks");
    let sent = mailer.sent.lock().unwrap();
    assert_eq!(sent.len(), 1);
    let mail = &sent[0];
    assert_eq!(mail.reply_to, "helene@example.ma");
    assert_eq!(mail.to, state.config.contact_to);
    assert_eq!(mail.from, state.config.contact_from);
    let gold = state
        .content
        .sponsors
        .tiers
        .iter()
        .find(|t| t.id == "gold")
        .unwrap()
        .name_en
        .clone();
    assert!(mail.subject.contains("Atlas Robotics"), "{}", mail.subject);
    assert!(mail.subject.contains(&gold), "{}", mail.subject);
}

#[tokio::test]
async fn email_preserves_unicode() {
    let (state, mailer) = setup();
    let mut fields = valid_fields(&token(&state));
    set(&mut fields, "organisation", "Société Générale");
    set(&mut fields, "name", "Hélène Aït-Benali محمد");
    let (status, _, _) = post(&state, &fields, None).await;
    assert_eq!(status, 303);
    let sent = mailer.sent.lock().unwrap();
    assert!(sent[0].subject.contains("Société Générale"));
    assert!(sent[0].body.contains("Organisation: Société Générale"));
    assert!(sent[0].body.contains("Name: Hélène Aït-Benali محمد"));
}

#[tokio::test]
async fn invalid_submission_rerenders_with_errors() {
    let (state, mailer) = setup();
    let mut fields = valid_fields(&token(&state));
    set(&mut fields, "email", "");
    set(&mut fields, "organisation", "Société <Générale>");
    let (status, headers, body) = post_form(
        app(state.clone()),
        "/fr/sponsors/contact",
        &as_refs(&fields),
        None,
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(headers["cache-control"], "no-store");
    assert!(body.contains(&state.content.fr.errors.required));
    assert!(body.contains("aria-invalid=\"true\""));
    assert!(body.contains("Société &#60;Générale&#62;"), "input kept");
    assert!(body.contains("name=\"token\" value=\""));
    assert_eq!(sent_count(&mailer), 0);
}

#[tokio::test]
async fn unparseable_reply_to_is_field_error() {
    let (state, mailer) = setup();
    let mut fields = valid_fields(&token(&state));
    set(&mut fields, "email", "a<b@c.ma");
    let (status, _, body) = post(&state, &fields, None).await;
    assert_eq!(status, 422);
    assert!(body.contains(&state.content.en.errors.invalid_email));
    assert_eq!(sent_count(&mailer), 0);
}

#[tokio::test]
async fn honeypot_pretends_success() {
    let (state, mailer) = setup();
    let mut fields = valid_fields(&token(&state));
    set(&mut fields, "extra_info", "http://spam");
    let (status, headers, _) = post(&state, &fields, None).await;
    assert_eq!(status, 303);
    assert_eq!(headers["location"], "/en/sponsors/thanks");
    assert_eq!(sent_count(&mailer), 0);
}

#[tokio::test]
async fn bad_token_pretends_success() {
    let (state, mailer) = setup();
    let fields = valid_fields("garbage");
    let (status, headers, _) = post(&state, &fields, None).await;
    assert_eq!(status, 303);
    assert_eq!(headers["location"], "/en/sponsors/thanks");
    assert_eq!(sent_count(&mailer), 0);
}

#[tokio::test]
async fn too_fast_submission_pretends_success() {
    let (mut state, mailer) = setup();
    let mut config = (*state.config).clone();
    config.min_fill_secs = 3;
    state.config = Arc::new(config);
    let fields = valid_fields(&sign_token(&state.config.form_secret, now_unix()));
    let (status, _, _) = post(&state, &fields, None).await;
    assert_eq!(status, 303);
    assert_eq!(sent_count(&mailer), 0);
}

#[tokio::test]
async fn expired_token_shows_banner_keeps_input() {
    let (state, mailer) = setup();
    let old = sign_token(&state.config.form_secret, now_unix() - 2 * 86_400);
    let mut fields = valid_fields(&old);
    set(
        &mut fields,
        "message",
        "A distinctive typed message for the team.",
    );
    let (status, headers, body) = post(&state, &fields, None).await;
    assert_eq!(status, 422);
    assert_eq!(headers["cache-control"], "no-store");
    assert!(body.contains(&state.content.en.errors.expired));
    assert!(
        !state
            .content
            .en
            .errors
            .expired
            .to_lowercase()
            .contains("reload")
    );
    assert!(
        !state
            .content
            .fr
            .errors
            .expired
            .to_lowercase()
            .contains("recharg")
    );
    assert!(body.contains("A distinctive typed message for the team."));
    assert_eq!(sent_count(&mailer), 0);
}

fn token_in(body: &str) -> String {
    let marker = "name=\"token\" value=\"";
    let start = body.find(marker).expect("token field") + marker.len();
    body[start..body[start..].find('"').unwrap() + start].to_owned()
}

#[tokio::test]
async fn corrected_resubmission_right_after_422_is_delivered() {
    let (mut state, mailer) = setup();
    let mut config = (*state.config).clone();
    config.min_fill_secs = 3;
    state.config = Arc::new(config);
    let mut fields = valid_fields(&token(&state));
    set(&mut fields, "email", "");
    let (status, _, body) = post(&state, &fields, None).await;
    assert_eq!(status, 422);
    assert_eq!(sent_count(&mailer), 0);

    // The sender fixes the email and presses Send again immediately.
    let mut fixed = valid_fields(&token_in(&body));
    set(&mut fixed, "email", "helene@example.ma");
    let (status, headers, _) = post(&state, &fixed, None).await;
    assert_eq!(status, 303);
    assert_eq!(headers["location"], "/en/sponsors/thanks");
    assert_eq!(sent_count(&mailer), 1);
}

#[tokio::test]
async fn get_on_contact_url_redirects_to_the_form() {
    let (state, _) = setup();
    let (status, headers, _) = get(app(state.clone()), "/en/sponsors/contact").await;
    assert_eq!(status, 303);
    assert_eq!(headers["location"], "/en/sponsors#contact");
    let (status, headers, _) = get(app(state.clone()), "/fr/sponsors/contact").await;
    assert_eq!(status, 303);
    assert_eq!(headers["location"], "/fr/sponsors#contact");
    let (status, _, body) = get(app(state), "/xx/sponsors/contact").await;
    assert_eq!(status, 404);
    assert!(body.contains("<html lang=\"fr\">"));
}

#[tokio::test]
async fn invalid_and_spam_posts_do_not_consume_rate_limit() {
    let (state, mailer) = setup();
    let good = valid_fields(&token(&state));
    let mut spam = good.clone();
    set(&mut spam, "extra_info", "http://spam");
    let mut invalid = good.clone();
    set(&mut invalid, "email", "");
    for _ in 0..3 {
        assert_eq!(post(&state, &spam, None).await.0, 303);
        assert_eq!(post(&state, &invalid, None).await.0, 422);
    }
    assert_eq!(sent_count(&mailer), 0);
    let (status, _, _) = post(&state, &good, None).await;
    assert_eq!(status, 303);
    assert_eq!(sent_count(&mailer), 1);
}

#[tokio::test]
async fn sixth_post_in_hour_is_rate_limited() {
    let (state, _) = setup();
    let fields = valid_fields(&token(&state));
    for i in 0..5 {
        let (status, _, _) = post(&state, &fields, None).await;
        assert_eq!(status, 303, "post {i}");
    }
    let (status, _, body) = post(&state, &fields, None).await;
    assert_eq!(status, 429);
    assert!(body.contains("class=\"message-email\""), "in-body email");
    assert!(body.contains(&format!("mailto:{}", state.content.site.contact_email)));
}

#[tokio::test]
async fn trusted_proxy_rate_limits_per_forwarded_ip() {
    let (mut state, _) = setup();
    let mut config = (*state.config).clone();
    config.trust_proxy_headers = true;
    state.config = Arc::new(config);
    let fields = valid_fields(&token(&state));
    for _ in 0..5 {
        let (status, _, _) = post(&state, &fields, Some("1.1.1.1")).await;
        assert_eq!(status, 303);
    }
    let (status, _, _) = post(&state, &fields, Some("1.1.1.1")).await;
    assert_eq!(status, 429);
    let (status, _, _) = post(&state, &fields, Some("2.2.2.2")).await;
    assert_eq!(status, 303);
}

#[tokio::test]
async fn send_failure_shows_fallback_email() {
    let (state, mailer) = setup();
    mailer.fail.store(true, Ordering::SeqCst);
    let fields = valid_fields(&token(&state));
    let (status, _, body) = post(&state, &fields, None).await;
    assert_eq!(status, 503);
    assert!(body.contains("class=\"message-email\""), "in-body email");
    assert!(body.contains(&format!("mailto:{}", state.content.site.contact_email)));
}

#[tokio::test]
async fn sponsors_get_includes_fresh_token() {
    let (state, _) = setup();
    let (status, headers, body) = get(app(state), "/en/sponsors").await;
    assert_eq!(status, 200);
    assert_eq!(headers["cache-control"], "no-store");
    let marker = "name=\"token\" value=\"";
    let start = body.find(marker).expect("token field") + marker.len();
    let value = &body[start..body[start..].find('"').unwrap() + start];
    let parts: Vec<&str> = value.split('.').collect();
    assert_eq!(parts.len(), 3, "issued.nonce.sig");
    let (digits, nonce, hex) = (parts[0], parts[1], parts[2]);
    assert!(!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()));
    assert_eq!(nonce.len(), 32);
    assert!(nonce.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(hex.len(), 64);
    assert!(hex.chars().all(|c| c.is_ascii_hexdigit()));
}

#[tokio::test]
async fn unknown_peer_address_shares_one_fail_closed_bucket() {
    let (state, mailer) = setup();
    let fields = valid_fields(&token(&state));
    let refs = as_refs(&fields);
    // No ConnectInfo at all: every such request lands in the 0.0.0.0 bucket.
    for i in 0..5 {
        let (status, _, _) = post_form_no_peer(app(state.clone()), POST, &refs).await;
        assert_eq!(status, 303, "post {i}");
    }
    let (status, _, _) = post_form_no_peer(app(state.clone()), POST, &refs).await;
    assert_eq!(status, 429, "the shared bucket is exhausted");
    assert_eq!(sent_count(&mailer), 5);
    // A visitor whose address is known is not affected by the shared bucket.
    let (status, _, _) = post(&state, &fields, None).await;
    assert_eq!(status, 303);
    assert_eq!(sent_count(&mailer), 6);
}

#[tokio::test]
async fn each_known_peer_address_has_its_own_rate_limit_bucket() {
    let (state, mailer) = setup();
    let fields = valid_fields(&token(&state));
    let refs = as_refs(&fields);
    let a = std::net::SocketAddr::from(([10, 0, 0, 1], 1111));
    let b = std::net::SocketAddr::from(([10, 0, 0, 2], 2222));
    for _ in 0..5 {
        assert_eq!(
            post_form_from(app(state.clone()), POST, &refs, a).await.0,
            303
        );
    }
    assert_eq!(
        post_form_from(app(state.clone()), POST, &refs, a).await.0,
        429
    );
    assert_eq!(
        post_form_from(app(state.clone()), POST, &refs, b).await.0,
        303
    );
    assert_eq!(sent_count(&mailer), 6);
}
