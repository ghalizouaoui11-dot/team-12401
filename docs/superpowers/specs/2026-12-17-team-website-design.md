# Team 12401 Website: Design

Date: 2026-12-17
Status: draft, awaiting approval

## 1. Intent

FRC team **12401** from Morocco (working name **"Placeholder"**, the real name comes later) is one of the first 10 FIRST Robotics Competition teams in Africa. The team needs a public website that does three things:

1. **Brings in sponsors.** This is the main job. A company should be able to see why the team is worth backing, see what each sponsorship tier gets them, download a brochure for their decision-makers, and contact the team through a form.
2. **Shows who the team is:** the story, the members, the robot and the season. This also gives sponsors proof that the team is real.
3. **Points people to the team's Instagram**, where day-to-day updates live.

Visitors are mostly Moroccan businesses (they read French), plus international FIRST-related sponsors and visitors (they read English). Most will visit on a phone.

Almost all real content, such as photos, member names, tier prices and the Instagram handle, **will be added later by the team**. The site must look finished with placeholders in, and filling in content must not require changing Rust code.

## 2. Goals, non-goals, anti-goals

**Goals**
- Pages in English and French, chosen by URL (`/en/...`, `/fr/...`), with a language switch on every page.
- A sponsor contact form that emails the team, works with JavaScript turned off, and blocks spam bots.
- A sponsorship brochure PDF (one per language) to download from the sponsor page.
- An Instagram link in the header or footer of every page, plus a call to action on the home page.
- Fast on mobile: under 200 KB per page before photos, a Lighthouse performance score of at least 95, and accessibility at WCAG 2.1 AA.
- Content (all text, tier list, team list, sponsor logos, Instagram handle, contact email) lives in plain content files that a non-programmer can edit.
- Written in Rust: one server program that can be deployed anywhere a Docker container runs.

**Non-goals (v1)**
- No admin panel, login, CMS or database.
- No blog or news feed. Instagram covers that.
- No online payments or donations.
- No embedded Instagram feed. It is slow, needs Meta API tokens and breaks often. A plain link and a button are enough.
- Choosing a host and domain, and deploying. The site will be *deployable* (Dockerfile, documented environment variables), but the hosting decision is a separate step.
- Arabic. The design must not rule it out: language is data, and layout uses logical CSS properties so right-to-left can be added later.

**Anti-goals: these would count as failure even if the site technically worked**
- Sponsor messages that get lost silently. If an email can't be sent, the sender must see an error, and the server must log it.
- A contact form that floods the team's inbox with spam.
- Text hard-coded in templates, so that translating or editing means touching code.
- A heavy, slow site that looks like a generic template and doesn't feel like *this* team.

## 3. Constraints

- Language: Rust (stable). Rendering happens on the server; the browser gets plain HTML and CSS, with at most a few lines of optional JavaScript.
- Development machine: Windows 11 with the MSVC Rust toolchain. CI runs on GitHub Actions (Linux).
- Repo: public, `github.com/ghalizouaoui11-dot/team-12401`. nf12pro is a collaborator. **No secrets in the repo**: SMTP credentials come from environment variables, and `.env` is gitignored.
- Hosting is unknown, so the server must read its port and other settings from environment variables, and serve its own static files.

## 4. Approaches considered

| Approach | Trade-off | Verdict |
|---|---|---|
| **A. Axum server and Askama templates**, rendered on the server | Fast, light pages that are good for Google. Templates are checked when the code compiles. One small program. Interactive features are limited, which is fine for this site. | **Chosen** |
| B. Leptos full-stack (Rust compiled to WebAssembly for the browser) | Rust in the browser too, but heavier tooling, slower builds and bigger pages, all for a site that is mostly content. | Rejected: overkill |
| C. Zola static site on GitHub Pages and Formspree | Cheapest hosting, but the form goes through a third-party service and there is barely any Rust code of the team's own. | Rejected: goes against "build it in Rust" |

The team picked A.

## 5. The design

### 5.1 Pages and routes

| Route | Page | Contents |
|---|---|---|
| `/` | — | Redirects to `/fr/` or `/en/` based on the browser's `Accept-Language` header. The default is `/fr/`. |
| `/{lang}/` | Home | Hero ("Team 12401 · Morocco · one of Africa's first 10 FRC teams"), what FRC is in two sentences, 3 highlight cards, a sponsor call to action, and an Instagram call to action |
| `/{lang}/team` | Team | Story and mission, members and mentors grid (photo, name, role), the robot and the current season, and achievements |
| `/{lang}/sponsors` | Sponsors | Why sponsor (impact), tier cards, current sponsors' logos, brochure download, and the **contact form** |
| `POST /{lang}/sponsors/contact` | — | Handles the form, then redirects (post/redirect/get pattern) |
| `/{lang}/sponsors/thanks` | Thank-you | Confirmation and a link back |
| `/static/...` | — | CSS, images, PDFs, favicon. Cached for a long time; file names include a content hash, or the URL includes a version query |
| `/robots.txt`, `/sitemap.xml` | — | SEO |
| `/healthz` | — | Returns 200, for the host's health checks |
| Any unknown path | 404 page | Shown in the language of the URL prefix, or French |

Every page has the same header (logo or wordmark, nav, EN/FR switch that keeps the current page) and the same footer (Instagram, contact email, the *FIRST* attribution line, and the year).

### 5.2 Content model (editable without code)

