//! Askama template structs, the shared layout context and render helpers.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use askama::Template;
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use sha2::{Digest, Sha256};

use crate::content::{Person, Site, Sponsor, Strings, Team, Tier};
use crate::form::{ContactForm, Field};
use crate::lang::Lang;
use crate::spam::sign_token;
use crate::state::AppState;

/// The first 10 hex characters of the SHA-256 of `css/site.css`, used to
/// bust browser caches when the stylesheet changes.
pub fn asset_version(static_dir: &Path) -> String {
    match std::fs::read(static_dir.join("css").join("site.css")) {
        Ok(bytes) => hex::encode(Sha256::digest(bytes))[..10].to_string(),
        Err(_) => "0000000000".to_string(),
    }
}

/// `base_url` without any trailing slash, so `{base}/path` never has `//`.
pub fn trim_base(base_url: &str) -> &str {
    base_url.trim_end_matches('/')
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Current calendar year (UTC), from days since the Unix epoch.
fn current_year() -> u64 {
    let days = now_unix() / 86_400;
    // Civil-from-days (Howard Hinnant), restricted to dates after 1970.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    yoe + era * 400 + u64::from(month <= 2)
}

/// Layout context shared by every page.
pub struct Page<'a> {
    pub lang: Lang,
    pub t: &'a Strings,
    pub site: &'a Site,
    /// Path after the language prefix, e.g. `"team"`; empty for the home page.
    pub path_suffix: &'static str,
    pub title: &'a str,
    pub description: &'a str,
    /// Absolute base URL without a trailing slash.
    pub base_url: &'a str,
    pub asset_version: &'a str,
    pub year: u64,
    pub noindex: bool,
    /// Language used for the `x-default` alternate.
    pub default_lang: Lang,
}

impl<'a> Page<'a> {
    pub fn new(
        state: &'a AppState,
        lang: Lang,
        path_suffix: &'static str,
        title: &'a str,
        description: &'a str,
    ) -> Page<'a> {
        Page {
            lang,
            t: state.content.strings(lang),
            site: &state.content.site,
            path_suffix,
            title,
            description,
            base_url: trim_base(&state.config.base_url),
            asset_version: &state.asset_version,
            year: current_year(),
            noindex: false,
            default_lang: state.default_lang(),
        }
    }

    /// Site-relative URL of this page in `lang`.
    pub fn url(&self, lang: &Lang) -> String {
        if self.path_suffix.is_empty() {
            format!("/{}/", lang.code())
        } else {
            format!("/{}/{}", lang.code(), self.path_suffix)
        }
    }

    pub fn abs(&self, lang: &Lang) -> String {
        format!("{}{}", self.base_url, self.url(lang))
    }

    /// `(language code, absolute URL)` for every `hreflang` alternate.
    pub fn alternates(&self) -> Vec<(&'static str, String)> {
        Lang::ALL.iter().map(|l| (l.code(), self.abs(l))).collect()
    }

    pub fn tier_name<'t>(&self, tier: &'t Tier) -> &'t str {
        tier.name(self.lang)
    }

    pub fn tier_perks<'t>(&self, tier: &'t Tier) -> &'t [String] {
        tier.perks(self.lang)
    }

    pub fn role<'t>(&self, person: &'t Person) -> &'t str {
        person.role(self.lang)
    }

    pub fn og_locale(&self) -> &'static str {
        match self.lang {
            Lang::Fr => "fr_MA",
            Lang::En => "en_US",
        }
    }

    pub fn home_url(&self) -> String {
        format!("/{}/", self.lang.code())
    }

    pub fn team_url(&self) -> String {
        format!("/{}/team", self.lang.code())
    }

    pub fn sponsors_url(&self) -> String {
        format!("/{}/sponsors", self.lang.code())
    }

    pub fn is_home(&self) -> bool {
        self.path_suffix.is_empty()
    }

    pub fn is_team(&self) -> bool {
        self.path_suffix == "team"
    }

    pub fn is_sponsors(&self) -> bool {
        self.path_suffix.starts_with("sponsors")
    }

    pub fn country(&self) -> &str {
        match self.lang {
            Lang::Fr => &self.site.country_fr,
            Lang::En => &self.site.country_en,
        }
    }
}

/// Everything the contact form template needs.
pub struct FormView<'a> {
    pub values: ContactForm,
    pub errors: BTreeMap<Field, &'a str>,
    pub banner: Option<&'a str>,
    pub token: String,
}

