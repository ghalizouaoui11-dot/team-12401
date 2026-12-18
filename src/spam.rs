//! Spam defences: signed time token, sliding-window rate limiter, client IP, link counting.

use std::collections::hash_map::RandomState;
use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasher, Hasher};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::http::HeaderMap;
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

pub const TOKEN_MAX_AGE_SECS: u64 = 7_200;

const DEFAULT_MAX_KEYS: usize = 10_000;
const PRUNE_INTERVAL: Duration = Duration::from_secs(60);

static NONCE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Counts `http://`, `https://` and `www.` occurrences, case-insensitively.
/// A `www.` that directly follows `http://` or `https://` belongs to the scheme
/// and is not counted twice; protocol-relative `//www.` is counted.
pub fn count_urls(s: &str) -> usize {
    let lower = s.to_lowercase();
    let schemes = lower.matches("http://").count() + lower.matches("https://").count();
    let bare_www = lower
        .match_indices("www.")
        .filter(|(i, _)| !(lower[..*i].ends_with("http://") || lower[..*i].ends_with("https://")))
        .count();
    schemes + bare_www
}

fn generate_nonce() -> String {
    let mut hasher = Sha256::new();
    let rs1 = RandomState::new().build_hasher().finish();
    let rs2 = RandomState::new().build_hasher().finish();
    let now_nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = NONCE_COUNTER.fetch_add(1, Ordering::Relaxed);
    hasher.update(rs1.to_le_bytes());
    hasher.update(rs2.to_le_bytes());
    hasher.update(now_nanos.to_le_bytes());
    hasher.update(seq.to_le_bytes());
    let digest = hasher.finalize();
    hex::encode(&digest[..16])
}

fn mac_for(secret: &[u8], payload: &str) -> HmacSha256 {
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(payload.as_bytes());
    mac
}

/// `"{issued_at}.{nonce_hex_32}.{hmac_hex_64}"`
pub fn sign_token(secret: &[u8], issued_at: u64) -> String {
    let nonce = generate_nonce();
    let payload = format!("{issued_at}.{nonce}");
    let tag = mac_for(secret, &payload).finalize().into_bytes();
    format!("{payload}.{}", hex::encode(tag))
}

#[derive(Debug, PartialEq, Eq)]
pub enum TokenCheck {
    Ok(String),
    Invalid,
    TooFast,
    ClockSkew,
    Expired,
}

pub fn check_token(secret: &[u8], token: &str, now: u64, min_secs: u64) -> TokenCheck {
    let mut parts = token.split('.');
    let (Some(issued), Some(nonce), Some(sig), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return TokenCheck::Invalid;
    };
    let Ok(issued_at) = issued.parse::<u64>() else {
        return TokenCheck::Invalid;
    };
    if nonce.len() != 32 || !nonce.bytes().all(|b| b.is_ascii_hexdigit()) {
        return TokenCheck::Invalid;
    }
    let Ok(sig) = hex::decode(sig) else {
        return TokenCheck::Invalid;
    };
    let payload = format!("{issued_at}.{nonce}");
    if mac_for(secret, &payload).verify_slice(&sig).is_err() {
        return TokenCheck::Invalid;
    }
    if now < issued_at {
        return TokenCheck::ClockSkew;
    }
    if now - issued_at < min_secs {
        return TokenCheck::TooFast;
    }
    if now - issued_at > TOKEN_MAX_AGE_SECS {
        return TokenCheck::Expired;
    }
    TokenCheck::Ok(nonce.to_owned())
}

struct SpentState {
    entries: HashMap<String, Instant>,
    last_prune: Option<Instant>,
}

/// Single-use token replay cache with TTL expiry and bounded capacity.
pub struct SpentTokens {
    state: Mutex<SpentState>,
    ttl: Duration,
    max_entries: usize,
}

impl SpentTokens {
    pub fn new(ttl: Duration, max_entries: usize) -> Self {
        SpentTokens {
            state: Mutex::new(SpentState {
                entries: HashMap::new(),
                last_prune: None,
            }),
            ttl,
            max_entries,
        }
    }

