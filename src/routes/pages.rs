//! HTML page routes: root redirect, the four pages and the 404 fallback.

use axum::extract::{Path, State};
use axum::http::{HeaderMap, Uri, header};
use axum::response::{IntoResponse, Redirect, Response};

use crate::lang::{Lang, negotiate};
use crate::routes::contact::no_store;
use crate::state::AppState;
use crate::views::{
    FormView, MessageKind, home_page, message_page, sponsors_page, team_page, thanks_page,
};

/// An unknown language prefix gets the French 404 page.
fn not_found_fr(state: &AppState) -> Response {
    message_page(state, Lang::Fr, MessageKind::NotFound)
}

pub async fn root(headers: HeaderMap) -> Response {
    let accept = headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok());
    let mut res = Redirect::to(&format!("/{}/", negotiate(accept).code())).into_response();
    res.headers_mut().insert(
        header::VARY,
        axum::http::HeaderValue::from_static("Accept-Language"),
    );
    res
}

pub async fn bare_lang(State(state): State<AppState>, Path(lang): Path<String>) -> Response {
    match Lang::from_code(&lang) {
        Some(lang) => Redirect::permanent(&format!("/{}/", lang.code())).into_response(),
        None => not_found_fr(&state),
    }
}

pub async fn home(State(state): State<AppState>, Path(lang): Path<String>) -> Response {
    match Lang::from_code(&lang) {
        Some(lang) => home_page(&state, lang),
        None => not_found_fr(&state),
    }
}

pub async fn team(State(state): State<AppState>, Path(lang): Path<String>) -> Response {
    match Lang::from_code(&lang) {
        Some(lang) => team_page(&state, lang),
        None => not_found_fr(&state),
    }
}

pub async fn sponsors(State(state): State<AppState>, Path(lang): Path<String>) -> Response {
    match Lang::from_code(&lang) {
        Some(lang) => no_store(sponsors_page(
            &state,
            lang,
            FormView::fresh(&state),
            axum::http::StatusCode::OK,
        )),
        None => not_found_fr(&state),
    }
}

pub async fn thanks(State(state): State<AppState>, Path(lang): Path<String>) -> Response {
    match Lang::from_code(&lang) {
        Some(lang) => thanks_page(&state, lang),
        None => not_found_fr(&state),
    }
}

/// 404 in the language of the first path segment, French by default.
pub async fn fallback(State(state): State<AppState>, uri: Uri) -> Response {
    let lang = uri
        .path()
        .trim_start_matches('/')
        .split('/')
        .next()
        .and_then(Lang::from_code)
        .unwrap_or(Lang::Fr);
    message_page(&state, lang, MessageKind::NotFound)
}
