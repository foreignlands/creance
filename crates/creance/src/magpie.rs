//! Optional host-only Magpie view. See <https://usemagpie.ai/docs/remote> (Stats API)
//! and yetone/magpie 2855c5cd, internal/{usage/usage,provider/quotas}.go.

use crate::api::{MagpieQuota, MagpieState, MagpieSummaryResponse, MagpieUsage, MagpieWindow};
use creance_net::wire;
use serde_json::Value;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

const HOST: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 3425);
const BUDGET: Duration = Duration::from_secs(2);
const MAX_BODY: usize = 2 << 20;
type Snapshot = Result<Value, MagpieState>;

pub(crate) fn summary() -> MagpieSummaryResponse {
    summary_with(|path| {
        // Numeric loopback only. No DNS, environment proxies, redirects, or
        // inherited auth headers. Each read has its own wall clock budget.
        let deadline = Instant::now() + BUDGET;
        let mut socket =
            TcpStream::connect_timeout(&HOST, BUDGET).map_err(|_| MagpieState::Unavailable)?;
        socket
            .set_write_timeout(Some(deadline.saturating_duration_since(Instant::now())))
            .map_err(|_| MagpieState::Unavailable)?;
        // Ask Go's net/http for a close-delimited, non-chunked response.
        write!(
            socket,
            "GET {path} HTTP/1.0\r\nHost: {HOST}\r\nConnection: close\r\n\r\n"
        )
        .map_err(|_| MagpieState::Unavailable)?;
        read_response(BoundedSocket { socket, deadline })
    })
}

fn summary_with(mut get: impl FnMut(&'static str) -> Snapshot) -> MagpieSummaryResponse {
    project(
        get("/v1/magpie/usage?period=7d"),
        get("/v1/magpie/quotas?kept=1&holds=0"),
    )
}

struct BoundedSocket {
    socket: TcpStream,
    deadline: Instant,
}

impl Read for BoundedSocket {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // A peer sending one byte before each timeout cannot extend the read.
        let left = self
            .deadline
            .checked_duration_since(Instant::now())
            .ok_or(io::ErrorKind::TimedOut)?;
        self.socket.set_read_timeout(Some(left))?;
        self.socket.read(buf)
    }
}

fn read_response(reader: impl Read) -> Snapshot {
    use MagpieState::{Unavailable, Unsupported};
    let (head, body) = wire::read_header_block(reader, 16 << 10).map_err(|_| Unavailable)?;
    let (line, fields) = wire::parse_header_block(&head);
    match line.split_ascii_whitespace().nth(1) {
        Some("200") => (),
        Some("404" | "405") => return Err(Unsupported),
        _ => return Err(Unavailable),
    }
    let len = wire::strict_content_length(&fields).map_err(|_| Unsupported)?;
    if len.is_some_and(|n| n > MAX_BODY)
        || fields
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("transfer-encoding"))
    {
        return Err(Unsupported);
    }
    let mut bytes = Vec::new();
    body.take((MAX_BODY + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| Unavailable)?;
    if bytes.len() > MAX_BODY || len.is_some_and(|n| n != bytes.len()) {
        return Err(Unsupported);
    }
    serde_json::from_slice(&bytes).map_err(|_| Unsupported)
}

fn project(usage: Snapshot, quotas: Snapshot) -> MagpieSummaryResponse {
    let (usage_state, usage) = usage
        .map(|v| gateway_usage(&v))
        .unwrap_or_else(|state| (state, None));
    let (quota_state, quotas) = quotas
        .map(|v| cached_quotas(&v))
        .unwrap_or_else(|state| (state, vec![]));
    MagpieSummaryResponse {
        usage_state,
        quota_state,
        usage,
        quotas,
    }
}

