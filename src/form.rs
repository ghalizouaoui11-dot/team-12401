//! Contact form parsing, normalisation and validation.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::content::Errors;
use crate::spam::count_urls;

const MAX_NAME: usize = 100;
const MAX_ORG: usize = 150;
const MAX_EMAIL: usize = 254;
const MAX_PHONE: usize = 30;
const MIN_MESSAGE: usize = 20;
const MAX_MESSAGE: usize = 2000;
const MAX_LINKS: usize = 3;

/// Raw POST body.
#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct ContactForm {
    pub name: String,
    pub organisation: String,
    pub email: String,
    pub phone: String,
    pub interest: String,
    pub message: String,
    pub extra_info: String,
    pub token: String,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Field {
    Name,
    Organisation,
    Email,
    Phone,
    Interest,
    Message,
}

impl Field {
    /// The HTML input name.
    pub fn id(self) -> &'static str {
        match self {
            Field::Name => "name",
            Field::Organisation => "organisation",
            Field::Email => "email",
            Field::Phone => "phone",
            Field::Interest => "interest",
            Field::Message => "message",
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum FormError {
    Required,
    TooShort,
    TooLong,
    InvalidEmail,
    InvalidPhone,
    InvalidInterest,
    TooManyLinks,
}

impl FormError {
    pub fn message(self, e: &Errors) -> &str {
        match self {
            FormError::Required => &e.required,
            FormError::TooShort => &e.too_short,
            FormError::TooLong => &e.too_long,
            FormError::InvalidEmail => &e.invalid_email,
            FormError::InvalidPhone => &e.invalid_phone,
            FormError::InvalidInterest => &e.invalid_interest,
            FormError::TooManyLinks => &e.too_many_links,
        }
    }
}

#[derive(Debug)]
pub struct ValidContact {
    pub name: String,
    pub organisation: String,
    pub email: String,
    pub phone: Option<String>,
    pub interest: String,
    pub message: String,
}

/// Control characters become spaces and whitespace runs collapse, so the value is one line.
fn single_line(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn email_ok(s: &str) -> bool {
    if s.chars().any(char::is_whitespace) || s.matches('@').count() != 1 {
        return false;
    }
    let Some((local, domain)) = s.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && s.parse::<lettre::Address>().is_ok()
}

fn phone_ok(s: &str) -> bool {
    if s.is_empty() {
        return true;
    }
    s.chars().any(|c| c.is_ascii_digit())
        && s.chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '+' | '(' | ')' | '-' | '.' | ' '))
}

pub fn validate(
    form: &ContactForm,
    tier_ids: &[&str],
) -> Result<ValidContact, BTreeMap<Field, FormError>> {
    let mut errors = BTreeMap::new();

    let name = single_line(&form.name);
    let organisation = single_line(&form.organisation);
    let email = single_line(&form.email);
    let phone = single_line(&form.phone);
    let interest = form.interest.trim().to_owned();
    // Browsers count a newline as one character in `maxlength`, but submit it as CRLF.
    let message: String = form
        .message
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect::<String>()
        .trim()
        .to_owned();

    let mut require_max = |field: Field, value: &str, max: usize| {
        if value.is_empty() {
            errors.insert(field, FormError::Required);
        } else if value.chars().count() > max {
            errors.insert(field, FormError::TooLong);
        }
    };
    require_max(Field::Name, &name, MAX_NAME);
    require_max(Field::Organisation, &organisation, MAX_ORG);
    require_max(Field::Email, &email, MAX_EMAIL);

    if !errors.contains_key(&Field::Email) && !email_ok(&email) {
        errors.insert(Field::Email, FormError::InvalidEmail);
    }

    if phone.chars().count() > MAX_PHONE {
        errors.insert(Field::Phone, FormError::TooLong);
    } else if !phone_ok(&phone) {
        errors.insert(Field::Phone, FormError::InvalidPhone);
    }

    if interest.is_empty() {
        errors.insert(Field::Interest, FormError::Required);
    } else if interest != "other" && !tier_ids.contains(&interest.as_str()) {
        errors.insert(Field::Interest, FormError::InvalidInterest);
    }

    let chars = message.chars().count();
    if message.is_empty() {
        errors.insert(Field::Message, FormError::Required);
    } else if chars < MIN_MESSAGE {
        errors.insert(Field::Message, FormError::TooShort);
    } else if chars > MAX_MESSAGE {
        errors.insert(Field::Message, FormError::TooLong);
    } else if count_urls(&message) > MAX_LINKS {
        errors.insert(Field::Message, FormError::TooManyLinks);
    }

    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(ValidContact {
        name,
        organisation,
        email,
        phone: (!phone.is_empty()).then_some(phone),
        interest,
        message,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIERS: [&str; 4] = ["bronze", "silver", "gold", "title"];

    fn good() -> ContactForm {
        ContactForm {
            name: "Ana Benali".into(),
            organisation: "Atlas Robotics".into(),
            email: "ana@example.ma".into(),
            phone: String::new(),
            interest: "gold".into(),
            message: "We would love to support the team this season.".into(),
            extra_info: String::new(),
            token: String::new(),
        }
    }

    fn err_of(f: &ContactForm, field: Field) -> Option<FormError> {
        validate(f, &TIERS).err().and_then(|mut m| m.remove(&field))
    }

    #[test]
    fn valid_form_passes_and_trims() {
        let mut f = good();
        f.email = "  Ana@Example.ma ".into();
        let v = validate(&f, &TIERS).ok().unwrap();
        assert_eq!(v.email, "Ana@Example.ma");
        assert_eq!(v.phone, None);
        assert_eq!(v.interest, "gold");
    }

    #[test]
    fn required_fields_reported_together() {
        let errs = validate(&ContactForm::default(), &TIERS).err().unwrap();
        for field in [
            Field::Name,
            Field::Organisation,
            Field::Email,
            Field::Interest,
            Field::Message,
        ] {
            assert_eq!(errs.get(&field), Some(&FormError::Required), "{field:?}");
        }
        assert!(!errs.contains_key(&Field::Phone));
    }

    #[test]
    fn accepts_accented_and_arabic_input() {
        let mut f = good();
        f.name = "Hélène Aït-Benali".into();
        f.organisation = "Société Générale Maroc".into();
        let v = validate(&f, &TIERS).ok().unwrap();
        assert_eq!(v.name, "Hélène Aït-Benali");
        assert_eq!(v.organisation, "Société Générale Maroc");
        f.name = "سارة".into();
        assert_eq!(validate(&f, &TIERS).ok().unwrap().name, "سارة");
    }

    #[test]
    fn single_line_fields_flatten_newlines() {
        let mut f = good();
        f.name = "Bob\r\nBcc: x@y.z".into();
        f.organisation = "Org\nTwo\t Lines".into();
        let v = validate(&f, &TIERS).ok().unwrap();
        assert_eq!(v.name, "Bob Bcc: x@y.z");
        assert_eq!(v.organisation, "Org Two Lines");
        assert!(!v.name.contains(['\r', '\n']));
    }

    #[test]
    fn message_keeps_newlines() {
        let mut f = good();
        f.message = "First line of the message\nsecond line of the message".into();
        assert!(validate(&f, &TIERS).ok().unwrap().message.contains('\n'));
    }

    #[test]
    fn message_length_counts_chars_not_bytes() {
        let mut f = good();
        f.message = "é".repeat(2000);
        assert!(validate(&f, &TIERS).is_ok());
        f.message = "é".repeat(2001);
        assert_eq!(err_of(&f, Field::Message), Some(FormError::TooLong));
        f.message = "é".repeat(19);
        assert_eq!(err_of(&f, Field::Message), Some(FormError::TooShort));
        f.message = "é".repeat(20);
        assert!(validate(&f, &TIERS).is_ok());
    }

    #[test]
    fn message_crlf_counts_as_one_char_like_the_browser() {
        let mut f = good();
        // 1000 x ("a" + CRLF) is 3000 raw chars but 2000 once newlines are normalised.
        f.message = "a\r\n".repeat(1000);
        let v = validate(&f, &TIERS).expect("2000 chars after normalising");
        assert!(!v.message.contains('\r'));
        f.message = "a\r\n".repeat(1001);
        assert_eq!(err_of(&f, Field::Message), Some(FormError::TooLong));
        f.message = "first line of text\rsecond line of text".into();
        assert_eq!(
            validate(&f, &TIERS)
                .ok()
                .unwrap()
                .message
                .matches('\n')
                .count(),
            1
        );
    }

    #[test]
    fn single_line_length_limits() {
        let mut f = good();
        f.name = "a".repeat(101);
        assert_eq!(err_of(&f, Field::Name), Some(FormError::TooLong));
        f = good();
        f.organisation = "a".repeat(151);
        assert_eq!(err_of(&f, Field::Organisation), Some(FormError::TooLong));
        f = good();
        f.email = format!("{}@b.ma", "a".repeat(250));
        assert_eq!(err_of(&f, Field::Email), Some(FormError::TooLong));
    }

    #[test]
    fn rejects_bad_email() {
        for bad in [
            "a@b", "a b@c.ma", "@c.ma", "a@", "a@@c.ma", "a@.ma", "a@c.ma.",
        ] {
            let mut f = good();
            f.email = bad.into();
            assert_eq!(
                err_of(&f, Field::Email),
                Some(FormError::InvalidEmail),
                "{bad}"
            );
        }
        let mut f = good();
        f.email = "x@sub.domain.ma".into();
        assert!(validate(&f, &TIERS).is_ok());
    }

    #[test]
    fn rejects_bad_phone() {
        for ok in ["+212 6 12-34-56-78", "(0522) 12.34.56"] {
            let mut f = good();
            f.phone = ok.into();
            let v = validate(&f, &TIERS).ok().unwrap();
            assert_eq!(v.phone.as_deref(), Some(ok));
        }
        let mut f = good();
        f.phone = "call me".into();
        assert_eq!(err_of(&f, Field::Phone), Some(FormError::InvalidPhone));
        f.phone = "1".repeat(31);
        assert_eq!(err_of(&f, Field::Phone), Some(FormError::TooLong));
    }

    #[test]
    fn interest_must_be_tier_or_other() {
        let mut f = good();
        for ok in ["gold", "other"] {
            f.interest = ok.into();
            assert!(validate(&f, &TIERS).is_ok(), "{ok}");
        }
        f.interest = "diamond".into();
        assert_eq!(
            err_of(&f, Field::Interest),
            Some(FormError::InvalidInterest)
        );
    }

    #[test]
    fn more_than_three_links_rejected() {
        let mut f = good();
        f.message = "Visit http://a.ma https://b.ma www.c.ma for details about us".into();
        assert!(validate(&f, &TIERS).is_ok());
        f.message = "Visit http://a.ma https://b.ma www.c.ma http://d.ma for details".into();
        assert_eq!(err_of(&f, Field::Message), Some(FormError::TooManyLinks));
    }

    #[test]
    fn field_ids_and_messages() {
        assert_eq!(Field::Organisation.id(), "organisation");
        assert_eq!(Field::Message.id(), "message");
    }

    fn fixture_errors() -> Errors {
        let e = |s: &str| s.to_string();
        Errors {
            required: e("E-required"),
            too_short: e("E-too_short"),
            too_long: e("E-too_long"),
            invalid_email: e("E-invalid_email"),
            invalid_phone: e("E-invalid_phone"),
            invalid_interest: e("E-invalid_interest"),
            too_many_links: e("E-too_many_links"),
            expired: e("E-expired"),
            too_fast: e("E-too_fast"),
            title_prefix: e("Error: "),
            rate_limited_title: e("x"),
            rate_limited_body: e("x"),
            send_failed_title: e("x"),
            send_failed_body: e("x"),
            not_found_title: e("x"),
            not_found_body: e("x"),
            back_home: e("x"),
        }
    }

    #[test]
    fn every_form_error_maps_to_its_own_message() {
        let e = fixture_errors();
        assert_eq!(FormError::Required.message(&e), "E-required");
        assert_eq!(FormError::TooShort.message(&e), "E-too_short");
        assert_eq!(FormError::TooLong.message(&e), "E-too_long");
        assert_eq!(FormError::InvalidEmail.message(&e), "E-invalid_email");
        assert_eq!(FormError::InvalidPhone.message(&e), "E-invalid_phone");
        assert_eq!(FormError::InvalidInterest.message(&e), "E-invalid_interest");
        assert_eq!(FormError::TooManyLinks.message(&e), "E-too_many_links");
    }

    #[test]
    fn validate_rejects_lettre_unparseable_email_alongside_other_errors() {
        let mut f = good();
        f.name = String::new();
        f.email = "a..b@example.ma".into();
        let errs = validate(&f, &TIERS).err().unwrap();
        assert_eq!(errs.get(&Field::Name), Some(&FormError::Required));
        assert_eq!(errs.get(&Field::Email), Some(&FormError::InvalidEmail));
    }

    #[test]
    fn rejects_punctuation_only_phone() {
        for bad in ["---", "+", "((("] {
            let mut f = good();
            f.phone = bad.into();
            assert_eq!(
                err_of(&f, Field::Phone),
                Some(FormError::InvalidPhone),
                "{bad}"
            );
        }
    }

    #[test]
    fn message_strips_control_chars_keeping_newlines_and_tabs() {
        let mut f = good();
        f.message = "\x1b[31mHello\x00\tWorld\nline2 extra chars".into();
        let v = validate(&f, &TIERS).expect("valid message");
        assert_eq!(v.message, "[31mHello\tWorld\nline2 extra chars");
    }
}
