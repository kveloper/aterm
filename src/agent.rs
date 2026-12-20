use crate::command::{self, Action};
use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::Value;
use std::{
    io::{self, Write},
    path::Path,
    process::{Command, Stdio},
};

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Codex,
    #[serde(rename = "claude_code")]
    ClaudeCode,
    ChatGpt,
    Claude,
}
impl Agent {
    pub fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::ClaudeCode => "Claude Code",
            Self::ChatGpt => "ChatGPT",
            Self::Claude => "Claude",
        }
    }
    pub fn light(self) -> bool {
        matches!(self, Self::ChatGpt | Self::Claude)
    }
    pub fn provider(self) -> Self {
        match self {
            Self::ChatGpt => Self::Codex,
            Self::Claude => Self::ClaudeCode,
            other => other,
        }
    }
    pub fn meter(self) -> usize {
        usize::from(self.provider() == Self::ClaudeCode)
    }
    pub fn cli(self) -> Command {
        let mut cmd = Command::new(match self {
            Self::Codex | Self::ChatGpt => "codex",
            Self::ClaudeCode | Self::Claude => "claude",
        });
        for key in [
            "OPENAI_API_KEY",
            "CODEX_API_KEY",
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
        ] {
            cmd.env_remove(key);
        }
        cmd
    }
    pub fn login(self) -> Command {
        let mut cmd = self.cli();
        cmd.args(match self {
            Self::Codex | Self::ChatGpt => ["login", "--device-auth"],
            Self::ClaudeCode | Self::Claude => ["auth", "login"],
        });
        cmd
    }
    // Only authentication links and device codes may leave the login process.
    pub fn login_prompt(self, output: &str) -> String {
        let hosts: &[&str] = match self {
            Self::Codex | Self::ChatGpt => &["auth.openai.com", "chatgpt.com"],
            Self::ClaudeCode | Self::Claude => &[
                "claude.ai",
                "claude.com",
                "console.anthropic.com",
                "platform.claude.com",
            ],
        };
        let link = output.split_whitespace().find(|s| {
            s.strip_prefix("https://")
                .and_then(|v| v.split_once('/'))
                .is_some_and(|(host, _)| hosts.contains(&host))
        });
        let Some(link) = link else {
            return "로그인 정보를 준비하고 있습니다.".into();
        };
        let mut info = format!("다른 기기의 브라우저에서 아래 주소를 열어 주세요.\n{link}");
        if self.provider() == Self::Codex {
            if let Some(code) = output.split_whitespace().find(|s| {
                s.split_once('-').is_some_and(|(a, b)| {
                    (4..=6).contains(&a.len())
                        && (4..=6).contains(&b.len())
                        && a.bytes()
                            .chain(b.bytes())
                            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
                })
            }) {
                info.push_str(&format!("\n인증 코드  {code}"));
            }
        } else {
            info.push_str("\n브라우저에 인증 코드가 나타나면 여기에 입력해 주세요.");
        }
        info
    }
    pub fn chat(self, model: &str, context: &str, message: &str) -> io::Result<Reply> {
        self.exchange(self.cli(), model, context, message)
    }
    fn exchange(
        self,
        mut cmd: Command,
        model: &str,
        context: &str,
        message: &str,
    ) -> io::Result<Reply> {
        const LIGHT: &str = "Answer briefly in the user's language. No reasoning, shell commands, code or tools. Return only JSON: {\"type\":\"answer\",\"text\":\"...\"}. For a local picture use {\"type\":\"image\",\"path\":\"filename or keyword\",\"fullscreen\":false}. For a model change use {\"type\":\"model\",\"model\":\"model id\"}. For a service change use {\"type\":\"switch\",\"agent\":\"chatgpt|claude|codex|claude_code\"}.";
        let mut prompt = format!("Recent chat:\n{context}\nUser:\n{message}");
        let mut instructions = None;
        if !self.light() {
            prompt.insert_str(
                0,
                concat!(include_str!("../skills/agentlab/SKILL.md"), "\n"),
            );
        }
        match self {
            Self::Codex | Self::ChatGpt => {
                if self.light() {
                    let mut file = tempfile::NamedTempFile::new()?;
                    file.write_all(LIGHT.as_bytes())?;
                    cmd.args([
                        "exec",
                        "--ephemeral",
                        "-c",
                        "project_doc_max_bytes=0",
                        "-c",
                        "model_reasoning_effort=\"low\"",
                        "-c",
                    ])
                    .arg(format!("model_instructions_file={:?}", file.path()));
                    instructions = Some(file);
                } else {
                    cmd.arg("exec");
                }
                cmd.args([
                    "--json",
                    "--skip-git-repo-check",
                    "--sandbox",
                    "read-only",
                    "-c",
                    "features.shell_tool=false",
                ]);
                if !model.is_empty() {
                    cmd.args(["--model", model]);
                }
                cmd.arg("-");
            }
            Self::ClaudeCode | Self::Claude => {
                if self.light() {
                    cmd.args(["--no-session-persistence", "--system-prompt", LIGHT]);
                }
                if !model.is_empty() {
                    cmd.args(["--model", model]);
                }
                cmd.args([
                    "-p",
                    "--output-format",
                    "stream-json",
                    "--verbose",
                    "--tools",
                    "",
                ]);
            }
        }
        // Keep chat history and shell results out of the process argument list.
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut stdin = child.stdin.take().unwrap();
        let writer = std::thread::spawn(move || stdin.write_all(prompt.as_bytes()));
        let out = child.wait_with_output()?;
        drop(instructions);
        let sent = writer
            .join()
            .map_err(|_| io::Error::other("입력 전송 중단"))?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        if stdout
            .lines()
            .filter_map(|s| serde_json::from_str::<Value>(s).ok())
            .any(|v| crate::quota::exhausted(&v))
        {
            return Ok(Reply {
                action: Action::Exhausted,
                observed: None,
                tokens: 0,
            });
        }
        if out.status.success() {
            sent?;
        }
        if !out.status.success() {
            return Err(io::Error::other(
                "응답을 받지 못했습니다. 로그인 상태와 연결을 확인해 주세요.",
            ));
        }
        self.parse(&stdout)
            .ok_or_else(|| io::Error::other("답변을 읽지 못했습니다. 다시 요청해 주세요."))
    }
    fn parse(self, s: &str) -> Option<Reply> {
        let mut tokens = 0;
        let mut observed = None;
        let mut last = None;
        let events: Vec<Value> = s
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        for v in &events {
            for key in [
                "input_tokens",
                "output_tokens",
                "cache_creation_input_tokens",
                "cache_read_input_tokens",
            ] {
                tokens += v["usage"][key].as_u64().unwrap_or(0);
            }
            if let Some(model) = v["message"]["model"]
                .as_str()
                .or_else(|| v["model"].as_str())
                .or_else(|| {
                    v["modelUsage"]
                        .as_object()?
                        .keys()
                        .next()
                        .map(String::as_str)
                })
            {
                if crate::models::valid(model) {
                    observed = Some(model.to_owned());
                }
            }
            match self.provider() {
                Self::ClaudeCode if v["type"] == "result" && v["is_error"] != true => {
                    last = v["result"].as_str()
                }
                Self::Codex if v["type"] == "turn.failed" => return None,
                Self::Codex
                    if v["type"] == "item.completed"
                        && v["item"]["type"] == "agent_message"
                        && matches!(v["item"]["phase"].as_str(), None | Some("final_answer")) =>
                {
                    last = v["item"]["text"].as_str()
                }
                _ => {}
            }
        }
        let action = command::decode(last?)?;
        if self.light()
            && !matches!(
                action,
                Action::Answer { .. }
                    | Action::Image { .. }
                    | Action::Switch { .. }
                    | Action::Model { .. }
                    | Action::Appearance { .. }
            )
        {
            return None;
        }
        Some(Reply {
            action,
            tokens,
            observed,
        })
    }
}
pub struct Reply {
    pub action: Action,
    pub tokens: u64,
    pub observed: Option<String>,
}

