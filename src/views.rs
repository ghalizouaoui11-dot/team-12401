//! Askama template structs, the shared layout context and render helpers.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use askama::Template;
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use sha2::{Digest, Sha256};

use crate::content::{FormStrings, Person, Site, Sponsor, Strings, Team, Tier};
use crate::form::{ContactForm, Field};
use crate::lang::Lang;
use crate::spam::sign_token;
use crate::state::AppState;

/// The first 10 hex characters of the SHA-256 of `css/site.css`, used to
/// bust browser caches when the stylesheet changes.
pub fn asset_version(static_dir: &Path) -> String {
    let path = static_dir.join("css").join("site.css");
    match std::fs::read(&path) {
        Ok(bytes) => hex::encode(Sha256::digest(bytes))[..10].to_string(),
        Err(err) => {
            tracing::warn!(
                path = %path.display(),
                error = %err,
                "could not read stylesheet for asset version; using fallback"
            );
            "0000000000".to_string()
        }
    }
}

/// `base_url` without surrounding whitespace or trailing slashes, so `{base}/path` never has `//`.
pub fn trim_base(base_url: &str) -> &str {
    base_url.trim().trim_end_matches('/')
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Current calendar year (UTC).
fn current_year() -> u64 {
    year_from_unix(now_unix())
}

/// Calendar year (UTC) of a Unix timestamp, from days since the epoch.
fn year_from_unix(unix: u64) -> u64 {
    let days = unix / 86_400;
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

/// Top-level navigation section highlighted via `aria-current="page"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageSection {
    Home,
    Team,
    Sponsors,
    None,
}

/// Layout context shared by every page.
pub struct Page<'a> {
    pub lang: Lang,
    pub t: &'a Strings,
    pub site: &'a Site,
    /// Path after the language prefix, e.g. `"team"`; empty for the home page.
    pub path_suffix: &'static str,
    pub section: PageSection,
    pub title: Cow<'a, str>,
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
        title: impl Into<Cow<'a, str>>,
        description: &'a str,
    ) -> Page<'a> {
        Page {
            lang,
            t: state.content.strings(lang),
            site: &state.content.site,
            path_suffix,
            section: PageSection::None,
            title: title.into(),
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

    pub fn tier_price<'t>(&self, tier: &'t Tier) -> &'t str {
        tier.price(self.lang)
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

    pub fn og_locale_alternate(&self) -> &'static str {
        match self.lang {
            Lang::Fr => "en_US",
            Lang::En => "fr_MA",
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
        self.section == PageSection::Home
    }

    pub fn is_team(&self) -> bool {
        self.section == PageSection::Team
    }

    pub fn is_sponsors(&self) -> bool {
        self.section == PageSection::Sponsors
    }

    pub fn country(&self) -> &str {
        match self.lang {
            Lang::Fr => &self.site.country_fr,
            Lang::En => &self.site.country_en,
        }
    }

    pub fn city(&self) -> &str {
        match self.lang {
            Lang::Fr => &self.site.city_fr,
            Lang::En => &self.site.city_en,
        }
    }

    pub fn school(&self) -> &str {
        match self.lang {
            Lang::Fr => &self.site.school_fr,
            Lang::En => &self.site.school_en,
        }
    }

    pub fn location(&self) -> String {
        format!("{}, {}", self.city(), self.country())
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

    /// `(input id, localized label, message)` for the error summary, in form order.
    pub fn summary<'b>(&self, labels: &'b FormStrings) -> Vec<(&'static str, &'b str, &'a str)> {
        self.errors
            .iter()
            .map(|(f, m)| {
                let label = match f {
                    Field::Name => labels.name.as_str(),
                    Field::Organisation => labels.organisation.as_str(),
                    Field::Email => labels.email.as_str(),
                    Field::Phone => labels.phone.as_str(),
                    Field::Interest => labels.interest.as_str(),
                    Field::Message => labels.message.as_str(),
                };
                (f.id(), label, *m)
            })
            .collect()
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
    let mut page = Page::new(state, lang, "", &meta.home_title, &meta.home_description);
    page.section = PageSection::Home;
    render(HomeTpl { page }, StatusCode::OK)
}