fn gateway_usage(v: &Value) -> (MagpieState, Option<MagpieUsage>) {
    if v["period"] != "7d" {
        return (MagpieState::Unsupported, None);
    }
    // Match Magpie Totals.Tokens(): neither cache IO nor reasoning (already
    // in output) is added. Never send a lossy integer to the webview.
    let safe = |n: &u64| *n < 1 << 53;
    let requests = v["calls"].as_u64().filter(safe);
    let tokens = v["input"]
        .as_u64()
        .zip(v["output"].as_u64())
        .and_then(|(a, b)| a.checked_add(b))
        .filter(safe);
    let unread = !v["unread"].is_null() && v["unread"] != "";
    match (requests, tokens) {
        (Some(0), _) | (None, None) if unread => (MagpieState::Partial, None),
        (None, None) => (MagpieState::Unsupported, None),
        (Some(0), Some(0)) => (MagpieState::Empty, None),
        (Some(0), _) => (MagpieState::Partial, None),
        (Some(_), Some(1..)) if !unread => (
            MagpieState::Available,
            Some(MagpieUsage { requests, tokens }),
        ),
        _ => (
            MagpieState::Partial,
            Some(MagpieUsage {
                requests,
                tokens: tokens.filter(|n| *n != 0),
            }),
        ),
    }
}

fn cached_quotas(v: &Value) -> (MagpieState, Vec<MagpieQuota>) {
    // Bound the UI projection as well as the input. Tiny untrusted values
    // (e.g. nulls) could otherwise expand into thousands of placeholder rows.
    const MAX_CARDS: usize = 64;
    const MAX_WINDOWS: usize = 32;
    let Some(cards) = v["data"].as_array().filter(|_| v["object"] == "list") else {
        return (MagpieState::Unsupported, vec![]);
    };
    let mut partial = false;
    let mut quotas = vec![];
    for card in cards {
        match card["kind"].as_str() {
            Some("balance") => continue,
            Some("subscription" | "plan") => (),
            _ => {
                partial = true;
                continue;
            }
        }
        let Some(windows) = card["windows"].as_array().filter(|w| !w.is_empty()) else {
            partial = true;
            continue;
        };
        if quotas.len() == MAX_CARDS {
            partial = true;
            break;
        }
        partial |= windows.len() > MAX_WINDOWS;
        // Accounts stay separate. Provider IDs, labels and window names may
        // be user-defined, so never pass arbitrary strings to the UI.
        let provider = match card["provider"].as_str() {
            Some("codex") => "Codex",
            Some("claude") => "Claude",
            Some("copilot") => "GitHub Copilot",
            Some("gemini") => "Gemini",
            Some("antigravity") => "Antigravity",
            Some("kimi") => "Kimi",
            Some("glm") => "GLM",
            Some("deepseek") => "DeepSeek",
            _ => "其他供应商",
        };
        let failed = ["error", "readError"]
            .iter()
            .any(|k| !card[*k].is_null() && card[*k] != "");
        let windows: Vec<_> = windows
            .iter()
            .take(MAX_WINDOWS)
            .map(|w| quota_window(w, failed))
            .collect();
        partial |= windows.iter().any(|w| w.used_percent.is_none());
        quotas.push(MagpieQuota {
            provider: provider.into(),
            windows,
        });
    }
    let state = if partial {
        MagpieState::Partial
    } else if quotas.is_empty() {
        MagpieState::Empty
    } else {
        MagpieState::Available
    };
    (state, quotas)
}

fn quota_window(w: &Value, failed: bool) -> MagpieWindow {
    let name = match w["name"].as_str() {
        Some("5 hours" | "5h") => "5 小时",
        Some("Weekly" | "7 days" | "7d") => "每周",
        Some("Daily" | "24 hours") => "每日",
        Some("Monthly") => "每月",
        _ => "额度窗口",
    };
    // After a reset Magpie can emit used:0 as a routing default until a
    // new reading arrives. Text, unlimited and wallet cards aren't ratios.
    let unknown = failed
        || !w["notReadSince"].is_null()
        || !w["balance"].is_null()
        || w["text"] == true
        || w["unlimited"] == true;
    MagpieWindow {
        name: name.into(),
        used_percent: w["used"].as_f64().filter(|used| !unknown && *used >= 0.0),
        resets_at: w["resetsAt"].as_str().and_then(reset_time),
    }
}

