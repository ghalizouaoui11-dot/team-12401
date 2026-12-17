# Team 12401 Website Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A bilingual (FR/EN) server-rendered Rust website for FRC team 12401. It shows the team, sends sponsors to a spam-protected contact form that emails the team and to a downloadable brochure, and links to Instagram.

**Architecture:** One Axum binary renders Askama templates from typed content structs that it loads from `content/*.toml` at startup and refuses to start if they fail validation. A `Mailer` trait (SMTP or console log) delivers the contact form. Spam protection is in-process: a honeypot, an HMAC time token and a sliding-window IP rate limiter. No database and no client-side framework.

**Tech Stack:** Rust stable (edition 2024), tokio, axum 0.8, askama, tower-http (fs, compression, set-header, trace), serde and toml, lettre (async SMTP with rustls), hmac and sha2, async-trait, tracing. Dev: tower (`util`) and http-body-util.

**Spec:** `docs/superpowers/specs/2026-12-17-team-website-design.md`

**Execution notes:** Tasks 2 and 4 depend only on Task 1 and touch disjoint files, so they can run in parallel. Everything else runs in order. Task 6 must invoke the `frontend-design:frontend-design` skill. Task 7 ends with `design:accessibility-review` and a whole-branch code review.

## Global Constraints

- Routes are prefixed with a language: `/fr/...` and `/en/...`. `/` redirects using `Accept-Language`, **default `fr`**.
- No text is hard-coded in templates. Every visible string comes from `content/{en,fr}.toml` or the other content files.
- Startup fails with a clear message if a content file is missing, a key is missing in either language, a string is empty, or a referenced file under `static/` does not exist.
- Form fields: name* (≤100 chars), organisation* (≤150), email* (≤254), phone (optional, ≤30, only `0-9 + ( ) - . space`), interest* (a tier `id` from `sponsors.toml` or `other`), message* (**20–2000 characters**, counted as Unicode chars, not bytes).
- Spam rules: honeypot field `website`; minimum fill time **3 seconds** (`Config.min_fill_secs`); **5 POSTs per IP per hour**; more than **3 URLs** in the message is rejected.
- Email: to `CONTACT_TO`, from `CONTACT_FROM`, `Reply-To` = the sponsor's email, the subject includes organisation and interest. A send failure shows an error page with `site.contact_email` and is logged at `error`.
- Env vars (exact names): `PORT` (8080), `BASE_URL`, `SMTP_HOST`, `SMTP_PORT`, `SMTP_USER`, `SMTP_PASS`, `CONTACT_FROM`, `CONTACT_TO`, `FORM_SECRET`, `MAIL_MODE` (`smtp`|`log`; default `log` in debug builds, `smtp` in release), `TRUST_PROXY_HEADERS` (default off), `CONTENT_DIR` (`./content`), `STATIC_DIR` (`./static`), `RUST_LOG`.
- A release build with `MAIL_MODE=smtp` and any SMTP var missing, or `FORM_SECRET` shorter than 32 chars, refuses to start.
- CSP: `default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self'; font-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'self'`. Also `X-Content-Type-Options: nosniff` and `Referrer-Policy: strict-origin-when-cross-origin`.
- Budget: under 200 KB per page before photos. At most 2 self-hosted font families (WOFF2, subset). Layout uses CSS logical properties only (no `left`/`right`/`margin-left`), for later right-to-left support.
- No secrets in git. `.env` is ignored, and `.env.example` documents every variable.
- Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. **French and accented input** ("Société Générale", "Hélène Aït-Benali", Arabic script in the name) passes validation and arrives unchanged in the email, including the subject. → Task 4 test `accepts_accented_and_arabic_input`, Task 5 test `email_preserves_unicode`.
2. **A newline in name or organisation** (email header injection via the subject) is flattened to a space before it reaches the subject. → Task 4 test `single_line_fields_flatten_newlines`.
3. **A message of exactly 2000 `é` characters** (4000 bytes) is accepted, and 2001 is rejected. → Task 4 test `message_length_counts_chars_not_bytes`.
4. **A garbled or multi-hop `X-Forwarded-For`** uses the last valid IP when trusted, falls back to the socket address when it is garbage, and is ignored when `TRUST_PROXY_HEADERS` is off. → Task 4 tests `client_ip_*`.
5. **Unknown language prefix or missing trailing slash** (`/de/`, `/en`, `/en/team/`): `/en` sends 308 to `/en/`, `/de/` returns the French 404 page with status 404, and nothing returns a 500. → Task 3 tests `lang_without_slash_redirects`, `unknown_lang_is_french_404`.

---

## File Structure

