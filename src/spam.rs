//! Spam defences: signed time token, sliding-window rate limiter, client IP, link counting.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::http::HeaderMap;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

const TOKEN_MAX_AGE_SECS: u64 = 86_400;

/// Counts `http://`, `https://` and `www.` occurrences, case-insensitively.
/// A `www.` that directly follows `//` belongs to the scheme and is not counted twice.
pub fn count_urls(s: &str) -> usize {
    let lower = s.to_lowercase();
    let schemes = lower.matches("http://").count() + lower.matches("https://").count();
    let bare_www = lower
        .match_indices("www.")
        .filter(|(i, _)| !lower[..*i].ends_with("//"))
        .count();
    schemes + bare_www
}

fn mac_for(secret: &[u8], issued_at: u64) -> HmacSha256 {
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(issued_at.to_string().as_bytes());
    mac
}

/// `"{issued_at}.{hex(hmac_sha256(secret, issued_at))}"`
pub fn sign_token(secret: &[u8], issued_at: u64) -> String {
    let tag = mac_for(secret, issued_at).finalize().into_bytes();
    format!("{issued_at}.{}", hex::encode(tag))
}

#[derive(Debug, PartialEq, Eq)]
pub enum TokenCheck {
    Ok,
    Invalid,
    TooFast,
    Expired,
}

pub fn check_token(secret: &[u8], token: &str, now: u64, min_secs: u64) -> TokenCheck {
    let Some((issued, sig)) = token.split_once('.') else {
        return TokenCheck::Invalid;
    };
    let Ok(issued_at) = issued.parse::<u64>() else {
        return TokenCheck::Invalid;
    };
    let Ok(sig) = hex::decode(sig) else {
        return TokenCheck::Invalid;
    };
    if mac_for(secret, issued_at).verify_slice(&sig).is_err() {
        return TokenCheck::Invalid;
    }
    if now < issued_at || now - issued_at < min_secs {
        return TokenCheck::TooFast;
    }
    if now - issued_at > TOKEN_MAX_AGE_SECS {
        return TokenCheck::Expired;
    }
    TokenCheck::Ok
}

/// Sliding-window limiter keyed by client IP.
pub struct RateLimiter {
    hits: Mutex<HashMap<IpAddr, VecDeque<Instant>>>,
    limit: u32,
    window: Duration,
}

impl RateLimiter {
    pub fn new(limit: u32, window: Duration) -> RateLimiter {
        RateLimiter {
            hits: Mutex::new(HashMap::new()),
            limit,
            window,
        }
    }

    /// True if the request is allowed (and is then recorded).
    pub fn check(&self, ip: IpAddr, now: Instant) -> bool {
        let mut map = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        // Prune expired entries everywhere and drop keys that became empty.
        map.retain(|_, q| {
            while q
                .front()
                .is_some_and(|t| now.saturating_duration_since(*t) >= self.window)
            {
                q.pop_front();
            }
            !q.is_empty()
        });
        let q = map.entry(ip).or_default();
        if q.len() >= self.limit as usize {
            return false;
        }
        q.push_back(now);
        true
    }
}

/// The client address. With `trust_proxy`, only the right-most entry of the last
/// `X-Forwarded-For` line counts: our own proxy appends the real client there, while
/// everything to its left is client-supplied and spoofable. An optional port is stripped
/// (`1.2.3.4:80`, `[::1]:443`, `[::1]`). If that entry is unparseable, or the line is not
/// visible ASCII, we fall back to the socket peer instead of trusting an earlier entry.
pub fn client_ip(headers: &HeaderMap, peer: Option<IpAddr>, trust_proxy: bool) -> Option<IpAddr> {
    if !trust_proxy {
        return peer;
    }
    headers
        .get_all("x-forwarded-for")
        .iter()
        .next_back()
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit(',').next())
        .and_then(|entry| parse_forwarded(entry.trim()))
        .or(peer)
}

