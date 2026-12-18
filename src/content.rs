//! Typed site content, loaded from `content/*.toml` at startup and validated.
//!
//! The server refuses to start when anything is missing or inconsistent, so a
//! page can never render with a blank or absent string.

use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::lang::Lang;

const PLACEHOLDER_PERSON: &str = "img/placeholder-person.svg";
const CORE_STATIC_ASSETS: [&str; 4] = [
    "css/site.css",
    "img/og.png",
    "img/pattern.svg",
    "favicon.svg",
];
const HIGHLIGHT_COUNT: usize = 3;
const HERO_STAT_COUNT: usize = 4;

#[derive(Debug)]
pub enum ContentError {
    Io {
        file: PathBuf,
        source: std::io::Error,
    },
    Parse {
        file: PathBuf,
        message: String,
    },
    Invalid(Vec<String>),
}

impl fmt::Display for ContentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ContentError::Io { file, source } => {
                write!(f, "cannot read {}: {source}", file.display())
            }
            ContentError::Parse { file, message } => {
                write!(f, "cannot parse {}: {message}", file.display())
            }
            ContentError::Invalid(problems) => {
                write!(f, "invalid content:")?;
                for p in problems {
                    write!(f, "\n  - {p}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for ContentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ContentError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Site {
    pub team_number: u32,
    pub team_name: String,
    pub city_en: String,
    pub city_fr: String,
    pub country_en: String,
    pub country_fr: String,
    pub school_en: String,
    pub school_fr: String,
    pub instagram_url: String,
    pub instagram_handle: String,
    pub contact_email: String,
    pub default_lang: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Person {
    pub name: String,
    pub role_en: String,
    pub role_fr: String,
    pub photo: Option<String>,
}

impl Person {
    pub fn photo_or_placeholder(&self) -> &str {
        self.photo.as_deref().unwrap_or(PLACEHOLDER_PERSON)
    }

    pub fn role(&self, lang: Lang) -> &str {
        match lang {
            Lang::En => &self.role_en,
            Lang::Fr => &self.role_fr,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Team {
    pub members: Vec<Person>,
    pub mentors: Vec<Person>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tier {
    pub id: String,
    pub name_en: String,
    pub name_fr: String,
    pub price_en: String,
    pub price_fr: String,
    pub perks_en: Vec<String>,
    pub perks_fr: Vec<String>,
}

impl Tier {
    pub fn name(&self, lang: Lang) -> &str {
        match lang {
            Lang::En => &self.name_en,
            Lang::Fr => &self.name_fr,
        }
    }

    pub fn price(&self, lang: Lang) -> &str {
        match lang {
            Lang::En => &self.price_en,
            Lang::Fr => &self.price_fr,
        }
    }

    pub fn perks(&self, lang: Lang) -> &[String] {
        match lang {
            Lang::En => &self.perks_en,
            Lang::Fr => &self.perks_fr,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sponsor {
    pub name: String,
    pub logo: String,
    pub url: Option<String>,
    pub tier: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sponsors {
    pub brochure_en: String,
    pub brochure_fr: String,
    pub tiers: Vec<Tier>,
    #[serde(default)]
    pub current: Vec<Sponsor>,
}

impl Sponsors {
    pub fn brochure(&self, lang: Lang) -> &str {
        match lang {
            Lang::En => &self.brochure_en,
            Lang::Fr => &self.brochure_fr,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Meta {
    pub home_title: String,
    pub home_description: String,
    pub team_title: String,
    pub team_description: String,
    pub sponsors_title: String,
    pub sponsors_description: String,
    pub thanks_title: String,
    pub og_image_alt: String,
    pub new_tab_hint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Nav {
    pub home: String,
    pub team: String,
    pub sponsors: String,
    pub switch_to: String,
    pub skip_to_content: String,
    pub menu: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Highlight {
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeroStat {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HomeStrings {
    pub hero_kicker: String,
    pub hero_title: String,
    pub hero_subtitle: String,
    pub hero_secondary_button: String,
    pub robot_stage_label: String,
    pub hero_stats: Vec<HeroStat>,
    pub what_is_frc_title: String,
    pub what_is_frc_body: String,
    pub sponsor_cta_title: String,
    pub sponsor_cta_body: String,
    pub sponsor_cta_button: String,
    pub instagram_cta_title: String,
    pub instagram_cta_body: String,
    pub instagram_cta_button: String,
    pub highlights: Vec<Highlight>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamStrings {
    pub story_title: String,
    pub story_body: String,
    pub members_title: String,
    pub mentors_title: String,
    pub robot_title: String,
    pub robot_body: String,
    pub achievements_title: String,
    pub achievements: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SponsorsStrings {
    pub why_title: String,
    pub why_body: String,
    pub tiers_title: String,
    pub current_title: String,
    pub no_sponsors_yet: String,
    pub brochure_title: String,
    pub brochure_body: String,
    pub brochure_button: String,
    pub form_title: String,
    pub form_intro: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormStrings {
    pub name: String,
    pub organisation: String,
    pub email: String,
    pub phone: String,
    pub optional: String,
    pub interest: String,
    pub interest_placeholder: String,
    pub interest_other: String,
    pub honeypot: String,
    pub message: String,
    pub submit: String,
    pub required_hint: String,
    pub errors_summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Errors {
    pub required: String,
    pub too_short: String,
    pub too_long: String,
    pub invalid_email: String,
    pub invalid_phone: String,
    pub invalid_interest: String,
    pub too_many_links: String,
    pub expired: String,
    pub too_fast: String,
    pub title_prefix: String,
    pub rate_limited_title: String,
    pub rate_limited_body: String,
    pub send_failed_title: String,
    pub send_failed_body: String,
    pub not_found_title: String,
    pub not_found_body: String,
    pub back_home: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Thanks {
    pub title: String,
    pub body: String,
    pub back: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Footer {
    pub affiliation: String,
    pub instagram: String,
    pub contact: String,
    pub first_attribution: String,
    pub rights: String,
}

/// Every string of one language (`en.toml` or `fr.toml`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Strings {
    pub meta: Meta,
    pub nav: Nav,
    pub home: HomeStrings,
    pub team: TeamStrings,
    pub sponsors: SponsorsStrings,
    pub form: FormStrings,
    pub errors: Errors,
    pub thanks: Thanks,
    pub footer: Footer,
}

#[derive(Debug, Clone)]
pub struct Content {
    pub site: Site,
    pub en: Strings,
    pub fr: Strings,
    pub team: Team,
    pub sponsors: Sponsors,
}

fn read_toml<T: serde::de::DeserializeOwned>(dir: &Path, name: &str) -> Result<T, ContentError> {
    let file = dir.join(name);
    let text = fs::read_to_string(&file).map_err(|source| ContentError::Io {
        file: file.clone(),
        source,
    })?;
    toml::from_str(&text).map_err(|e| ContentError::Parse {
        file,
        message: e.to_string(),
    })
}

/// Visit every string in `value` with its dotted path, e.g. `home.highlights[1].title`.
fn walk_strings(value: &toml::Value, path: &str, visit: &mut impl FnMut(&str, &str)) {
    match value {
        toml::Value::String(s) => visit(path, s),
        toml::Value::Array(items) => {
            for (i, v) in items.iter().enumerate() {
                walk_strings(v, &format!("{path}[{i}]"), visit);
            }
        }
        toml::Value::Table(table) => {
            for (k, v) in table {
                let child = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                };
                walk_strings(v, &child, visit);
            }
        }
        _ => {}
    }
}

fn has_todo(s: &str) -> bool {
    s.to_ascii_lowercase().contains("[todo")
}

fn valid_url(url: &str, allow_http: bool) -> bool {
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let rest = if let Some(r) = url.strip_prefix("https://") {
        r
    } else if allow_http {
        match url.strip_prefix("http://") {
            Some(r) => r,
            None => return false,
        }
    } else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty()
}

fn valid_tier_id(id: &str) -> bool {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_lowercase() || first.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-'))
}

fn safe_static_rel(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.contains('\\')
        && Path::new(rel)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

fn to_value<T: Serialize>(v: &T) -> toml::Value {
    toml::Value::try_from(v).expect("content structs always serialise to TOML")
}

impl Content {
    /// Load and validate every content file. All problems found are reported together.
    pub fn load(content_dir: &Path, static_dir: &Path) -> Result<Content, ContentError> {
        let content = Content {
            site: read_toml(content_dir, "site.toml")?,
            en: read_toml(content_dir, "en.toml")?,
            fr: read_toml(content_dir, "fr.toml")?,
            team: read_toml(content_dir, "team.toml")?,
            sponsors: read_toml(content_dir, "sponsors.toml")?,
        };
        let problems = content.problems(static_dir);
        if problems.is_empty() {
            Ok(content)
        } else {
            Err(ContentError::Invalid(problems))
        }
    }

    pub fn strings(&self, lang: Lang) -> &Strings {
        match lang {
            Lang::En => &self.en,
            Lang::Fr => &self.fr,
        }
    }

    /// Dotted paths (prefixed by file name) of every value still containing `[TODO`
    /// (case-insensitive). `"Placeholder"` is the team's real official name and is not flagged.
    pub fn todo_placeholders(&self) -> Vec<String> {
        let mut found = Vec::new();
        for (file, value) in self.files() {
            walk_strings(&value, "", &mut |path, s| {
                if has_todo(s) {
                    found.push(format!("{file}: {path}"));
                }
            });
        }
        found
    }

    fn files(&self) -> [(&'static str, toml::Value); 5] {
        [
            ("site.toml", to_value(&self.site)),
            ("en.toml", to_value(&self.en)),
            ("fr.toml", to_value(&self.fr)),
            ("team.toml", to_value(&self.team)),
            ("sponsors.toml", to_value(&self.sponsors)),
        ]
    }

    fn problems(&self, static_dir: &Path) -> Vec<String> {
        let mut problems = Vec::new();

        for (file, value) in self.files() {
            walk_strings(&value, "", &mut |path, s| {
                if s.trim().is_empty() {
                    problems.push(format!("{file}: {path} is empty"));
                }
            });
        }

        for (file, strings) in [("en.toml", &self.en), ("fr.toml", &self.fr)] {
            let n = strings.home.highlights.len();
            if n != HIGHLIGHT_COUNT {
                problems.push(format!(
                    "{file}: home.highlights must have exactly {HIGHLIGHT_COUNT} entries (found {n})"
                ));
            }
            let stats = strings.home.hero_stats.len();
            if stats != HERO_STAT_COUNT {
                problems.push(format!(
                    "{file}: home.hero_stats must have exactly {HERO_STAT_COUNT} entries (found {stats})"
                ));
            }
            if strings.team.achievements.is_empty() {
                problems.push(format!("{file}: team.achievements must not be empty"));
            }
        }

        if !valid_url(&self.site.instagram_url, false) {
            problems.push("site.toml: instagram_url must be a valid https:// URL".into());
        }
        if !has_todo(&self.site.contact_email)
            && self.site.contact_email.parse::<lettre::Address>().is_err()
        {
            problems.push("site.toml: contact_email must be a valid email address".into());
        }
        if !matches!(self.site.default_lang.as_str(), "fr" | "en") {
            problems.push("site.toml: default_lang must be \"fr\" or \"en\"".into());
        }

        if self.team.members.is_empty() {
            problems.push("team.toml: members must not be empty".into());
        }
        if self.team.mentors.is_empty() {
            problems.push("team.toml: mentors must not be empty".into());
        }
        if self.sponsors.tiers.is_empty() {
            problems.push("sponsors.toml: tiers must not be empty".into());
        }

        let mut seen: Vec<&str> = Vec::new();
        for tier in &self.sponsors.tiers {
            if tier.id == "other" {
                problems.push("sponsors.toml: tier id \"other\" is reserved".into());
            } else if !valid_tier_id(&tier.id) {
                problems.push(format!(
                    "sponsors.toml: tier id \"{}\" must be a lowercase ASCII slug",
                    tier.id
                ));
            }
            if seen.contains(&tier.id.as_str()) {
                problems.push(format!("sponsors.toml: duplicate tier id \"{}\"", tier.id));
            }
            seen.push(&tier.id);
            if tier.perks_en.is_empty() {
                problems.push(format!(
                    "sponsors.toml: tier \"{}\" perks_en must not be empty",
                    tier.id
                ));
            }
            if tier.perks_fr.is_empty() {
                problems.push(format!(
                    "sponsors.toml: tier \"{}\" perks_fr must not be empty",
                    tier.id
                ));
            }
            if tier.perks_en.len() != tier.perks_fr.len() {
                problems.push(format!(
                    "sponsors.toml: tier \"{}\" perks_en ({}) and perks_fr ({}) must have the same length",
                    tier.id,
                    tier.perks_en.len(),
                    tier.perks_fr.len()
                ));
            }
        }
        for sponsor in &self.sponsors.current {
            if !seen.contains(&sponsor.tier.as_str()) {
                problems.push(format!(
                    "sponsors.toml: sponsor \"{}\" uses unknown tier \"{}\"",
                    sponsor.name, sponsor.tier
                ));
            }
            if let Some(url) = &sponsor.url
                && !valid_url(url, true)
            {
                problems.push(format!(
                    "sponsors.toml: sponsor \"{}\" url must be a valid http:// or https:// URL",
                    sponsor.name
                ));
            }
        }

        let mut check_static = |file: &str, what: &str, rel: &str| {
            if !safe_static_rel(rel) || !static_dir.join(rel).is_file() {
                problems.push(format!(
                    "{file}: {what} refers to missing or invalid file static/{rel}"
                ));
            }
        };
        check_static("sponsors.toml", "brochure_en", &self.sponsors.brochure_en);
        check_static("sponsors.toml", "brochure_fr", &self.sponsors.brochure_fr);
        for sponsor in &self.sponsors.current {
            check_static("sponsors.toml", "logo", &sponsor.logo);
        }
        for person in self.team.members.iter().chain(&self.team.mentors) {
            check_static("team.toml", "photo", person.photo_or_placeholder());
        }
        check_static("team.toml", "placeholder photo", PLACEHOLDER_PERSON);
        for asset in CORE_STATIC_ASSETS {
            check_static("static", "core asset", asset);
        }

        problems
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    fn repo(p: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(p)
    }

    fn copy_dir(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let target = to.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_dir(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), target).unwrap();
            }
        }
    }

    /// A private copy of `content/` and `static/` that a test may mutate.
    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new() -> Fixture {
            static N: AtomicU32 = AtomicU32::new(0);
            let root = std::env::temp_dir().join(format!(
                "team12401-content-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::SeqCst)
            ));
            let _ = fs::remove_dir_all(&root);
            copy_dir(&repo("content"), &root.join("content"));
            copy_dir(&repo("static"), &root.join("static"));
            Fixture { root }
        }
        fn content(&self) -> PathBuf {
            self.root.join("content")
        }
        fn statics(&self) -> PathBuf {
            self.root.join("static")
        }
        /// Replace `from` by `to` in a content file; panics if `from` is absent.
        fn edit(&self, file: &str, from: &str, to: &str) {
            let path = self.content().join(file);
            let text = fs::read_to_string(&path).unwrap();
            assert!(text.contains(from), "fixture edit: `{from}` not in {file}");
            fs::write(path, text.replacen(from, to, 1)).unwrap();
        }
        fn load(&self) -> Result<Content, ContentError> {
            Content::load(&self.content(), &self.statics())
        }
        fn load_err(&self) -> String {
            match self.load() {
                Ok(_) => panic!("expected content to be rejected"),
                Err(e) => e.to_string(),
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn shipped_content_loads() {
        Content::load(&repo("content"), &repo("static")).unwrap();
    }

    #[test]
    fn missing_french_key_names_file_and_key() {
        let f = Fixture::new();
        let text = fs::read_to_string(f.content().join("fr.toml")).unwrap();
        let kept: Vec<&str> = text
            .lines()
            .filter(|l| !l.trim_start().starts_with("hero_title"))
            .collect();
        assert!(kept.len() < text.lines().count());
        fs::write(f.content().join("fr.toml"), kept.join("\n")).unwrap();
        let e = f.load_err();
        assert!(e.contains("fr.toml") && e.contains("hero_title"), "{e}");
    }

    #[test]
    fn empty_string_is_rejected() {
        let f = Fixture::new();
        let text = fs::read_to_string(f.content().join("en.toml")).unwrap();
        let mut in_nav = false;
        let mut out = Vec::new();
        for line in text.lines() {
            if line.starts_with('[') {
                in_nav = line.trim() == "[nav]";
            }
            if in_nav && line.trim_start().starts_with("team ") {
                out.push("team = \"\"".to_string());
            } else {
                out.push(line.to_string());
            }
        }
        fs::write(f.content().join("en.toml"), out.join("\n")).unwrap();
        let e = f.load_err();
        assert!(e.contains("nav.team") && e.contains("en.toml"), "{e}");
    }

    #[test]
    fn missing_static_file_is_rejected() {
        let f = Fixture::new();
        f.edit("sponsors.toml", "docs/sponsorship-fr.pdf", "docs/nope.pdf");
        assert!(f.load_err().contains("docs/nope.pdf"));
    }

    #[test]
    fn missing_member_photo_is_rejected() {
        let f = Fixture::new();
        f.edit(
            "team.toml",
            "name = \"[TODO: member 1]\"",
            "name = \"A\"\nphoto = \"img/ghost.webp\"",
        );
        assert!(f.load_err().contains("img/ghost.webp"));
    }

    #[test]
    fn sponsor_with_unknown_tier_is_rejected() {
        let f = Fixture::new();
        let mut text = fs::read_to_string(f.content().join("sponsors.toml")).unwrap();
        text.push_str(
            "\n[[current]]\nname = \"Acme\"\nlogo = \"img/placeholder-logo.svg\"\ntier = \"platinum-x\"\n",
        );
        fs::write(f.content().join("sponsors.toml"), text).unwrap();
        assert!(f.load_err().contains("platinum-x"));
    }

    #[test]
    fn highlights_must_be_exactly_three() {
        let f = Fixture::new();
        let text = fs::read_to_string(f.content().join("en.toml")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let start = lines
            .iter()
            .rposition(|line| line.trim() == "[[home.highlights]]")
            .unwrap();
        let end = lines[start..]
            .iter()
            .position(|line| line.trim().is_empty())
            .map(|n| start + n)
            .unwrap_or(lines.len());
        let mut kept = Vec::with_capacity(lines.len());
        kept.extend_from_slice(&lines[..start]);
        kept.extend_from_slice(&lines[end..]);
        let cut = format!("{}\n", kept.join("\n"));
        fs::write(f.content().join("en.toml"), cut).unwrap();
        assert!(f.load_err().contains("highlights"));
    }

    #[test]
    fn instagram_url_must_be_https() {
        let f = Fixture::new();
        f.edit(
            "site.toml",
            "https://www.instagram.com",
            "http://www.instagram.com",
        );
        assert!(f.load_err().contains("instagram_url"));
    }

    #[test]
    fn missing_file_is_an_io_error_naming_the_file() {
        let f = Fixture::new();
        fs::remove_file(f.content().join("team.toml")).unwrap();
        assert!(f.load_err().contains("team.toml"));
    }

    #[test]
    fn todo_placeholders_are_listed() {
        let c = Content::load(&repo("content"), &repo("static")).unwrap();
        let todos = c.todo_placeholders();
        assert!(!todos.is_empty());
        assert!(todos.iter().any(|p| p.starts_with("fr.toml")), "{todos:?}");
    }

    #[test]
    fn helpers_pick_the_requested_language() {
        let c = Content::load(&repo("content"), &repo("static")).unwrap();
        assert_ne!(
            c.strings(crate::lang::Lang::Fr).nav.home,
            c.strings(crate::lang::Lang::En).nav.home
        );
        let tier = &c.sponsors.tiers[0];
        assert_eq!(tier.name(crate::lang::Lang::En), tier.name_en);
        assert_eq!(tier.price(crate::lang::Lang::En), tier.price_en);
        assert_eq!(tier.price(crate::lang::Lang::Fr), tier.price_fr);
        assert_eq!(tier.perks(crate::lang::Lang::Fr), tier.perks_fr.as_slice());
        let p = &c.team.members[0];
        assert_eq!(p.photo_or_placeholder(), "img/placeholder-person.svg");
    }

    #[test]
    fn sponsor_url_must_be_valid_http_or_https() {
        for bad in ["javascript:alert(1)", "www.acme.ma", "https://"] {
            let f = Fixture::new();
            let mut text = fs::read_to_string(f.content().join("sponsors.toml")).unwrap();
            text.push_str(&format!(
                "\n[[current]]\nname = \"Acme\"\nlogo = \"img/placeholder-logo.svg\"\nurl = \"{bad}\"\ntier = \"gold\"\n"
            ));
            fs::write(f.content().join("sponsors.toml"), text).unwrap();
            let err = f.load_err();
            assert!(err.contains("url"), "{bad}: {err}");
        }
    }

    #[test]
    fn instagram_url_and_contact_email_strict_validation() {
        let f = Fixture::new();
        f.edit(
            "site.toml",
            "https://www.instagram.com/[TODO-handle]",
            "https://",
        );
        assert!(f.load_err().contains("instagram_url"));

        let f = Fixture::new();
        f.edit(
            "site.toml",
            "[TODO: contact@example.com]",
            "bad email@example.ma",
        );
        assert!(f.load_err().contains("contact_email"));

        let f = Fixture::new();
        f.edit(
            "site.toml",
            "[TODO: contact@example.com]",
            "team@example.ma",
        );
        assert!(f.load().is_ok());
    }

    #[test]
    fn tier_id_must_be_ascii_slug() {
        for bad in ["gold ", " other ", "gold tier"] {
            let f = Fixture::new();
            f.edit("sponsors.toml", "id = \"gold\"", &format!("id = \"{bad}\""));
            let err = f.load_err();
            assert!(err.contains("tier"), "{bad:?}: {err}");
        }
    }

    #[test]
    fn check_static_rejects_backslashes_and_drive_paths() {
        let f = Fixture::new();
        let mut text = fs::read_to_string(f.content().join("sponsors.toml")).unwrap();
        text.push_str(
            "\n[[current]]\nname = \"Acme\"\nlogo = \"img\\\\placeholder-logo.svg\"\ntier = \"gold\"\n",
        );
        fs::write(f.content().join("sponsors.toml"), text).unwrap();
        assert!(f.load_err().contains("placeholder-logo.svg"));

        let f = Fixture::new();
        f.edit(
            "sponsors.toml",
            "docs/sponsorship-en.pdf",
            "C:/Windows/win.ini",
        );
        assert!(f.load_err().contains("C:/Windows/win.ini"));
    }

    #[test]
    fn empty_collections_and_mismatched_perk_counts_rejected() {
        let f = Fixture::new();
        f.edit(
            "sponsors.toml",
            "perks_en = [\"[TODO: perk 1]\", \"[TODO: perk 2]\"]",
            "perks_en = []",
        );
        assert!(f.load_err().contains("perks"));

        let f = Fixture::new();
        f.edit(
            "sponsors.toml",
            "perks_en = [\"[TODO: perk 1]\", \"[TODO: perk 2]\"]",
            "perks_en = [\"[TODO: perk 1]\"]",
        );
        assert!(f.load_err().contains("perks"));

        let f = Fixture::new();
        fs::write(
            f.content().join("team.toml"),
            "members = []\n\n[[mentors]]\nname = \"M\"\nrole_en = \"Mentor\"\nrole_fr = \"Mentor\"\n",
        )
        .unwrap();
        assert!(f.load_err().contains("members"));
    }

    #[test]
    fn missing_core_static_asset_is_rejected() {
        for asset in ["css/site.css", "img/og.png"] {
            let f = Fixture::new();
            fs::remove_file(f.statics().join(asset)).unwrap();
            let err = f.load_err();
            assert!(err.contains(asset), "{asset}: {err}");
        }
    }

    #[test]
    fn placeholder_team_name_is_official_and_not_flagged() {
        let c = Content::load(&repo("content"), &repo("static")).unwrap();
        let todos = c.todo_placeholders();
        assert!(
            !todos.iter().any(|p| p == "site.toml: team_name"),
            "{todos:?}"
        );
    }
}
