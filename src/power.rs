use std::process::Command;

// Only the user's complete input can request power control. Never deserialize it
// from an agent response, an earlier message or command output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Power {
    Reboot,
    Shutdown,
}

impl Power {
    pub fn parse(input: &str) -> Option<Self> {
        let input = input.trim();
        if input.chars().any(char::is_control) {
            return None;
        }
        let text = input.to_ascii_lowercase();
        match text.as_str() {
            "!reboot"
            | "reboot"
            | "sudo reboot"
            | "systemctl reboot"
            | "sudo systemctl reboot"
            | "restart computer"
            | "restart the computer"
            | "reboot now" => return Some(Self::Reboot),
            "!shutdown" | "shutdown" | "poweroff" | "systemctl poweroff" => {
                return Some(Self::Shutdown)
            }
            _ => {}
        }

        let compact = text.replace(' ', "");
        let mut phrase = compact.trim_end_matches(['.', '!']);
        let mut device = false;
        for _ in 0..3 {
            if let Some(rest) = ["지금바로", "지금", "바로", "제발", "좀"]
                .iter()
                .find_map(|s| phrase.strip_prefix(s))
            {
                phrase = rest;
            } else if !device {
                let Some(rest) = [
                    "가상머신",
                    "컴퓨터",
                    "시스템",
                    "데비안",
                    "debian",
                    "게스트",
                    "pc",
                    "vm",
                    "기기",
                ]
                .iter()
                .find_map(|s| phrase.strip_prefix(s)) else {
                    break;
                };
                device = true;
                phrase = rest.strip_prefix(['을', '를']).unwrap_or(rest);
            } else {
                break;
            }
        }
        for verb in [
            "재부팅",
            "다시시작",
            "재시작",
            "리부팅",
            "리붓",
            "리부트",
            "reboot",
        ] {
            if !device && matches!(verb, "다시시작" | "재시작") {
                continue;
            }
            if let Some(rest) = phrase.strip_prefix(verb) {
                let rest = rest.strip_prefix('을').unwrap_or(rest);
                let rest = rest.strip_prefix('좀').unwrap_or(rest);
                return matches!(
                    rest,
                    "" | "해"
                        | "해줘"
                        | "해줘요"
                        | "해주세요"
                        | "해라"
                        | "하자"
                        | "해봐"
                        | "시켜"
                        | "시켜줘"
                        | "시켜주세요"
                        | "부탁해"
                        | "부탁합니다"
                )
                .then_some(Self::Reboot);
            }
        }
        match phrase {
            "껐다켜줘" | "껐다가켜줘" | "껐다다시켜줘" | "껐다가다시켜줘" if device => {
                Some(Self::Reboot)
            }
            "전원종료" | "전원꺼" | "전원꺼줘" | "전원을꺼줘" | "전원을꺼주세요" => {
                Some(Self::Shutdown)
            }
            "꺼" | "꺼줘" | "꺼주세요" | "종료" | "종료해" | "종료해줘" | "종료해주세요"
                if device =>
            {
                Some(Self::Shutdown)
            }
            _ => None,
        }
    }

    pub fn command(self) -> Command {
        let mut cmd = Command::new("/usr/bin/systemctl");
        cmd.args([
            "--no-ask-password",
            match self {
                Self::Reboot => "reboot",
                Self::Shutdown => "poweroff",
            },
        ]);
        cmd
    }
}

#[test]
fn direct_power_requests_only() {
    for request in [
        "재부팅",
        "지금 재부팅해 줘",
        "재부팅 좀 해",
        "재부팅 시켜줘",
        "가상 머신을 다시 시작해 주세요.",
        "컴퓨터를 재시작해",
        "VM 재부팅해줘",
        "데비안 재부팅",
        "reboot",
        "!reboot",
        "sudo reboot",
        "systemctl reboot",
    ] {
        assert_eq!(Power::parse(request), Some(Power::Reboot), "{request}");
    }
    for request in [
        "!shutdown",
        "컴퓨터 꺼줘",
        "시스템 종료해 줘",
        "전원을 꺼 줘",
    ] {
        assert_eq!(Power::parse(request), Some(Power::Shutdown), "{request}");
    }
    for input in [
        "재부팅해 줘?",
        "재부팅이 안 돼",
        "재부팅 거부하지 마",
        "재부팅하지 마",
        "재부팅하는 법",
        "재부팅 전에 업데이트해줘",
        "앱 종료해줘",
        "종료",
        "reboot; id",
        "!reboot later",
        "!shutdown later",
        "호스트 재부팅",
        "재부팅\n하지마",
    ] {
        assert_eq!(Power::parse(input), None, "{input}");
    }
    for (request, verb) in [(Power::Reboot, "reboot"), (Power::Shutdown, "poweroff")] {
        let cmd = request.command();
        assert_eq!(cmd.get_program(), "/usr/bin/systemctl");
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            ["--no-ask-password", verb]
        );
    }
}
