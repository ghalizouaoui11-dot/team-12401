//! Delivery of the contact form: SMTP in production, a console log in development.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Address, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::config::{Config, SmtpSettings};
use crate::content::Site;
use crate::form::ValidContact;
use crate::lang::Lang;

#[derive(Debug, thiserror::Error)]
pub enum MailError {
    #[error("invalid address `{0}`")]
    Address(String),
    #[error("cannot build message: {0}")]
    Build(String),
    #[error("smtp transport: {0}")]
    Transport(String),
    #[error("mail delivery disabled (test failure switch)")]
    Disabled,
}

#[derive(Debug, Clone)]
pub struct ContactEmail {
    pub to: String,
    pub from: String,
    pub reply_to: String,
    pub subject: String,
    pub body: String,
}

/// `YYYY-MM-DD HH:MM:SS UTC` for a Unix timestamp.
fn format_utc(unix: u64) -> String {
    let days = unix / 86_400;
    let secs = unix % 86_400;
    // Civil-from-days (Howard Hinnant), for dates after 1970.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

impl ContactEmail {
    pub fn build(
        c: &ValidContact,
        interest_label: &str,
        lang: Lang,
        cfg: &Config,
        site: &Site,
    ) -> ContactEmail {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let subject = format!(
            "[Team {}] Sponsor enquiry: {} ({})",
            site.team_number, c.organisation, interest_label
        );
        let body = format!(
            "Name: {}\nOrganisation: {}\nEmail: {}\nPhone: {}\nInterest: {} ({})\nLanguage: {}\nReceived: {}\n\nMessage:\n{}\n",
            c.name,
            c.organisation,
            c.email,
            c.phone.as_deref().unwrap_or("-"),
            interest_label,
            c.interest,
            lang.code(),
            format_utc(now),
            c.message,
        );
        ContactEmail {
            to: cfg.contact_to.clone(),
            from: cfg.contact_from.clone(),
            reply_to: c.email.clone(),
            subject,
            body,
        }
    }

    /// The wire message. Address problems become `MailError::Address`.
    fn to_message(&self) -> Result<Message, MailError> {
        let mailbox = |s: &str| {
            s.parse::<Mailbox>()
                .map_err(|_| MailError::Address(s.to_owned()))
        };
        let reply_to = self
            .reply_to
            .parse::<Address>()
            .map_err(|_| MailError::Address(self.reply_to.clone()))?;
        Message::builder()
            .from(mailbox(&self.from)?)
            .reply_to(Mailbox::new(None, reply_to))
            .to(mailbox(&self.to)?)
            .subject(self.subject.clone())
            .header(ContentType::TEXT_PLAIN)
            .body(self.body.clone())
            .map_err(|e| MailError::Build(e.to_string()))
    }
}

#[async_trait]
pub trait Mailer: Send + Sync {
    async fn send(&self, email: ContactEmail) -> Result<(), MailError>;
}

pub struct SmtpMailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
}

impl SmtpMailer {
    pub fn new(s: &SmtpSettings) -> Result<SmtpMailer, MailError> {
        let host = s.host.trim();
        if host.is_empty()
            || host
                .bytes()
                .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
        {
            return Err(MailError::Transport(format!(
                "invalid SMTP host `{}`",
                s.host
            )));
        }
        let builder = if s.port == 465 {
            AsyncSmtpTransport::<Tokio1Executor>::relay(host)
        } else {
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host)
        }
        .map_err(|e| MailError::Transport(e.to_string()))?;
        let transport = builder
            .port(s.port)
            .credentials(Credentials::new(s.user.clone(), s.pass.clone()))
            .timeout(Some(Duration::from_secs(15)))
            .build();
        Ok(SmtpMailer { transport })
    }
}

#[async_trait]
impl Mailer for SmtpMailer {
    async fn send(&self, email: ContactEmail) -> Result<(), MailError> {
        let message = email.to_message()?;
        tokio::time::timeout(Duration::from_secs(20), self.transport.send(message))
            .await
            .map_err(|_| MailError::Transport("smtp send timed out".into()))?
            .map(|_| ())
            .map_err(|e| MailError::Transport(e.to_string()))
    }
}