```
Cargo.toml                 deps; [profile.release] lto = "thin", codegen-units = 1, strip = true
.env.example               every env var, documented
.github/workflows/ci.yml   fmt, clippy -D warnings, test, release build, docker build
Dockerfile, .dockerignore  multi-stage; runtime image holds binary + content/ + static/
src/main.rs                tracing init, Config::from_env, Content::load, build AppState, serve with ConnectInfo
src/lib.rs                 pub mods; pub fn app(state: AppState) -> Router
src/config.rs              Config, MailMode, ConfigError
src/state.rs               AppState
src/lang.rs                Lang, negotiate()
src/content.rs             Content and all content structs; load + validate
src/form.rs                ContactForm (raw), ValidContact, Field, FormError, validate()
src/spam.rs                FormToken sign/verify, RateLimiter, client_ip(), count_urls()
src/mailer.rs              Mailer trait, ContactEmail, SmtpMailer, LogMailer, RecordingMailer
src/views.rs               Askama template structs + render helper
src/routes/mod.rs          router assembly, security headers, static serving, fallback
src/routes/pages.rs        root redirect, home, team, sponsors (GET), thanks, 404
src/routes/contact.rs      POST /{lang}/sponsors/contact
src/routes/seo.rs          robots.txt, sitemap.xml, healthz
templates/                 base.html, home.html, team.html, sponsors.html, _contact_form.html, thanks.html, message.html (404/429/503)
content/                   site.toml, en.toml, fr.toml, team.toml, sponsors.toml, README.md
static/                    css/site.css, fonts/, img/ (placeholder SVGs), docs/sponsorship-{en,fr}.pdf, favicon.svg
tests/common/mod.rs        test_state(), helpers
tests/pages.rs, tests/contact.rs
```

---

### Task 1: Project skeleton, config, health route, CI

**Files:**
- Create: `Cargo.toml`, `src/main.rs`, `src/lib.rs`, `src/config.rs`, `src/state.rs`, `src/routes/mod.rs`, `src/routes/seo.rs` (healthz only for now), `.env.example`, `.github/workflows/ci.yml`, `tests/common/mod.rs`, `tests/pages.rs`

**Interfaces:**
- Produces:
  - `pub enum MailMode { Smtp, Log }`
  - `pub struct SmtpSettings { host: String, port: u16, user: String, pass: String }`
  - `pub struct Config { port: u16, base_url: String, mail_mode: MailMode, smtp: Option<SmtpSettings>, contact_from: String, contact_to: String, form_secret: Vec<u8>, trust_proxy_headers: bool, content_dir: PathBuf, static_dir: PathBuf, min_fill_secs: u64, rate_limit_per_hour: u32 }` (all fields `pub`)
  - `Config::from_env() -> Result<Config, ConfigError>` and `Config::from_lookup(get: impl Fn(&str) -> Option<String>, release: bool) -> Result<Config, ConfigError>` (testable core; `from_env` passes `std::env::var(..).ok()` and `!cfg!(debug_assertions)`)
  - Defaults when unset: `BASE_URL` = `http://localhost:{port}`; in `Log` mode `CONTACT_FROM`/`CONTACT_TO` default to `team12401@localhost`, while in `Smtp` mode they are required. `SMTP_PORT` defaults to 587.
  - `Config::for_tests() -> Config` (mail Log, `min_fill_secs: 0`, a fixed 32-byte secret, `content_dir`/`static_dir` = repo `content/`/`static/` via `env!("CARGO_MANIFEST_DIR")`)
  - `pub struct AppState { pub config: Arc<Config>, pub content: Arc<Content>, pub mailer: Arc<dyn Mailer>, pub limiter: Arc<RateLimiter>, pub asset_version: String }`. `Content`, `Mailer` and `RateLimiter` are filled in by Tasks 2, 4 and 5. Until then, use `pub struct Content;`, `pub trait Mailer: Send + Sync {}` and `pub struct RateLimiter;` stubs in their eventual modules so the skeleton compiles.
  - `pub fn app(state: AppState) -> Router` in `src/lib.rs`
  - `tests/common/mod.rs`: `pub fn test_state() -> AppState` and `pub async fn get(app: Router, uri: &str) -> (StatusCode, HeaderMap, String)`

- [ ] **Step 1: Initialise the crate and add dependencies**

Run in the repo root: `cargo init --name team12401 --vcs none`, then
`cargo add tokio -F full; cargo add axum; cargo add askama; cargo add tower-http -F fs,compression-gzip,compression-br,set-header,trace; cargo add serde -F derive; cargo add toml; cargo add tracing; cargo add tracing-subscriber -F env-filter; cargo add thiserror; cargo add hmac sha2 hex; cargo add async-trait; cargo add lettre --no-default-features -F tokio1,tokio1-rustls-tls,smtp-transport,builder,hostname; cargo add --dev tower -F util; cargo add --dev http-body-util`.
Add the `[profile.release]` settings from the File Structure section.
Expected: `cargo build` succeeds.

- [ ] **Step 2: Write failing config tests** (in `src/config.rs` `#[cfg(test)]`)

```rust
#[test] fn defaults_in_debug() { let c = Config::from_lookup(|_| None, false).unwrap();
    assert_eq!(c.port, 8080); assert!(matches!(c.mail_mode, MailMode::Log));
    assert_eq!(c.min_fill_secs, 3); assert_eq!(c.rate_limit_per_hour, 5); assert!(!c.trust_proxy_headers); }
#[test] fn release_defaults_to_smtp_and_requires_settings() {
    let err = Config::from_lookup(|_| None, true).unwrap_err().to_string();
    assert!(err.contains("SMTP_HOST")); }
#[test] fn release_with_log_mode_override_starts() {
    let env = [("MAIL_MODE","log"),("FORM_SECRET","x".repeat(32).leak() as &str)];
    let c = Config::from_lookup(|k| env.iter().find(|(n,_)| *n==k).map(|(_,v)| v.to_string()), true).unwrap();
    assert!(matches!(c.mail_mode, MailMode::Log)); }
#[test] fn release_rejects_short_secret() { /* MAIL_MODE=log, FORM_SECRET="short" -> Err mentioning FORM_SECRET */ }
#[test] fn trust_proxy_parses_true_1_yes() { /* "true","1","yes" -> true; "false","0", unset -> false */ }
```