pub struct Store(Connection);
impl Store {
    pub fn open(file: &Path) -> rusqlite::Result<Self> {
        let db = Connection::open(file)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS chat (
            id INTEGER PRIMARY KEY, agent TEXT NOT NULL, role TEXT NOT NULL,
            body TEXT NOT NULL, tokens INTEGER NOT NULL, created TEXT DEFAULT CURRENT_TIMESTAMP);
            CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT);
            UPDATE chat SET agent='Claude Code',role=CASE WHEN role='Claude' THEN 'Claude Code' ELSE role END WHERE agent='Claude' AND NOT EXISTS(SELECT 1 FROM settings WHERE key='profiles_v2');
            UPDATE settings SET value='Claude Code' WHERE key='agent' AND value='Claude' AND NOT EXISTS(SELECT 1 FROM settings WHERE key='profiles_v2');
            INSERT OR IGNORE INTO settings VALUES('profiles_v2','1');",
        )?;
        Ok(Self(db))
    }
    pub fn select(&self, a: Agent) -> rusqlite::Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO settings VALUES ('agent',?)",
            [a.name()],
        )?;
        Ok(())
    }
    pub fn needs_font_migration(&self) -> rusqlite::Result<bool> {
        self.0.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM settings WHERE key='font_migrated')",
            [],
            |row| row.get(0),
        )
    }
    pub fn finish_font_migration(&self) -> rusqlite::Result<()> {
        self.0.execute(
            "INSERT OR IGNORE INTO settings VALUES ('font_migrated','1')",
            [],
        )?;
        Ok(())
    }
    pub fn selected(&self) -> Option<Agent> {
        let name: String = self
            .0
            .query_row("SELECT value FROM settings WHERE key='agent'", [], |r| {
                r.get(0)
            })
            .ok()?;
        match name.as_str() {
            "Codex" => Some(Agent::Codex),
            "Claude Code" => Some(Agent::ClaudeCode),
            "Claude" => Some(Agent::Claude),
            "ChatGPT" => Some(Agent::ChatGpt),
            _ => None,
        }
    }
    pub fn model(&self, a: Agent) -> String {
        self.0
            .query_row(
                "SELECT value FROM settings WHERE key=?",
                [format!("model:{}", a.name())],
                |row| row.get::<_, String>(0),
            )
            .ok()
            .filter(|s| s.is_empty() || crate::models::provider(s) == Some(a.provider()))
            .unwrap_or_else(|| {
                if a == Agent::Claude {
                    "haiku".into()
                } else {
                    String::new()
                }
            })
    }
    pub fn set_model(&self, a: Agent, model: &str) -> rusqlite::Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO settings VALUES (?,?)",
            params![format!("model:{}", a.name()), model],
        )?;
        Ok(())
    }
    pub fn log(&self, a: Agent, role: &str, body: &str, tokens: u64) -> rusqlite::Result<()> {
        self.0.execute(
            "INSERT INTO chat(agent,role,body,tokens) VALUES(?,?,?,?)",
            params![a.name(), role, body, tokens],
        )?;
        Ok(())
    }
    #[cfg(test)]
    pub fn count(&self, a: Agent) -> u64 {
        self.0
            .query_row(
                "SELECT coalesce(sum(tokens),0) FROM chat WHERE agent=?",
                [a.name()],
                |r| r.get(0),
            )
            .unwrap_or(0)
    }
    pub fn history(&self, a: Agent) -> rusqlite::Result<Vec<(String, String)>> {
        let mut q = self
            .0
            .prepare("SELECT role,body FROM chat WHERE agent=? AND role!='internal' ORDER BY id DESC LIMIT 40")?;
        let mut rows = q
            .query_map([a.name()], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.retain(|(role, body): &(String, String)| {
            (role == "나" || role == a.name()) && command::prose(body)
        });
        rows.reverse();
        Ok(rows)
    }
    pub fn context(&self, a: Agent) -> rusqlite::Result<String> {
        let mut messages = vec![];
        let mut n = 0;
        let (rows, bytes) = if a.light() { (4, 1800) } else { (12, 6000) };
        for row in self.history(a)?.into_iter().rev().take(rows) {
            let json = serde_json::to_string(&row).unwrap();
            n += json.len();
            if n > bytes {
                break;
            }
            messages.push(json)
        }
        messages.reverse();
        Ok(messages.join("\n"))
    }
}

