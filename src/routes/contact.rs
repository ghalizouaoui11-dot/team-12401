//! `POST /{lang}/sponsors/contact`: spam checks, validation, delivery.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Instant;

use axum::Form;
use axum::extract::connect_info::ConnectInfo;
use axum::extract::rejection::FormRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};

use crate::form::{ContactForm, Field, FormError, ValidContact, validate};
use crate::lang::Lang;
use crate::mailer::ContactEmail;
use crate::spam::{TokenCheck, check_token, client_ip, sign_token};
use crate::state::AppState;
use crate::views::{FormView, MessageKind, message_page, now_unix, sponsors_page};

pub fn no_store(mut res: Response) -> Response {
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

/// Re-render the form with `errors`, the typed input and a fresh token (422, never cached).
fn rerender(
    state: &AppState,
    lang: Lang,
    form: ContactForm,
    errors: BTreeMap<Field, FormError>,
    banner: Option<&str>,
) -> Response {
    let t = &state.content.strings(lang).errors;
    let view = FormView {
        values: form,
        errors: errors.into_iter().map(|(f, e)| (f, e.message(t))).collect(),
        banner,
        // Back-dated by the minimum fill time: the sender already filled the form once,
        // so a prompt corrected resubmission must not be dropped as "too fast".
        token: sign_token(
            &state.config.form_secret,
            now_unix().saturating_sub(state.config.min_fill_secs),
        ),
    };
    no_store(sponsors_page(
        state,
        lang,
        view,
        StatusCode::UNPROCESSABLE_ENTITY,
    ))
}

fn thanks_redirect(lang: Lang) -> Response {
    Redirect::to(&format!("/{}/sponsors/thanks", lang.code())).into_response()
}

pub async fn submit(
    State(state): State<AppState>,
    Path(lang): Path<String>,
    peer: Option<axum::Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    form: Result<Form<ContactForm>, FormRejection>,
) -> Response {
    let Some(lang) = Lang::from_code(&lang) else {
        return super::pages::not_found_default(&state);
    };
    let Form(form) = match form {
        Ok(f) => f,
        Err(rejection) => return rejection.into_response(),
    };
    let config = &state.config;

    // The client address is only needed for the rate limit (checked just before delivery)
    // and for logging. An unknown address shares one bucket (fail closed).
    let peer_ip = peer.map(|axum::Extension(ConnectInfo(addr))| addr.ip());
    let ip = client_ip(&headers, peer_ip, config.trust_proxy_headers).unwrap_or_else(|| {
        tracing::warn!("cannot determine client address; using the shared rate-limit bucket");
        IpAddr::V4(Ipv4Addr::UNSPECIFIED)
    });

    // 1. Honeypot: bots fill it, people never see it.
    if !form.extra_info.trim().is_empty() {
        tracing::info!(%ip, reason = "honeypot", "contact form dropped");
        return thanks_redirect(lang);
    }

    // 2. Signed time token.
    let nonce = match check_token(
        &config.form_secret,
        &form.token,
        now_unix(),
        config.min_fill_secs,
    ) {
        TokenCheck::Ok(nonce) => nonce,
        TokenCheck::Invalid => {
            tracing::info!(%ip, reason = "invalid_token", "contact form re-shown");
            let banner = state.content.strings(lang).errors.too_fast.as_str();
            return rerender(&state, lang, form, BTreeMap::new(), Some(banner));
        }
        TokenCheck::TooFast | TokenCheck::ClockSkew => {
            tracing::info!(%ip, reason = "too_fast", "contact form re-shown");
            let banner = state.content.strings(lang).errors.too_fast.as_str();
            return rerender(&state, lang, form, BTreeMap::new(), Some(banner));
        }
        TokenCheck::Expired => {
            tracing::info!(%ip, reason = "expired_token", "contact form re-shown");
            let banner = state.content.strings(lang).errors.expired.as_str();
            return rerender(&state, lang, form, BTreeMap::new(), Some(banner));
        }
    };

    // 3. Validation (includes lettre::Address check for Reply-To).
    let tier_ids: Vec<&str> = state
        .content
        .sponsors
        .tiers
        .iter()
        .map(|t| t.id.as_str())
        .collect();
    let valid = match validate(&form, &tier_ids) {
        Ok(v) => v,
        Err(errors) => return rerender(&state, lang, form, errors, None),
    };

    // 4. Rate limit. Only submissions that would be delivered use up allowance, so spam
    //    drops and validation errors never lock a real sender out.
    let now = Instant::now();
    if let Err(retry_after) = state.limiter.check(ip, now) {
        tracing::info!(%ip, reason = "rate_limited", "contact form rejected");
        let mut res = no_store(message_page(&state, lang, MessageKind::RateLimited));
        if let Ok(val) = HeaderValue::from_str(&retry_after.to_string()) {
            res.headers_mut().insert(header::RETRY_AFTER, val);
        }
        return res;
    }

    // 5. Single-use token replay protection.
    if !state.spent_tokens.mark_if_unused(&nonce, now) {
        state.limiter.release(ip, now);
        tracing::info!(%ip, reason = "replayed_token", "contact form re-shown");
        let banner = state.content.strings(lang).errors.expired.as_str();
        return rerender(&state, lang, form, BTreeMap::new(), Some(banner));
    }

    // 6. Deliver.
    let label = interest_label(&state, &valid, lang);
    let email = ContactEmail::build(&valid, &label, lang, config, &state.content.site);
    match state.mailer.send(email).await {
        Ok(()) => thanks_redirect(lang),
        Err(err) => {
            state.limiter.release(ip, now);
            tracing::error!(%ip, error = %err, "contact email could not be sent");
            no_store(message_page(&state, lang, MessageKind::SendFailed))
        }
    }
}

fn interest_label(state: &AppState, valid: &ValidContact, lang: Lang) -> String {
    state
        .content
        .sponsors
        .tiers
        .iter()
        .find(|t| t.id == valid.interest)
        .map(|t| t.name(lang).to_owned())
        .unwrap_or_else(|| state.content.strings(lang).form.interest_other.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::validate;
    use crate::state::test_state;
    use axum::body::to_bytes;

    fn valid(interest: &str) -> ValidContact {
        let form = ContactForm {
            name: "Ana".into(),
            organisation: "Atlas".into(),
            email: "ana@example.ma".into(),
            interest: interest.into(),
            message: "We would love to support the team this season.".into(),
            ..ContactForm::default()
        };
        validate(&form, &["bronze", "silver", "gold", "title"]).expect("valid")
    }

    #[test]
    fn interest_label_uses_the_tier_name_in_the_requested_language() {
        let state = test_state();
        let gold = state
            .content
            .sponsors
            .tiers
            .iter()
            .find(|t| t.id == "gold")
            .unwrap();
        assert_eq!(
            interest_label(&state, &valid("gold"), Lang::En),
            gold.name_en
        );
        assert_eq!(
            interest_label(&state, &valid("gold"), Lang::Fr),
            gold.name_fr
        );
    }

    #[test]
    fn interest_label_for_other_is_the_localised_other_string() {
        let state = test_state();
        assert_eq!(
            interest_label(&state, &valid("other"), Lang::Fr),
            state.content.fr.form.interest_other
        );
        assert_eq!(
            interest_label(&state, &valid("other"), Lang::En),
            state.content.en.form.interest_other
        );
    }

    #[test]
    fn no_store_sets_cache_control() {
        let res = no_store(StatusCode::OK.into_response());
        assert_eq!(res.headers()[header::CACHE_CONTROL], "no-store");
    }

    #[tokio::test]
    async fn rerender_is_422_no_store_and_keeps_input() {
        let state = test_state();
        let form = ContactForm {
            name: "Distinct Name".into(),
            ..ContactForm::default()
        };
        let errors = BTreeMap::from([(Field::Email, FormError::Required)]);
        let res = rerender(&state, Lang::En, form, errors, None);
        assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(res.headers()[header::CACHE_CONTROL], "no-store");
        let body =
            String::from_utf8(to_bytes(res.into_body(), 1 << 20).await.unwrap().to_vec()).unwrap();
        assert!(body.contains("Distinct Name"));
        assert!(body.contains(&state.content.en.errors.required));
    }

    #[tokio::test]
    async fn rerender_backdates_the_token_by_min_fill_secs() {
        let mut state = test_state();
        let mut config = (*state.config).clone();
        config.min_fill_secs = 30;
        state.config = std::sync::Arc::new(config);
        let before = now_unix();
        let res = rerender(
            &state,
            Lang::En,
            ContactForm::default(),
            BTreeMap::new(),
            None,
        );
        let after = now_unix();
        let body =
            String::from_utf8(to_bytes(res.into_body(), 1 << 20).await.unwrap().to_vec()).unwrap();
        let marker = "name=\"token\" value=\"";
        let start = body.find(marker).unwrap() + marker.len();
        let token = &body[start..start + body[start..].find('"').unwrap()];
        let issued: u64 = token.split_once('.').unwrap().0.parse().unwrap();
        assert!((before - 30..=after - 30).contains(&issued), "{issued}");
        // ...so the corrected resubmission passes the minimum-fill check right away.
        assert!(matches!(
            check_token(&state.config.form_secret, token, after, 30),
            TokenCheck::Ok(_)
        ));
    }
}