- [ ] **Step 3: Run and confirm the tests fail.** Run: `cargo test --lib config`. Expected: compile errors or failures.

- [ ] **Step 4: Implement `Config::from_lookup` and `from_env`.** In debug builds, a missing `FORM_SECRET` is replaced by 32 random bytes from `std::time`/`RandomState` hashing, with a `warn!` log. `ConfigError` is a `thiserror` enum whose messages name the env var.

- [ ] **Step 5: Run and confirm the tests pass.** Run: `cargo test --lib config`. Expected: 5 passed.

- [ ] **Step 6: Write the failing integration test** `tests/pages.rs::healthz_ok`: `get(app(test_state()), "/healthz")` returns `(200, _, "ok")`. Also check that the response has `x-content-type-options: nosniff`, a `content-security-policy` exactly equal to the CSP in Global Constraints, and `referrer-policy`.

- [ ] **Step 7: Implement `app()`** in `src/routes/mod.rs`: the router with `/healthz`; `SetResponseHeaderLayer::overriding` for the three security headers; `CompressionLayer`; `TraceLayer`. Write `main.rs`: tracing init, build state, `axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())`, bind `0.0.0.0:{port}`, graceful shutdown on Ctrl-C.

- [ ] **Step 8: Run all tests.** Run: `cargo test`. Expected: all pass.

- [ ] **Step 9: Add `.env.example` and CI.** `.env.example` lists every env var from Global Constraints, each with a one-line comment. `ci.yml` runs on push and pull request, on `ubuntu-latest`, using `dtolnay/rust-toolchain@stable` with clippy and rustfmt and `Swatinem/rust-cache@v2`, with these steps: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo build --release`. (The docker job is added in Task 7.)

- [ ] **Step 10: Verify formatting and lints.** Run: `cargo fmt --check; cargo clippy --all-targets -- -D warnings`. Expected: no output, exit 0.

- [ ] **Step 11: Commit.** `git add Cargo.toml Cargo.lock src tests .env.example .github` then `git commit -m "feat: project skeleton, config, healthz, CI"`

---

### Task 2: Content model, loading and validation (parallel with Task 4)

**Files:**
- Create: `src/content.rs`, `content/site.toml`, `content/en.toml`, `content/fr.toml`, `content/team.toml`, `content/sponsors.toml`, `content/README.md`, `static/img/placeholder-person.svg`, `static/img/placeholder-logo.svg`, `static/docs/sponsorship-en.pdf`, `static/docs/sponsorship-fr.pdf`
- Modify: `src/state.rs` (replace the `Content` stub), `src/main.rs` (call `Content::load`)

**Interfaces:**
- Consumes: `Config.content_dir`, `Config.static_dir`, `Lang` (Task 3 defines it; this task creates `src/lang.rs` with just `pub enum Lang { Fr, En }` plus `code() -> &'static str`, and Task 3 extends it)
- Produces:
  - `pub struct Content { pub site: Site, pub en: Strings, pub fr: Strings, pub team: Team, pub sponsors: Sponsors }`
  - `impl Content { pub fn load(content_dir: &Path, static_dir: &Path) -> Result<Content, ContentError>; pub fn strings(&self, lang: Lang) -> &Strings; pub fn todo_placeholders(&self) -> Vec<String> }`
  - `pub struct Site { team_number: u32, team_name: String, country_en: String, country_fr: String, instagram_url: String, instagram_handle: String, contact_email: String, default_lang: String }`
  - `pub struct Team { members: Vec<Person>, mentors: Vec<Person> }`; `pub struct Person { name: String, role_en: String, role_fr: String, photo: Option<String> }` with `fn photo_or_placeholder(&self) -> &str` returning `"img/placeholder-person.svg"` when unset
  - `pub struct Sponsors { brochure_en: String, brochure_fr: String, tiers: Vec<Tier>, current: Vec<Sponsor> }`; `pub struct Tier { id: String, name_en: String, name_fr: String, price: String, perks_en: Vec<String>, perks_fr: Vec<String> }`; `pub struct Sponsor { name: String, logo: String, url: Option<String>, tier: String }`; helpers `Tier::name(lang)`, `Tier::perks(lang)`, `Person::role(lang)`
  - `pub struct Strings` with the sections `meta, nav, home, team, sponsors, form, errors, thanks, footer`. The section struct types are named `Meta, Nav, HomeStrings, Highlight { title, body }, TeamStrings, SponsorsStrings, FormStrings, Errors, Thanks, Footer`. The exact keys are listed in Step 3. Every struct uses `#[serde(deny_unknown_fields)]`, and all fields are `pub String` except where noted.
  - `pub enum ContentError { Io { file: PathBuf, source }, Parse { file: PathBuf, message: String }, Invalid(Vec<String>) }`. `Display` lists every problem, one per line.

- [ ] **Step 1: Write failing tests** in `src/content.rs` `#[cfg(test)]`. Use `tempfile`-free fixtures: copy the real `content/` into `std::env::temp_dir().join(unique)` with a helper `fixture() -> PathBuf`, then mutate files.