#[test]
fn login_only_shows_verification_details() {
    let raw="Running a command\nhttps://example.org/no\nhttps://auth.openai.com/codex/device\nABCD-1234\n!run echo private";
    let hint = Agent::Codex.login_prompt(raw);
    assert!(hint.contains("ABCD-1234"));
    assert!(hint.contains("auth.openai.com"));
    assert!(!hint.contains("private") && !hint.contains("example.org"));
    assert!(!Agent::ClaudeCode.login_prompt(raw).contains("ABCD-1234"));
}

#[test]
fn final_answer_only() {
    let events = r#"{"type":"item.completed","item":{"type":"reasoning","text":"private"}}
{"type":"item.completed","item":{"type":"agent_message","phase":"commentary","text":"thinking"}}
{"type":"item.completed","item":{"type":"command_execution","command":"whoami"}}
{"type":"item.completed","item":{"type":"agent_message","text":"{\"type\":\"answer\",\"text\":\"반갑습니다.\"}"}}
{"type":"turn.completed","usage":{"input_tokens":10,"output_tokens":2}}"#;
    let r = Agent::Codex.parse(events).unwrap();
    assert_eq!(
        r.action,
        Action::Answer {
            text: "반갑습니다.".into()
        }
    );
    assert_eq!(r.tokens, 12);
    assert!(Agent::Codex
        .parse(r#"{"type":"error","message":"private"}"#)
        .is_none());
    assert!(Agent::ClaudeCode
        .parse(r#"{"type":"result","result":"private","is_error":true}"#)
        .is_none());
    assert!(Agent::ClaudeCode
        .parse(r#"{"type":"result","result":"{\"type\":\"answer\",\"text\":\"!run whoami\"}"}"#)
        .is_none());
}

#[test]
fn chat_via_stdin() {
    for (agent, flags, json) in [
        (
            Agent::Codex,
            "exec --json --skip-git-repo-check --sandbox read-only -c features.shell_tool=false -",
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"{\"type\":\"wifi\"}"}}"#,
        ),
        (
            Agent::ClaudeCode,
            "-p --output-format stream-json --verbose --tools ",
            r#"{"type":"result","result":"{\"type\":\"wifi\"}","usage":{"input_tokens":3,"cache_read_input_tokens":8,"output_tokens":4}}"#,
        ),
    ] {
        let mut cli = Command::new("/bin/sh");
        cli.env("FLAGS", flags).env("REPLY", json).args([
            "-c",
            r#"
            [ "$*" = "$FLAGS" ] || exit 11
            prompt=$(cat)
            case "$prompt" in
                *'image'*'테스트 기록'*'질문'*) printf '%s\n' "$REPLY" ;;
                *) exit 12 ;;
            esac
        "#,
            "mock-cli",
        ]);
        let r = agent.exchange(cli, "", "테스트 기록", "질문").unwrap();
        assert_eq!(r.action, Action::Wifi);
        if agent == Agent::ClaudeCode {
            assert_eq!(r.tokens, 15)
        }
    }
}