pub fn team_page(state: &AppState, lang: Lang) -> Response {
    let meta = &state.content.strings(lang).meta;
    let mut page = Page::new(
        state,
        lang,
        "team",
        &meta.team_title,
        &meta.team_description,
    );
    page.section = PageSection::Team;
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
    let strings = state.content.strings(lang);
    let meta = &strings.meta;
    let title: Cow<'a, str> = if form.has_errors() || form.banner.is_some() {
        Cow::Owned(format!(
            "{}{}",
            strings.errors.title_prefix, meta.sponsors_title
        ))
    } else {
        Cow::Borrowed(&meta.sponsors_title)
    };
    let mut page = Page::new(state, lang, "sponsors", title, &meta.sponsors_description);
    page.section = PageSection::Sponsors;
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
    page.section = PageSection::None;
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
    page.section = PageSection::None;
    page.noindex = true;
    crate::routes::contact::no_store(render(
        MessageTpl {
            page,
            heading,
            body,
            show_email,
        },
        status,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::test_state;
    use axum::body::to_bytes;

    async fn body_of(res: Response) -> (StatusCode, String) {
        let status = res.status();
        let bytes = to_bytes(res.into_body(), 1 << 20).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn scratch_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("team12401-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("css")).unwrap();
        dir
    }

    #[test]
    fn asset_version_is_ten_hex_chars_and_stable() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("static");
        let v = asset_version(&dir);
        assert_eq!(v.len(), 10);
        assert!(v.chars().all(|c| c.is_ascii_hexdigit()), "{v}");
        assert_eq!(v, asset_version(&dir));
        assert_ne!(v, "0000000000", "shipped stylesheet must be found");
    }

    #[test]
    fn asset_version_changes_with_the_stylesheet() {
        let dir = scratch_dir("asset-change");
        let css = dir.join("css").join("site.css");
        std::fs::write(&css, "a{color:red}").unwrap();
        let first = asset_version(&dir);
        std::fs::write(&css, "a{color:blue}").unwrap();
        let second = asset_version(&dir);
        std::fs::remove_dir_all(&dir).ok();
        assert_ne!(first, second);
    }

    #[test]
    fn asset_version_falls_back_when_css_is_missing() {
        let dir = std::env::temp_dir().join(format!("team12401-nope-{}", std::process::id()));
        assert_eq!(asset_version(&dir), "0000000000");
    }

    #[test]
    fn trim_base_removes_every_trailing_slash() {
        assert_eq!(trim_base("https://a.ma"), "https://a.ma");
        assert_eq!(trim_base("https://a.ma/"), "https://a.ma");
        assert_eq!(trim_base("https://a.ma//"), "https://a.ma");
        assert_eq!(trim_base("  https://a.ma/  "), "https://a.ma");
    }

    #[test]
    fn year_from_unix_handles_epoch_leap_days_and_new_year() {
        assert_eq!(year_from_unix(0), 1970);
        assert_eq!(year_from_unix(951_782_400), 2000); // 2000-02-29
        assert_eq!(year_from_unix(1_709_251_199), 2024); // 2024-02-29 23:59:59
        assert_eq!(year_from_unix(1_735_689_599), 2024); // 2024-12-31 23:59:59
        assert_eq!(year_from_unix(1_735_689_600), 2025); // 2025-01-01 00:00:00
    }

    #[test]
    fn current_year_is_plausible() {
        let y = current_year();
        assert!((2026..2200).contains(&y), "{y}");
    }

    #[test]
    fn page_urls_and_alternates() {
        let state = test_state();
        let team = Page::new(&state, Lang::En, "team", "t", "d");
        assert_eq!(team.url(&Lang::Fr), "/fr/team");
        assert_eq!(team.abs(&Lang::En), "http://localhost:8080/en/team");
        assert_eq!(
            team.alternates(),
            vec![
                ("fr", "http://localhost:8080/fr/team".to_string()),
                ("en", "http://localhost:8080/en/team".to_string()),
            ]
        );
        let home = Page::new(&state, Lang::Fr, "", "t", "d");
        assert_eq!(home.url(&Lang::En), "/en/");
        assert_eq!(home.home_url(), "/fr/");
        assert_eq!(home.team_url(), "/fr/team");
        assert_eq!(home.sponsors_url(), "/fr/sponsors");
    }

    #[test]
    fn page_trims_trailing_slash_of_base_url() {
        let mut state = test_state();
        let mut config = (*state.config).clone();
        config.base_url = "https://example.ma/".into();
        state.config = std::sync::Arc::new(config);
        let page = Page::new(&state, Lang::Fr, "", "t", "d");
        assert_eq!(page.abs(&Lang::Fr), "https://example.ma/fr/");
    }

    #[test]
    fn page_section_flags() {
        let state = test_state();
        let flags = |section: PageSection| {
            let mut p = Page::new(&state, Lang::En, "", "t", "d");
            p.section = section;
            (p.is_home(), p.is_team(), p.is_sponsors())
        };
        assert_eq!(flags(PageSection::Home), (true, false, false));
        assert_eq!(flags(PageSection::Team), (false, true, false));
        assert_eq!(flags(PageSection::Sponsors), (false, false, true));
        assert_eq!(flags(PageSection::None), (false, false, false));
    }

    #[test]
    fn page_language_dependent_helpers() {
        let state = test_state();
        let fr = Page::new(&state, Lang::Fr, "", "t", "d");
        let en = Page::new(&state, Lang::En, "", "t", "d");
        assert_eq!(fr.og_locale(), "fr_MA");
        assert_eq!(en.og_locale(), "en_US");
        assert_eq!(fr.og_locale_alternate(), "en_US");
        assert_eq!(en.og_locale_alternate(), "fr_MA");
        assert_eq!(fr.country(), state.content.site.country_fr);
        assert_eq!(en.country(), state.content.site.country_en);

        let tier = &state.content.sponsors.tiers[2];
        assert_eq!(fr.tier_name(tier), tier.name_fr);
        assert_eq!(en.tier_name(tier), tier.name_en);
        assert_eq!(fr.tier_price(tier), tier.price_fr);
        assert_eq!(en.tier_price(tier), tier.price_en);
        assert_eq!(fr.tier_perks(tier), tier.perks_fr.as_slice());
        assert_eq!(en.tier_perks(tier), tier.perks_en.as_slice());
        let person = &state.content.team.members[0];
        assert_eq!(fr.role(person), person.role_fr);
        assert_eq!(en.role(person), person.role_en);
    }

    #[test]
    fn form_view_fresh_is_empty_with_a_valid_token() {
        let state = test_state();
        let view = FormView::fresh(&state);
        assert!(!view.has_errors());
        assert!(view.banner.is_none());
        assert_eq!(view.val("name"), "");
        let parts: Vec<&str> = view.token.split('.').collect();
        assert_eq!(parts.len(), 3, "issued.nonce.sig");
        assert!(parts[0].parse::<u64>().unwrap() <= now_unix());
        assert_eq!(parts[1].len(), 32);
        assert_eq!(parts[2].len(), 64);
    }

    #[test]
    fn form_view_looks_up_values_and_errors_by_input_id() {
        let state = test_state();
        let mut view = FormView::fresh(&state);
        view.values.name = "Ana".into();
        view.values.interest = "gold".into();
        view.errors.insert(Field::Email, "bad email");
        view.errors.insert(Field::Name, "need name");
        assert_eq!(view.val("name"), "Ana");
        assert_eq!(view.val("interest"), "gold");
        assert_eq!(view.val("nonsense"), "");
        assert_eq!(view.err("email"), Some("bad email"));
        assert_eq!(view.err("phone"), None);
        assert_eq!(view.err("nonsense"), None);
        assert!(view.has_errors());
        // Summary follows form order (name before email), not insertion order.
        let labels = &state.content.en.form;
        assert_eq!(
            view.summary(labels),
            vec![
                ("name", labels.name.as_str(), "need name"),
                ("email", labels.email.as_str(), "bad email"),
            ]
        );
    }

    #[tokio::test]
    async fn message_page_status_and_email_per_kind() {
        let state = test_state();
        for (kind, status, email) in [
            (MessageKind::NotFound, 404, false),
            (MessageKind::RateLimited, 429, true),
            (MessageKind::SendFailed, 503, true),
        ] {
            for lang in Lang::ALL {
                let (got, body) = body_of(message_page(&state, lang, kind)).await;
                assert_eq!(got, status, "{kind:?} {lang:?}");
                assert_eq!(
                    body.contains("class=\"message-email\""),
                    email,
                    "{kind:?} {lang:?}"
                );
                assert!(
                    body.contains("noindex"),
                    "{kind:?} {lang:?} must be noindex"
                );
                assert!(body.contains(&format!("<html lang=\"{}\">", lang.code())));
            }
        }
    }

    #[tokio::test]
    async fn thanks_page_is_noindex_and_ok() {
        let state = test_state();
        let (status, body) = body_of(thanks_page(&state, Lang::En)).await;
        assert_eq!(status, 200);
        assert!(body.contains("noindex"));
    }
}