```rust
#[test] fn shipped_content_loads() { Content::load(repo("content"), repo("static")).unwrap(); }
#[test] fn missing_french_key_names_file_and_key() { /* delete `hero_title` line from fr.toml */
    let e = load_err(); assert!(e.contains("fr.toml") && e.contains("hero_title")); }
#[test] fn empty_string_is_rejected() { /* set en.toml nav.team = "" */ assert!(load_err().contains("nav.team")); }
#[test] fn missing_static_file_is_rejected() { /* sponsors.toml brochure_fr = "docs/nope.pdf" */ assert!(load_err().contains("docs/nope.pdf")); }
#[test] fn sponsor_with_unknown_tier_is_rejected() { /* current[0].tier = "platinum-x" */ assert!(load_err().contains("platinum-x")); }
#[test] fn highlights_must_be_exactly_three() { /* remove one [[home.highlights]] in en.toml */ assert!(load_err().contains("highlights")); }
#[test] fn instagram_url_must_be_https() { /* "http://..." */ assert!(load_err().contains("instagram_url")); }
#[test] fn todo_placeholders_are_listed() { assert!(!Content::load(..).unwrap().todo_placeholders().is_empty()); }
```

- [ ] **Step 2: Run and confirm the tests fail.** Run: `cargo test --lib content`. Expected: FAIL (the module is missing).

