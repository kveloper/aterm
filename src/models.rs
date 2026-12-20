use crate::{Action, Agent};

pub fn valid(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-._".contains(&c))
}

pub fn provider(id: &str) -> Option<Agent> {
    if !valid(id) {
        return None;
    }
    if matches!(id, "haiku" | "sonnet" | "opus") || id.starts_with("claude-") {
        Some(Agent::ClaudeCode)
    } else if id.starts_with("gpt-") || id.starts_with("codex-") || matches!(id, "o3" | "o4-mini") {
        Some(Agent::Codex)
    } else {
        None
    }
}

// Parse common switches locally, even when the active account has no quota.
pub fn local(m: &str) -> Option<Action> {
    let m = m
        .trim_start_matches("모델을")
        .trim_start_matches("사용할모델을");
    let m = [
        "바꿔주세요",
        "전환해주세요",
        "변경해주세요",
        "바꿔줘",
        "변경해줘",
        "전환해줘",
        "이동해줘",
        "사용해줘",
        "써줘",
        "전환해",
        "변경해",
        "전환",
        "바꿔",
        "변경",
        "이동",
        "해줘",
    ]
    .iter()
    .find_map(|s| m.strip_suffix(s))
    .unwrap_or(m);
    let m = m
        .strip_suffix("으로")
        .or_else(|| m.strip_suffix('로'))
        .unwrap_or(m);
    if m == "기본모델" || m == "자동모델" || m == "기본" {
        return Some(Action::Model {
            model: "default".into(),
        });
    }
    let m = m.trim_end_matches("모델");
    let id = match m {
        "하이쿠" | "클로드하이쿠" | "claudehaiku" => "haiku",
        "소넷" | "클로드소넷" | "claudesonnet" => "sonnet",
        "오푸스" | "클로드오푸스" | "claudeopus" => "opus",
        "기본값" | "default" => "default",
        _ => m,
    };
    let mut model = id.to_owned();
    if id.starts_with("gpt") && id.as_bytes().get(3).is_some_and(u8::is_ascii_digit) {
        model.insert(3, '-');
    }
    for suffix in ["mini", "nano", "codex", "sol", "luna", "astra", "terra"] {
        if let Some(base) = model.strip_suffix(suffix) {
            if base.ends_with(|c: char| c.is_ascii_digit()) {
                model = format!("{base}-{suffix}");
                break;
            }
        }
    }
    (model == "default" || provider(&model).is_some()).then_some(Action::Model { model })
}

#[test]
fn switch_phrases() {
    for (s, id) in [
        ("gpt5.4mini로바꿔줘", "gpt-5.4-mini"),
        ("모델을소넷으로전환해줘", "sonnet"),
        ("클로드하이쿠로변경해줘", "haiku"),
    ] {
        assert_eq!(local(s), Some(Action::Model { model: id.into() }));
    }
    assert!(local("gpt-5.4에대해알려줘").is_none());
    assert!(provider("gpt-5;pwd").is_none());
}
