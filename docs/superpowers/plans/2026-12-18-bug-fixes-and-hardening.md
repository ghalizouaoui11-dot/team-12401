# Team 12401 Website Bug Fixes & Hardening Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fix all 33 verified bugs from the Team 12401 website code review—hardening rate-limiting and DoS defences, eliminating silent sponsor message loss, fixing WCAG 2.1 AA accessibility and form UX defects, tightening config/content/Docker/CI validation, and closing all test blind spots.

**Architecture:** Incremental, TDD-first hardening across the existing Axum + Askama Rust server without adding new runtime dependencies or changing the database-free single-binary architecture. Tasks are ordered from foundational config/content/spam primitives up through routes, views/templates/CSS, Docker/CI, and full integration test coverage so every commit compiles and passes the full test suite.

**Tech Stack:** Rust stable (edition 2024, Rust 1.100), tokio, axum 0.8, askama 0.16, tower-http 0.7, serde + toml, lettre 0.11 (rustls), hmac + sha2 + hex, tracing.

**Spec:** `docs/superpowers/specs/2026-12-17-team-website-design.md` (and verified findings from the 2026-12-18 full-repo code review)

**Execution notes:** Tasks 1 and 2 touch mostly disjoint files except `src/content.rs` (Task 1 fixes the Windows CRLF test line in `src/content.rs`, Task 2 extends `src/content.rs` validation), so execute Tasks 1 → 2 → 3 → 4 → 5 → 6 → 7 sequentially to avoid merge conflicts. Task 6 may run in parallel with Task 5 only after Task 4 settles `GET /` (`302`) and the honeypot field name (`extra_info`).

## Global Constraints