    /// Returns `true` the first time `nonce` is seen within `ttl`, and `false` on replay
    /// or when the cache is at `max_entries` capacity after pruning expired entries.
    pub fn mark_if_unused(&self, nonce: &str, now: Instant) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state
            .last_prune
            .is_some_and(|t| now.saturating_duration_since(t) >= PRUNE_INTERVAL)
        {
            Self::prune(&mut state, self.ttl, now);
        }
        if let Some(&seen_at) = state.entries.get(nonce) {
            if now.saturating_duration_since(seen_at) < self.ttl {
                return false;
            }
            state.entries.remove(nonce);
        }
        if state.entries.len() >= self.max_entries {
            Self::prune(&mut state, self.ttl, now);
            if state.entries.len() >= self.max_entries {
                return false;
            }
        }
        if state.last_prune.is_none() {
            state.last_prune = Some(now);
        }
        state.entries.insert(nonce.to_owned(), now);
        true
    }

    fn prune(state: &mut SpentState, ttl: Duration, now: Instant) {
        state
            .entries
            .retain(|_, seen_at| now.saturating_duration_since(*seen_at) < ttl);
        let len = state.entries.len();
        state.entries.shrink_to(len);
        state.last_prune = Some(now);
    }
}

fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(v4) => IpAddr::V4(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6(Ipv6Addr::from(u128::from(v6) & !0xffff_ffff_ffff_ffffu128)),
        },
    }
}

struct RateLimiterState {
    hits: HashMap<IpAddr, VecDeque<Instant>>,
    last_prune: Option<Instant>,
}

/// Sliding-window limiter keyed by normalized client IP (`/64` for IPv6, IPv4-mapped unwrapped).
pub struct RateLimiter {
    state: Mutex<RateLimiterState>,
    limit: u32,
    window: Duration,
    max_keys: usize,
}

impl RateLimiter {
    pub fn new(limit: u32, window: Duration) -> RateLimiter {
        Self::with_max_keys(limit, window, DEFAULT_MAX_KEYS)
    }

    pub fn with_max_keys(limit: u32, window: Duration, max_keys: usize) -> RateLimiter {
        RateLimiter {
            state: Mutex::new(RateLimiterState {
                hits: HashMap::new(),
                last_prune: None,
            }),
            limit,
            window,
            max_keys,
        }
    }

    /// Returns `Ok(())` if the request is allowed (and recorded), or `Err(retry_after_secs)`
    /// when rate-limited or the key table is saturated.
    pub fn check(&self, ip: IpAddr, now: Instant) -> Result<(), u64> {
        let key = normalize_ip(ip);
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());

        if state
            .last_prune
            .is_some_and(|t| now.saturating_duration_since(t) >= PRUNE_INTERVAL)
        {
            Self::prune_all(&mut state, self.window, now);
        }

        if let Some(q) = state.hits.get_mut(&key) {
            Self::prune_bucket(q, self.window, now);
            if q.is_empty() {
                state.hits.remove(&key);
            }
        }

        if !state.hits.contains_key(&key) && state.hits.len() >= self.max_keys {
            Self::prune_all(&mut state, self.window, now);
            if state.hits.len() >= self.max_keys {
                return Err(self.window.as_secs().max(1));
            }
        }

        if state.last_prune.is_none() {
            state.last_prune = Some(now);
        }

        if self.limit == 0 {
            return Err(self.window.as_secs().max(1));
        }

