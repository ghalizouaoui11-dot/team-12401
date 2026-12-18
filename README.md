# Team 12401 · Placeholder

Website for FIRST Robotics Competition team **12401 "Placeholder"** from Morocco, one of the first 10 FRC teams in Africa.

The site shows who the team is, invites sponsors to get in touch (spam-protected contact form and downloadable sponsorship brochure), and links to the team's Instagram. It is available in French (default) and English. It is a single Rust binary (Axum + Askama) with no database.

## Run locally

Requires a recent stable Rust toolchain (edition 2024).

```sh
cargo run
```

Then open <http://localhost:8080>. Debug builds default to `MAIL_MODE=log`, so contact form emails are printed to the console instead of being sent.

```sh
cargo test    # unit and integration tests
```

See [`TESTING.md`](TESTING.md) for the test layout, how to add tests and what CI runs.

### Windows ARM64 build prerequisites

The `ring` crate (used by TLS) needs clang. Install the MSVC C++ build tools and LLVM (`winget install LLVM.LLVM`), and make sure `C:\Program Files\LLVM\bin` is on `PATH`.

## Configuration

All settings are environment variables; every one is documented in [`.env.example`](.env.example). The server does not read a `.env` file itself, so provide them yourself:

- Local preview (debug builds; `MAIL_MODE=log` never emails anything, so do not use it in production):
- bash: `export MAIL_MODE=log FORM_SECRET=...` then `cargo run`
- PowerShell: `$env:MAIL_MODE='log'; $env:FORM_SECRET=('x'*32); cargo run`
- Docker: `docker run --env-file .env ...`

Release builds default to `MAIL_MODE=smtp` and refuse to start if an SMTP variable is missing or `FORM_SECRET` is shorter than 32 characters.

## Editing content

All text, team members, sponsorship tiers and the Instagram link live in `content/*.toml`; no Rust knowledge needed. See [`content/README.md`](content/README.md). Entries still marked `[TODO: ...]` are listed in the startup log as warnings.

## Deploy

Any Docker host works:

```sh
docker build -t team12401 .
docker run -d -p 8080:8080 --env-file .env team12401
```

- In production `BASE_URL` (the public `https://` URL, used by the sitemap and canonical links), `FORM_SECRET` (32+ characters) and the SMTP settings (`SMTP_HOST`, `SMTP_USER`, `SMTP_PASS`, `CONTACT_FROM`, `CONTACT_TO`; `SMTP_PORT` defaults to 587) are required. The server refuses to start without them, so sponsor messages cannot be lost to a missing setup.
- `MAIL_MODE=log` is for local preview only: messages are written to the log and are not emailed. A release build with `MAIL_MODE=log` logs a loud warning at start-up, and refuses to start if `SMTP_HOST` is also set.
- Behind a reverse proxy (nginx, Caddy, a platform router) set `TRUST_PROXY_HEADERS=true` so rate limiting sees real client IPs. Leave it off when exposed directly. The server uses the right-most `X-Forwarded-For` entry, which is the address the platform proxy saw. If a CDN sits in front of that proxy, that entry is the CDN's address, so all visitors would share one rate-limit bucket.
- To update content without rebuilding, mount your own folders over `/app/content`, `/app/static/img`, and `/app/static/docs` (do not mount over all of `/app/static`, as that shadows the bundled `css/`, `fonts/`, and `favicon.svg` — if overriding `STATIC_DIR`, copy the full `static/` tree first), then restart the container.
- The image runs as a non-root user and has a health check on `/healthz`.

CI (GitHub Actions) runs format, clippy, tests, a release build, a Docker build and a container smoke test on every pull request and on pushes to `main`.
