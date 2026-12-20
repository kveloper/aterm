use crate::agent::Agent;
use std::path::PathBuf;
#[derive(Debug, PartialEq)]
pub enum Action {
    Edit(PathBuf),
    Image(PathBuf, bool),
    Movie(PathBuf),
    Present(PathBuf),
    Run(String),
    Login(Agent),
    Switch(Agent),
    Volume(bool),
    Wifi,
    Help,
    Reload,
    Quit,
}

pub fn parse(line: &str) -> Result<Action, String> {
    use Action::*;
    let (name, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
    let rest = rest.trim();
    if name == "!image" && rest == "-fullscreen" {
        return Err("파일 경로가 필요합니다".into());
    }
    let mut full = false;
    let path = if name == "!image" && rest.starts_with("-fullscreen ") {
        full = true;
        rest["-fullscreen ".len()..].trim()
    } else {
        rest
    };
    let file = || {
        let p = path.strip_prefix('-').unwrap_or(path).trim();
        let p = p
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(p);
        if p.is_empty() {
            return Err("파일 경로가 필요합니다".to_owned());
        }
        Ok(if let Some(s) = p.strip_prefix("~/") {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(s)
        } else {
            PathBuf::from(p)
        })
    };
    if line.trim().chars().any(char::is_control) {
        return Err("한 줄씩 입력하세요".into());
    }
    Ok(match name {
        "!image" => Image(file()?, full),
        "!edit" => Edit(file()?),
        "!pt" => Present(file()?),
        "!movie" => Movie(file()?),
        "!run" if !rest.is_empty() => Run(rest.to_owned()),
        _ if !rest.is_empty() => return Err("잘못된 인수입니다".into()),
        "!login-openai" => Login(Agent::Codex),
        "!login-anthropic" => Login(Agent::Claude),
        "!switch-openai" => Switch(Agent::Codex),
        "!switch-anthropic" => Switch(Agent::Claude),
        "!volume-up" => Volume(true),
        "!volume-down" => Volume(false),
        "!wifi" => Wifi,
        "!help" => Help,
        "!reload" => Reload,
        "!quit" => Quit,
        _ => return Err("알 수 없는 명령 · !help".into()),
    })
}
#[test]
fn parse_commands() {
    assert_eq!(
        parse("!image -fullscreen -/a b.png").unwrap(),
        Action::Image("/a b.png".into(), true)
    );
    assert_eq!(
        parse("!edit -\"한 글.txt\"").unwrap(),
        Action::Edit("한 글.txt".into())
    );
    assert!(parse("!edit -").is_err());
    assert!(parse("!run whoami\nid").is_err());
    assert_eq!(
        parse("!login-anthropic").unwrap(),
        Action::Login(Agent::Claude)
    );
}