        let q = state.hits.entry(key).or_default();
        if q.len() >= self.limit as usize {
            let retry_after = q
                .front()
                .map(|oldest| {
                    let elapsed = now.saturating_duration_since(*oldest);
                    self.window.saturating_sub(elapsed).as_secs()
                })
                .unwrap_or_else(|| self.window.as_secs())
                .max(1);
            return Err(retry_after);
        }
        q.push_back(now);
        Ok(())
    }

    /// Removes `ts` from the caller's bucket if present, dropping the key if empty.
    pub fn release(&self, ip: IpAddr, ts: Instant) {
        let key = normalize_ip(ip);
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(q) = state.hits.get_mut(&key) {
            if let Some(pos) = q.iter().rposition(|t| *t == ts) {
                q.remove(pos);
            }
            if q.is_empty() {
                state.hits.remove(&key);
            }
        }
    }

    fn prune_bucket(q: &mut VecDeque<Instant>, window: Duration, now: Instant) {
        while q
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= window)
        {
            q.pop_front();
        }
    }

    fn prune_all(state: &mut RateLimiterState, window: Duration, now: Instant) {
        state.hits.retain(|_, q| {
            Self::prune_bucket(q, window, now);
            !q.is_empty()
        });
        let len = state.hits.len();
        state.hits.shrink_to(len);
        state.last_prune = Some(now);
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
    if let Some(rest) = entry.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        if !after.is_empty() {
            let port = after.strip_prefix(':')?;
            port.parse::<u16>().ok()?;
        }
        return host.parse::<Ipv6Addr>().ok().map(IpAddr::V6);
    }
    if entry.matches(':').count() == 1 {
        let (host, port) = entry.split_once(':')?;
        port.parse::<u16>().ok()?;
        return host.parse::<Ipv4Addr>().ok().map(IpAddr::V4);
    }
    entry.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    const S: &[u8] = b"0123456789abcdef0123456789abcdef";

    #[test]
    fn token_roundtrip() {
        assert!(matches!(
            check_token(S, &sign_token(S, 100), 104, 3),
            TokenCheck::Ok(_)
        ));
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
            check_token(S, &sign_token(S, 100), 100 + TOKEN_MAX_AGE_SECS + 1, 3),
            TokenCheck::Expired
        );
        assert!(matches!(
            check_token(S, &sign_token(S, 100), 100 + TOKEN_MAX_AGE_SECS, 3),
            TokenCheck::Ok(_)
        ));
    }

    #[test]
    fn token_tampered_or_garbage_invalid() {
        let good = sign_token(S, 100);
        assert_eq!(
            check_token(b"another-secret-another-secret-xx", &good, 104, 3),
            TokenCheck::Invalid
        );
        for bad in ["abc", "100.zz", "", ".", "100.", "x.00", "100.00.00"] {
            assert_eq!(check_token(S, bad, 104, 3), TokenCheck::Invalid, "{bad}");
        }
        // Altered timestamp with the old nonce and signature.
        let rest = good.split_once('.').unwrap().1;
        assert_eq!(
            check_token(S, &format!("50.{rest}"), 104, 3),
            TokenCheck::Invalid
        );
    }

    #[test]
    fn token_from_the_future_is_clock_skew() {
        assert_eq!(
            check_token(S, &sign_token(S, 500), 100, 3),
            TokenCheck::ClockSkew
        );
    }

    #[test]
    fn rate_limiter_allows_five_per_hour() {
        let rl = RateLimiter::new(5, Duration::from_secs(3600));
        let ip: IpAddr = "9.9.9.9".parse().unwrap();
        let other: IpAddr = "8.8.8.8".parse().unwrap();
        let t0 = Instant::now();
        for _ in 0..5 {
            assert_eq!(rl.check(ip, t0), Ok(()));
        }
        assert!(rl.check(ip, t0).is_err());
        assert_eq!(rl.check(other, t0), Ok(()));
        assert_eq!(rl.check(ip, t0 + Duration::from_secs(3601)), Ok(()));
    }

    #[test]
    fn rate_limiter_drops_empty_keys() {
        let rl = RateLimiter::new(1, Duration::from_secs(10));
        let a: IpAddr = "1.1.1.1".parse().unwrap();
        let b: IpAddr = "2.2.2.2".parse().unwrap();
        let t0 = Instant::now();
        assert_eq!(rl.check(a, t0), Ok(()));
        assert_eq!(rl.check(b, t0 + Duration::from_secs(61)), Ok(()));
        assert_eq!(rl.state.lock().unwrap().hits.len(), 1);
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

    #[test]
    fn rate_limiter_groups_ipv6_by_64_and_normalizes_v4_mapped() {
        let rl = RateLimiter::new(5, Duration::from_secs(3600));
        let t0 = Instant::now();
        for host in 1..=5 {
            let addr: IpAddr = format!("2001:db8:1:2::{host}").parse().unwrap();
            assert_eq!(rl.check(addr, t0), Ok(()));
        }
        let sixth: IpAddr = "2001:db8:1:2::ff".parse().unwrap();
        let retry_after = rl.check(sixth, t0).unwrap_err();
        assert!(retry_after > 0);

        let v4: IpAddr = "203.0.113.5".parse().unwrap();
        let v4_mapped: IpAddr = "::ffff:203.0.113.5".parse().unwrap();
        for _ in 0..3 {
            assert_eq!(rl.check(v4, t0), Ok(()));
        }
        for _ in 0..2 {
            assert_eq!(rl.check(v4_mapped, t0), Ok(()));
        }
        assert!(rl.check(v4, t0).is_err());
        assert!(rl.check(v4_mapped, t0).is_err());
    }

    #[test]
    fn rate_limiter_release_refunds_failed_delivery() {
        let rl = RateLimiter::new(5, Duration::from_secs(3600));
        let ip: IpAddr = "198.51.100.1".parse().unwrap();
        let t0 = Instant::now();
        for i in 0..5 {
            assert_eq!(rl.check(ip, t0 + Duration::from_secs(i)), Ok(()));
        }
        assert!(rl.check(ip, t0 + Duration::from_secs(5)).is_err());
        rl.release(ip, t0 + Duration::from_secs(4));
        assert_eq!(rl.check(ip, t0 + Duration::from_secs(5)), Ok(()));
    }

    #[test]
    fn rate_limiter_enforces_max_keys_cap() {
        let rl = RateLimiter::with_max_keys(5, Duration::from_secs(3600), 2);
        let t0 = Instant::now();
        assert_eq!(rl.check("198.51.100.1".parse().unwrap(), t0), Ok(()));
        assert_eq!(rl.check("198.51.100.2".parse().unwrap(), t0), Ok(()));
        assert!(rl.check("198.51.100.3".parse().unwrap(), t0).is_err());
    }

    #[test]
    fn token_includes_unique_nonce_and_spent_tokens_blocks_replay() {
        let t1 = sign_token(S, 100);
        let t2 = sign_token(S, 100);
        assert_ne!(t1, t2);

        let TokenCheck::Ok(nonce) = check_token(S, &t1, 104, 3) else {
            panic!("expected TokenCheck::Ok(nonce)");
        };
        assert_eq!(nonce.len(), 32);

        let spent = SpentTokens::new(Duration::from_secs(TOKEN_MAX_AGE_SECS), 100);
        let now = Instant::now();
        assert!(spent.mark_if_unused(&nonce, now));
        assert!(!spent.mark_if_unused(&nonce, now));

        assert_eq!(
            check_token(S, &sign_token(S, 500), 100, 3),
            TokenCheck::ClockSkew
        );
        assert_eq!(
            check_token(S, &sign_token(S, 100), 100 + 7_201, 3),
            TokenCheck::Expired
        );
    }

    #[test]
    fn parse_forwarded_rejects_malformed_ports() {
        let peer = ip("10.0.0.1");
        assert_eq!(
            client_ip(&xff("9.9.9.9, [2001:db8::1]garbage"), peer, true),
            peer
        );
        assert_eq!(
            client_ip(&xff("9.9.9.9, 1.2.3.4:notaport"), peer, true),
            peer
        );
    }

    #[test]
    fn count_urls_counts_protocol_relative_www() {
        assert_eq!(
            count_urls("//www.a.com //www.b.com //www.c.com //www.d.com"),
            4
        );
    }
}
