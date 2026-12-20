use crate::agent::Agent;
use serde::Deserialize;
use std::path::PathBuf;

// Only the provider adapter decodes this private protocol. Chat input is never decoded.
#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Answer {
        text: String,
    },
    Edit {
        path: PathBuf,
    },
    Image {
        path: PathBuf,
        #[serde(default)]
        fullscreen: bool,
    },
    Movie {
        path: PathBuf,
    },
    Present {
        path: PathBuf,
    },
    Run {
        summary: String,
        command: String,
    },
    Login {
        agent: Agent,
    },
    Model {
        model: String,
    },
    Switch {
        agent: Agent,
    },
    Volume {
        up: bool,
    },
    Wifi,
    Appearance {
        theme: Option<String>,
        font_size: Option<i32>,
    },
    Reload,
    #[serde(skip)]
    Exhausted,
    #[serde(skip)]
    Quit,
}

pub fn decode(raw: &str) -> Option<Action> {
    let raw = raw.trim();
    let raw = raw
        .strip_prefix("```json")
        .and_then(|s| s.strip_suffix("```"))
        .unwrap_or(raw);
    let action: Action = serde_json::from_str(raw).ok()?;
    match &action {
        Action::Answer { text } if !prose(text) => None,
        Action::Model { model }
            if model != "default" && crate::models::provider(model).is_none() =>
        {
            None
        }
        Action::Appearance { theme, font_size }
            if !appearance_valid(theme.as_deref(), *font_size) =>
        {
            None
        }
        Action::Run { summary, command }
            if !prose(summary)
                || summary.chars().count() > 200
                || summary.contains(command.trim())
                || command.trim().is_empty()
                || command.chars().any(char::is_control) =>
        {
            None
        }
        Action::Edit { path }
        | Action::Image { path, .. }
        | Action::Movie { path }
        | Action::Present { path }
            if path.as_os_str().is_empty() =>
        {
            None
        }
        _ => Some(action),
    }
}

// A second guard for accidental protocol fragments in answers and older chat rows.
pub fn prose(text: &str) -> bool {
    let s = text.trim().to_lowercase();
    if s.is_empty()
        || s.starts_with(['!', '{', '['])
        || s.chars().any(|c| c.is_control() && c != '\n')
    {
        return false;
    }
    let markers = [
        "!run",
        "!edit",
        "!movie",
        "!image",
        "!pt",
        "!login-",
        "!switch-",
        "!volume-",
        "!wifi",
        "!help",
        "!quit",
        "!shutdown",
        "!reboot",
        "!reload",
        "<think",
        "</think",
        "<analysis",
        "<reasoning",
        "<tool",
        "~~~",
        "`",
        "명령 실행 결과",
        "exit status:",
        "[sudo]",
        "/bin/",
        "sudo ",
        "bash -",
        "curl ",
        "apt-get ",
        "systemctl ",
        "\"command\"",
        "\"action\"",
        "\"type\":",
        "analysis:",
        "reasoning:",
        "thought:",
        "thinking:",
        "thought process:",
        "chain of thought",
        "내부 추론:",
        "추론 과정:",
        "생각 과정:",
    ];
    if markers.iter().any(|m| s.contains(m)) {
        return false;
    }
    !s.lines().any(|line| {
        let l = line.trim_start_matches([' ', '-', '*', '>']);
        matches!(
            l.trim(),
            "ls" | "pwd" | "whoami" | "reboot" | "shutdown" | "uname" | "id"
        ) || [
            "$ ",
            "# ",
            "!",
            "ls ",
            "cd ",
            "rm ",
            "cp ",
            "mv ",
            "cat ",
            "git ",
            "python ",
            "python3 ",
            "sh ",
            "bash ",
            "echo ",
            "nmcli ",
            "apt ",
            "uname ",
            "wget ",
            "mkdir ",
            "chmod ",
            "touch ",
            "find /",
            "grep ",
            "docker ",
            "npm ",
            "cargo ",
            "journalctl ",
            "ip addr",
            "ip route",
            "codex exec",
            "claude -",
            "command:",
            "tool:",
        ]
        .iter()
        .any(|p| l.starts_with(p))
    })
}

pub fn resolve(path: PathBuf) -> PathBuf {
    match path.strip_prefix("~") {
        Ok(p) => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(p),
        Err(_) => path,
    }
}

pub fn appearance_valid(theme: Option<&str>, size: Option<i32>) -> bool {
    (theme.is_some() || size.is_some())
        && matches!(theme, None | Some("dark" | "light"))
        && size.is_none_or(|n| (8..=64).contains(&n))
}