fn parse_forwarded(entry: &str) -> Option<IpAddr> {
    let host = if let Some(rest) = entry.strip_prefix('[') {
        rest.split_once(']')?.0
    } else if entry.matches(':').count() == 1 {
        entry.split_once(':')?.0
    } else {
        entry
    };
    host.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    const S: &[u8] = b"0123456789abcdef0123456789abcdef";

    #[test]
    fn token_roundtrip() {
        assert_eq!(check_token(S, &sign_token(S, 100), 104, 3), TokenCheck::Ok);
    }

    #[test]
    fn token_too_fast() {
        assert_eq!(
            check_token(S, &sign_token(S, 100), 101, 3),
            TokenCheck::TooFast
        );
    }

    #[test]
    fn token_expired() {
        assert_eq!(
            check_token(S, &sign_token(S, 100), 100 + 86_401, 3),
            TokenCheck::Expired
        );
        assert_eq!(
            check_token(S, &sign_token(S, 100), 100 + 86_400, 3),
            TokenCheck::Ok
        );
    }

    #[test]
    fn token_tampered_or_garbage_invalid() {
        let good = sign_token(S, 100);
        assert_eq!(
            check_token(b"another-secret-another-secret-xx", &good, 104, 3),
            TokenCheck::Invalid
        );
        for bad in ["abc", "100.zz", "", ".", "100.", "x.00"] {
            assert_eq!(check_token(S, bad, 104, 3), TokenCheck::Invalid, "{bad}");
        }
        // Altered timestamp with the old signature.
        let sig = good.split_once('.').unwrap().1;
        assert_eq!(
            check_token(S, &format!("50.{sig}"), 104, 3),
            TokenCheck::Invalid
        );
    }

    #[test]
    fn token_from_the_future_is_too_fast() {
        assert_eq!(
            check_token(S, &sign_token(S, 500), 100, 3),
            TokenCheck::TooFast
        );
    }

    #[test]
    fn rate_limiter_allows_five_per_hour() {
        let rl = RateLimiter::new(5, Duration::from_secs(3600));
        let ip: IpAddr = "9.9.9.9".parse().unwrap();
        let other: IpAddr = "8.8.8.8".parse().unwrap();
        let t0 = Instant::now();
        for _ in 0..5 {
            assert!(rl.check(ip, t0));
        }
        assert!(!rl.check(ip, t0));
        assert!(rl.check(other, t0));
        assert!(rl.check(ip, t0 + Duration::from_secs(3601)));
    }

    #[test]
    fn rate_limiter_drops_empty_keys() {
        let rl = RateLimiter::new(1, Duration::from_secs(10));
        let a: IpAddr = "1.1.1.1".parse().unwrap();
        let b: IpAddr = "2.2.2.2".parse().unwrap();
        let t0 = Instant::now();
        assert!(rl.check(a, t0));
        assert!(rl.check(b, t0 + Duration::from_secs(11)));
        assert_eq!(rl.hits.lock().unwrap().len(), 1);
    }

    #[test]
    fn urls_counted_case_insensitively() {
        assert_eq!(
            count_urls("see HTTP://a.ma and https://b.ma and WWW.c.ma"),
            3
        );
        assert_eq!(count_urls("https://www.a.ma"), 1);
        assert_eq!(count_urls("no links here"), 0);
    }

    fn xff(v: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", HeaderValue::from_str(v).unwrap());
        h
    }

    fn ip(s: &str) -> Option<IpAddr> {
        Some(s.parse().unwrap())
    }

    #[test]
    fn client_ip_ignores_header_when_untrusted() {
        assert_eq!(
            client_ip(&xff("1.2.3.4"), ip("10.0.0.1"), false),
            ip("10.0.0.1")
        );
    }

    #[test]
    fn client_ip_uses_rightmost_forwarded_when_trusted() {
        assert_eq!(
            client_ip(&xff("1.1.1.1, 2.2.2.2"), ip("10.0.0.1"), true),
            ip("2.2.2.2")
        );
        assert_eq!(
            client_ip(&xff("1.1.1.1, garbage"), ip("10.0.0.1"), true),
            ip("10.0.0.1")
        );
    }

    #[test]
    fn client_ip_strips_port_from_rightmost() {
        let peer = ip("10.0.0.1");
        assert_eq!(
            client_ip(&xff("9.9.9.9, 1.2.3.4:5678"), peer, true),
            ip("1.2.3.4")
        );
        assert_eq!(
            client_ip(&xff("9.9.9.9, [2001:db8::1]:443"), peer, true),
            ip("2001:db8::1")
        );
        assert_eq!(
            client_ip(&xff("9.9.9.9, [2001:db8::1]"), peer, true),
            ip("2001:db8::1")
        );
        assert_eq!(
            client_ip(&xff("9.9.9.9, 2001:db8::1"), peer, true),
            ip("2001:db8::1")
        );
        assert_eq!(client_ip(&xff("9.9.9.9, unknown"), peer, true), peer);
    }

    #[test]
    fn client_ip_falls_back_when_header_garbage() {
        assert_eq!(
            client_ip(&xff("nope"), ip("10.0.0.1"), true),
            ip("10.0.0.1")
        );
        assert_eq!(client_ip(&HeaderMap::new(), None, true), None);
    }
}
