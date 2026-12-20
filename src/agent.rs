use rusqlite::{params, Connection};
use serde_json::Value;
use std::{
    io::{self, Write},
    path::Path,
    process::{Command, Stdio},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Agent {
    Codex,
    Claude,
}
impl Agent {
    pub fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude",
        }
    }
    pub fn cli(self) -> Command {
        let mut cmd = Command::new(match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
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
            Self::Codex => ["login", "--device-auth"],
            Self::Claude => ["auth", "login"],
        });
        cmd
    }
    pub fn chat(self, context: &str, message: &str) -> io::Result<Reply> {
        self.exchange(self.cli(), context, message)
    }
    fn exchange(self, mut cmd: Command, context: &str, message: &str) -> io::Result<Reply> {
        let prompt = format!(
            "{}\nRecent chat (JSON pairs):\n{}\nUser:\n{}",
            include_str!("../skills/agentlab/SKILL.md"),
            context,
            message
        );
        match self {
            Self::Codex => {
                cmd.args([
                    "exec",
                    "--json",
                    "--skip-git-repo-check",
                    "--sandbox",
                    "read-only",
                    "-c",
                    "features.shell_tool=false",
                    "-",
                ]);
            }
            Self::Claude => {
                cmd.args(["-p", "--output-format", "json", "--tools", ""]);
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
        let sent = writer
            .join()
            .map_err(|_| io::Error::other("입력 전송 중단"))?;
        if out.status.success() {
            sent?;
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let reply = self.parse(&stdout);
        if !out.status.success() || reply.text.is_empty() {
            let err = String::from_utf8_lossy(&out.stderr);
            let detail: &str = if !reply.text.is_empty() {
                &reply.text
            } else if !err.is_empty() {
                &err
            } else {
                &stdout
            };
            return Err(io::Error::other(format!(
                "{} {} · {}",
                self.name(),
                out.status,
                detail.chars().take(1000).collect::<String>()
            )));
        }
        Ok(reply)
    }
    fn parse(self, s: &str) -> Reply {
        let mut r = Reply::default();
        let events = match self {
            Self::Claude => serde_json::from_str::<Value>(s)
                .into_iter()
                .collect::<Vec<_>>(),
            Self::Codex => s
                .lines()
                .filter_map(|l| serde_json::from_str(l).ok())
                .collect(),
        };
        for v in events {
            let usage = &v["usage"];
            for key in [
                "input_tokens",
                "output_tokens",
                "cache_creation_input_tokens",
                "cache_read_input_tokens",
            ] {
                r.tokens += usage[key].as_u64().unwrap_or(0);
            }
            if let Some(text) = v["result"].as_str() {
                r.text = text.to_owned()
            }
            if v["item"]["type"] == "agent_message" {
                if !r.text.is_empty() {
                    r.text.push('\n')
                }
                r.text
                    .push_str(v["item"]["text"].as_str().unwrap_or_default());
            }
            if v["type"] == "error" {
                r.text = v["message"].as_str().unwrap_or_default().into()
            }
        }
        r
    }
}
#[derive(Default)]
pub struct Reply {
    pub text: String,
    pub tokens: u64,
}

pub struct Store(Connection);
impl Store {
    pub fn open(file: &Path) -> rusqlite::Result<Self> {
        let db = Connection::open(file)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS chat (
            id INTEGER PRIMARY KEY, agent TEXT NOT NULL, role TEXT NOT NULL,
            body TEXT NOT NULL, tokens INTEGER NOT NULL, created TEXT DEFAULT CURRENT_TIMESTAMP);
            CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT);",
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
    pub fn selected(&self) -> Option<Agent> {
        let name: String = self
            .0
            .query_row("SELECT value FROM settings WHERE key='agent'", [], |r| {
                r.get(0)
            })
            .ok()?;
        match name.as_str() {
            "Codex" => Some(Agent::Codex),
            "Claude" => Some(Agent::Claude),
            _ => None,
        }
    }
    pub fn log(&self, a: Agent, role: &str, body: &str, tokens: u64) -> rusqlite::Result<()> {
        self.0.execute(
            "INSERT INTO chat(agent,role,body,tokens) VALUES(?,?,?,?)",
            params![a.name(), role, body, tokens],
        )?;
        Ok(())
    }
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
            .prepare("SELECT role,body FROM chat WHERE agent=? ORDER BY id DESC LIMIT 40")?;
        let mut rows = q
            .query_map([a.name()], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.reverse();
        Ok(rows)
    }
    pub fn context(&self, a: Agent) -> rusqlite::Result<String> {
        let mut messages = vec![];
        let mut n = 0;
        for row in self.history(a)?.into_iter().rev() {
            let json = serde_json::to_string(&row).unwrap();
            n += json.len();
            if n > 16000 {
                break;
            }
            messages.push(json)
        }
        messages.reverse();
        Ok(messages.join("\n"))
    }
}

#[test]
fn chat_via_stdin() {
    // A local CLI stand-in checks argv and actually reads the pipe to EOF.
    for (agent, flags, json) in [
        (
            Agent::Codex,
            "exec --json --skip-git-repo-check --sandbox read-only -c features.shell_tool=false -",
            r#"{"item":{"type":"agent_message","text":"!wifi"}}"#,
        ),
        (
            Agent::Claude,
            "-p --output-format json --tools ",
            r#"{"result":"!wifi"}"#,
        ),
    ] {
        let mut cli = Command::new("/bin/sh");
        cli.env("FLAGS", flags).env("REPLY", json).args([
            "-c",
            r#"
            [ "$*" = "$FLAGS" ] || exit 11
            prompt=$(cat)
            case "$prompt" in
                *'!image'*'테스트 기록'*'질문'*) printf '%s\n' "$REPLY" ;;
                *) exit 12 ;;
            esac
        "#,
            "mock-cli",
        ]);
        assert_eq!(
            agent.exchange(cli, "테스트 기록", "질문").unwrap().text,
            "!wifi"
        );
    }
}

#[test]
fn usage_and_context() {
    let c = Agent::Codex;
    let r=c.parse("{\"item\":{\"type\":\"agent_message\",\"text\":\"hello\"}}\n{\"usage\":{\"input_tokens\":10,\"output_tokens\":2,\"cached_input_tokens\":6}}");
    assert_eq!((r.text.as_str(), r.tokens), ("hello", 12));
    let db = Store::open(Path::new(":memory:")).unwrap();
    db.select(c).unwrap();
    assert_eq!(db.selected(), Some(c));
    db.log(c, "assistant", &r.text, r.tokens).unwrap();
    assert_eq!(db.count(c), 12);
    assert!(db.context(Agent::Claude).unwrap().is_empty());
    let r=Agent::Claude.parse("{\"result\":\"hi\",\"usage\":{\"input_tokens\":3,\"cache_read_input_tokens\":8,\"output_tokens\":4}}");
    assert_eq!((r.text.as_str(), r.tokens), ("hi", 15));
}