fn appearance(m: &str) -> Option<Action> {
    let simple = [
        "으로바꿔줘",
        "으로변경해줘",
        "으로해줘",
        "로바꿔줘",
        "로전환해줘",
        "로변경해줘",
        "로해줘",
        "로바꿔",
        "로전환",
        "로변경",
        "로해",
        "켜줘",
        "해줘",
    ]
    .iter()
    .find_map(|suffix| m.strip_suffix(suffix))
    .unwrap_or(m);
    let theme = match simple {
        "다크모드" | "darkmode" | "어두운모드" => Some("dark"),
        "라이트모드" | "lightmode" | "밝은모드" => Some("light"),
        _ => None,
    };
    let font_size = [
        "글자크기",
        "글씨크기",
        "폰트크기",
        "글자",
        "글씨",
        "폰트",
        "fontsize",
    ]
    .iter()
    .find_map(|prefix| simple.strip_prefix(prefix))
    .and_then(|s| {
        s.trim_start_matches(['를', '을'])
            .trim_end_matches("px")
            .trim_end_matches("픽셀")
            .parse()
            .ok()
    });
    (theme.is_some() || font_size.is_some()).then(|| Action::Appearance {
        theme: theme.map(String::from),
        font_size,
    })
}

// Keep login and recovery available without an authenticated agent or internet.
pub fn local(message: &str) -> Option<Action> {
    if let Some(action) = crate::pictures::local(message) {
        return Some(action);
    }
    let m = message
        .trim()
        .trim_end_matches(['.', '!', '?'])
        .to_lowercase()
        .replace(' ', "");
    if let Some(change) = appearance(&m) {
        return Some(change);
    }
    if let Some(action) = crate::models::local(&m) {
        return Some(action);
    }
    match m.as_str() {
        "와이파이"
        | "와이파이연결"
        | "와이파이연결해줘"
        | "와이파이찾아줘"
        | "와이파이다시찾아줘"
        | "wifi"
        | "wi-fi" => Some(Action::Wifi),
        "종료"
        | "종료해줘"
        | "앱종료"
        | "앱종료해줘"
        | "터미널종료해줘"
        | "agentlab종료"
        | "quit" => Some(Action::Quit),
        "설정다시읽어줘" | "설정다시불러와줘" => Some(Action::Reload),
        _ => {
            let (agent, tail) = [
                ("코덱스", Agent::Codex),
                ("codex", Agent::Codex),
                ("클로드코드", Agent::ClaudeCode),
                ("클로드", Agent::Claude),
                ("챗지피티", Agent::ChatGpt),
                ("챗gpt", Agent::ChatGpt),
                ("chatgpt", Agent::ChatGpt),
                ("claudecode", Agent::ClaudeCode),
                ("claude", Agent::Claude),
            ]
            .into_iter()
            .find_map(|(name, a)| m.strip_prefix(name).map(|t| (a, t)))?;
            let tail = tail
                .trim_start_matches("으로")
                .trim_start_matches(['에', '로']);
            match tail {
                "" | "로그인" | "로그인해줘" | "login" => Some(Action::Login { agent }),
                "바꿔줘" | "전환" | "전환해줘" | "변경해줘" | "이동" | "이동해줘" | "변경"
                | "바꿔" | "전환해주세요" | "바꿔주세요" | "해줘" => {
                    Some(Action::Switch { agent })
                }
                _ => None,
            }
        }
    }
}

pub fn consent(message: &str) -> Option<bool> {
    match message
        .trim()
        .trim_end_matches(['.', '!'])
        .replace(' ', "")
        .to_lowercase()
        .as_str()
    {
        "네" | "예" | "응" | "그래" | "좋아" | "승인" | "진행해줘" | "해줘" | "실행해줘"
        | "보내줘" | "yes" => Some(true),
        "아니요" | "아니오" | "아니" | "취소" | "취소해줘" | "하지마" | "보내지마" | "no" => {
            Some(false)
        }
        _ => None,
    }
}

#[test]
fn internal_data_is_not_chat() {
    for s in [
        "!run whoami",
        "whoami",
        "실행합니다.\n!image -file",
        "<think>test</think>",
        "sudo apt update",
        "명령 실행 결과 (데이터):\nsecret",
        "$ ls",
        "분석\n\u{60}git status\u{60}",
    ] {
        assert!(!prose(s));
        assert!(local(s).is_none());
    }
    assert!(prose("알겠습니다! 필요한 파일을 찾았어요."));
    assert!(decode(r#"{"type":"answer","text":"안녕","reasoning":"test"}"#).is_none());
    assert!(decode(r#"{"type":"run","summary":"파일을 찾습니다","command":"ls -l"}"#).is_some());
    assert!(decode(r#"{"type":"run","summary":"sudo reboot","command":"sudo reboot"}"#).is_none());
    assert_eq!(consent("네, 잠깐만"), None);
    assert_eq!(consent("보내지 마"), Some(false));
    assert_eq!(
        local("클로드로 전환해 줘"),
        Some(Action::Switch {
            agent: Agent::Claude
        })
    );
}
