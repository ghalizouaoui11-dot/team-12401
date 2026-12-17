//! `POST /{lang}/sponsors/contact`: spam checks, validation, delivery.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Instant;

use axum::Form;
use axum::extract::connect_info::ConnectInfo;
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
    Form(form): Form<ContactForm>,
) -> Response {
    let Some(lang) = Lang::from_code(&lang) else {
        return super::pages::not_found_default(&state);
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
    if !form.website.trim().is_empty() {
        tracing::info!(%ip, reason = "honeypot", "contact form dropped");
        return thanks_redirect(lang);
    }

    // 2. Signed time token.
    match check_token(
        &config.form_secret,
        &form.token,
        now_unix(),
        config.min_fill_secs,
    ) {
        TokenCheck::Ok => {}
        TokenCheck::Invalid => {
            tracing::info!(%ip, reason = "invalid_token", "contact form dropped");
            return thanks_redirect(lang);
        }
        TokenCheck::TooFast => {
            tracing::info!(%ip, reason = "too_fast", "contact form dropped");
            return thanks_redirect(lang);
        }
        TokenCheck::Expired => {
            tracing::info!(%ip, reason = "expired_token", "contact form re-shown");
            let banner = state.content.strings(lang).errors.expired.as_str();
            return rerender(&state, lang, form, BTreeMap::new(), Some(banner));
        }
    }

    // 3. Validation, plus a check that lettre can use the address as Reply-To.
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
    if valid.email.parse::<lettre::Address>().is_err() {
        let errors = BTreeMap::from([(Field::Email, FormError::InvalidEmail)]);
        return rerender(&state, lang, form, errors, None);
    }

    // 4. Rate limit. Only submissions that would be delivered use up allowance, so spam
    //    drops and validation errors never lock a real sender out.
    if !state.limiter.check(ip, Instant::now()) {
        tracing::info!(%ip, reason = "rate_limited", "contact form rejected");
        return message_page(&state, lang, MessageKind::RateLimited);
    }

    // 5. Deliver.
    let label = interest_label(&state, &valid, lang);
    let email = ContactEmail::build(&valid, &label, lang, config, &state.content.site);
    match state.mailer.send(email).await {
        Ok(()) => thanks_redirect(lang),
        Err(err) => {
            tracing::error!(%ip, error = %err, "contact email could not be sent");
            message_page(&state, lang, MessageKind::SendFailed)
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
