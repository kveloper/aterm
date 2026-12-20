use crate::Agent;
use serde_json::{json, Value};
use std::{
    io::{self, BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

// One worker per service. Ignore any query started before a login or a new reply.
pub struct Meter {
    pub remaining: Option<u8>,
    notified: bool,
    refresh: Instant,
    pub default_model: Option<String>,
    pending: Option<Receiver<(Option<u8>, Option<String>)>>,
}
impl Default for Meter {
    fn default() -> Self {
        Self {
            remaining: None,
            notified: false,
            refresh: Instant::now(),
            default_model: None,
            pending: None,
        }
    }
}
impl Meter {
    pub fn label(&self) -> String {
        self.remaining
            .map_or_else(|| "—".into(), |n| format!("{n}%"))
    }
    pub fn invalidate(&mut self) {
        self.pending = None;
        self.refresh = Instant::now();
    }
    pub fn update(&mut self, remaining: Option<u8>) -> bool {
        self.remaining = remaining;
        if remaining == Some(0) {
            // A failed turn can be the only evidence on older CLI versions.
            self.refresh = Instant::now() + Duration::from_secs(120);
        }
        let notice = remaining == Some(0) && !self.notified;
        if remaining.is_some() {
            self.notified = remaining == Some(0);
        }
        notice
    }
    pub fn poll(&mut self, agent: Agent) -> Option<Option<u8>> {
        if let Some(rx) = &self.pending {
            let result = match rx.try_recv() {
                Ok((remaining, model)) => {
                    if model.is_some() {
                        self.default_model = model;
                    }
                    remaining
                }
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(_) => None,
            };
            self.pending = None;
            self.refresh =
                Instant::now() + Duration::from_secs(if result.is_some() { 300 } else { 120 });
            return Some(result);
        }
        if Instant::now() >= self.refresh {
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            thread::spawn(move || {
                let mut model = None;
                let reading = query(agent, &mut model).ok().flatten();
                let _ = tx.send((reading, model));
            });
        }
        None
    }
}

// Never round a nonempty budget down to zero.
fn left(used: f64) -> Option<u8> {
    (used.is_finite() && used >= 0.).then(|| (100. - used).ceil().max(0.) as u8)
}
fn read_limits(agent: Agent, data: &Value, now: u64) -> Option<u8> {
    match agent {
        Agent::Codex | Agent::ChatGpt => {
            let limits = data
                .pointer("/rateLimitsByLimitId/codex")
                .filter(|v| v.is_object())
                .unwrap_or(&data["rateLimits"]);
            ["primary", "secondary"]
                .iter()
                .filter_map(|k| {
                    let w = &limits[k];
                    if w["resetsAt"].as_u64().is_some_and(|t| t <= now) {
                        return None;
                    }
                    left(w["usedPercent"].as_f64()?)
                })
                .min()
        }
        Agent::ClaudeCode | Agent::Claude => {
            let limits = &data["rate_limits"];
            if let Some(rows) = limits["limits"].as_array() {
                if let Some(active) = rows.iter().find(|v| v["is_active"] == true) {
                    return left(active["percent"].as_f64()?);
                }
                return rows
                    .iter()
                    .filter(|r| matches!(r["kind"].as_str(), Some("session" | "weekly_all")))
                    .filter_map(|r| left(r["percent"].as_f64()?))
                    .min();
            }
            ["five_hour", "seven_day"]
                .iter()
                .filter_map(|k| {
                    let w = &limits[k];
                    if w["resets_at"].as_u64().is_some_and(|t| t <= now) {
                        return None;
                    }
                    left(
                        w["used_percentage"]
                            .as_f64()
                            .or_else(|| w["utilization"].as_f64())?,
                    )
                })
                .min()
        }
    }
}

// SDK control requests only. No user message, model turn or access to credential files.
fn query(agent: Agent, model: &mut Option<String>) -> io::Result<Option<u8>> {
    let cli = agent.cli();
    let mut cmd = Command::new("/usr/bin/timeout");
    cmd.args(["-k", "2", "15"]).arg(cli.get_program());
    for (key, _) in cli.get_envs() {
        cmd.env_remove(key);
    }
    match agent {
        Agent::Codex | Agent::ChatGpt => cmd.arg("app-server"),
        Agent::ClaudeCode | Agent::Claude => cmd.args([
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--no-session-persistence",
            "--tools",
            "",
        ]),
    };
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let result = exchange(
        agent,
        child.stdin.take().unwrap(),
        BufReader::new(child.stdout.take().unwrap()),
        model,
    );
    child.wait()?;
    result
}
fn exchange(
    agent: Agent,
    mut input: impl Write,
    output: impl BufRead,
    model: &mut Option<String>,
) -> io::Result<Option<u8>> {
    let (init, read) = match agent {
        Agent::Codex | Agent::ChatGpt => (
            json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"aterm","title":"aterm","version":env!("CARGO_PKG_VERSION")}}}),
            json!({"id":2,"method":"account/rateLimits/read"}),
        ),
        Agent::ClaudeCode | Agent::Claude => (
            json!({"type":"control_request","request_id":"init","request":{"subtype":"initialize"}}),
            json!({"type":"control_request","request_id":"limits","request":{"subtype":"get_usage","skip_behaviors":true}}),
        ),
    };
    writeln!(input, "{init}")?;
    input.flush()?;
    let mut initialized = false;
    for line in output.lines() {
        let Ok(v) = serde_json::from_str::<Value>(&line?) else {
            continue;
        };
        let response = &v["response"];
        let data = match agent.provider() {
            Agent::Codex if v["id"] == 1 && !initialized => {
                if !v["result"].is_object() {
                    return Ok(None);
                }
                writeln!(input, "{}", json!({"method":"initialized","params":{}}))?;
                writeln!(
                    input,
                    "{}",
                    json!({"id":3,"method":"config/read","params":{}})
                )?;
                input.flush()?;
                initialized = true;
                continue;
            }
            Agent::Codex if initialized && v["id"] == 3 => {
                *model = v
                    .pointer("/result/config/model")
                    .and_then(Value::as_str)
                    .filter(|id| crate::models::valid(id))
                    .map(str::to_owned);
                if model.is_none() {
                    writeln!(
                        input,
                        "{}",
                        json!({"id":4,"method":"model/list","params":{}})
                    )?;
                    input.flush()?;
                    continue;
                }
                None
            }
            Agent::Codex if initialized && v["id"] == 4 => {
                *model = v
                    .pointer("/result/data")
                    .and_then(Value::as_array)
                    .and_then(|items| items.iter().find(|m| m["isDefault"] == true))
                    .and_then(|m| m["model"].as_str())
                    .filter(|id| crate::models::valid(id))
                    .map(str::to_owned);
                None
            }
            Agent::ClaudeCode
                if v["type"] == "control_response"
                    && response["request_id"] == "init"
                    && !initialized =>
            {
                if response["subtype"] != "success" {
                    return Ok(None);
                }
                None
            }
            Agent::Codex if initialized && v["id"] == 2 => Some(&v["result"]),
            Agent::ClaudeCode
                if initialized
                    && v["type"] == "control_response"
                    && response["request_id"] == "limits" =>
            {
                Some(&response["response"])
            }
            _ => continue,
        };
        if let Some(data) = data {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            return Ok(read_limits(agent, data, now));
        }
        initialized = true;
        writeln!(input, "{read}")?;
        input.flush()?;
    }
    Ok(None)
}

