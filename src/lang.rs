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
/// `Accept-Language` header (RFC 9110 §12.4.2), or `default` when none is acceptable.
pub fn negotiate(accept_language: Option<&str>, default: Lang) -> Lang {
    let Some(header) = accept_language else {
        return default;
    };

    let mut explicit: [Option<(f32, usize)>; 2] = [None, None];
    let mut wildcard: Option<(f32, usize)> = None;

    for (idx, entry) in header.split(',').enumerate() {
        let mut parts = entry.split(';');
        let tag = parts.next().unwrap_or("").trim();
        if tag.is_empty() {
            continue;
        }
        let mut q = 1.0_f32;
        let mut seen_q = false;
        let mut valid = true;
        for param in parts {
            let param = param.trim();
            if let Some(v) = param
                .strip_prefix("q=")
                .or_else(|| param.strip_prefix("Q="))
            {
                if seen_q {
                    valid = false;
                } else {
                    seen_q = true;
                    match v.trim().parse::<f32>() {
                        Ok(parsed) if (0.0..=1.0).contains(&parsed) => q = parsed,
                        _ => valid = false,
                    }
                }
            } else if !param.is_empty() {
                valid = false;
            }
        }
        if !valid {
            continue;
        }

        if tag == "*" {
            if wildcard.is_none_or(|(best_q, _)| q > best_q) {
                wildcard = Some((q, idx));
            }
            continue;
        }

        let primary = tag.split('-').next().unwrap_or("").to_ascii_lowercase();
        let Some(lang) = Lang::from_code(&primary) else {
            continue;
        };
        let slot = match lang {
            Lang::Fr => 0,
            Lang::En => 1,
        };
        if explicit[slot].is_none_or(|(best_q, _)| q > best_q) {
            explicit[slot] = Some((q, idx));
        }
    }

    let mut best: Option<(f32, usize, Lang)> = None;
    for lang in [default, default.other()] {
        let slot = match lang {
            Lang::Fr => 0,
            Lang::En => 1,
        };
        let effective = match explicit[slot] {
            Some((q, order)) if q > 0.0 => Some((q, order)),
            Some(_) => None, // Explicitly excluded via q=0
            None => wildcard.filter(|(q, _)| *q > 0.0),
        };
        if let Some((q, order)) = effective
            && best.is_none_or(|(best_q, best_order, _)| {
                q > best_q || (q == best_q && order < best_order)
            })
        {
            best = Some((q, order, lang));
        }
    }

    best.map_or(default, |(_, _, lang)| lang)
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

    #[test]
    fn negotiate_handles_uppercase_q_wildcard_and_zero_exclusion() {
        assert_eq!(negotiate(Some("en;Q=0.9, fr;q=0.5"), Lang::Fr), Lang::En);
        assert_eq!(
            negotiate(Some("de-DE, fr;q=0, *;q=0.5"), Lang::Fr),
            Lang::En
        );
        assert_eq!(negotiate(Some("*;q=0.9, en;q=0.5"), Lang::Fr), Lang::Fr);
        assert_eq!(negotiate(Some("en;q=0.1;q=0.9"), Lang::Fr), Lang::Fr);
    }
}
