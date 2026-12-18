//! Runtime configuration, read from environment variables.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MailMode {
    Smtp,
    Log,
}

#[derive(Debug, Clone)]
pub struct SmtpSettings {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub pass: String,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub port: u16,
    pub base_url: String,
    pub mail_mode: MailMode,
    pub smtp: Option<SmtpSettings>,
    pub contact_from: String,
    pub contact_to: String,
    pub form_secret: Vec<u8>,
    pub trust_proxy_headers: bool,
    pub content_dir: PathBuf,
    pub static_dir: PathBuf,
    pub min_fill_secs: u64,
    pub rate_limit_per_hour: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("environment variable {0} is required")]
    Missing(&'static str),
    #[error("environment variable {0} is invalid: {1}")]
    Invalid(&'static str, String),
}

const MIN_SECRET_LEN: usize = 32;

impl Config {
    pub fn from_env() -> Result<Config, ConfigError> {
        Config::from_lookup(|k| std::env::var(k).ok(), !cfg!(debug_assertions))
    }

    pub fn from_lookup(
        get: impl Fn(&str) -> Option<String>,
        release: bool,
    ) -> Result<Config, ConfigError> {
        // Treat empty values as unset so a bare `VAR=` in .env behaves sensibly.
        let get = |k: &str| get(k).filter(|v| !v.trim().is_empty());

        let port = match get("PORT") {
            Some(v) => v
                .trim()
                .parse::<u16>()
                .map_err(|e| ConfigError::Invalid("PORT", e.to_string()))?,
            None => 8080,
        };
        let base_url = match get("BASE_URL") {
            Some(u) if release && !(u.starts_with("http://") || u.starts_with("https://")) => {
                return Err(ConfigError::Invalid(
                    "BASE_URL",
                    "must start with http:// or https://".into(),
                ));
            }
            Some(u) => u,
            None if release => return Err(ConfigError::Missing("BASE_URL")),
            None => format!("http://localhost:{port}"),
        };

        let mail_mode = match get("MAIL_MODE").as_deref().map(str::trim) {
            Some("smtp") => MailMode::Smtp,
            Some("log") => MailMode::Log,
            Some(other) => {
                return Err(ConfigError::Invalid(
                    "MAIL_MODE",
                    format!("expected `smtp` or `log`, got `{other}`"),
                ));
            }
            None if release => MailMode::Smtp,
            None => MailMode::Log,
        };
        if release && mail_mode == MailMode::Log && get("SMTP_HOST").is_some() {
            return Err(ConfigError::Invalid(
                "MAIL_MODE",
                "`log` contradicts SMTP_HOST; sponsor messages would not be emailed. Use `smtp` or unset SMTP_HOST".into(),
            ));
        }

        let (smtp, contact_from, contact_to) = match mail_mode {
            MailMode::Smtp => {
                let host = get("SMTP_HOST").ok_or(ConfigError::Missing("SMTP_HOST"))?;
                let port = match get("SMTP_PORT") {
                    Some(v) => v
                        .trim()
                        .parse::<u16>()
                        .map_err(|e| ConfigError::Invalid("SMTP_PORT", e.to_string()))?,
                    None => 587,
                };
                let user = get("SMTP_USER").ok_or(ConfigError::Missing("SMTP_USER"))?;
                let pass = get("SMTP_PASS").ok_or(ConfigError::Missing("SMTP_PASS"))?;
                let from = get("CONTACT_FROM").ok_or(ConfigError::Missing("CONTACT_FROM"))?;
                let to = get("CONTACT_TO").ok_or(ConfigError::Missing("CONTACT_TO"))?;
                for (name, value) in [("CONTACT_FROM", &from), ("CONTACT_TO", &to)] {
                    value
                        .trim()
                        .parse::<lettre::message::Mailbox>()
                        .map_err(|e| ConfigError::Invalid(name, e.to_string()))?;
                }
                (
                    Some(SmtpSettings {
                        host,
                        port,
                        user,
                        pass,
                    }),
                    from,
                    to,
                )
            }
            MailMode::Log => (
                None,
                get("CONTACT_FROM").unwrap_or_else(|| "team12401@localhost".into()),
                get("CONTACT_TO").unwrap_or_else(|| "team12401@localhost".into()),
            ),
        };

        let form_secret = match get("FORM_SECRET") {
            Some(s) if release && s.len() < MIN_SECRET_LEN => {
                return Err(ConfigError::Invalid(
                    "FORM_SECRET",
                    format!("must be at least {MIN_SECRET_LEN} characters"),
                ));
            }
            Some(s) => s.into_bytes(),
            None if release => return Err(ConfigError::Missing("FORM_SECRET")),
            None => {
                tracing::warn!(
                    "FORM_SECRET not set: using a random per-process secret (debug build)"
                );
                random_secret()
            }
        };

        let trust_proxy_headers = get("TRUST_PROXY_HEADERS")
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes"))
            .unwrap_or(false);

        Ok(Config {
            port,
            base_url,
            mail_mode,
            smtp,
            contact_from,
            contact_to,
            form_secret,
            trust_proxy_headers,
            content_dir: get("CONTENT_DIR")
                .unwrap_or_else(|| "./content".into())
                .into(),
            static_dir: get("STATIC_DIR")
                .unwrap_or_else(|| "./static".into())
                .into(),
            min_fill_secs: 3,
            rate_limit_per_hour: 5,
        })
    }

    /// Deterministic configuration for integration tests.
    pub fn for_tests() -> Config {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        Config {
            port: 8080,
            base_url: "http://localhost:8080".into(),
            mail_mode: MailMode::Log,
            smtp: None,
            contact_from: "team12401@localhost".into(),
            contact_to: "team12401@localhost".into(),
            form_secret: b"0123456789abcdef0123456789abcdef".to_vec(),
            trust_proxy_headers: false,
            content_dir: root.join("content"),
            static_dir: root.join("static"),
            min_fill_secs: 0,
            rate_limit_per_hour: 5,
        }
    }
}

/// 32 bytes derived from std's randomly keyed hasher and the clock. Debug builds only.
fn random_secret() -> Vec<u8> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut out = Vec::with_capacity(32);
    for i in 0u64..4 {
        let mut h = RandomState::new().build_hasher();
        h.write_u128(nanos);
        h.write_u64(i);
        out.extend_from_slice(&h.finish().to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup<'a>(env: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| {
            env.iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn defaults_in_debug() {
        let c = Config::from_lookup(|_| None, false).unwrap();
        assert_eq!(c.port, 8080);
        assert!(matches!(c.mail_mode, MailMode::Log));
        assert_eq!(c.min_fill_secs, 3);
        assert_eq!(c.rate_limit_per_hour, 5);
        assert!(!c.trust_proxy_headers);
    }

    const SECRET: &str = "0123456789abcdef0123456789abcdef";

    fn smtp_env<'a>() -> Vec<(&'a str, &'a str)> {
        vec![
            ("BASE_URL", "https://team12401.example.ma"),
            ("FORM_SECRET", SECRET),
            ("SMTP_HOST", "smtp.example.ma"),
            ("SMTP_USER", "user"),
            ("SMTP_PASS", "pass"),
            ("CONTACT_FROM", "site@example.ma"),
            ("CONTACT_TO", "team@example.ma"),
        ]
    }

    fn with<'a>(
        mut env: Vec<(&'a str, &'a str)>,
        key: &'a str,
        value: &'a str,
    ) -> Vec<(&'a str, &'a str)> {
        env.retain(|(k, _)| *k != key);
        env.push((key, value));
        env
    }

    #[test]
    fn release_defaults_to_smtp_and_requires_settings() {
        let env = [("BASE_URL", "https://team12401.example.ma")];
        let err = Config::from_lookup(lookup(&env), true)
            .unwrap_err()
            .to_string();
        assert!(err.contains("SMTP_HOST"));
    }

    #[test]
    fn release_smtp_success_path() {
        let env = smtp_env();
        let c = Config::from_lookup(lookup(&env), true).unwrap();
        assert!(matches!(c.mail_mode, MailMode::Smtp));
        let smtp = c.smtp.unwrap();
        assert_eq!(smtp.host, "smtp.example.ma");
        assert_eq!(smtp.port, 587);
        assert_eq!(c.base_url, "https://team12401.example.ma");
        assert_eq!(c.contact_to, "team@example.ma");
    }

    #[test]
    fn release_with_log_mode_override_starts() {
        let env = [
            ("MAIL_MODE", "log"),
            ("FORM_SECRET", SECRET),
            ("BASE_URL", "https://team12401.example.ma"),
        ];
        let c = Config::from_lookup(lookup(&env), true).unwrap();
        assert!(matches!(c.mail_mode, MailMode::Log));
    }

    #[test]
    fn release_log_mode_with_smtp_host_is_contradictory() {
        let env = with(smtp_env(), "MAIL_MODE", "log");
        let err = Config::from_lookup(lookup(&env), true)
            .unwrap_err()
            .to_string();
        assert!(err.contains("MAIL_MODE"), "{err}");
        // Debug builds stay permissive.
        assert!(Config::from_lookup(lookup(&env), false).is_ok());
    }

    #[test]
    fn release_rejects_short_secret() {
        let env = [
            ("MAIL_MODE", "log"),
            ("FORM_SECRET", "short"),
            ("BASE_URL", "https://team12401.example.ma"),
        ];
        let err = Config::from_lookup(lookup(&env), true)
            .unwrap_err()
            .to_string();
        assert!(err.contains("FORM_SECRET"));
    }

    #[test]
    fn release_requires_valid_base_url() {
        let env = [("MAIL_MODE", "log"), ("FORM_SECRET", SECRET)];
        let err = Config::from_lookup(lookup(&env), true)
            .unwrap_err()
            .to_string();
        assert!(err.contains("BASE_URL"), "{err}");
        let env = with(smtp_env(), "BASE_URL", "team12401.example.ma");
        let err = Config::from_lookup(lookup(&env), true)
            .unwrap_err()
            .to_string();
        assert!(err.contains("BASE_URL"), "{err}");
        // Debug builds keep the localhost default.
        let c = Config::from_lookup(|_| None, false).unwrap();
        assert_eq!(c.base_url, "http://localhost:8080");
    }

    #[test]
    fn smtp_mode_validates_mailboxes() {
        let env = with(smtp_env(), "CONTACT_TO", "team@example.ma,");
        let err = Config::from_lookup(lookup(&env), true)
            .unwrap_err()
            .to_string();
        assert!(err.contains("CONTACT_TO"), "{err}");
        let env = with(smtp_env(), "CONTACT_FROM", "not an address");
        let env = with(env, "MAIL_MODE", "smtp");
        let err = Config::from_lookup(lookup(&env), false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("CONTACT_FROM"), "{err}");
        let env = with(smtp_env(), "CONTACT_FROM", "Team 12401 <site@example.ma>");
        assert!(Config::from_lookup(lookup(&env), true).is_ok());
    }
    #[test]
    fn trust_proxy_parses_true_1_yes() {
        for v in ["true", "1", "yes"] {
            let env = [("TRUST_PROXY_HEADERS", v)];
            assert!(
                Config::from_lookup(lookup(&env), false)
                    .unwrap()
                    .trust_proxy_headers
            );
        }
        for v in ["false", "0"] {
            let env = [("TRUST_PROXY_HEADERS", v)];
            assert!(
                !Config::from_lookup(lookup(&env), false)
                    .unwrap()
                    .trust_proxy_headers
            );
        }
        assert!(
            !Config::from_lookup(|_| None, false)
                .unwrap()
                .trust_proxy_headers
        );
    }
}