pub fn exhausted(event: &Value) -> bool {
    let message = match event["type"].as_str() {
        Some("rate_limit_event") => return event["rate_limit_info"]["status"] == "rejected",
        Some("error") => &event["message"],
        Some("turn.failed") => &event["error"]["message"],
        Some("result") if event["is_error"] == true => &event["result"],
        _ => return false,
    };
    let text = message.as_str().unwrap_or("").to_ascii_lowercase();
    [
        "usage_limit_reached",
        "hit your usage limit",
        "hit your limit",
        "hit your session limit",
        "hit your weekly limit",
        "claude ai usage limit reached",
        "usage limit exceeded",
    ]
    .iter()
    .any(|m| text.contains(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_protocols_read_limits_and_model_without_a_turn() {
        for (a, reply, method, expected) in [
            (
                Agent::Codex,
                r#"{"id":1,"result":{}}
{"method":"account/updated"}
{"id":3,"result":{"config":{}}}
{"id":4,"result":{"data":[{"model":"gpt-5.4","isDefault":true}]}}
{"id":2,"result":{"rateLimitsByLimitId":{"codex":{"primary":{"usedPercent":21},"secondary":{"usedPercent":85}}},"rateLimits":{"primary":{"usedPercent":9}}}}"#,
                "account/rateLimits/read",
                15,
            ),
            (
                Agent::ClaudeCode,
                r#"{"type":"control_response","response":{"request_id":"init","subtype":"success","response":{}}}
{"type":"control_response","response":{"request_id":"limits","subtype":"success","response":{"rate_limits":{"limits":[{"kind":"weekly_scoped","percent":100,"is_active":false},{"kind":"session","percent":27,"is_active":true}]}}}}"#,
                "get_usage",
                73,
            ),
        ] {
            let mut request = vec![];
            let mut model = None;
            assert_eq!(
                exchange(a, &mut request, reply.as_bytes(), &mut model).unwrap(),
                Some(expected)
            );
            if a == Agent::Codex {
                assert_eq!(model.as_deref(), Some("gpt-5.4"));
            }
            let req = String::from_utf8(request).unwrap();
            assert!(req.contains(method));
            assert!(!req.contains("turn/start") && !req.contains("\"user\""));
        }
    }
    #[test]
    fn resets_and_unknown_limits() {
        let limits = json!({"rateLimits":{"primary":{"usedPercent":100,"resetsAt":55},"secondary":{"usedPercent":99.9}}});
        assert_eq!(read_limits(Agent::Codex, &limits, 54), Some(0));
        assert_eq!(read_limits(Agent::Codex, &limits, 55), Some(1));
        let claude = json!({"rate_limits":{"five_hour":{"used_percentage":15},"seven_day":{"used_percentage":28}}});
        assert_eq!(read_limits(Agent::ClaudeCode, &claude, 0), Some(72));
        for a in [Agent::Codex, Agent::ClaudeCode] {
            assert_eq!(
                read_limits(
                    a,
                    &json!({"usage":{"input_tokens":500},"rate_limits":null}),
                    0
                ),
                None
            );
        }
    }
    #[test]
    fn exhaustion_is_an_event_not_chat_text() {
        assert!(exhausted(
            &json!({"type":"rate_limit_event","rate_limit_info":{"status":"rejected"}})
        ));
        assert!(exhausted(
            &json!({"type":"turn.failed","error":{"message":"You've hit your usage limit."}})
        ));
        assert!(!exhausted(
            &json!({"type":"result","result":"You've hit your usage limit."})
        ));
        let mut meter = Meter::default();
        assert_eq!(meter.label(), "—");
        assert!(meter.update(Some(0)));
        assert_eq!(meter.label(), "0%");
        assert!(!meter.update(None));
        assert!(!meter.update(Some(0)));
        assert!(!meter.update(Some(100)));
        assert!(meter.update(Some(0)));
    }
}
