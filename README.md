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

### Windows ARM64 build prerequisites

The `ring` crate (used by TLS) needs clang. Install the MSVC C++ build tools and LLVM (`winget install LLVM.LLVM`), and make sure `C:\Program Files\LLVM\bin` is on `PATH`.

## Configuration

All settings are environment variables; every one is documented in [`.env.example`](.env.example). The server does not read a `.env` file itself, so provide them yourself:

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

- Behind a reverse proxy (nginx, Caddy, a platform router) set `TRUST_PROXY_HEADERS=true` so rate limiting sees real client IPs. Leave it off when exposed directly.
- Set `BASE_URL` to the public URL (used by the sitemap and canonical links).
- To update content without rebuilding, mount your own folder over `/app/content` (and `/app/static` for images and PDFs) and set `CONTENT_DIR`/`STATIC_DIR` if you use other paths, then restart the container.
- The image runs as a non-root user and has a health check on `/healthz`.

CI (GitHub Actions) runs format, clippy, tests, a release build and a Docker build on every push.