// Go emits RFC3339Nano. Limit both format and ranges before reflecting an
// untrusted string. The workspace has no date-parsing dependency.
fn reset_time(s: &str) -> Option<String> {
    fn digits(s: &str, len: usize) -> Option<u16> {
        if s.len() != len || !s.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        s.parse().ok()
    }
    fn valid_hm(s: &str) -> Option<()> {
        let (h, m) = s.split_once(':')?;
        (digits(h, 2)? < 24 && digits(m, 2)? < 60).then_some(())
    }
    if !s.is_ascii() || !(20..=35).contains(&s.len()) {
        return None;
    }
    let stamp = if let Some(utc) = s.strip_suffix('Z') {
        utc
    } else {
        let (stamp, zone) = s.split_at(s.len() - 6);
        valid_hm(zone.strip_prefix(['+', '-'])?)?;
        stamp
    };
    let (date, clock) = stamp.split_once('T')?;
    let (year, rest) = date.split_once('-')?;
    let (month, day) = rest.split_once('-')?;
    let y = digits(year, 4)?;
    let days = match digits(month, 2)? {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        _ => return None,
    };
    let (hm, seconds) = clock.rsplit_once(':')?;
    valid_hm(hm)?;
    let (sec, nanos) = seconds.split_once('.').unwrap_or((seconds, "0"));
    if !(1..=days).contains(&digits(day, 2)?) || digits(sec, 2)? >= 60 {
        return None;
    }
    ((1..=9).contains(&nanos.len()) && nanos.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fixed_routes_only_and_no_redirects_or_error_details() {
        assert_eq!(HOST, SocketAddr::from(([127, 0, 0, 1], 3425)));
        let mut queried = Vec::new();
        let result = summary_with(|path| {
            queried.push(path);
            match queried.len() {
                1 => read_response(
                    &b"HTTP/1.0 302 Found\r\nLocation: http://private/\r\n\r\nprivate"[..],
                ),
                _ => {
                    read_response(&b"HTTP/1.0 200 OK\r\n\r\n{\"object\":\"list\",\"data\":[]}"[..])
                }
            }
        });
        assert_eq!(
            queried,
            [
                "/v1/magpie/usage?period=7d",
                "/v1/magpie/quotas?kept=1&holds=0"
            ]
        );
        assert_eq!(result.usage_state, MagpieState::Unavailable);
        assert_eq!(result.quota_state, MagpieState::Empty);
        assert!(!json!(result).to_string().contains("private"));
    }

    #[test]
    fn rejects_unrecognized_or_unbounded_replies() {
        for response in [
            "HTTP/1.0 404 Not Found\r\n\r\n",
            "HTTP/1.0 200 OK\r\n\r\nnot JSON",
            "HTTP/1.0 200 OK\r\nContent-Length: 3\r\n\r\n{}",
            "HTTP/1.0 200 OK\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\n{}",
            "HTTP/1.0 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{}",
            "HTTP/1.0 200 OK\r\nContent-Length: 99999999\r\n\r\n{}",
        ] {
            assert_eq!(
                read_response(response.as_bytes()),
                Err(MagpieState::Unsupported)
            );
        }
        let oversized = b"HTTP/1.0 200 OK\r\n\r\n{}"
            .as_slice()
            .chain(io::repeat(b' '));
        assert_eq!(read_response(oversized), Err(MagpieState::Unsupported));
        let valid = "HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\n{}";
        assert_eq!(read_response(valid.as_bytes()), Ok(json!({})));
    }

    #[test]
    fn no_usage_reports_or_unread_logs_arent_evidence_of_zero_tokens() {
        for v in [
            json!({"period":"7d","calls":4,"input":0,"output":0}),
            json!({"period":"7d","calls":4,"input":u64::MAX,"output":3}),
            json!({"period":"7d","calls":4,"input":1_u64 << 53,"output":3}),
        ] {
            let (state, usage) = gateway_usage(&v);
            assert_eq!(state, MagpieState::Partial);
            assert_eq!(usage.unwrap().tokens, None);
        }
        let (state, usage) = gateway_usage(&json!({
            "period":"7d", "calls":0, "input":0, "output":0, "unread":"/private"
        }));
        assert_eq!(state, MagpieState::Partial);
        assert!(usage.is_none());
    }

    #[test]
    fn public_reset_times_exclude_private_strings_and_invalid_dates() {
        for s in [
            "2028-02-29T10:10:10.123456789+08:00",
            "2027-01-31T23:59:59-05:30",
            "2027-01-01T01:02:03Z",
        ] {
            assert_eq!(reset_time(s).as_deref(), Some(s));
        }
        for s in [
            "2027-01-01T01:02:03Z-private",
            "2027-01-01T01:02:03Z\n",
            "2027-01-01T01:02:03.1userZ",
            "2027-01-01T01:02:03+99:00",
            "2027-99-99T99:99:99Z",
            "2027-02-29T10:12:14Z",
        ] {
            assert!(reset_time(s).is_none(), "{s}");
        }
    }

    #[test]
    fn gateway_only_and_cached_windows_do_not_expose_account_details() {
        let result = project(
            Ok(json!({
                "period":"7d", "calls":12, "input":420, "output":95,
                "cache_read":5000, "cache_write":1300, "reasoning":30,
                "path":"private", "sessions":[{"name":"private"}]
            })),
            Ok(json!({"object":"list", "data":[
                {"provider":"codex", "kind":"subscription", "pin":"private",
                 "user":"private", "windows":[{"name":"5 hours", "used":12.5,
                     "resetsAt":"2027-01-01T18:15:00Z"}]},
                {"provider":"codex", "kind":"subscription",
                 "windows":[{"name":"Weekly","used":0}]},
                {"provider":"private", "kind":"balance", "balance":"private"}
            ]})),
        );
        assert_eq!(
            json!(result),
            json!({
                "usage_state":"available", "usage":{"requests":12, "tokens":515},
                "quota_state":"available", "quotas":[
                    {"provider":"Codex","windows":[{"name":"5 小时","used_percent":12.5,
                         "resets_at":"2027-01-01T18:15:00Z"}]},
                    {"provider":"Codex","windows":[{"name":"每周","used_percent":0.0,"resets_at":null}]}
                ]
            })
        );
    }

    #[test]
    fn limits_display_rows_and_marks_truncation() {
        let many = vec![json!({"name":"Weekly","used":25}); 33];
        let (state, cards) = cached_quotas(&json!({"object":"list","data":[
            {"provider":"codex","kind":"plan","windows":many}
        ]}));
        assert_eq!(state, MagpieState::Partial);
        assert_eq!(cards[0].windows.len(), 32);
        let many = vec![
            json!({"provider":"codex","kind":"subscription",
            "windows":[{"name":"5 hours","used":19}]} );
            65
        ];
        let (state, cards) = cached_quotas(&json!({"object":"list","data":many}));
        assert_eq!(state, MagpieState::Partial);
        assert_eq!(cards.len(), 64);
    }

    #[test]
    fn mixed_availability_and_unknown_values_never_become_zero() {
        let result = project(
            Ok(json!({"period":"7d","calls":2,"input":9,"unread":"private"})),
            Ok(json!({"object":"list","data":[
                {"provider":"private","kind":"plan","user":"private","windows":[
                    {"name":"private","used":0,"notReadSince":"2027-01-01T01:00:00Z"},
                    {"name":"private","used":0,"text":true},
                    {"name":"private","used":0,"balance":42.0},
                    {"name":"private","used":0,"unlimited":true},
                    {"name":"private","resetsAt":"private"},
                    {"name":"Weekly","used":109}
                ]}
            ]})),
        );
        assert_eq!(result.usage_state, MagpieState::Partial);
        assert_eq!(result.quota_state, MagpieState::Partial);
        assert!(!json!(result).to_string().contains("private"));
        assert_eq!(result.usage.unwrap().tokens, None);
        let windows = &result.quotas[0].windows;
        assert_eq!(windows.len(), 6);
        assert!(windows[..5].iter().all(|w| w.used_percent.is_none()));
        assert_eq!(windows[5].used_percent, Some(109.0));
    }

    #[test]
    fn empty_unavailable_and_incompatible_sources_are_independent() {
        let empty = project(
            Ok(json!({"period":"7d","calls":0,"input":0,"output":0})),
            Ok(json!({"object":"list","data":[]})),
        );
        assert_eq!(empty.usage_state, MagpieState::Empty);
        assert_eq!(empty.quota_state, MagpieState::Empty);
        assert!(empty.usage.is_none() && empty.quotas.is_empty());
        let rejected = project(
            Ok(json!({"period":"30d","calls":9,"input":500,"output":300})),
            Err(MagpieState::Unavailable),
        );
        assert_eq!(rejected.usage_state, MagpieState::Unsupported);
        assert_eq!(rejected.quota_state, MagpieState::Unavailable);
        let absent = project(Ok(json!({})), Ok(json!({"data":null})));
        assert_eq!(absent.usage_state, MagpieState::Unsupported);
        assert_eq!(absent.quota_state, MagpieState::Unsupported);
    }
}
