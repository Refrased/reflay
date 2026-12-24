//! Network layer: IGN -> UUID (Minecraft services, playerdb fallback),
//! Hypixel API v2 player fetch with rate-limit backoff, and the optional
//! custom anti-sniper lookup (Cubelify-format response).
//!
//! Rules: the API key is sent only as the `API-Key` header to
//! api.hypixel.net, never in a URL, never logged. No unwrap on any
//! network/parse path; every failure becomes a visible status string.

use serde_json::Value;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::stats::{parse_player, PlayerStats};

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(12))
        .user_agent("REFLAY/0.1 (personal Hypixel Bedwars overlay)")
        .build()
}

/// Insert dashes into a 32-char undashed UUID. Already-dashed or
/// unexpected input is returned unchanged.
pub fn dash_uuid(id: &str) -> String {
    let clean: String = id.chars().filter(|c| *c != '-').collect();
    if clean.len() == 32 && clean.chars().all(|c| c.is_ascii_hexdigit()) {
        format!(
            "{}-{}-{}-{}-{}",
            &clean[0..8],
            &clean[8..12],
            &clean[12..16],
            &clean[16..20],
            &clean[20..32]
        )
    } else {
        id.to_string()
    }
}

pub fn undash_uuid(id: &str) -> String {
    id.chars().filter(|c| *c != '-').collect()
}

#[derive(Clone, Debug)]
pub enum FetchOutcome {
    Loaded(Box<PlayerStats>),
    /// No Mojang record, or Mojang record but no Hypixel player:
    /// nicked / unknown / never joined.
    Nicked,
    /// Human-readable error for the row/status line.
    Error(String),
}

#[derive(Clone, Debug)]
pub struct FetchResult {
    /// Name as requested (roster key).
    pub requested_name: String,
    pub outcome: FetchOutcome,
    /// Status note worth showing (rate limit, anti-sniper failure...).
    pub note: Option<String>,
    pub antisniper: Option<AntiSniper>,
}

#[derive(Clone, Debug)]
pub struct AntiTag {
    pub text: String,
    pub tooltip: String,
    pub color: String,
}

#[derive(Clone, Debug)]
pub struct AntiSniper {
    pub score: Option<f32>,
    pub tags: Vec<AntiTag>,
}

/// Shared rate-limit state: epoch-ms until which workers should wait.
#[derive(Clone, Default)]
pub struct RateLimitGate {
    pub blocked_until_ms: Arc<AtomicI64>,
}

impl RateLimitGate {
    pub fn wait_if_blocked(&self) {
        loop {
            let until = self.blocked_until_ms.load(Ordering::SeqCst);
            let wait = until - now_ms();
            if wait <= 0 {
                return;
            }
            // Cap a single sleep; re-check after.
            std::thread::sleep(Duration::from_millis(wait.min(5_000) as u64));
        }
    }

    pub fn block_for(&self, secs: i64) {
        let until = now_ms() + secs.max(1) * 1000;
        // Only extend, never shorten, an existing block.
        let mut current = self.blocked_until_ms.load(Ordering::SeqCst);
        while until > current {
            match self.blocked_until_ms.compare_exchange(
                current,
                until,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => break,
                Err(actual) => current = actual,
            }
        }
    }

    pub fn seconds_remaining(&self) -> i64 {
        ((self.blocked_until_ms.load(Ordering::SeqCst) - now_ms()) / 1000).max(0)
    }
}

enum UuidLookup {
    Found { uuid_dashed: String, name: String },
    NotFound,
    Error(String),
}

