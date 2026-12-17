//! Supported site languages and `Accept-Language` negotiation.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Fr,
    En,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::Fr, Lang::En];

    pub fn from_code(s: &str) -> Option<Lang> {
        match s {
            "fr" => Some(Lang::Fr),
            "en" => Some(Lang::En),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::Fr => "fr",
            Lang::En => "en",
        }
    }

    pub fn other(self) -> Lang {
        match self {
            Lang::Fr => Lang::En,
            Lang::En => Lang::Fr,
        }
    }
}

/// The supported language with the highest quality value in an
/// `Accept-Language` header, or `default` when none is acceptable.
pub fn negotiate(accept_language: Option<&str>, default: Lang) -> Lang {
    let Some(header) = accept_language else {
        return default;
    };
    let mut best: Option<(f32, Lang)> = None;
    for entry in header.split(',') {
        let mut parts = entry.split(';');
        let tag = parts.next().unwrap_or("").trim();
        let mut q = 1.0_f32;
        let mut valid = true;
        for param in parts {
            let param = param.trim();
            if let Some(v) = param.strip_prefix("q=") {
                match v.trim().parse::<f32>() {
                    Ok(parsed) if (0.0..=1.0).contains(&parsed) => q = parsed,
                    _ => valid = false,
                }
            } else if !param.is_empty() {
                valid = false;
            }
        }
        if !valid || q <= 0.0 {
            continue;
        }
        let primary = tag.split('-').next().unwrap_or("").to_ascii_lowercase();
        let Some(lang) = Lang::from_code(&primary) else {
            continue;
        };
        if best.is_none_or(|(best_q, _)| q > best_q) {
            best = Some((q, lang));
        }
    }
    best.map_or(default, |(_, lang)| lang)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiate_picks_highest_supported_q() {
        assert_eq!(
            negotiate(Some("en-US,en;q=0.9,fr;q=0.8"), Lang::Fr),
            Lang::En
        );
        assert_eq!(
            negotiate(Some("de-DE,fr;q=0.5,en;q=0.4"), Lang::En),
            Lang::Fr
        );
        assert_eq!(negotiate(Some("garbage;;q=x"), Lang::Fr), Lang::Fr);
        assert_eq!(negotiate(None, Lang::Fr), Lang::Fr);
        assert_eq!(negotiate(Some("de-DE"), Lang::En), Lang::En);
        assert_eq!(negotiate(None, Lang::En), Lang::En);
    }

    #[test]
    fn negotiate_ignores_zero_q_and_uses_first_on_ties() {
        assert_eq!(negotiate(Some("fr;q=0,en"), Lang::Fr), Lang::En);
        assert_eq!(negotiate(Some("en,fr"), Lang::Fr), Lang::En);
        assert_eq!(negotiate(Some("EN-gb"), Lang::Fr), Lang::En);
    }

    #[test]
    fn codes_round_trip() {
        for lang in Lang::ALL {
            assert_eq!(Lang::from_code(lang.code()), Some(lang));
            assert_ne!(lang.other(), lang);
        }
        assert_eq!(Lang::from_code("de"), None);
    }
}