- [ ] **Step 3: Write the content files.** `en.toml` and `fr.toml` share exactly these keys (`home.highlights` is an array of exactly 3 `{title, body}` tables, and `team.achievements` is an array of strings):
  - `meta`: home_title, home_description, team_title, team_description, sponsors_title, sponsors_description, thanks_title, og_image_alt
  - `nav`: home, team, sponsors, switch_to (the *other* language's name, e.g. "English" in fr.toml), skip_to_content, menu
  - `home`: hero_kicker, hero_title, hero_subtitle, what_is_frc_title, what_is_frc_body, highlights, sponsor_cta_title, sponsor_cta_body, sponsor_cta_button, instagram_cta_title, instagram_cta_body, instagram_cta_button
  - `team`: story_title, story_body, members_title, mentors_title, robot_title, robot_body, achievements_title, achievements
  - `sponsors`: why_title, why_body, tiers_title, current_title, no_sponsors_yet, brochure_title, brochure_body, brochure_button, form_title, form_intro
  - `form`: name, organisation, email, phone, optional, interest, interest_other, message, submit, required_hint, errors_summary
  - `errors`: required, too_short, too_long, invalid_email, invalid_phone, invalid_interest, too_many_links, expired, rate_limited_title, rate_limited_body, send_failed_title, send_failed_body, not_found_title, not_found_body, back_home
  - `thanks`: title, body, back
  - `footer`: instagram, contact, first_attribution, rights

  The real facts go in the copy: team 12401, Morocco, "one of the first 10 FRC teams in Africa" ("l'une des 10 premières équipes FRC d'Afrique"). Everything else unknown is `[TODO: ...]`. `site.toml` has `team_name = "Placeholder"` and `default_lang = "fr"`. `team.toml` has 3 placeholder members and 1 mentor with no photo. `sponsors.toml` has 4 tiers (`bronze`, `silver`, `gold`, `title`) with `[TODO]` prices in MAD and an empty `current` list. The placeholder PDFs are minimal valid one-page PDFs reading "Sponsorship brochure – coming soon" / "Brochure de sponsoring – bientôt disponible". `content/README.md` explains in plain English how to edit each file, add a member photo, replace the brochures and change the Instagram link.

- [ ] **Step 4: Implement `Content::load`.** Parse each file with `toml::from_str`, mapping errors to `ContentError::Parse { file, message }` (serde's message already names the missing field). Then collect every problem into one `Vec<String>`: empty strings (found by serialising each `Strings` to `toml::Value` and walking it with a path such as `fr.toml: nav.team`), `highlights.len() != 3`, `instagram_url` not starting with `https://`, `contact_email` without `@`, unknown `Sponsor.tier`, and any referenced static path (photos, logos, brochures) missing under `static_dir`. `todo_placeholders()` returns the dotted paths of values containing `[TODO`. `main.rs` logs them at `warn` on startup.

- [ ] **Step 5: Run and confirm the tests pass.** Run: `cargo test --lib content`. Expected: 8 passed.

- [ ] **Step 6: Commit.** `git add src content static` then `git commit -m "feat: content model with startup validation and placeholder content"`

---

### Task 3: Language routing, page templates, SEO

**Files:**
- Create: `src/views.rs`, `src/routes/pages.rs`, `templates/base.html`, `templates/home.html`, `templates/team.html`, `templates/sponsors.html`, `templates/_contact_form.html`, `templates/thanks.html`, `templates/message.html`
- Modify: `src/lang.rs`, `src/routes/mod.rs`, `src/routes/seo.rs`, `tests/pages.rs`

**Interfaces:**
- Consumes: `Content`, `Strings`, `AppState`, `Config.base_url`
- Produces:
  - `impl Lang { pub fn from_code(s: &str) -> Option<Lang>; pub fn code(self) -> &'static str; pub fn other(self) -> Lang; pub const ALL: [Lang; 2] }`
  - `pub fn negotiate(accept_language: Option<&str>) -> Lang`: the highest-q tag whose primary subtag is `fr` or `en`, otherwise `Lang::Fr`
  - `pub struct Page<'a> { lang: Lang, t: &'a Strings, site: &'a Site, path_suffix: &'static str, title: &'a str, description: &'a str, base_url: &'a str, asset_version: &'a str }`. This is the shared layout context; `path_suffix` is e.g. `"team"` and is used for the language switch and `hreflang`.
  - `pub struct FormView<'a> { values: ContactForm, errors: BTreeMap<Field, &'a str>, banner: Option<&'a str>, token: String }` (`ContactForm`/`Field` come from Task 4. If Task 4 has not landed yet, this task depends on it: run Task 3 after Tasks 2 and 4.)
  - Templates: `HomeTpl`, `TeamTpl`, `SponsorsTpl { page, tiers, current, form: FormView }`, `ThanksTpl`, `MessageTpl { page, heading, body, show_email: bool }`
  - `pub fn render(t: impl Template, status: StatusCode) -> Response` (an error is logged and returned as a 500 with plain text)
  - `pub fn sponsors_page(state: &AppState, lang: Lang, form: FormView, status: StatusCode) -> Response`, used by Task 5 to re-render the page with errors
  - `pub fn message_page(state: &AppState, lang: Lang, kind: MessageKind) -> Response` with `pub enum MessageKind { NotFound, RateLimited, SendFailed }` → status 404/429/503
  - `asset_version`: the first 10 hex chars of the SHA-256 of `static/css/site.css`, computed in `main.rs` (and in `test_state()`)

- [ ] **Step 1: Write failing tests** in `src/lang.rs` and `tests/pages.rs`:

```rust
// lang.rs
assert_eq!(negotiate(Some("en-US,en;q=0.9,fr;q=0.8")), Lang::En);
assert_eq!(negotiate(Some("de-DE,fr;q=0.5,en;q=0.4")), Lang::Fr);
assert_eq!(negotiate(Some("garbage;;q=x")), Lang::Fr);
assert_eq!(negotiate(None), Lang::Fr);
// tests/pages.rs
#[tokio::test] async fn root_redirects_by_accept_language() // "/" + Accept-Language en → 302/303, Location "/en/"; no header → "/fr/"
#[tokio::test] async fn lang_without_slash_redirects()      // "/en" → 308, Location "/en/"
#[tokio::test] async fn pages_render_in_both_languages()    // for each of /fr/, /en/, /fr/team, /en/team, /fr/sponsors, /en/sponsors, /fr/sponsors/thanks: 200,
                                                             // body contains <html lang="fr"|"en">, the matching meta title from content, and site.instagram_url
#[tokio::test] async fn language_switch_keeps_page()        // /en/team body contains href="/fr/team"
#[tokio::test] async fn hreflang_alternates_present()       // /fr/sponsors contains rel="alternate" hreflang="en" href="{base_url}/en/sponsors"
#[tokio::test] async fn unknown_lang_is_french_404()        // /de/ → 404, lang="fr", contains fr errors.not_found_title
#[tokio::test] async fn unknown_path_404_uses_prefix_lang() // /en/nope → 404, lang="en"
#[tokio::test] async fn sponsors_page_lists_tiers_and_brochure() // /en/sponsors contains every tier name_en and href="/static/docs/sponsorship-en.pdf"
#[tokio::test] async fn static_files_served_with_cache()    // /static/css/site.css → 200, cache-control contains max-age
#[tokio::test] async fn robots_and_sitemap()                // robots.txt has "Sitemap: {base_url}/sitemap.xml"; sitemap.xml lists exactly 6 URLs: /fr/, /en/, /fr/team, /en/team, /fr/sponsors, /en/sponsors (not thanks)
```

- [ ] **Step 2: Run and confirm the tests fail.** Run: `cargo test`. Expected: the new tests fail.

- [ ] **Step 3: Implement `Lang` and `negotiate`.**

- [ ] **Step 4: Implement the templates.** `base.html` holds `<html lang>`, the meta description, canonical, `hreflang` alternates for both languages plus `x-default` → fr, Open Graph tags (`og:title`, `og:description`, `og:url`, `og:locale` `fr_MA`/`en_US`, `og:image` = `{base_url}/static/img/og.png`, alt from `meta.og_image_alt`), `<link rel="stylesheet" href="/static/css/site.css?v={{asset_version}}">`, a skip link, a header with nav and the language switch, `<main id="main">`, and a footer with the Instagram link (`rel="noopener"`, `target="_blank"`), a `mailto:` contact link, the FIRST attribution and the year. There is no `<script>` and no inline `style`. Content templates use only strings from `t`/`site`/`team`/`sponsors`. `_contact_form.html` contains `<form method="post" action="/{lang}/sponsors/contact" id="contact" novalidate>` with labelled inputs for every field. Invalid inputs get `aria-invalid="true"` and `aria-describedby` → the error id. There is an error summary at the top when there are errors, a hidden honeypot `<div class="hp" aria-hidden="true"><label>Website<input name="website" tabindex="-1" autocomplete="off"></label></div>`, and a hidden `token` input. A placeholder `static/css/site.css` with the `.hp` hiding rule and `static/img/og.png` are created here; real styling comes in Task 6.

- [ ] **Step 5: Implement the routes.** In `pages.rs`: `GET /` (redirect 303 via `negotiate`), `GET /{lang}` (308 → `/{lang}/`), `GET /{lang}/`, `/{lang}/team`, `/{lang}/sponsors`, `/{lang}/sponsors/thanks`. An unparseable `lang` → `message_page(.., NotFound)` in French. The router fallback derives the language from the first path segment (defaulting to French). Static files: `nest_service("/static", ServeDir::new(static_dir))` with `Cache-Control: public, max-age=31536000, immutable` for `/static/css/` and `/static/fonts/`, and `public, max-age=86400` for everything else (the team replaces images and PDFs under the same names). In `seo.rs`: `robots.txt` and `sitemap.xml` (the 6 content-page URLs with `xhtml:link` alternates).

- [ ] **Step 6: Run all tests.** Run: `cargo test`. Expected: all pass.

- [ ] **Step 7: Lints, then commit.** Run `cargo clippy --all-targets -- -D warnings`, then `git add src templates static tests` and `git commit -m "feat: bilingual pages, language routing, SEO"`

---

### Task 4: Form validation and spam defences (parallel with Task 2)

**Files:**
- Create: `src/form.rs`, `src/spam.rs`
- Modify: `src/state.rs` (the real `RateLimiter`), `src/lib.rs`

**Interfaces:**
- Consumes: `Config` (secret, min_fill_secs, rate_limit_per_hour, trust_proxy_headers)
- Produces:
  - `#[derive(Deserialize, Default, Clone)] pub struct ContactForm { pub name: String, pub organisation: String, pub email: String, pub phone: String, pub interest: String, pub message: String, pub website: String, pub token: String }` (raw POST body, all `#[serde(default)]`)
  - `#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)] pub enum Field { Name, Organisation, Email, Phone, Interest, Message }` with `fn id(self) -> &'static str` (the HTML input name)
  - `#[derive(Debug, PartialEq)] pub enum FormError { Required, TooShort, TooLong, InvalidEmail, InvalidPhone, InvalidInterest, TooManyLinks }` with `fn message(self, e: &Errors) -> &str` (maps to the `errors.*` strings)
  - `pub struct ValidContact { pub name: String, pub organisation: String, pub email: String, pub phone: Option<String>, pub interest: String, pub message: String }`
  - `pub fn validate(form: &ContactForm, tier_ids: &[&str]) -> Result<ValidContact, BTreeMap<Field, FormError>>`
  - `pub fn count_urls(s: &str) -> usize` (counts `http://`, `https://` and `www.` occurrences, case-insensitive)
  - `pub fn sign_token(secret: &[u8], issued_at: u64) -> String` → `"{issued_at}.{hex(hmac_sha256(secret, issued_at))}"`
  - `pub enum TokenCheck { Ok, Invalid, TooFast, Expired }`; `pub fn check_token(secret: &[u8], token: &str, now: u64, min_secs: u64) -> TokenCheck` (Expired when `now - issued_at > 86_400`; uses constant-time `verify_slice`)
  - `pub struct RateLimiter`; `RateLimiter::new(limit: u32, window: Duration)`; `fn check(&self, ip: IpAddr, now: Instant) -> bool` (true = allowed and recorded; `Mutex<HashMap<IpAddr, VecDeque<Instant>>>`, a sliding window that prunes old entries on each call and drops empty keys)
  - `pub fn client_ip(headers: &HeaderMap, peer: Option<IpAddr>, trust_proxy: bool) -> Option<IpAddr>`

- [ ] **Step 1: Write failing tests** in `src/form.rs` and `src/spam.rs`:

```rust
// form.rs  (helper good() returns a valid ContactForm; tiers = ["bronze","silver","gold","title"])
#[test] fn valid_form_passes_and_trims() // email "  Ana@Example.ma " → "Ana@Example.ma"; phone "" → None
#[test] fn required_fields_reported_together() // all empty → errors for Name, Organisation, Email, Interest, Message all == Required
#[test] fn accepts_accented_and_arabic_input() // name "Hélène Aït-Benali", org "Société Générale Maroc", name "سارة" → Ok, values unchanged
#[test] fn single_line_fields_flatten_newlines() // name "Bob\r\nBcc: x@y.z" → Ok, name == "Bob Bcc: x@y.z" (no '\r' or '\n')
#[test] fn message_length_counts_chars_not_bytes() // "é".repeat(2000) ok; 2001 → TooLong; 19 chars → TooShort
#[test] fn rejects_bad_email() // "a@b", "a b@c.ma", "@c.ma", "a@" → InvalidEmail; "x@sub.domain.ma" ok
#[test] fn rejects_bad_phone() // "+212 6 12-34-56-78" ok, "(0522) 12.34.56" ok, "call me" → InvalidPhone, 31 chars → TooLong
#[test] fn interest_must_be_tier_or_other() // "gold" ok, "other" ok, "diamond" → InvalidInterest
#[test] fn more_than_three_links_rejected() // 3 URLs ok, 4 → TooManyLinks on Message
// spam.rs
#[test] fn token_roundtrip() // check_token(s, &sign_token(s,100), 104, 3) == Ok
#[test] fn token_too_fast() // now 101 → TooFast
#[test] fn token_expired() // now 100+86_401 → Expired
#[test] fn token_tampered_or_garbage_invalid() // other secret / "abc" / "100.zz" / "" → Invalid
#[test] fn rate_limiter_allows_five_per_hour() // 5 × true, 6th false, same ip; other ip true; after now+3601s true again
#[test] fn client_ip_ignores_header_when_untrusted() // XFF "1.2.3.4", peer 10.0.0.1, trust=false → 10.0.0.1
#[test] fn client_ip_uses_last_valid_forwarded_when_trusted() // "1.1.1.1, 2.2.2.2" → 2.2.2.2; "1.1.1.1, garbage" → 1.1.1.1
#[test] fn client_ip_falls_back_when_header_garbage() // "nope" → peer
```

- [ ] **Step 2: Run and confirm the tests fail.** Run: `cargo test --lib form spam`. Expected: FAIL.

- [ ] **Step 3: Implement the form module.** Normalisation: trim all fields. In name, organisation, email and phone, replace every `char::is_control` with a space and collapse runs of whitespace. The message keeps newlines. Length rules come from Global Constraints. The email check (no regex crate): exactly one `@`, a non-empty local part, a domain containing `.` and not starting or ending with `.`, and no whitespace.

- [ ] **Step 4: Implement the spam module.**

- [ ] **Step 5: Run and confirm the tests pass.** Run: `cargo test --lib form spam`. Expected: 17 passed.

- [ ] **Step 6: Commit.** `git add src` then `git commit -m "feat: contact form validation and spam defences"`

---

### Task 5: Mailer and the contact POST handler

**Files:**
- Create: `src/mailer.rs`, `src/routes/contact.rs`, `tests/contact.rs`
- Modify: `src/routes/mod.rs`, `src/routes/pages.rs` (the sponsors GET issues a fresh token), `src/main.rs` (choose the mailer from `MailMode`), `tests/common/mod.rs`

**Interfaces:**
- Consumes: `validate`, `check_token`, `sign_token`, `RateLimiter`, `client_ip` (Task 4); `sponsors_page`, `message_page`, `FormView` (Task 3); `Content` (Task 2)
- Produces:
  - `pub struct ContactEmail { pub to: String, pub from: String, pub reply_to: String, pub subject: String, pub body: String }`
  - `ContactEmail::build(c: &ValidContact, interest_label: &str, lang: Lang, cfg: &Config, site: &Site) -> ContactEmail`. `interest_label` is the tier name in the page language, or `form.interest_other` for `other`. The subject is `"[Team {team_number}] Sponsor enquiry: {organisation} ({interest_label})"`. The body is a plain-text labelled list of every field, with the page language and the time in UTC.
  - `#[async_trait] pub trait Mailer: Send + Sync { async fn send(&self, email: ContactEmail) -> Result<(), MailError>; }`
  - `SmtpMailer::new(s: &SmtpSettings) -> Result<SmtpMailer, MailError>` (port 465 → `relay` with implicit TLS; otherwise `starttls_relay`; credentials from settings; 15 s timeout)
  - `LogMailer` (logs the full email at `info`)
  - `RecordingMailer { pub sent: Mutex<Vec<ContactEmail>>, pub fail: AtomicBool }` (public so integration tests can use it)
  - `tests/common`: `test_state_with(mailer: Arc<RecordingMailer>) -> AppState`; `post_form(app, uri, fields: &[(&str, &str)], forwarded_for: Option<&str>) -> (StatusCode, HeaderMap, String)`. This uses `MockConnectInfo(SocketAddr::from(([127,0,0,1], 9999)))`. `valid_fields(token: &str) -> Vec<(&str, String)>`.

- [ ] **Step 1: Write failing tests** in `tests/contact.rs` (state uses `min_fill_secs: 0`; tokens come from `sign_token(secret, now)`):

```rust
#[tokio::test] async fn valid_submission_sends_and_redirects() // 303 Location "/en/sponsors/thanks"; sent.len()==1; reply_to == form email; to == cfg.contact_to; subject contains org and the en tier name
#[tokio::test] async fn email_preserves_unicode()          // org "Société Générale" appears unchanged in subject and body
#[tokio::test] async fn invalid_submission_rerenders_with_errors() // missing email → 422; body contains fr errors.required, aria-invalid="true", the typed organisation value; sent.len()==0
#[tokio::test] async fn honeypot_pretends_success()        // website="http://spam" → 303 to thanks; sent.len()==0
#[tokio::test] async fn bad_token_pretends_success()       // token "garbage" → 303; sent.len()==0
#[tokio::test] async fn expired_token_shows_banner_keeps_input() // token issued 2 days ago → 422; body contains errors.expired and typed message
#[tokio::test] async fn sixth_post_in_hour_is_rate_limited() // 5 posts ok; 6th → 429, body contains site.contact_email
#[tokio::test] async fn trusted_proxy_rate_limits_per_forwarded_ip() // TRUST on: 5 posts with XFF 1.1.1.1 then 1 with 2.2.2.2 → last is 303 not 429
#[tokio::test] async fn send_failure_shows_fallback_email() // fail=true → 503; body contains site.contact_email; nothing panics
#[tokio::test] async fn sponsors_get_includes_fresh_token() // body contains name="token" value="<digits>.<64 hex>"
```

Also add a unit test in `src/mailer.rs`: `ContactEmail::build` subject equals the exact format above for a fixed input, and `phone: None` renders as `-` in the body.

- [ ] **Step 2: Run and confirm the tests fail.** Run: `cargo test --test contact`. Expected: FAIL.

- [ ] **Step 3: Implement `mailer.rs`.** For lettre, use `Message::builder().from().reply_to().to().subject().header(ContentType::TEXT_PLAIN).body(body)`. Address parse failures map to `MailError`. Log SMTP errors at `error` with the error text but no credentials.

- [ ] **Step 4: Implement `contact.rs`.** The flow, in order:
  1. Rate limit (on failure → `message_page(RateLimited)`).
  2. Honeypot is non-empty → 303 to thanks.
  3. `check_token`: `Invalid`/`TooFast` → 303 to thanks; `Expired` → re-render with the `errors.expired` banner (422).
  4. `validate`: errors → re-render (422) with the input kept and a fresh token.
  5. `mailer.send`: `Err` → `message_page(SendFailed)`; `Ok` → 303 `/{lang}/sponsors/thanks`.

  Log each spam drop at `info` with the reason and IP. The sponsors GET handler passes `sign_token(secret, now_unix)`.

- [ ] **Step 5: Choose the mailer in `main.rs`.** `MailMode::Smtp` → `SmtpMailer`, `Log` → `LogMailer`.

- [ ] **Step 6: Run all tests.** Run: `cargo test`. Expected: all pass.

- [ ] **Step 7: Lints, then commit.** Run `cargo clippy --all-targets -- -D warnings`, then `git add src tests` and `git commit -m "feat: sponsor contact form delivery with SMTP/log mailer"`

---

### Task 6: Visual design

**REQUIRED SKILL:** invoke `frontend-design:frontend-design` before writing any CSS.

**Files:**
- Create/replace: `static/css/site.css`, `static/fonts/*.woff2`, `static/img/og.png` (1200×630), `static/img/pattern.svg`, `static/favicon.svg`
- Modify: `templates/*.html` (markup and classes only; no new strings unless added to **both** `en.toml` and `fr.toml`)

**Interfaces:**
- Consumes: the templates and class hooks from Tasks 3 and 5. It must keep every `id`, form field `name`, `aria-*` attribute and the `.hp` honeypot hiding.
- Produces: the theme tokens as CSS custom properties at the top of `site.css`: `--color-bg`, `--color-surface`, `--color-text`, `--color-muted`, `--color-primary`, `--color-primary-contrast`, `--color-accent`, `--color-error`, `--font-display`, `--font-body`, `--radius`, `--space-1`…`--space-6`. A comment above them says "change these to the team's real colours".

- [ ] **Step 1: Follow the direction in spec §5.5.** Bold engineering and robotics energy, with a Moroccan zellige-inspired geometric pattern used sparingly (`pattern.svg` as a background texture on the hero and the footer). Mobile-first. Use logical properties only. Fonts: at most 2 families from Fontsource (OFL), WOFF2 with Latin and Latin-ext subsets (French accents), `font-display: swap`, preloaded in `base.html`. The nav collapses on narrow screens without JavaScript (a `<details>` element or a CSS-only pattern). `prefers-reduced-motion` is respected.

- [ ] **Step 2: Check page weight.** Run the server (`cargo run`), then fetch each page and add up the HTML, CSS and font bytes (PowerShell `Invoke-WebRequest`). Expected: under 200 KB per page, excluding photos.

- [ ] **Step 3: Check visually in the browser pane at 375 px and 1280 px wide** for `/fr/`, `/en/team` and `/fr/sponsors`, including the form with errors shown (submit it empty). Check text contrast of at least 4.5:1 for each colour pair in use.

- [ ] **Step 4: Run all tests.** Run: `cargo test`. Expected: all pass (markup changes must not break the assertions).

- [ ] **Step 5: Commit.** `git add static templates` then `git commit -m "feat: visual design"`

---

### Task 7: Docker, docs, final verification

**Files:**
- Create: `Dockerfile`, `.dockerignore`
- Modify: `.github/workflows/ci.yml` (add a `docker` job: `docker build .`), `README.md`

- [ ] **Step 1: Write the Dockerfile.** Builder stage `rust:1-slim-bookworm` (`cargo build --release --locked`, with the dependency layer cached by building against a dummy `main.rs` first). Runtime stage `debian:bookworm-slim` with `ca-certificates`, a non-root user, `COPY` the binary, `content/` and `static/`, `ENV MAIL_MODE=smtp PORT=8080`, `EXPOSE 8080`, `HEALTHCHECK` on `/healthz`. `.dockerignore` excludes `target/`, `.git/`, `.env`.

- [ ] **Step 2: Update the README.** Explain how to run locally (`cargo run`, then open `http://localhost:8080`), how to run the tests, every env var (a link to `.env.example`), how to edit content (a link to `content/README.md`), how to deploy (any Docker host; set `TRUST_PROXY_HEADERS=true` behind a proxy; mount `CONTENT_DIR` to update content without a rebuild), and that `[TODO]` placeholders are listed in the startup logs.

- [ ] **Step 3: Run the full verification.** Run: `cargo fmt --check; cargo clippy --all-targets -- -D warnings; cargo test; cargo build --release`. Expected: all succeed. Then start the release binary with `$env:MAIL_MODE='log'; $env:FORM_SECRET=('x'*32); .\target\release\team12401.exe`, and check `/`, `/fr/`, `/en/sponsors`, and a real form submission (wait more than 3 seconds before submitting): the logged email appears and the thank-you page shows.

- [ ] **Step 4: Run the accessibility audit.** Invoke `design:accessibility-review` on `/fr/` and `/fr/sponsors` (with form errors shown), and fix the findings.

- [ ] **Step 5: Request the whole-branch review.** Invoke `superpowers:requesting-code-review` and fix the confirmed findings.

- [ ] **Step 6: Commit and push the branch.** `git add Dockerfile .dockerignore .github README.md` then `git commit -m "chore: Dockerfile, docs"`, then `git push -u origin feat/website-design`. Confirm that CI is green on GitHub.