fn lookup_uuid(agent: &ureq::Agent, name: &str) -> UuidLookup {
    // Primary: official Minecraft services profile lookup.
    let url = format!(
        "https://api.minecraftservices.com/minecraft/profile/lookup/name/{}",
        url_escape(name)
    );
    match agent.get(&url).call() {
        Ok(resp) => {
            if let Ok(json) = resp.into_json::<Value>() {
                if let (Some(id), Some(real_name)) = (
                    json.get("id").and_then(|v| v.as_str()),
                    json.get("name").and_then(|v| v.as_str()),
                ) {
                    return UuidLookup::Found {
                        uuid_dashed: dash_uuid(id),
                        name: real_name.to_string(),
                    };
                }
            }
            // Malformed success body: fall through to fallback.
        }
        Err(ureq::Error::Status(404, _)) => {
            // Could be a genuinely unknown name, or a transient quirk;
            // confirm with the fallback before calling it nicked.
        }
        Err(ureq::Error::Status(429, _)) => {
            return UuidLookup::Error(
                "Minecraft profile lookup rate-limited, retry in a bit".to_string(),
            );
        }
        Err(_) => {
            // Network/other: try fallback before giving up.
        }
    }

    // Fallback: playerdb.co
    let url = format!(
        "https://playerdb.co/api/player/minecraft/{}",
        url_escape(name)
    );
    match agent.get(&url).call() {
        Ok(resp) => match resp.into_json::<Value>() {
            Ok(json) => {
                let player = json.get("data").and_then(|d| d.get("player"));
                if let Some(player) = player {
                    if let (Some(id), Some(real_name)) = (
                        player.get("id").and_then(|v| v.as_str()),
                        player.get("username").and_then(|v| v.as_str()),
                    ) {
                        return UuidLookup::Found {
                            uuid_dashed: dash_uuid(id),
                            name: real_name.to_string(),
                        };
                    }
                }
                UuidLookup::NotFound
            }
            Err(e) => UuidLookup::Error(format!("playerdb parse error: {e}")),
        },
        Err(ureq::Error::Status(400, _)) | Err(ureq::Error::Status(404, _)) => {
            UuidLookup::NotFound
        }
        Err(ureq::Error::Status(code, _)) => {
            UuidLookup::Error(format!("UUID lookup failed (HTTP {code})"))
        }
        Err(e) => UuidLookup::Error(format!("UUID lookup network error: {e}")),
    }
}

/// Minimal percent-escaping for path segments (names are [A-Za-z0-9_]
/// in practice, but custom URLs get user input too).
pub fn url_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Fill a custom anti-sniper URL template.
/// {{id}} = dashed UUID, {{name}} = IGN, {{sources}} = "reflay".
pub fn fill_antisniper_url(template: &str, uuid_dashed: &str, name: &str) -> String {
    template
        .replace("{{id}}", &url_escape(uuid_dashed))
        .replace("{{name}}", &url_escape(name))
        .replace("{{sources}}", "reflay")
}

/// Parse a Cubelify-format anti-sniper response:
/// { "score": { "value": 87 }, "tags": [ { "text": "...", "tooltip":
/// "...", "color": "..." } ] }
/// Also tolerates "score" being a bare number. Unknown shapes -> None.
pub fn parse_antisniper(json: &Value) -> Option<AntiSniper> {
    if !json.is_object() {
        return None;
    }
    let score = match json.get("score") {
        Some(Value::Object(obj)) => obj.get("value").and_then(|v| v.as_f64()),
        Some(Value::Number(n)) => n.as_f64(),
        _ => None,
    }
    .map(|v| (v as f32).clamp(0.0, 100.0));

    let mut tags = Vec::new();
    if let Some(arr) = json.get("tags").and_then(|t| t.as_array()) {
        for tag in arr {
            let text = tag
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if text.is_empty() {
                continue;
            }
            tags.push(AntiTag {
                text,
                tooltip: tag
                    .get("tooltip")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                color: tag
                    .get("color")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            });
        }
    }
    if score.is_none() && tags.is_empty() {
        None
    } else {
        Some(AntiSniper { score, tags })
    }
}

fn fetch_antisniper(
    agent: &ureq::Agent,
    template: &str,
    uuid_dashed: &str,
    name: &str,
) -> Result<Option<AntiSniper>, String> {
    let url = fill_antisniper_url(template, uuid_dashed, name);
    match agent.get(&url).call() {
        Ok(resp) => match resp.into_json::<Value>() {
            Ok(json) => Ok(parse_antisniper(&json)),
            Err(e) => Err(format!("anti-sniper parse error: {e}")),
        },
        Err(ureq::Error::Status(code, _)) => {
            Err(format!("anti-sniper source HTTP {code}"))
        }
        Err(e) => Err(format!("anti-sniper network error: {e}")),
    }
}

