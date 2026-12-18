//! HTML page routes: root redirect, the four pages and the 404 fallback.

use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Redirect, Response};

use crate::lang::{Lang, negotiate};
use crate::routes::contact::no_store;
use crate::state::AppState;
use crate::views::{
    FormView, MessageKind, home_page, message_page, sponsors_page, team_page, thanks_page,
};

/// An unknown language prefix gets the 404 page in the site's default language.
pub fn not_found_default(state: &AppState) -> Response {
    message_page(state, state.default_lang(), MessageKind::NotFound)
}

fn found_redirect(location: &str) -> Response {
    (
        StatusCode::FOUND,
        [(
            header::LOCATION,
            HeaderValue::from_str(location).expect("valid redirect location"),
        )],
    )
        .into_response()
}

pub async fn root(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let accept = headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok());
    let mut res = found_redirect(&format!(
        "/{}/",
        negotiate(accept, state.default_lang()).code()
    ));
    res.headers_mut()
        .insert(header::VARY, HeaderValue::from_static("Accept-Language"));
    res
}

pub async fn bare_lang(State(state): State<AppState>, Path(lang): Path<String>) -> Response {
    match Lang::from_code(&lang) {
        Some(lang) => Redirect::permanent(&format!("/{}/", lang.code())).into_response(),
        None => not_found_default(&state),
    }
}

fn trailing_slash(state: &AppState, lang: &str, suffix: &str) -> Response {
    match Lang::from_code(lang) {
        Some(lang) => Redirect::permanent(&format!("/{}/{suffix}", lang.code())).into_response(),
        None => not_found_default(state),
    }
}

pub async fn team_slash(State(state): State<AppState>, Path(lang): Path<String>) -> Response {
    trailing_slash(&state, &lang, "team")
}

pub async fn sponsors_slash(State(state): State<AppState>, Path(lang): Path<String>) -> Response {
    trailing_slash(&state, &lang, "sponsors")
}

pub async fn thanks_slash(State(state): State<AppState>, Path(lang): Path<String>) -> Response {
    trailing_slash(&state, &lang, "sponsors/thanks")
}

pub async fn home(State(state): State<AppState>, Path(lang): Path<String>) -> Response {
    match Lang::from_code(&lang) {
        Some(lang) => home_page(&state, lang),
        None => not_found_default(&state),
    }
}

pub async fn team(State(state): State<AppState>, Path(lang): Path<String>) -> Response {
    match Lang::from_code(&lang) {
        Some(lang) => team_page(&state, lang),
        None => not_found_default(&state),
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
        None => not_found_default(&state),
    }
}

pub async fn thanks(State(state): State<AppState>, Path(lang): Path<String>) -> Response {
    match Lang::from_code(&lang) {
        Some(lang) => thanks_page(&state, lang),
        None => not_found_default(&state),
    }
}

/// 404 in the language of the first path segment, the site default otherwise.
pub async fn fallback(State(state): State<AppState>, uri: Uri) -> Response {
    let lang = uri
        .path()
        .trim_start_matches('/')
        .split('/')
        .next()
        .and_then(Lang::from_code)
        .unwrap_or_else(|| state.default_lang());
    message_page(&state, lang, MessageKind::NotFound)
}

/// `GET` on the POST URL (for example a reload after the form expired) goes back to the form.
pub async fn contact_get(Path(lang): Path<String>, State(state): State<AppState>) -> Response {
    match Lang::from_code(&lang) {
        Some(lang) => found_redirect(&format!("/{}/sponsors#contact", lang.code())),
        None => not_found_default(&state),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::test_state;
    use axum::body::to_bytes;
    use axum::http::StatusCode;

    async fn body_of(res: Response) -> String {
        let bytes = to_bytes(res.into_body(), 1 << 20).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    #[tokio::test]
    async fn not_found_default_uses_the_site_default_language() {
        let mut state = test_state();
        let res = not_found_default(&state);
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        assert!(body_of(res).await.contains("<html lang=\"fr\">"));

        let mut content = (*state.content).clone();
        content.site.default_lang = "en".into();
        state.content = std::sync::Arc::new(content);
        assert!(
            body_of(not_found_default(&state))
                .await
                .contains("<html lang=\"en\">")
        );
    }

    #[tokio::test]
    async fn fallback_picks_the_language_of_the_first_path_segment() {
        for (path, lang) in [
            ("/en/nope", "en"),
            ("/fr/a/b/c", "fr"),
            ("/en", "en"),
            ("/xx/team", "fr"),
            ("/nope", "fr"),
            ("/", "fr"),
        ] {
            let res = fallback(State(test_state()), path.parse().unwrap()).await;
            assert_eq!(res.status(), StatusCode::NOT_FOUND, "{path}");
            assert!(
                body_of(res)
                    .await
                    .contains(&format!("<html lang=\"{lang}\">")),
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn root_negotiates_language_and_sets_vary() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ACCEPT_LANGUAGE,
            "en-GB,en;q=0.8,fr;q=0.5".parse().unwrap(),
        );
        let res = root(State(test_state()), headers).await;
        assert_eq!(res.headers()[header::LOCATION], "/en/");
        assert_eq!(res.headers()[header::VARY], "Accept-Language");

        let res = root(State(test_state()), HeaderMap::new()).await;
        assert_eq!(res.headers()[header::LOCATION], "/fr/");

        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT_LANGUAGE, "de,es;q=0.5".parse().unwrap());
        let res = root(State(test_state()), headers).await;
        assert_eq!(
            res.headers()[header::LOCATION],
            "/fr/",
            "unsupported falls back to default"
        );
    }

    #[tokio::test]
    async fn root_and_contact_get_return_302_found() {
        let res = root(State(test_state()), HeaderMap::new()).await;
        assert_eq!(res.status(), StatusCode::FOUND);
        assert_eq!(res.headers()[header::LOCATION], "/fr/");
        assert_eq!(res.headers()[header::VARY], "Accept-Language");

        let res = contact_get(Path("fr".into()), State(test_state())).await;
        assert_eq!(res.status(), StatusCode::FOUND);
        assert_eq!(res.headers()[header::LOCATION], "/fr/sponsors#contact");
    }
}