/// Development mailer: writes the whole email to the log and sends nothing.
pub struct LogMailer;

#[async_trait]
impl Mailer for LogMailer {
    async fn send(&self, email: ContactEmail) -> Result<(), MailError> {
        tracing::info!(
            "contact email (MAIL_MODE=log, not sent)\nTo: {}\nFrom: {}\nReply-To: {}\nSubject: {}\n\n{}",
            email.to,
            email.from,
            email.reply_to,
            email.subject,
            email.body
        );
        Ok(())
    }
}

/// Test mailer: keeps what it was asked to send, or fails on demand.
#[derive(Default)]
pub struct RecordingMailer {
    pub sent: Mutex<Vec<ContactEmail>>,
    pub fail: AtomicBool,
}

#[async_trait]
impl Mailer for RecordingMailer {
    async fn send(&self, email: ContactEmail) -> Result<(), MailError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(MailError::Disabled);
        }
        self.sent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(email);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site() -> Site {
        Site {
            team_number: 12401,
            team_name: "Placeholder".into(),
            city_en: "Casablanca".into(),
            city_fr: "Casablanca".into(),
            country_en: "Morocco".into(),
            country_fr: "Maroc".into(),
            school_en: "Casablanca American School".into(),
            school_fr: "Casablanca American School".into(),
            instagram_url: "https://instagram.com/x".into(),
            instagram_handle: "@x".into(),
            contact_email: "team@example.ma".into(),
            default_lang: "fr".into(),
        }
    }

    fn contact(phone: Option<&str>) -> ValidContact {
        ValidContact {
            name: "Hélène Aït-Benali".into(),
            organisation: "Société Générale".into(),
            email: "helene@example.ma".into(),
            phone: phone.map(str::to_owned),
            interest: "gold".into(),
            message: "Nous aimerions soutenir l'équipe cette saison.".into(),
        }
    }

    #[test]
    fn subject_has_exact_format() {
        let e = ContactEmail::build(
            &contact(None),
            "Gold",
            Lang::En,
            &Config::for_tests(),
            &site(),
        );
        assert_eq!(
            e.subject,
            "[Team 12401] Sponsor enquiry: Société Générale (Gold)"
        );
        assert_eq!(e.reply_to, "helene@example.ma");
    }

    #[test]
    fn missing_phone_renders_dash() {
        let e = ContactEmail::build(
            &contact(None),
            "Gold",
            Lang::Fr,
            &Config::for_tests(),
            &site(),
        );
        assert!(e.body.contains("Phone: -\n"), "{}", e.body);
        assert!(e.body.contains("Language: fr\n"));
        assert!(e.body.contains(" UTC\n"));
        let e = ContactEmail::build(
            &contact(Some("+212 600")),
            "Gold",
            Lang::Fr,
            &Config::for_tests(),
            &site(),
        );
        assert!(e.body.contains("Phone: +212 600\n"));
    }

    #[test]
    fn utc_format_known_instant() {
        assert_eq!(format_utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(format_utc(1_781_654_400 + 3_661), "2026-06-17 01:01:01 UTC");
    }

    #[test]
    fn message_builds_for_unicode_and_rejects_bad_address() {
        let mut e = ContactEmail::build(
            &contact(None),
            "Gold",
            Lang::En,
            &Config::for_tests(),
            &site(),
        );
        assert!(e.to_message().is_ok());
        e.reply_to = "a<b@c.ma".into();
        assert!(matches!(e.to_message(), Err(MailError::Address(_))));
    }

    #[test]
    fn smtp_mailer_builds_for_port_587_and_465_and_rejects_bad_host() {
        for port in [587, 465] {
            let s = SmtpSettings {
                host: "smtp.example.com".into(),
                port,
                user: "user".into(),
                pass: "pass".into(),
            };
            assert!(
                SmtpMailer::new(&s).is_ok(),
                "expected SmtpMailer::new to succeed for port {port}"
            );
        }
        let bad = SmtpSettings {
            host: "bad host name".into(),
            port: 587,
            user: "user".into(),
            pass: "pass".into(),
        };
        assert!(SmtpMailer::new(&bad).is_err());
    }
}