```
content/
  site.toml          # team number, name, Instagram URL, contact email, social links, default language
  en.toml            # every English string, plus English page copy
  fr.toml            # the same keys in French
  team.toml          # members and mentors: name, role_en, role_fr, photo
  sponsors.toml      # tiers (name, price, perks en and fr) and current sponsors (name, logo, url, tier)
static/
  img/               # photos and logos (WebP preferred)
  docs/sponsorship-en.pdf, sponsorship-fr.pdf   # brochures supplied by the team (placeholder PDFs for now)
```

The server loads and checks every content file **at startup**. It refuses to start if a file is missing, a key is missing in one language, or a file reference is broken, and it names the problem clearly. A missing French string must never quietly fall back to a blank. The content ships next to the binary (copied into the Docker image).

Placeholders: every placeholder value is clearly marked (for example `"[TODO: team photo]"`), and `content/README.md` explains in plain words how to edit each file.

### 5.3 The sponsor contact form

- **Fields:** name*, organisation*, email*, phone (optional), interest (a choice of tier names plus "Other / in-kind"), message* (20–2000 characters). Fields marked * are required.
- **Validation** runs on the server (HTML `required`/`type=email` attributes are only a convenience). On an error, the form page is shown again with the user's input kept and an error message next to each bad field, in the page's language.
- **Spam defence,** with no CAPTCHA and no third-party service:
  1. A hidden honeypot field. If it is filled in, the server pretends it succeeded and drops the message.
  2. A time trap: a signed timestamp in a hidden field. Forms submitted less than 3 seconds after the page loaded are rejected. The signature uses an HMAC secret from the environment.
  3. Per-IP rate limiting: 5 submissions per IP per hour, in memory.
  4. Links in the message are allowed, but a message with more than 3 URLs is rejected.
- **Delivery:** an SMTP email to `CONTACT_TO` (from the environment), with `Reply-To` set to the sponsor's address so the team can reply directly. The subject includes the organisation and tier. Sending goes through a `Mailer` trait so tests use a fake mailer. If sending fails, the sponsor sees an error page with the team's email address as a fallback, and the failure is logged.
- **Success:** a redirect to the thank-you page.

### 5.4 Configuration (environment variables)

`PORT` (default 8080), `BASE_URL`, `SMTP_HOST`, `SMTP_PORT`, `SMTP_USER`, `SMTP_PASS`, `CONTACT_FROM`, `CONTACT_TO`, `FORM_SECRET`, `MAIL_MODE`, `TRUST_PROXY_HEADERS`, `CONTENT_DIR`, `STATIC_DIR`, `RUST_LOG`. A documented `.env.example` file is committed.

- **`MAIL_MODE`** is `smtp` or `log`. In `log` mode, emails are printed to the console instead of sent. The default is `log` in debug builds and `smtp` in release builds. A release build in `smtp` mode with SMTP settings missing refuses to start. Setting `MAIL_MODE=log` explicitly lets the release Docker image run locally for a preview.
- **`TRUST_PROXY_HEADERS`** (default off). When it is on, the rate limiter takes the client's IP from `X-Forwarded-For` instead of the connection. Most hosts sit behind a proxy, and without this every visitor would share one IP and one rate limit.
- **`CONTENT_DIR` / `STATIC_DIR`** (default `./content`, `./static`). A host can mount the content folder from outside the image, so content edits can go live without rebuilding the image.

### 5.5 Look and feel

To be designed during implementation with the frontend-design skill. Direction: bold and confident, with a robotics/engineering feel and a Moroccan accent (for example zellige-inspired geometric patterns used sparingly as texture). It must not look like a generic template. Colours are defined as CSS custom properties in one place, so the team can switch to its real colours and logo later. Self-hosted fonts, at most 2 families, subset. Mobile-first. Layout uses logical properties (`margin-inline`, etc.) so Arabic right-to-left is possible later.

### 5.6 Quality bar

- **Tests:** unit tests for form validation, spam rules, content loading and validation, and language negotiation. Integration tests for every route through Axum's router with the fake mailer (status codes, language switching, form error and success paths, 404).
- **CI (GitHub Actions):** `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`, and a release build, on every push and pull request.
- **Security headers** (tower-http): Content-Security-Policy (no inline scripts), X-Content-Type-Options, Referrer-Policy, frame-ancestors none. Compression is on.
- **SEO:** a `<title>` and meta description per page and language, `hreflang` alternate links, Open Graph tags (so links shared on Instagram and WhatsApp show a preview), sitemap.xml and robots.txt.
- **Dockerfile:** multi-stage build producing a small runtime image with the binary, `content/` and `static/`.

## 6. Decided by the team

- Rust, server-rendered (approach A).
- Sponsors contact the team through a form; a downloadable sponsorship PDF is also offered.
- English and French.
- Repo `team-12401` (public), local folder `C:\Users\ghali\team-12401`, nf12pro is a collaborator.
- Team name is "Placeholder" for now. The team number is 12401.

## 7. My calls (the team can override)

- Default language is French, because most target sponsors are Moroccan businesses.
- SMTP for sending email (works with Gmail, Zoho, Brevo and others) rather than one specific email API.
- No embedded Instagram feed: a link and a call to action only.
- No database: content files only.
- Placeholder brochure PDFs until the team supplies the real ones. Generating PDFs is out of scope.
- `MAIL_MODE`, `TRUST_PROXY_HEADERS`, and `CONTENT_DIR`/`STATIC_DIR` settings (section 5.4). They were added after a builder review so that release images can be previewed locally, rate limiting works behind a host's proxy, and content can be updated without a rebuild.

## 8. Left to the builder

Crate choices within the approach (for example `lettre`, `tower_governor` or a hand-rolled limiter, `toml`/`serde`), module layout, CSS organisation, exact copy for placeholders, image pipeline details, and the visual design specifics within section 5.5.
