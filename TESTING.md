# Testing

The suite is fast (a couple of seconds once built), needs no network and no real mail server, and all tests run in parallel.

## Running tests

```sh
cargo test                                   # everything
cargo test --lib                             # unit tests only (inside src/)
cargo test --test workflows                  # one integration file (tests/workflows.rs)
cargo test sponsor_happy_path                # tests whose name contains this text
cargo test --test contact -- --nocapture     # show println!/log output
cargo fmt --check && cargo clippy --all-targets -- -D warnings   # what CI also checks
```

## Layout

| Where | What it covers |
| --- | --- |
| `#[cfg(test)] mod tests` in each `src/*.rs` and `src/routes/*.rs` | Pure logic and small handlers: config parsing, content validation, form validation, token signing, rate limiting, view helpers, sitemap, language fallback, cache rules. |
| `tests/pages.rs` | One request per page through the real router: rendering, headers, SEO tags, 404s, static files, no inline script or style. |
| `tests/contact.rs` | The contact form in isolation: every spam check, validation, rate limit and delivery outcome. |
| `tests/workflows.rs` | Multi-request user journeys: language negotiation, language switch, sponsor happy path, correction after an error, bot then real sponsor, link crawl, sitemap vs canonical. |
| `tests/common/mod.rs` | Shared helpers: `test_state()`, `test_state_with(mailer)`, `get`, `get_with`, `post_form`, `post_form_from`, `post_form_no_peer`, `valid_fields`, and small HTML scanners (`internal_links`, `token_in`, `select_options`, `lang_switch_href`, `canonical`). |

Unit tests inside `src/` can use `crate::state::test_state()` (only compiled for tests).

## Writing tests

- Build the app with `app(test_state())` and send requests with `get` or `post_form`. Use `test_state_with(Arc<RecordingMailer>)` to inspect sent emails (`mailer.sent`) or force a failure (`mailer.fail`).
- Do not sleep. The form rejects a submission made less than `min_fill_secs` after the token was issued (0 in tests). To model a visitor who took a while, sign a token in the past: `sign_token(&state.config.form_secret, now_unix() - 10)`.
- Client address: `post_form` sends as `127.0.0.1:9999` by supplying the `ConnectInfo` extension that the handler reads. Do not use axum's `MockConnectInfo` for this; the handler would not see it and every request would share the fail-closed `0.0.0.0` rate-limit bucket. Use `post_form_from` for another address and `post_form_no_peer` for none.
- Change configuration for one test by cloning it: `let mut c = (*state.config).clone(); c.min_fill_secs = 3; state.config = Arc::new(c);`. The same works for `state.content`.
- Text in HTML is escaped by Askama (`'` becomes `&#39;`); compare against the escaped form (see `esc()` in `tests/pages.rs`).

### Adding a new page

1. Add the route, template and view function as for the existing pages.
2. Add it to the `cases` list in `pages_render_in_both_languages` and the `paths` list in `no_page_has_inline_script_or_style_in_either_language` (`tests/pages.rs`), and to `CONTENT_PAGES` in `tests/workflows.rs` (language switch journey).
3. If it should be indexed, add its suffix to `PAGES` in `src/routes/seo.rs`; update the expected URL list and count in `sitemap_lists_exactly_the_six_indexable_urls_with_alternates` (`src/routes/seo.rs`), `robots_and_sitemap` (`tests/pages.rs`), and `sitemap_urls_all_resolve_and_match_their_canonical` (`tests/workflows.rs`). The crawl test then follows any link to it automatically.

### Adding a content key

1. Add the key to both `content/fr.toml` and `content/en.toml` (unknown or missing keys fail at startup, since the structs deny unknown fields) and to the struct in `src/content.rs`.
2. If it is in `Errors`, extend `fixture_errors()` in `src/form.rs` tests; every `FormError` variant must have a distinct fixture string.
3. Assert it appears on the page in `tests/pages.rs` if it matters for behaviour. Run `cargo test` to see which fixtures need the new field.

## What CI runs

`.github/workflows/ci.yml`, on pushes to `main` and on every pull request:

- **check**: `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, `cargo build --release --locked`.
- **docker**: builds the image, then runs it as a deployment smoke test (`MAIL_MODE=log`): waits for the container `HEALTHCHECK` on `/healthz` to report `healthy`, checks that `/` redirects (`302`) to `/fr/`, that the main pages, `/robots.txt`, and static assets return `200`, that the asset version hash is computed, that the sitemap and a security header are present, then submits the contact form with a real token (after waiting past the minimum fill time) and checks the redirect to the thanks page and that the message shows up in `docker logs`. Container logs are printed when any step fails, and the container is always removed.

To reproduce the smoke test locally: `docker build -t team12401 .`, then run the container with the same `-e` flags as in the workflow and use `curl`.

## Windows ARM64

The `ring` crate needs clang to build. Install LLVM (`winget install LLVM.LLVM`) and the MSVC C++ build tools, and put `C:\Program Files\LLVM\bin` on `PATH` in the same shell before `cargo test`. In PowerShell: `$env:Path = "C:\Program Files\LLVM\bin;$env:Path"`.