/// Fetch one player end-to-end. Blocking; call from worker threads.
/// Retries Hypixel 429s (max 2) honouring RateLimit-Reset / Retry-After.
pub fn fetch_player(
    requested_name: &str,
    api_key: &str,
    antisniper_template: &str,
    gate: &RateLimitGate,
) -> FetchResult {
    let agent = agent();
    let mut note: Option<String> = None;

    let (uuid_dashed, real_name) = match lookup_uuid(&agent, requested_name) {
        UuidLookup::Found { uuid_dashed, name } => (uuid_dashed, name),
        UuidLookup::NotFound => {
            return FetchResult {
                requested_name: requested_name.to_string(),
                outcome: FetchOutcome::Nicked,
                note: None,
                antisniper: None,
            };
        }
        UuidLookup::Error(e) => {
            return FetchResult {
                requested_name: requested_name.to_string(),
                outcome: FetchOutcome::Error(e),
                note: None,
                antisniper: None,
            };
        }
    };

    if api_key.trim().is_empty() {
        return FetchResult {
            requested_name: requested_name.to_string(),
            outcome: FetchOutcome::Error(
                "No Hypixel API key — paste one in Settings".to_string(),
            ),
            note: None,
            antisniper: None,
        };
    }

    let url = format!(
        "https://api.hypixel.net/v2/player?uuid={}",
        undash_uuid(&uuid_dashed)
    );

    let mut attempt = 0;
    let outcome = loop {
        gate.wait_if_blocked();
        attempt += 1;
        match agent.get(&url).set("API-Key", api_key.trim()).call() {
            Ok(resp) => {
                // Surface a nearly-exhausted quota before it bites.
                if let Some(remaining) = resp
                    .header("RateLimit-Remaining")
                    .and_then(|v| v.parse::<i64>().ok())
                {
                    if remaining <= 5 {
                        note = Some(format!(
                            "Hypixel API quota low: {remaining} requests left this window"
                        ));
                    }
                }
                match resp.into_json::<Value>() {
                    Ok(json) => {
                        let success = json
                            .get("success")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        let player = json.get("player");
                        if success {
                            match player {
                                Some(p) if !p.is_null() => {
                                    match parse_player(p, &real_name, &uuid_dashed) {
                                        Some(stats) => {
                                            break FetchOutcome::Loaded(Box::new(stats))
                                        }
                                        None => {
                                            break FetchOutcome::Error(
                                                "Hypixel returned an unreadable player object"
                                                    .to_string(),
                                            )
                                        }
                                    }
                                }
                                // Mojang knows them, Hypixel doesn't:
                                // never joined, or a nick's underlying
                                // account has no Hypixel data.
                                _ => break FetchOutcome::Nicked,
                            }
                        } else {
                            let cause = json
                                .get("cause")
                                .and_then(|v| v.as_str())
                                .unwrap_or("unknown cause")
                                .to_string();
                            break FetchOutcome::Error(format!("Hypixel API: {cause}"));
                        }
                    }
                    Err(e) => {
                        break FetchOutcome::Error(format!("Hypixel response parse error: {e}"))
                    }
                }
            }
            Err(ureq::Error::Status(403, _)) => {
                break FetchOutcome::Error(
                    "Hypixel API key rejected (403) — dev keys expire in days; \
                     regenerate at developer.hypixel.net"
                        .to_string(),
                );
            }
            Err(ureq::Error::Status(429, resp)) => {
                let reset = resp
                    .header("RateLimit-Reset")
                    .and_then(|v| v.parse::<i64>().ok())
                    .or_else(|| {
                        resp.header("Retry-After")
                            .and_then(|v| v.parse::<i64>().ok())
                    })
                    .unwrap_or(30)
                    .clamp(1, 120);
                gate.block_for(reset);
                note = Some(format!(
                    "Hypixel rate limit hit — backing off {reset}s"
                ));
                if attempt >= 3 {
                    break FetchOutcome::Error(format!(
                        "Hypixel rate limited (429), retry after {reset}s"
                    ));
                }
                // loop: wait_if_blocked() at the top sleeps it out.
            }
            Err(ureq::Error::Status(code, _)) => {
                break FetchOutcome::Error(format!("Hypixel API HTTP {code}"));
            }
            Err(e) => {
                break FetchOutcome::Error(format!("Hypixel network error: {e}"));
            }
        }
    };

    // Optional custom anti-sniper, only for players we resolved.
    let mut antisniper = None;
    if !antisniper_template.trim().is_empty() {
        if let FetchOutcome::Loaded(_) = outcome {
            match fetch_antisniper(&agent, antisniper_template.trim(), &uuid_dashed, &real_name) {
                Ok(parsed) => antisniper = parsed,
                Err(e) => {
                    // Silent-status: note it, never fail the row.
                    note = Some(match note {
                        Some(existing) => format!("{existing}; {e}"),
                        None => e,
                    });
                }
            }
        }
    }

    FetchResult {
        requested_name: requested_name.to_string(),
        outcome,
        note,
        antisniper,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn uuid_dashing() {
        assert_eq!(
            dash_uuid("0123456789abcdef0123456789abcdef"),
            "01234567-89ab-cdef-0123-456789abcdef"
        );
        assert_eq!(
            dash_uuid("01234567-89ab-cdef-0123-456789abcdef"),
            "01234567-89ab-cdef-0123-456789abcdef"
        );
        assert_eq!(dash_uuid("nope"), "nope");
        assert_eq!(
            undash_uuid("01234567-89ab-cdef-0123-456789abcdef"),
            "0123456789abcdef0123456789abcdef"
        );
    }

    #[test]
    fn antisniper_url_templating() {
        let url = fill_antisniper_url(
            "https://example.com/antisniper?id={{id}}&name={{name}}&sources={{sources}}",
            "01234567-89ab-cdef-0123-456789abcdef",
            "Some Name",
        );
        assert_eq!(
            url,
            "https://example.com/antisniper?id=01234567-89ab-cdef-0123-456789abcdef&name=Some%20Name&sources=reflay"
        );
    }

    #[test]
    fn antisniper_response_parse() {
        let json = json!({
            "score": { "value": 87 },
            "tags": [
                { "text": "SNIPER", "tooltip": "Flagged by source", "color": "#ff5555" },
                { "text": "", "tooltip": "empty is dropped", "color": "red" },
                { "text": "ALT", "tooltip": "", "color": "gold" }
            ]
        });
        let parsed = parse_antisniper(&json).unwrap();
        assert_eq!(parsed.score, Some(87.0));
        assert_eq!(parsed.tags.len(), 2);
        assert_eq!(parsed.tags[0].text, "SNIPER");
        assert_eq!(parsed.tags[1].color, "gold");

        // Bare-number score tolerated; score clamped to 100.
        let parsed = parse_antisniper(&json!({ "score": 250 })).unwrap();
        assert_eq!(parsed.score, Some(100.0));

        // Garbage shapes -> None, never a panic.
        assert!(parse_antisniper(&json!({})).is_none());
        assert!(parse_antisniper(&json!([1, 2, 3])).is_none());
        assert!(parse_antisniper(&json!(null)).is_none());
    }

    #[test]
    fn test_key_blank_inputs_never_hit_network() {
        // Blank key / blank IGN must explain themselves, not report a
        // misleading key failure (and must not make a request).
        assert!(test_key("", "obfuscating").contains("No key entered"));
        assert!(test_key("   ", "obfuscating").contains("No key entered"));
        let msg = test_key("some-key", "  ");
        assert!(msg.contains("Set your IGN"), "{msg}");
        assert!(msg.contains("Key not tested yet"), "{msg}");
        assert!(!msg.contains("some-key"), "key echoed: {msg}");
    }

    #[test]
    fn rate_limit_suffix_formats_headers() {
        assert_eq!(
            rate_limit_suffix(Some(287), Some(300)),
            " Rate limit: 287/300 requests left this window."
        );
        assert_eq!(
            rate_limit_suffix(Some(5), None),
            " Rate limit: 5 requests left this window."
        );
        assert_eq!(
            rate_limit_suffix(None, Some(300)),
            " Rate limit: 300 requests per window."
        );
        assert_eq!(rate_limit_suffix(None, None), "");
    }

    #[test]
    fn rate_limit_gate_blocks_and_expires() {
        let gate = RateLimitGate::default();
        assert_eq!(gate.seconds_remaining(), 0);
        gate.block_for(30);
        assert!(gate.seconds_remaining() > 0);
        // A shorter block must not shorten the existing one.
        let before = gate.blocked_until_ms.load(Ordering::SeqCst);
        gate.block_for(1);
        assert_eq!(gate.blocked_until_ms.load(Ordering::SeqCst), before);
    }
}

/// " Rate limit: X/Y requests left this window." suffix for key-test
/// messages, from RateLimit-Remaining / RateLimit-Limit headers.
/// Empty when neither header was present.
fn rate_limit_suffix(remaining: Option<i64>, limit: Option<i64>) -> String {
    match (remaining, limit) {
        (Some(r), Some(l)) => {
            format!(" Rate limit: {r}/{l} requests left this window.")
        }
        (Some(r), None) => format!(" Rate limit: {r} requests left this window."),
        (None, Some(l)) => format!(" Rate limit: {l} requests per window."),
        (None, None) => String::new(),
    }
}

fn rate_limit_headers(resp: &ureq::Response) -> (Option<i64>, Option<i64>) {
    (
        resp.header("RateLimit-Remaining")
            .and_then(|v| v.parse::<i64>().ok()),
        resp.header("RateLimit-Limit")
            .and_then(|v| v.parse::<i64>().ok()),
    )
}

/// Test an API key for real: Hypixel API v2 has no /v2/key endpoint
/// (it 404s), so resolve the configured own IGN to a UUID and fetch
/// GET /v2/player?uuid= with the key. Returns a human-readable result
/// with the exact HTTP status and rate-limit headers when present.
/// The key itself is never included in the returned string. Blocking;
/// call from a worker thread (the UI already does).
pub fn test_key(api_key: &str, own_ign: &str) -> String {
    if api_key.trim().is_empty() {
        return "No key entered yet — paste one above, then Test Key.".to_string();
    }
    let ign = own_ign.trim();
    if ign.is_empty() {
        return "Set your IGN in Settings first — Test Key checks the key by                 fetching your player stats, so it needs your IGN. Key not tested yet."
            .to_string();
    }
    let agent = agent();
    let (uuid_dashed, real_name) = match lookup_uuid(&agent, ign) {
        UuidLookup::Found { uuid_dashed, name } => (uuid_dashed, name),
        UuidLookup::NotFound => {
            return format!(
                "Couldn't resolve IGN '{ign}' to a Minecraft account — check the                  spelling in Settings. Key not tested yet."
            );
        }
        UuidLookup::Error(e) => {
            return format!("Couldn't resolve IGN '{ign}': {e}. Key not tested yet.");
        }
    };

    let url = format!(
        "https://api.hypixel.net/v2/player?uuid={}",
        undash_uuid(&uuid_dashed)
    );
    match agent.get(&url).set("API-Key", api_key.trim()).call() {
        Ok(resp) => {
            let status = resp.status();
            let (remaining, limit) = rate_limit_headers(&resp);
            let suffix = rate_limit_suffix(remaining, limit);
            match resp.into_json::<Value>() {
                Ok(json) => {
                    let success = json
                        .get("success")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    if success {
                        match json.get("player") {
                            Some(p) if !p.is_null() => format!(
                                "Key OK (HTTP {status}) — fetched stats for {real_name}.{suffix}"
                            ),
                            _ => format!(
                                "Key OK (HTTP {status}) — but Hypixel has no player                                  data for {real_name} yet.{suffix}"
                            ),
                        }
                    } else {
                        let cause = json
                            .get("cause")
                            .and_then(|v| v.as_str())
                            .unwrap_or("unknown cause");
                        format!("Key test failed (HTTP {status}): {cause}.{suffix}")
                    }
                }
                Err(e) => {
                    format!("Key test: HTTP {status} but unreadable body ({e}).{suffix}")
                }
            }
        }
        Err(ureq::Error::Status(403, resp)) => {
            let (remaining, limit) = rate_limit_headers(&resp);
            let suffix = rate_limit_suffix(remaining, limit);
            format!(
                "Key rejected (HTTP 403) — invalid, expired, or not yet approved.                  Dev keys expire in days (regenerate at developer.hypixel.net);                  a personal key only works once its application review is approved.{suffix}"
            )
        }
        Err(ureq::Error::Status(429, resp)) => {
            let (remaining, limit) = rate_limit_headers(&resp);
            let suffix = rate_limit_suffix(remaining, limit);
            let reset = resp
                .header("RateLimit-Reset")
                .and_then(|v| v.parse::<i64>().ok())
                .or_else(|| {
                    resp.header("Retry-After")
                        .and_then(|v| v.parse::<i64>().ok())
                });
            match reset {
                Some(secs) => format!(
                    "Key test rate-limited (HTTP 429) — retry in ~{secs}s.{suffix}"
                ),
                None => format!(
                    "Key test rate-limited (HTTP 429) — wait a minute and retry.{suffix}"
                ),
            }
        }
        Err(ureq::Error::Status(code, resp)) => {
            let (remaining, limit) = rate_limit_headers(&resp);
            let suffix = rate_limit_suffix(remaining, limit);
            let cause = resp
                .into_json::<Value>()
                .ok()
                .and_then(|j| {
                    j.get("cause")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                })
                .unwrap_or_else(|| "no cause given".to_string());
            format!("Key test failed (HTTP {code}): {cause}.{suffix}")
        }
        Err(e) => format!("Key test network error: {e}"),
    }
}