impl<'a> FormView<'a> {
    /// An empty form carrying a freshly signed token.
    pub fn fresh(state: &AppState) -> FormView<'a> {
        FormView {
            values: ContactForm::default(),
            errors: BTreeMap::new(),
            banner: None,
            token: sign_token(&state.config.form_secret, now_unix()),
        }
    }

    fn field(id: &str) -> Option<Field> {
        [
            Field::Name,
            Field::Organisation,
            Field::Email,
            Field::Phone,
            Field::Interest,
            Field::Message,
        ]
        .into_iter()
        .find(|f| f.id() == id)
    }

    /// The error message for the input called `id`, if any.
    pub fn err(&self, id: &str) -> Option<&'a str> {
        Self::field(id).and_then(|f| self.errors.get(&f).copied())
    }

    /// The submitted value of the input called `id`.
    pub fn val(&self, id: &str) -> &str {
        match id {
            "name" => &self.values.name,
            "organisation" => &self.values.organisation,
            "email" => &self.values.email,
            "phone" => &self.values.phone,
            "interest" => &self.values.interest,
            "message" => &self.values.message,
            _ => "",
        }
    }

    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }

    /// `(input id, message)` for the error summary, in form order.
    pub fn summary(&self) -> Vec<(&'static str, &'a str)> {
        self.errors.iter().map(|(f, m)| (f.id(), *m)).collect()
    }
}

#[derive(Template)]
#[template(path = "home.html")]
pub struct HomeTpl<'a> {
    pub page: Page<'a>,
}

#[derive(Template)]
#[template(path = "team.html")]
pub struct TeamTpl<'a> {
    pub page: Page<'a>,
    pub team: &'a Team,
}

#[derive(Template)]
#[template(path = "sponsors.html")]
pub struct SponsorsTpl<'a> {
    pub page: Page<'a>,
    pub tiers: &'a [Tier],
    pub current: &'a [Sponsor],
    pub brochure: &'a str,
    pub form: FormView<'a>,
}

#[derive(Template)]
#[template(path = "thanks.html")]
pub struct ThanksTpl<'a> {
    pub page: Page<'a>,
}

#[derive(Template)]
#[template(path = "message.html")]
pub struct MessageTpl<'a> {
    pub page: Page<'a>,
    pub heading: &'a str,
    pub body: &'a str,
    pub show_email: bool,
}

/// Render a template; a render error is logged and becomes a plain-text 500.
pub fn render(t: impl Template, status: StatusCode) -> Response {
    match t.render() {
        Ok(body) => (status, Html(body)).into_response(),
        Err(err) => {
            tracing::error!("template render failed: {err}");
            (StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error").into_response()
        }
    }
}

pub fn home_page(state: &AppState, lang: Lang) -> Response {
    let meta = &state.content.strings(lang).meta;
    let page = Page::new(state, lang, "", &meta.home_title, &meta.home_description);
    render(HomeTpl { page }, StatusCode::OK)
}

pub fn team_page(state: &AppState, lang: Lang) -> Response {
    let meta = &state.content.strings(lang).meta;
    let page = Page::new(
        state,
        lang,
        "team",
        &meta.team_title,
        &meta.team_description,
    );
    render(
        TeamTpl {
            page,
            team: &state.content.team,
        },
        StatusCode::OK,
    )
}

/// The sponsors page with `form` (empty, or with errors to show), used for
/// the GET page and when the POST handler re-renders after a failure.
pub fn sponsors_page<'a>(
    state: &'a AppState,
    lang: Lang,
    form: FormView<'a>,
    status: StatusCode,
) -> Response {
    let meta = &state.content.strings(lang).meta;
    let page = Page::new(
        state,
        lang,
        "sponsors",
        &meta.sponsors_title,
        &meta.sponsors_description,
    );
    let sponsors = &state.content.sponsors;
    render(
        SponsorsTpl {
            page,
            tiers: &sponsors.tiers,
            current: &sponsors.current,
            brochure: sponsors.brochure(lang),
            form,
        },
        status,
    )
}

pub fn thanks_page(state: &AppState, lang: Lang) -> Response {
    let meta = &state.content.strings(lang).meta;
    let mut page = Page::new(
        state,
        lang,
        "sponsors/thanks",
        &meta.thanks_title,
        &meta.sponsors_description,
    );
    page.noindex = true;
    render(ThanksTpl { page }, StatusCode::OK)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageKind {
    NotFound,
    RateLimited,
    SendFailed,
}

pub fn message_page(state: &AppState, lang: Lang, kind: MessageKind) -> Response {
    let t = state.content.strings(lang);
    let (status, heading, body, show_email) = match kind {
        MessageKind::NotFound => (
            StatusCode::NOT_FOUND,
            &t.errors.not_found_title,
            &t.errors.not_found_body,
            false,
        ),
        MessageKind::RateLimited => (
            StatusCode::TOO_MANY_REQUESTS,
            &t.errors.rate_limited_title,
            &t.errors.rate_limited_body,
            true,
        ),
        MessageKind::SendFailed => (
            StatusCode::SERVICE_UNAVAILABLE,
            &t.errors.send_failed_title,
            &t.errors.send_failed_body,
            true,
        ),
    };
    let mut page = Page::new(state, lang, "", heading, body);
    page.noindex = true;
    render(
        MessageTpl {
            page,
            heading,
            body,
            show_email,
        },
        status,
    )
}