- Routes are prefixed with a language: `/fr/...` and `/en/...`. `/` redirects using `Accept-Language`, **default `fr`** (`site.toml:default_lang`).
- No visible text is hard-coded in templates; every user-facing string comes from `content/{en,fr}.toml` or the other content files.
- Startup fails with a clear message if a content file is missing, a key is missing in either language, a string is empty, a URL/slug is invalid, or a referenced/core file under `static/` does not exist.
- Anti-goal #1: **Sponsor messages must never be lost silently.** Only the hidden honeypot silently drops bot submissions; time-trap/invalid/expired/clock-skew tokens re-render `422` with preserved input and a fresh token.
- Form fields: name* (≤100 chars), organisation* (≤150), email* (≤254, valid `lettre::Address`), phone (optional, ≤30, only `0-9 + ( ) - . space` and ≥1 digit when non-empty), interest* (tier `id` from `sponsors.toml` or `other`), message* (**20–2000 Unicode chars**, control chars except `\n`/`\t` stripped).
- Spam & DoS rules: honeypot field `extra_info` (non-profile name, `autocomplete="one-time-code"`); single-use signed token with 128-bit nonce, minimum fill time **3 seconds** (`Config.min_fill_secs`), TTL **2 hours** (`7_200` s); **5 POSTs per IPv4 / IPv6 `/64` per hour** with bounded map capacity; contact POST body limit **16 KiB**; >**3 URLs** rejected.
- Security headers: CSP includes `object-src 'none'` (no inline scripts/styles); `X-Content-Type-Options: nosniff`; `Referrer-Policy: strict-origin-when-cross-origin`; `X-Frame-Options: DENY`; `Permissions-Policy: camera=(), microphone=(), geolocation=()`; conditional `Strict-Transport-Security` when `BASE_URL` uses `https://`.
- Accessibility: WCAG 2.1 AA (≥4.5:1 text contrast, ≥3:1 non-text UI contrast, labelled error summary links, accurate `aria-current="page"`, logical CSS properties preserved for future RTL, `<200 KB` page budget before photos).
- Cross-platform: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` pass cleanly on both Windows 11 (MSVC) and Linux (GitHub Actions / Docker).

## Review Focus

1. **IPv6 `/64` rotation and IPv4-mapped IPv6 (`::ffff:1.2.3.4`)**: An attacker rotating the host suffix of an IPv6 `/64` or alternating IPv4 and `::ffff:` must hit the same 5/hour rate-limit bucket, and flooding thousands of distinct subnets must stay bounded in memory. → Task 3 tests `rate_limiter_groups_ipv6_by_64_and_normalizes_v4_mapped`, `rate_limiter_enforces_max_keys_cap`; Task 7 test `ipv6_same_64_shares_rate_limit_bucket`.
2. **Oversized or maliciously escaped contact POST bodies**: Sending a >16 KiB POST body to `POST /{lang}/sponsors/contact` must fail immediately with `413 Payload Too Large` before allocating form strings or reflecting HTML. → Task 4 & Task 7 test `oversized_contact_post_is_rejected_with_413`.
3. **Autofill / clock-skew / secret-rotation sponsor submissions**: A real sponsor whose token is `TooFast`, `ClockSkew`, `Invalid`, or `Expired` must see `422` with every typed field preserved and a fresh working token—never a silent `303` to `/thanks`. → Task 4 tests `too_fast_invalid_and_clock_skew_rerender_and_keep_input`; Task 7 updates `tests/contact.rs`.
4. **Windows CRLF checkouts and `.env` whitespace**: `cargo test` must pass on CRLF checkouts, and whitespace-padded `BASE_URL`/`SMTP_HOST`/`CONTACT_FROM`/`CONTACT_TO` must be trimmed at startup while malformed `BASE_URL` or `TRUST_PROXY_HEADERS` typos fail fast. → Task 1 tests `highlights_must_be_exactly_three`, `trims_env_values_and_validates_base_url_and_trust_proxy`.
5. **CSS-referenced assets & static path traversal**: Every font (`latin` + `latin-ext`, `400`/`700`/`800`), `pattern.svg`, and `og.png` must return `200`, while `/static/../Cargo.toml` and `/static/%2e%2e/content/site.toml` must never leak files outside `static/`. → Task 7 tests `static_path_traversal_is_blocked`, `crawling_from_both_home_pages_finds_no_broken_links` (extended to parse CSS `url(...)` and `og:image`).

---

## File Structure

```
.gitattributes                  Enforce LF line endings + binary rules for webp/jpg/jpeg
.gitignore                      Add .superpowers/
.dockerignore                   Exclude OS/editor junk (.DS_Store, Thumbs.db, nested .env, tests, docs)
Cargo.toml                      Pin rust-version = "1.100"; narrow tokio features
Dockerfile                      ${PORT:-8080} HEALTHCHECK fallback; pin Rust minor version
.github/workflows/ci.yml        Least-privilege permissions, timeouts, --locked, HEALTHCHECK + static asset smoke checks, 302 & extra_info updates
README.md, TESTING.md           Fix /app/static volume-mount docs and sitemap test update guide
src/main.rs                     Log listener.local_addr(); replace .expect() with clean error exit; wire SpentTokens
src/config.rs                   Trim values, validate BASE_URL/PORT/SMTP_PORT/TRUST_PROXY_HEADERS/FORM_SECRET, redact Debug
src/state.rs                    Add spent_tokens: Arc<SpentTokens> to AppState and test_state()
src/content.rs                  Fix CRLF test, validate Sponsor.url/instagram_url/contact_email/tier.id/Windows paths/non-empty collections/core static assets, localize Tier.price, flag team_name="Placeholder", add new UI/error strings
src/spam.rs                     IPv6 /64 + v4-mapped bounded RateLimiter with reserve/release/retry_after, single-use nonce tokens (2h TTL) + SpentTokens, strict parse_forwarded, fix //www. URL bypass
src/form.rs                     Rename honeypot to extra_info, move lettre::Address check into validate(), require digit in phone, strip control chars in message
src/lang.rs                     RFC 9110 Accept-Language negotiation (case-insensitive Q=, *, q=0 exclusion, duplicate q= rejection)
src/mailer.rs                   20s total timeout on SmtpMailer::send; offline unit tests for SmtpMailer::new (587, 465, invalid host)
src/views.rs                    PageSection enum (fix aria-current & og:url), og_locale_alternate, tier_price, labelled FormView::summary, 422 title prefix, no_store on message_page, warn on missing site.css
src/routes/mod.rs               16 KiB contact body limit, object-src 'none' + X-Frame-Options + Permissions-Policy + conditional HSTS, 308 trailing-slash redirects on subpages
src/routes/pages.rs             302 Found on GET / and GET /{lang}/sponsors/contact
src/routes/contact.rs           Check lang before Form extraction, honeypot extra_info, 422 re-render on TooFast/ClockSkew/Invalid/Replay, refund rate-limit on SMTP 503, no_store + Retry-After on 429/503
src/routes/seo.rs               no_store on /healthz, XML-escape sitemap URLs
content/{en,fr,sponsors}.toml   Add interest_placeholder, too_fast, title_prefix, new_tab_hint, explicit 20-char too_short, price_en/price_fr
content/README.md               Document price_en/price_fr
templates/*.html                Suppress OG on noindex, og:locale:alternate, footer direct links, new-tab sr-only hints, labelled error summary with <h3>, empty <select> option, minlength="20", extra_info honeypot, download attr, tier_price
static/css/site.css             Fix nav underline contrast, .sponsor-logos SVG sizing, .sr-only, forced-colors menu label, mobile hero opacity, overflow-wrap, tier gauge contrast, minmax(0,1fr), @media print
static/img/placeholder-logo.svg Add explicit width="240" height="120"
static/docs/sponsorship-fr.pdf  Fix clipped placeholder text and use "partenariat"
tests/{common/mod,contact,pages,workflows}.rs  Update for 302/extra_info/422 token behavior + close all coverage gaps
```

---

### Task 1: Cross-Platform Line Endings, Config Hardening & Mailer Safety

**Files:**
- Modify: `.gitattributes:1-3`, `.gitignore:1-15`
- Modify: `src/content.rs:610-621`
- Modify: `src/config.rs:14-175`
- Modify: `src/mailer.rs:127-155`
- Modify: `src/main.rs:68-86`

**Interfaces:**
- Produces:
  - `Config` & `SmtpSettings`: custom `std::fmt::Debug` redacting `pass` and `form_secret` as `"[REDACTED]"`.
  - `Config::from_lookup`: trims `BASE_URL`, `SMTP_HOST`, `SMTP_USER`, `CONTACT_FROM`, `CONTACT_TO`, `CONTENT_DIR`, `STATIC_DIR`; validates `BASE_URL` whenever set (non-empty host, no whitespace/control/`?`/`#`/`&`/`<`/`>`/`"`/`'`, strips trailing `/`); rejects `PORT=0` and `SMTP_PORT=0`; strictly parses `TRUST_PROXY_HEADERS` (`true|1|yes` / `false|0|no`, else `ConfigError::Invalid`); validates `FORM_SECRET.trim().chars().count() >= 32` (and rejects leading/trailing whitespace in release).
  - `SmtpMailer::send`: enforces a 20-second total deadline (`tokio::time::timeout`) around `self.transport.send(message)`.

- [ ] **Step 1: Confirm existing CRLF test failure and write failing config & mailer tests**

Run `cargo test --lib content::tests::highlights_must_be_exactly_three` (on Windows CRLF checkout it fails at `src/content.rs:620`).

Add failing unit tests in `src/config.rs`:
```rust
#[test]
fn debug_redacts_secrets() {
    let env = [
        ("BASE_URL", "https://team12401.ma"),
        ("FORM_SECRET", "super-secret-hmac-key-0123456789abcd"),
        ("SMTP_HOST", "smtp.example.com"),
        ("SMTP_USER", "user@example.com"),
        ("SMTP_PASS", "super-secret-smtp-pass"),
        ("CONTACT_FROM", "from@example.com"),
        ("CONTACT_TO", "to@example.com"),
    ];
    let c = Config::from_lookup(lookup(&env), true).unwrap();
    let dbg = format!("{c:?}");
    assert!(!dbg.contains("super-secret-smtp-pass"));
    assert!(!dbg.contains("super-secret-hmac-key"));
    assert!(dbg.contains("[REDACTED]"));
}

#[test]
fn trims_env_values_and_rejects_bad_base_url_ports_and_trust_proxy() {
    // Trims BASE_URL (and strips trailing '/'), SMTP_HOST, CONTACT_FROM, CONTACT_TO, CONTENT_DIR, STATIC_DIR
    // Rejects BASE_URL="https://", "https://a.ma?x=1&y=2", "https://a.ma\r\n" in both debug and release
    // Rejects PORT="0", SMTP_PORT="0"
    // Rejects TRUST_PROXY_HEADERS="on" and "ture"; accepts "false", "0", "no"
    // Rejects release FORM_SECRET with 32 spaces + "a"
}
```

Add failing unit tests in `src/mailer.rs`:
```rust
#[test]
fn smtp_mailer_builds_for_port_587_and_465_and_rejects_bad_host() {
    for port in [587, 465] {
        let s = SmtpSettings {
            host: "smtp.example.com".into(),
            port,
            user: "u".into(),
            pass: "p".into(),
        };
        assert!(SmtpMailer::new(&s).is_ok(), "port {port}");
    }
    let bad = SmtpSettings {
        host: "bad host name".into(),
        port: 587,
        user: "u".into(),
        pass: "p".into(),
    };
    assert!(SmtpMailer::new(&bad).is_err());
}
```

- [ ] **Step 2: Run tests to verify failures**

Run: `cargo test --lib config::tests mailer::tests content::tests::highlights_must_be_exactly_three`
Expected: FAIL on the new config tests and `highlights_must_be_exactly_three` (on CRLF checkouts).

- [ ] **Step 3: Implement Task 1 fixes**

1. In `.gitattributes`, add `* text=auto eol=lf` and binary rules for `*.webp`, `*.jpg`, `*.jpeg`. In `.gitignore`, add `.superpowers/`.
2. In `src/content.rs:610-621`, rewrite `highlights_must_be_exactly_three` to find the end of the last `[[home.highlights]]` block line-by-line (splitting on empty/whitespace-only lines instead of literal `"\n\n"`).
3. In `src/config.rs`:
   - Remove `#[derive(Debug)]` from `SmtpSettings` and `Config`; implement `std::fmt::Debug` manually using `f.debug_struct(...)` with `"[REDACTED]"` for `pass` and `form_secret`.
   - Trim returned strings from `BASE_URL`, `SMTP_HOST`, `SMTP_USER`, `CONTACT_FROM`, `CONTACT_TO`, `CONTENT_DIR`, `STATIC_DIR`.
   - Validate `BASE_URL` via a helper `validate_base_url(raw: &str) -> Result<String, ConfigError>`: trim, strip trailing `/`, require `http://` or `https://` followed by a non-empty host (does not start with `/` or `:`), forbid ASCII whitespace/control chars, `?`, `#`, `&`, `<`, `>`, `"`, `'`. Run whenever `BASE_URL` is set (debug or release).
   - Reject `port == 0` for both `PORT` and `SMTP_PORT`.
   - Parse `TRUST_PROXY_HEADERS` strictly: `"true" | "1" | "yes" => true`, `"false" | "0" | "no" => false`, other => `Err(ConfigError::Invalid("TRUST_PROXY_HEADERS", ...))`.
   - For `FORM_SECRET` in release mode, reject leading/trailing whitespace or `s.trim().chars().count() < MIN_SECRET_LEN`.
4. In `src/mailer.rs:146-154`, wrap `self.transport.send(message)` in `tokio::time::timeout(Duration::from_secs(20), ...)`, mapping timeout to `MailError::Transport("smtp send timed out".into())`.
5. In `src/main.rs:68-85`, log `listener.local_addr()` (falling back to `addr`) and replace `.expect("server error")` with `if let Err(e) = ... { tracing::error!("server error: {e}"); std::process::exit(1); }`.

- [ ] **Step 4: Run tests to verify all pass**

Run: `cargo test`
Expected: All unit and integration tests PASS (0 failed).

- [ ] **Step 5: Commit**

```bash
git add .gitattributes .gitignore src/content.rs src/config.rs src/mailer.rs src/main.rs
git commit -m "fix: harden config validation, redact debug secrets, timeout SMTP, fix CRLF test"
```

---

### Task 2: Content Validation & Localization Hardening

**Files:**
- Modify: `src/content.rs:95-145, 220-298, 373-467`
- Modify: `content/en.toml:66-95`, `content/fr.toml:66-95`, `content/sponsors.toml:1-44`, `content/README.md`
- Modify: `src/views.rs:116-123` (temporary `tier_price` bridge so build stays green), `templates/sponsors.html:15`
- Modify: `src/form.rs` (`fixture_errors()` in tests for any new `Errors` fields)

**Interfaces:**
- Consumes: `Config` from Task 1.
- Produces:
  - `Tier`: `pub price_en: String`, `pub price_fr: String`, `pub fn price(&self, lang: Lang) -> &str`.
  - `FormStrings`: adds `pub interest_placeholder: String` and `pub honeypot: String`.
  - `Errors`: adds `pub too_fast: String`, `pub title_prefix: String`, and updates `too_short` to state the 20-character minimum.
  - `Meta`: adds `pub new_tab_hint: String` (e.g., `"opens in a new tab"` / `"ouvre dans un nouvel onglet"`).
  - `Content::todo_placeholders(&self) -> Vec<String>`: case-insensitive `[TODO` match plus `"site.toml: team_name"` when `team_name.eq_ignore_ascii_case("placeholder")`.
  - `Content::problems`: validates `Sponsor.url` (`http://`/`https://` + host, no whitespace/controls), `site.instagram_url` (non-empty host, no whitespace), non-TODO `site.contact_email` (`lettre::Address`), `tier.id` (`^[a-z0-9][a-z0-9_-]*$` & `!= "other"`), non-empty collections (`tiers`, `perks_en`/`perks_fr` equal length, `members`, `mentors`, `achievements`), safe relative static paths (no `\\`, all `Component::Normal`), and core static assets (`css/site.css`, `img/og.png`, `img/pattern.svg`, `favicon.svg`).

- [ ] **Step 1: Write failing content validation tests** (in `src/content.rs` `#[cfg(test)]`)

Add unit tests asserting startup rejection for:
- `sponsor_url_must_be_valid_http_or_https`: rejects `"javascript:alert(1)"`, `"www.acme.ma"`, `"https://"`.
- `instagram_url_and_contact_email_strict_validation`: rejects `instagram_url = "https://"`, rejects non-TODO `contact_email = "bad email@example.ma"`.
- `tier_id_must_be_ascii_slug`: rejects `"gold "`, `" other "`, `"gold tier"`.
- `check_static_rejects_backslashes_and_drive_paths`: rejects `"img\\placeholder-logo.svg"` and `"C:/Windows/win.ini"`.
- `empty_collections_and_mismatched_perk_counts_rejected`: rejects empty `perks_en`, mismatched `perks_en.len() != perks_fr.len()`, empty `members`.
- `missing_core_static_asset_is_rejected`: removing `css/site.css` or `img/og.png` fails `Content::load`.
- `todo_placeholders_flags_working_team_name`: `c.todo_placeholders()` contains `"site.toml: team_name"`.

- [ ] **Step 2: Run tests to verify failures**

Run: `cargo test --lib content::tests`
Expected: FAIL on all 7 new tests.

- [ ] **Step 3: Implement validation rules, localized `Tier.price`, and new content keys**

1. Update `content/sponsors.toml`: replace `price = "[TODO: price in MAD]"` with `price_en = "[TODO: price in MAD]"` and `price_fr = "[TODO : montant en MAD]"` on all 4 tiers; update `content/README.md` to document `price_en`/`price_fr`.
2. Update `content/en.toml` and `content/fr.toml`:
   - Under `[meta]`: add `new_tab_hint = "opens in a new tab"` / `"ouvre dans un nouvel onglet"`.
   - Under `[form]`: add `interest_placeholder = "Select an option"` / `"Choisissez une option"` and `honeypot = "Leave this blank"` / `"Laisser ce champ vide"`.
   - Under `[errors]`:
     - Update `too_short` to `"Please write at least 20 characters."` / `"Merci d'écrire au moins 20 caractères."`.
     - Add `too_fast = "Your message was sent too quickly or the form session reset. Your text has been kept, please press Send message again."` / `"Votre message a été envoyé trop rapidement ou la session du formulaire a été réinitialisée. Votre texte a été conservé, merci d'appuyer de nouveau sur Envoyer le message."`.
     - Add `title_prefix = "Error: "` / `"Erreur : "`.
3. Update structs in `src/content.rs`, `fixture_errors()` in `src/form.rs`, `Page::tier_price` in `src/views.rs`, and `templates/sponsors.html:15` (`{{ page.tier_price(tier) }}`).
4. Implement all validation checks in `Content::problems()` and `Content::todo_placeholders()` in `src/content.rs`.

- [ ] **Step 4: Run tests to verify all pass**

Run: `cargo test`
Expected: All tests PASS.

- [ ] **Step 5: Commit**

```bash
git add src/content.rs src/form.rs src/views.rs templates/sponsors.html content/en.toml content/fr.toml content/sponsors.toml content/README.md
git commit -m "fix: tighten content startup validation and localize tier prices and error strings"
```

---

### Task 3: Rate Limiter, Single-Use Anti-Spam Tokens & Input Validation Security

**Files:**
- Modify: `src/spam.rs:1-291`
- Modify: `src/state.rs:1-68`
- Modify: `src/main.rs:59-67`
- Modify: `src/form.rs:18-185`
- Modify: `src/lang.rs:37-107`
- Modify: `src/routes/contact.rs` & `templates/_contact_form.html` & `tests/common/mod.rs` (minimal compilation glue for `extra_info` and `sign_token` / `RateLimiter` / `SpentTokens` signatures; behavior tests live in Tasks 4 & 7)

**Interfaces:**
- Produces:
  - `src/spam.rs`:
    - `pub const TOKEN_MAX_AGE_SECS: u64 = 7_200;`
    - `pub fn sign_token(secret: &[u8], issued_at: u64) -> String` producing `"{issued_at}.{nonce_hex_32}.{hmac_hex_64}"` using OS randomness (`getrandom` or `RandomState` + `SystemTime`/atomic counter — note `getrandom` is already in `Cargo.lock` via `ring`/`rustls`, or use `std::collections::hash_map::RandomState` mixed with `AtomicU64` + `SystemTime` hashed via SHA-256 to avoid adding any new direct dependency in `Cargo.toml`!).
    - `pub enum TokenCheck { Ok(String), Invalid, TooFast, ClockSkew, Expired }` (`Ok(nonce)` returns the verified nonce string).
    - `pub struct SpentTokens` with `pub fn new(ttl: Duration, max_entries: usize) -> Self` and `pub fn mark_if_unused(&self, nonce: &str, now: Instant) -> bool`.
    - `RateLimiter`:
      - Normalizes keys: IPv4-mapped IPv6 → IPv4; IPv6 → masked `/64` (`u128 & !0xffff_ffff_ffff_ffff`).
      - Bounded to `max_keys: usize` (default `10_000`), periodic global prune every 60s + `shrink_to`, per-call prune of caller's `VecDeque`.
      - `pub fn check(&self, ip: IpAddr, now: Instant) -> Result<(), u64>` (returns `Err(retry_after_secs)` when limited) and `pub fn release(&self, ip: IpAddr, ts: Instant)` (pops the exact timestamp if SMTP delivery fails).
    - `parse_forwarded`: rejects non-`u16` ports and trailing text after `]`.
    - `count_urls`: catches protocol-relative `//www.` links.
  - `src/state.rs`: `AppState` gains `pub spent_tokens: Arc<SpentTokens>`.
  - `src/form.rs`: `ContactForm.extra_info` replaces `website`; `validate()` includes `lettre::Address` check, digit-in-phone check, and strips control chars other than `\n`/`\t` from `message`.
  - `src/lang.rs`: RFC 9110 `negotiate(header: Option<&str>, default: Lang) -> Lang`.

- [ ] **Step 1: Write failing unit tests for `spam`, `form`, and `lang`**

In `src/spam.rs`:
- `rate_limiter_groups_ipv6_by_64_and_normalizes_v4_mapped`: 5 hits across distinct hosts in `2001:db8:1:2::1..5` exhaust the bucket; `2001:db8:1:2::ff` returns `Err(retry_after > 0)`; `::ffff:203.0.113.5` shares bucket with `203.0.113.5`.
- `rate_limiter_release_refunds_failed_delivery`: 5 checks + 1 release allows a 6th check.
- `rate_limiter_enforces_max_keys_cap`: inserting beyond `max_keys` fails closed without growing map beyond `max_keys`.
- `token_includes_unique_nonce_and_spent_tokens_blocks_replay`: two `sign_token` calls at same timestamp differ; `check_token` returns `Ok(nonce)`; `SpentTokens::mark_if_unused` returns `true` once then `false`; `now < issued_at` returns `TokenCheck::ClockSkew`; age `7_201` returns `Expired`.
- `parse_forwarded_rejects_malformed_ports`: `"[2001:db8::1]garbage"` and `"1.2.3.4:notaport"` fall back to `peer`.
- `count_urls_counts_protocol_relative_www`: `"//www.a.com //www.b.com //www.c.com //www.d.com"` returns `4`.

In `src/form.rs`:
- `validate_rejects_lettre_unparseable_email_alongside_other_errors`: submitting empty `name` + `email = "a..b@example.ma"` returns BOTH `Field::Name` and `Field::Email` in one pass.
- `rejects_punctuation_only_phone`: `"---"`, `"+"`, `"((("` fail with `FormError::InvalidPhone`.
- `message_strips_control_chars_keeping_newlines_and_tabs`: `"\x1b[31mHello\x00\tWorld\nline2 extra chars"` becomes `"[31mHello\tWorld\nline2 extra chars"` (no `\x1b` or `\x00`).

In `src/lang.rs`:
- `negotiate_handles_uppercase_q_wildcard_and_zero_exclusion`:
  - `"en;Q=0.9, fr;q=0.5"` → `Lang::En`
  - `"de-DE, fr;q=0, *;q=0.5"` (default `Fr`) → `Lang::En`
  - `"*;q=0.9, en;q=0.5"` (default `Fr`) → `Lang::Fr`
  - `"en;q=0.1;q=0.9"` ignored as malformed → default.

- [ ] **Step 2: Run tests to verify failures**

Run: `cargo test --lib spam::tests form::tests lang::tests`
Expected: FAIL on the new tests.

- [ ] **Step 3: Implement `src/spam.rs`, `src/state.rs`, `src/main.rs`, `src/form.rs`, `src/lang.rs`**

1. Implement `RateLimiter` key normalization (`normalize_ip`), `max_keys` cap, periodic prune, `check() -> Result<(), u64>`, and `release(ip, ts)` in `src/spam.rs`.
2. Implement `nonce` generation (SHA-256 over `RandomState` + `SystemTime` + `AtomicU64`, truncated to 16 bytes / 32 hex chars), 3-part HMAC over `"{issued_at}.{nonce}"`, `TOKEN_MAX_AGE_SECS = 7_200`, `TokenCheck::ClockSkew`, and `SpentTokens` in `src/spam.rs`. Wire `SpentTokens` into `AppState` (`src/state.rs`, `src/main.rs`).
3. Harden `parse_forwarded` and fix `count_urls` in `src/spam.rs`.
4. Update `src/form.rs`: rename `website` → `extra_info`, add `email.parse::<lettre::Address>().is_ok()` to `email_ok`, require `phone.chars().any(|c| c.is_ascii_digit())` when `!phone.is_empty()`, and strip control chars except `\n` and `\t` from `message`.
5. Update `src/lang.rs::negotiate` per RFC 9110 §12.4.2.
6. Update existing callers (`src/routes/contact.rs`, `templates/_contact_form.html`, `tests/common/mod.rs`, `tests/contact.rs`) to compile with the new `extra_info`, `TokenCheck::Ok(_)`, and `RateLimiter::check` types.

- [ ] **Step 4: Run full test suite to verify**

Run: `cargo test`
Expected: All tests PASS.

- [ ] **Step 5: Commit**

```bash
git add src/spam.rs src/state.rs src/main.rs src/form.rs src/lang.rs src/routes/contact.rs templates/_contact_form.html tests/
git commit -m "fix: harden rate limiter (IPv6 /64, bounded), single-use tokens, form validation, and Accept-Language"
```

---

### Task 4: Contact Route Hardening, Routing/HTTP Semantics, SEO & Security Headers

**Files:**
- Modify: `src/routes/mod.rs:18-78`
- Modify: `src/routes/contact.rs:20-142`
- Modify: `src/routes/pages.rs:19-94`
- Modify: `src/routes/seo.rs:14-68`
- Modify: `src/views.rs:20-30, 349-382`

**Interfaces:**
- Consumes: `RateLimiter::check`/`release`, `TokenCheck::{Ok, Invalid, TooFast, ClockSkew, Expired}`, `SpentTokens`, and `Errors::too_fast` from Tasks 2–3.
- Produces:
  - `POST /{lang}/sponsors/contact`: wrapped in `DefaultBodyLimit::max(16 * 1024)`; checks `Lang::from_code` before `Form` rejection; honeypot (`extra_info`) silently redirects `303`; `TooFast`/`ClockSkew`/`Invalid`/replayed-nonce/`Expired` all re-render `422` (`no_store`) with preserved input and fresh token; `429` sets `Cache-Control: no-store` and `Retry-After`; SMTP `503` releases the rate-limit slot and sets `Cache-Control: no-store`; successful send consumes the token nonce.
  - `src/routes/mod.rs`: `CSP` includes `object-src 'none'`; adds `X-Frame-Options: DENY`, `Permissions-Policy: camera=(), microphone=(), geolocation=()`, and conditional `Strict-Transport-Security: max-age=31536000; includeSubDomains` when `base_url.starts_with("https://")`; adds `308` redirects for `/{lang}/team/`, `/{lang}/sponsors/`, `/{lang}/sponsors/thanks/`.
  - `GET /` and `GET /{lang}/sponsors/contact`: return `302 Found` (`StatusCode::FOUND`).
  - `GET /healthz`: returns `200` with `Cache-Control: no-store`.
  - `GET /sitemap.xml`: XML-escapes URLs; `trim_base` trims whitespace before stripping `/`.

- [ ] **Step 1: Write failing unit tests for routes, headers, SEO, and contact handler**

In `src/routes/mod.rs` tests:
- `security_headers_include_frame_options_permissions_and_conditional_hsts`: checks `object-src 'none'` in CSP, `x-frame-options: DENY`, `permissions-policy`, HSTS absent on `http://` and present on `https://`.
- `trailing_slash_subpages_redirect_308`: `/fr/team/`, `/en/sponsors/`, `/fr/sponsors/thanks/` return `308` to `/fr/team`, `/en/sponsors`, `/fr/sponsors/thanks`.

In `src/routes/seo.rs` tests:
- `healthz_is_no_store`: `healthz()` returns `Cache-Control: no-store` and body `"ok"`.
- `sitemap_xml_escapes_special_chars`: `base_url` containing `&` or `<` is escaped to `&amp;` / `&lt;`.

In `src/routes/pages.rs` tests:
- `root_and_contact_get_return_302_found`: assert `StatusCode::FOUND` on `GET /` and `GET /fr/sponsors/contact`.

In `src/routes/contact.rs` & `tests/contact.rs`:
- Update `too_fast_submission_pretends_success` & `bad_token_pretends_success` → `too_fast_and_invalid_tokens_rerender_422_and_keep_input`: assert `422`, `Cache-Control: no-store`, preserved user input, localized banner, fresh token, and 0 sent emails.
- Add `token_replay_is_rejected_with_422`, `send_failure_refunds_rate_limit_and_sets_no_store`, `rate_limited_sets_no_store_and_retry_after`, `oversized_post_body_returns_413`, `unknown_lang_non_form_post_returns_404`.

- [ ] **Step 2: Run tests to verify failures**

Run: `cargo test --lib routes:: && cargo test --test contact`
Expected: FAIL on the new/updated route tests.

- [ ] **Step 3: Implement route, header, contact, and SEO fixes**

1. Update `src/routes/mod.rs`: add `object-src 'none'` to `CSP`, add `X-Frame-Options: DENY`, `Permissions-Policy`, conditional `Strict-Transport-Security`, `DefaultBodyLimit::max(16 * 1024)` on the contact route, and `308` redirects for `/{lang}/team/`, `/{lang}/sponsors/`, `/{lang}/sponsors/thanks/`.
2. Update `src/routes/contact.rs`:
   - Extract `form: Result<Form<ContactForm>, FormRejection>`, check `Lang::from_code(&lang)` first, then unwrap form rejection (`Err(rej) => return rej.into_response()`).
   - Check honeypot `form.extra_info`.
   - On `TokenCheck::TooFast | TokenCheck::ClockSkew | TokenCheck::Invalid`, re-render `422` with `errors.too_fast` banner and preserved input.
   - Remove duplicate `lettre::Address` check.
   - Reserve rate limit via `let now = Instant::now(); if let Err(retry_after) = state.limiter.check(ip, now)` → `429` with `no_store` and `Retry-After: {retry_after}`.
   - Check `state.spent_tokens.mark_if_unused(&nonce, now)`; if already spent, release rate-limit slot and re-render `422` with `errors.expired` banner.
   - On `mailer.send(email).await`: `Ok(()) => thanks_redirect(lang)`, `Err(err) => { state.limiter.release(ip, now); ... no_store(message_page(&state, lang, MessageKind::SendFailed)) }`.
3. Update `src/routes/pages.rs`: return `(StatusCode::FOUND, [(header::LOCATION, ...)])` for `root` (with `Vary: Accept-Language`) and `contact_get`; add `trailing_slash_redirect` helper for subpages.
4. Update `src/routes/seo.rs` & `src/views.rs`: wrap `healthz` in `no_store`, XML-escape `sitemap.xml` URLs, trim whitespace in `trim_base`, and log `tracing::warn!` in `asset_version` when `css/site.css` cannot be read.
5. Update existing status assertions (`303` → `302` on `GET /` and `GET /{lang}/sponsors/contact`, `404` → `308` on `/en/team/`) in `tests/pages.rs`, `tests/contact.rs`, and `tests/workflows.rs`.

- [ ] **Step 4: Run full test suite to verify**

Run: `cargo test`
Expected: All tests PASS.

- [ ] **Step 5: Commit**

```bash
git add src/routes/ src/views.rs tests/
git commit -m "fix: harden contact route (16KB limit, no silent drops, quota refund, Retry-After), security headers, and SEO"
```

---

### Task 5: Templates, Views, Accessibility (WCAG 2.1 AA), CSS & Static Assets

**Files:**
- Modify: `src/views.rs:58-226, 276-382`
- Modify: `templates/base.html:1-65`
- Modify: `templates/_contact_form.html:1-61`
- Modify: `templates/home.html:34-42`
- Modify: `templates/sponsors.html:12-46`
- Modify: `static/css/site.css:340-415, 510-530, 645-925, 1020-1126`
- Modify: `static/img/placeholder-logo.svg`
- Modify: `static/docs/sponsorship-fr.pdf`

**Interfaces:**
- Consumes: `FormStrings.interest_placeholder`, `Errors.title_prefix`, `Meta.new_tab_hint`, and `Tier::price` from Task 2.
- Produces:
  - `pub enum PageSection { Home, Team, Sponsors, None }` on `Page` (`is_home()`, `is_team()`, `is_sponsors()` match `self.section` strictly).
  - `Page::og_locale_alternate(&self) -> &'static str` (`"en_US"` for Fr, `"fr_MA"` for En).
  - `Page::title: String` (or `Cow<'a, str>`) prefixed with `errors.title_prefix` on `sponsors_page` when `form.has_errors() || form.banner.is_some()`.
  - `FormView::summary<'b>(&self, labels: &'b FormStrings) -> Vec<(&'static str, &'b str, &'a str)>` returning `(id, localized_label, error_message)`.

- [ ] **Step 1: Write failing view & template accessibility tests**

In `src/views.rs` & `tests/pages.rs`:
- `error_and_thanks_pages_never_mark_nav_aria_current_or_emit_og_tags`: assert `404`, `429`, `503`, and `/fr/sponsors/thanks` contain zero `aria-current="page"` and zero `property="og:url"`, and that `404`/`429`/`503` include `Cache-Control: no-store`.
- `indexable_pages_include_og_locale_alternate`: `/fr/` contains `og:locale:alternate` = `en_US`; `/en/` contains `fr_MA`.
- `error_summary_includes_field_labels_heading_and_title_prefix`: submitting an empty form returns `422` with `<title>Error: ...`, `<h3 id="error-summary-title">`, and distinct summary links containing `"Your name:"`, `"Organisation:"`, `"Email address:"`, `"Interest"` / `"I am interested in:"`, `"Message:"`.
- `contact_form_has_empty_select_option_minlength_and_safe_honeypot`: `/en/sponsors` contains `<option value=""`, `minlength="20"`, `name="extra_info"`, `autocomplete="one-time-code"`, and does NOT contain `name="website"`.
- `external_links_have_noreferrer_and_brochure_has_download`: checks `rel="noopener noreferrer"` and new-tab hint on `target="_blank"` links, and `download` on the brochure button.

- [ ] **Step 2: Run tests to verify failures**

Run: `cargo test --lib views::tests && cargo test --test pages`
Expected: FAIL on the 5 new tests.

- [ ] **Step 3: Implement view, template, CSS, and placeholder asset fixes**

1. In `src/views.rs`:
   - Add `PageSection` (`Home`, `Team`, `Sponsors`, `None`) to `Page`; set `Home`/`Team`/`Sponsors` on the three main pages and `None` on `thanks_page` and `message_page`.
   - Add `Page::og_locale_alternate(&self)`.
   - Change `Page::title` to `Cow<'a, str>` and prefix `sponsors_page` title with `t.errors.title_prefix` when `form.has_errors() || form.banner.is_some()`.
   - Update `FormView::summary(&self, form: &FormStrings)` to return `(f.id(), label, *m)`.
   - Wrap `message_page` output in `crate::routes::contact::no_store(...)`.
2. In `templates/base.html`:
   - Move OpenGraph/Twitter `<meta>` tags inside the `{% else %}` branch of `{% if page.noindex %}` and add `<meta property="og:locale:alternate" content="{{ page.og_locale_alternate() }}">`.
   - Link the actual Instagram handle and email address directly in `<footer>` (`rel="noopener noreferrer"` + `<span class="sr-only"> ({{ page.t.meta.new_tab_hint }})</span>` on Instagram).
3. In `templates/home.html` and `templates/sponsors.html`:
   - Add `rel="noopener noreferrer"` and `<span class="sr-only"> ({{ page.t.meta.new_tab_hint }})</span>` to all `target="_blank"` links.
   - Add `download` attribute to the brochure CTA (`sponsors.html:44`).
   - Add `data-tier="{{ s.tier }}"` on current sponsor `<li>` items (`sponsors.html:32`).
4. In `templates/_contact_form.html`:
   - Replace `<p>{{ page.t.form.errors_summary }}</p>` with `<h3 id="error-summary-title">{{ page.t.form.errors_summary }}</h3>` and `aria-labelledby="error-summary-title"` on `.error-summary`.
   - Render `<li><a href="#{{ id }}">{{ label }}: {{ msg }}</a></li>` from `form.summary(&page.t.form)`.
   - Add empty default `<option value=""{% if form.val("interest").is_empty() %} selected{% endif %}>{{ page.t.form.interest_placeholder }}</option>` at top of `<select id="interest">`.
   - Add `minlength="20"` to `<textarea id="message">`.
   - Update honeypot to `<div class="hp" aria-hidden="true"><label>{{ page.t.form.honeypot }}<input name="extra_info" tabindex="-1" autocomplete="one-time-code"></label></div>`.
5. In `static/css/site.css`:
   - Add `.sr-only` utility class.
   - Change `.site-nav a[aria-current="page"]` `text-decoration-color` to `var(--color-primary)`.
   - Set `.sponsor-logos a { display: grid; place-items: center; inline-size: 100%; }` and `.sponsor-logos img { inline-size: 100%; block-size: 5rem; object-fit: contain; }`.
   - Add `@media (forced-colors: active)` keeping `.nav-menu-label` visible below `30rem`.
   - Lower `.hero::before` opacity to `0.25` by default and `0.6` at `@media (min-width: 48rem)`.
   - Add `overflow-wrap: anywhere;` to `.message-email` and `.footer-links`.
   - Improve `.tier::before` gauge contrast on light cards (`--color-primary` filled, `#c9cbea` unfilled; keep `--color-accent` on `.tier:last-child`).
   - Replace `1fr` with `minmax(0, 1fr)` on `.highlight-list`, `.pair`, `.tiers`, and `.contact-form`.
   - Add concise `@media print` stylesheet (dark bands reset to black-on-white; hide header, skip link, contact form, decorative footer border).
6. In `static/img/placeholder-logo.svg`, add `width="240" height="120"`.
7. Regenerate `static/docs/sponsorship-fr.pdf` placeholder stream at `18 Tf` (`50 700 Td`) reading `"Brochure de partenariat - bientot disponible"` (or proper WinAnsi `\364` / `\226` with updated `xref` byte offsets and `/Length`) so nothing clips off the right edge.

- [ ] **Step 4: Run full test suite to verify**

Run: `cargo test`
Expected: All tests PASS (including `no_page_has_inline_script_or_style_in_either_language`).

- [ ] **Step 5: Commit**

```bash
git add src/views.rs templates/ static/ tests/
git commit -m "fix: resolve WCAG 2.1 AA, form UX, OG metadata, CSS contrast/layout, and placeholder asset bugs"
```

---

### Task 6: Docker, CI/CD, Dependencies & Documentation Hardening

**Files:**
- Modify: `Dockerfile:1-37`
- Modify: `.dockerignore:1-7`
- Modify: `Cargo.toml:1-29`
- Modify: `.github/workflows/ci.yml:1-113`
- Modify: `README.md:42-57`
- Modify: `TESTING.md:36-56`

**Interfaces:**
- Consumes: `GET /` returning `302`, empty `<option value="">` in `<select id="interest">`, and `extra_info` honeypot field from Tasks 4–5.
- Produces: hardened reproducible container build, least-privilege CI workflow with full static/healthcheck smoke tests, and accurate deployment/testing docs.

- [ ] **Step 1: Update `Cargo.toml`, `Dockerfile`, and `.dockerignore`**

1. In `Cargo.toml`: add `rust-version = "1.100"` under `[package]`; change `tokio` features from `["full"]` to `["rt-multi-thread", "macros", "net", "signal", "time"]`.
2. In `Dockerfile`:
   - Pin Rust minor image (`FROM rust:1.100-slim-bookworm AS builder`) matching `Cargo.toml` and CI (`dtolnay/rust-toolchain@stable` → `toolchain: "1.100.1"` in `.github/workflows/ci.yml`).
   - Update `HEALTHCHECK` (`line 36`) to `CMD curl -fsS -o /dev/null "http://127.0.0.1:${PORT:-8080}/healthz" || exit 1`.
3. In `.dockerignore`: ignore `.git`, `target`, `docs`, `.superpowers`, `**/.env`, `**/.env.*`, `.DS_Store`, `Thumbs.db`, `*.swp`, `**/*.rs.bk`, `.vscode`, `.idea`, `.github`, `tests`, `README.md`, `TESTING.md` (remove `!.env.example`).

- [ ] **Step 2: Update `.github/workflows/ci.yml`**

1. Add top-level `permissions: { contents: read }` and PR concurrency group (`cancel-in-progress: ${{ github.event_name == 'pull_request' }}`).
2. Add `timeout-minutes: 15` to `check`, and pass `--locked` to `cargo clippy`, `cargo test`, and `cargo build --release`.
3. Update `docker` smoke test:
   - Run container with `--health-interval=2s --health-start-period=1s`.
   - Inside readiness loop, fail fast if `docker inspect -f '{{.State.Running}}' site` is not `true`, and also wait until `docker inspect -f '{{.State.Health.Status}}' site` equals `healthy`.
   - Assert `GET /` returns `302` to `$base/fr/`.
   - Assert `200` on `/robots.txt`, `/static/css/site.css`, `/static/fonts/lexend-latin-400-normal.woff2`, `/static/img/og.png`, `/static/docs/sponsorship-en.pdf`, and verify `/fr/` does not contain `?v=0000000000`.
   - Parse non-empty tier option (`grep -o '<option value="[^"]\+"'` instead of `[^"]*`) so the empty placeholder option is skipped.
   - Submit `extra_info=` instead of `website=`.
   - Retry `docker logs site` grep up to 6 times (0.5s apart) to eliminate log-driver flush races.

- [ ] **Step 3: Update `README.md` and `TESTING.md`**

1. In `README.md:54`, instruct operators to mount `/app/static/img` and `/app/static/docs` (not all of `/app/static`, which shadows `css/`, `fonts/`, and `favicon.svg`).
2. In `TESTING.md:40`, note both `tests/pages.rs::robots_and_sitemap` and `tests/workflows.rs::sitemap_urls_all_resolve_and_match_their_canonical` when adding a new indexable page.

- [ ] **Step 4: Verify crate builds and passes with narrowed `tokio` features**

Run: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`
Expected: Exit `0`, all tests PASS (and `Cargo.lock` stays clean if no new deps were added).

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock Dockerfile .dockerignore .github/workflows/ci.yml README.md TESTING.md
git commit -m "chore: harden Dockerfile, .dockerignore, CI smoke tests, tokio features, and deploy docs"
```

---

### Task 7: Comprehensive Integration & Security Test Suite + Final Verification

**Files:**
- Modify: `tests/common/mod.rs`
- Modify: `tests/contact.rs`
- Modify: `tests/pages.rs`
- Modify: `tests/workflows.rs`

**Interfaces:**
- Consumes: all hardened routes, rate limiter, single-use tokens, headers, and templates from Tasks 1–6.
- Produces: complete regression coverage closing every test blind spot from the code review.

- [ ] **Step 1: Extend helpers in `tests/common/mod.rs` and remove duplicate `token_in` in `tests/contact.rs`**

1. Add `pub fn css_urls(css: &str) -> Vec<String>` in `tests/common/mod.rs` extracting every `/static/...` path inside `url(...)`.
2. Add `pub fn og_image_path(html: &str) -> Option<String>` extracting the path from `<meta property="og:image" content="...">`.
3. Import `common::token_in` in `tests/contact.rs` and delete the duplicate definition.

- [ ] **Step 2: Add integration tests covering all remaining blind spots**

In `tests/contact.rs`:
- Strengthen `invalid_and_spam_posts_do_not_consume_rate_limit` to loop `0..=state.config.rate_limit_per_hour` separately for honeypot, invalid fields, bad token, too-fast token, and expired token, then assert a full `rate_limit_per_hour` valid submissions still deliver.
- Strengthen `sponsors_get_includes_fresh_token` to verify the rendered token passes `check_token(..., min_secs = 0)`.
- Add `untrusted_proxy_ignores_spoofed_xff_headers` (rotating `X-Forwarded-For` with `trust_proxy_headers = false` still hits 429 on 6th post).
- Add `trusted_proxy_uses_rightmost_xff_ignoring_spoofed_left_ip` (`X-Forwarded-For: <rotating>, 198.51.100.7` hits 429 on 6th post).
- Add `ipv6_same_64_shares_rate_limit_bucket` (5 posts from `2001:db8:abcd:1::1..5`, 6th from `2001:db8:abcd:1::99` → `429`).
- Add `french_contact_error_rate_limit_and_send_failure_flows` (verifying `/fr/sponsors/contact` renders French 422/429/503 responses).

In `tests/pages.rs`:
- Add `static_path_traversal_is_blocked` (`/static/../Cargo.toml`, `/static/%2e%2e/content/site.toml` → `404` or `400`, never `200`).
- Add `head_requests_and_gzip_compression_work` (`HEAD /fr/` → `200`; `GET /fr/` with `Accept-Encoding: gzip` → `content-encoding: gzip`).
- Extend `no_page_has_inline_script_or_style_in_either_language` to also verify `422`, `429`, and `503` responses.

In `tests/workflows.rs`:
- Update `sponsor_happy_path_from_form_to_email` to submit the actual rendered `token_in(&page)` directly (instead of substituting `aged_token`), proving GET→POST HMAC round-trip end-to-end.
- Extend `crawling_from_both_home_pages_finds_no_broken_links` to fetch `/static/css/site.css`, extract every `css_urls(&css)` (verifying all 6 `.woff2` fonts and `pattern.svg` return `200`), and verify `og:image` returns `200`.
- Relax `sitemap_urls_all_resolve_and_match_their_canonical` line 334 from `assert_eq!(locs.len(), 6)` to `assert!(!locs.is_empty())` so it matches `TESTING.md:40`.

- [ ] **Step 3: Run full verification gate**

Run:
```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```
Expected: All 4 commands exit `0` with 0 warnings and 0 failed tests.

- [ ] **Step 4: Commit**

```bash
git add tests/
git commit -m "test: close security, proxy spoofing, IPv6, token round-trip, traversal, and CSS asset test gaps"
```