#[test]
fn lightweight_cli_uses_selected_model() {
    for (agent, model, flags, json) in [
        (
            Agent::ChatGpt,
            "gpt-5.4",
            "--ephemeral",
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"{\"type\":\"image\",\"path\":\"foo.jpg\"}"}}"#,
        ),
        (
            Agent::Claude,
            "haiku",
            "--system-prompt",
            r#"{"type":"result","result":"{\"type\":\"image\",\"path\":\"foo.jpg\"}","modelUsage":{"claude-haiku-4-5":{}}}"#,
        ),
    ] {
        let mut cli = Command::new("/bin/sh");
        cli.env("MODEL", model)
            .env("FLAG", flags)
            .env("REPLY", json)
            .args([
                "-c",
                r#"
        case "$*" in *"$FLAG"*"--model $MODEL"*) ;; *) exit 1;; esac
        prompt=$(cat)
        case "$prompt" in *"type"*|*"single simple program"*) exit 2;; esac
        printf '%s\n' "$REPLY"
        "#,
                "mock",
            ]);
        let reply = agent.exchange(cli, model, "", "파일 보여줘").unwrap();
        assert!(matches!(reply.action, Action::Image { .. }));
        if agent == Agent::Claude {
            assert_eq!(reply.observed.as_deref(), Some("claude-haiku-4-5"));
        }
    }
    assert!(Agent::Claude.parse(r#"{"type":"result","result":"{\"type\":\"run\",\"summary\":\"확인합니다.\",\"command\":\"date\"}"}"#).is_none());
}

#[test]
fn migrate_claude_code_and_keep_light_chat_separate() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("history.sqlite3");
    let db = Store::open(&path).unwrap();
    db.0.execute("DELETE FROM settings WHERE key='profiles_v2'", [])
        .unwrap();
    db.select(Agent::Claude).unwrap();
    db.log(Agent::Claude, "Claude", "이전 대화", 5).unwrap();
    drop(db);
    let db = Store::open(&path).unwrap();
    assert_eq!(db.selected(), Some(Agent::ClaudeCode));
    assert_eq!(db.history(Agent::ClaudeCode).unwrap().len(), 1);
    assert!(db.history(Agent::Claude).unwrap().is_empty());
    db.select(Agent::Claude).unwrap();
    for i in 0..12 {
        db.log(Agent::Claude, "나", &format!("질문 {i}"), 0)
            .unwrap();
    }
    assert_eq!(db.context(Agent::Claude).unwrap().lines().count(), 4);
    drop(db);
    assert_eq!(Store::open(&path).unwrap().selected(), Some(Agent::Claude));
}

#[test]
fn history_excludes_internal_rows() {
    let db = Store::open(Path::new(":memory:")).unwrap();
    let a = Agent::Codex;
    db.select(a).unwrap();
    assert_eq!(db.selected(), Some(a));
    db.log(a, "나", "사진 열어 줘", 0).unwrap();
    db.log(a, a.name(), "!image -path", 12).unwrap();
    db.log(a, "나", "명령 실행 결과 (데이터):\nsecret", 0)
        .unwrap();
    db.log(a, "internal", "", 7).unwrap();
    assert_eq!(db.count(a), 19);
    assert_eq!(
        db.history(a).unwrap(),
        vec![("나".into(), "사진 열어 줘".into())]
    );
    assert!(!db.context(a).unwrap().contains("secret"));
    assert!(db.context(Agent::ClaudeCode).unwrap().is_empty());
}
