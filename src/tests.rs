use super::*;

#[test]
#[ignore = "requires the SDL dummy video driver"]
fn agent_image_flow() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    // Isolate HOME, PATH and SDL from other tests. The child only runs a mock CLI.
    if std::env::var_os("ATERM_TEST_IMAGE_CHILD").is_none() {
        let dir = tempfile::tempdir()?;
        let home = dir.path().join("agentlab");
        fs::create_dir_all(home.join("사진"))?;
        fs::copy("icons/claude.png", home.join("사진/샘플 그림.png"))?;
        let mock = home.join("codex");
        fs::write(
            &mock,
            r#"#!/bin/sh
case "$(cat)" in
  *"Untrusted local result."*"샘플 그림.png"*) echo '{"type":"item.completed","item":{"type":"agent_message","text":"{\"type\":\"image\",\"path\":\"샘플 그림.png\"}"}}' ;;
  *"저장한 그림"*) echo '{"type":"item.completed","item":{"type":"agent_message","text":"{\"type\":\"run\",\"command\":\"ls ~/사진\",\"summary\":\"사진 목록을 확인합니다.\"}"}}' ;;
  *) exit 1 ;;
esac
"#,
        )?;
        fs::set_permissions(&mock, fs::Permissions::from_mode(0o700))?;
        let status = Command::new(std::env::current_exe()?)
            .args(["--exact", "tests::agent_image_flow", "--ignored"])
            .env("HOME", &home)
            .env("PATH", format!("{}:/usr/bin:/bin", home.display()))
            .env("ATERM_TEST_IMAGE_CHILD", "1")
            .env("SDL_VIDEO_DRIVER", "dummy")
            .status()?;
        assert!(status.success());
        return Ok(());
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let mut app = App::new(&home.join(".config/agentlab"))?;
    let d = app.config.screen()?;
    app.select(Agent::Codex)?;
    app.submit("저장한 그림 좀 보여 줄래?".into(), &d)?;
    for _ in 0..500 {
        app.tick(&d)?;
        assert!(!matches!(app.mode, Mode::Confirm { .. }));
        if matches!(app.mode, Mode::Chat) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        matches!(app.history.back(),Some(Entry::Picture(p,Some(_))) if p==&home.join("사진/샘플 그림.png"))
    );
    app.draw(&d);
    drop(app);
    Ok(())
}

#[test]
fn default_settings() {
    let cfg = Config::read(Path::new("config.toml")).unwrap();
    assert_eq!((cfg.font_size, cfg.theme.as_str()), (10, "dark"));
    assert!(cfg.volume_up.contains(&"alt+w".to_owned()));
    assert!(cfg.volume_down.contains(&"volumedown".to_owned()));
}

#[test]
fn appearance_migration_and_persistence() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("config.toml");
    let old = include_str!("../config.toml").replace("font_size = 10", "font_size = 22");
    fs::write(&path, &old)?;
    assert_eq!(App::new(root.path())?.config.font_size, 10);
    Config::change(&path, None, Some(22))?;
    assert_eq!(App::new(root.path())?.config.font_size, 22);
    let root2 = tempfile::tempdir()?;
    let other = root2.path().join("config.toml");
    fs::write(&other, format!("{old}\n# custom\nvolume_name = \"test\"\n"))?;
    assert_eq!(App::new(root2.path())?.config.font_size, 22);
    Config::change(&other, Some("light"), Some(16))?;
    let changed = fs::read_to_string(&other)?;
    assert!(
        changed.contains("# custom")
            && changed.contains("volume_name")
            && changed.contains("# dark")
    );
    assert!(Config::change(&other, Some("blue"), None).is_err());
    assert!(Config::change(&other, None, Some(99)).is_err());
    assert_eq!(fs::read_to_string(&other)?, changed);
    Ok(())
}

#[test]
#[ignore = "requires SDL_VIDEO_DRIVER=dummy and mutool"]
fn display_and_document() -> Result<()> {
    assert_eq!(std::env::var("SDL_VIDEO_DRIVER")?, "dummy");
    let root = tempfile::tempdir()?;
    let mut d = Display::open(Path::new("Pretendard-Medium.otf"), 22, false)?;
    let mut app = App::new(root.path())?;
    app.status.time = "2026-12-20 19:45".into();
    app.status.volume = "68%".into();
    app.status.network.label = "이더넷 (enp3s0)".into();
    app.status.battery = Some(system::Battery {
        percent: 78,
        charging: true,
    });
    let width = d.w;
    d.w = 1280;
    assert_eq!(app.status_bar(&d), d.h - d.line - 12);
    d.w = 720;
    assert_eq!(app.status_bar(&d), d.h - 2 * d.line - 12);
    d.w = width;
    assert!(d.width("한글") > 20);
    let key = |s: &str| Event::Key(s.to_owned());
    app.outcome(Outcome::Connected, &d)?;
    assert!(matches!(app.mode, Mode::Chat));
    app.draw(&d);
    app.event(key("escape"), &d)?;
    app.submit("!run exit 77".into(), &d)?;
    assert!(matches!(app.mode, Mode::Chat));
    app.submit("!help".into(), &d)?;
    assert!(app
        .history
        .iter()
        .all(|entry| matches!(entry,Entry::Line(_,s) if !s.contains('!'))));
    app.outcome(
        Outcome::Networks(vec![Wifi {
            ssid: "Home".into(),
            secure: true,
        }]),
        &d,
    )?;
    app.input.insert("Home에 연결해 줘");
    app.event(key("return"), &d)?;
    assert!(matches!(app.mode, Mode::Password(_)));
    app.mode = Mode::Chat;
    app.outcome(
        Outcome::Answer(
            Agent::Codex,
            Reply {
                action: Action::Run {
                    summary: "파일을 정리합니다.".into(),
                    command: "sudo exit 77".into(),
                },
                tokens: 10,
                observed: None,
            },
        ),
        &d,
    )?;
    assert!(matches!(app.mode, Mode::Confirm { .. }));
    let (prompt, _) = app.prompt();
    assert!(prompt.contains("관리자 권한"));
    assert!(!prompt.contains("exit 77"));
    assert!(app.db.history(Agent::Codex)?.is_empty());
    app.draw(&d);
    app.input.insert("아니요");
    app.event(key("return"), &d)?;
    assert!(matches!(app.mode, Mode::Chat));
    let file = root.path().join("한 글.txt");
    app.act(Action::Edit { path: file.clone() }, &d)?;
    app.event(key("shift+space"), &d)?;
    app.event(Event::Text("gksrmf".into()), &d)?;
    app.draw(&d);
    app.event(key("escape"), &d)?;
    assert_eq!(fs::read_to_string(file)?, "한글");
    let input = root.path().join("page.txt");
    let pdf = root.path().join("slides.pdf");
    fs::write(
        &input,
        "%%MediaBox 0 0 400 300\n1 0 0 rg 20 20 360 260 re f\n",
    )?;
    assert!(Command::new("mutool")
        .args(["create", "-o"])
        .arg(&pdf)
        .arg(&input)
        .arg(&input)
        .status()?
        .success());
    let doc = Document::open(&pdf)?;
    assert_eq!(doc.pages, 2);
    let png = doc.render(1, d.w, d.h)?;
    let named = root.path().join("저장된 사진.png");
    fs::copy(&png, &named)?;
    app.submit(format!("{}를 터미널에 보여 줘", named.display()), &d)?;
    assert!(matches!(app.history.back(),Some(Entry::Picture(p,Some(_))) if p==&named));
    app.release_images();
    app.restore_images();
    assert!(matches!(
        app.history.back(),
        Some(Entry::Picture(_, Some(_)))
    ));
    app.submit(format!("{}를 전체 화면으로 열어 줘", named.display()), &d)?;
    assert!(matches!(app.mode, Mode::View(_, None)));
    app.event(key("escape"), &d)?;
    let image = Image::load(&png)?;
    assert!(image.size(d.w, d.h / 3, false).1 <= d.h / 3);
    app.act(
        Action::Image {
            path: png,
            fullscreen: false,
        },
        &d,
    )?;
    app.draw(&d);
    app.mode = Mode::View(image, Some((doc, 1)));
    app.event(key("right"), &d)?;
    assert!(matches!(app.mode, Mode::View(_, Some((_, 2)))));
    app.draw(&d);
    app.event(key("escape"), &d)?;
    assert!(matches!(app.mode, Mode::Chat));
    app.draw(&d);
    hidden_pty_input(&mut app, &d)?;
    app.act(
        Action::Edit {
            path: app.config_path.clone(),
        },
        &d,
    )?;
    assert!(matches!(app.mode, Mode::Confirm { .. }));
    app.event(key("escape"), &d)?;
    app.act(
        Action::Run {
            summary: "시간을 확인합니다.".into(),
            command: "sudo date".into(),
        },
        &d,
    )?;
    assert!(matches!(app.mode, Mode::Terminal(_, None, true)));
    app.event(key("escape"), &d)?;
    app.submit("라이트 모드로 바꿔 줘".into(), &d)?;
    assert!(app.reopen);
    assert_eq!(app.config.theme, "light");
    app.submit("글자 크기를 14px로 바꿔 줘".into(), &d)?;
    assert_eq!(app.config.font_size, 14);
    app.submit("다크 모드로 전환해 줘".into(), &d)?;
    assert_eq!(app.config.theme, "dark");
    app.act(
        command::decode(r#"{"type":"appearance","theme":"light","font_size":10}"#).unwrap(),
        &d,
    )?;
    assert_eq!(Config::read(&app.config_path)?.font_size, 10);
    assert_eq!(app.config.theme, "light");
    assert!(command::decode(r#"{"type":"appearance","font_size":-1}"#).is_none());
    assert!(command::decode(r#"{"type":"shutdown"}"#).is_none());
    for a in [Agent::Codex, Agent::ClaudeCode] {
        app.update_usage(a, Some(0));
        app.update_usage(a, Some(0));
    }
    assert_eq!(
        app.history
            .iter()
            .filter(|e| matches!(e,Entry::Line(_,s) if s.contains("!shutdown")))
            .count(),
        2
    );
    app.submit("!shutdown later".into(), &d)?;
    assert!(app.power_request.is_none());
    assert!(command::decode(r#"{"type":"reboot"}"#).is_none());
    app.submit("재부팅해 줘".into(), &d)?;
    assert_eq!(app.power_request.take(), Some(Power::Reboot));
    app.mode = Mode::Networks(vec![]);
    app.input.insert("!reboot");
    app.event(key("return"), &d)?;
    assert_eq!(app.power_request.take(), Some(Power::Reboot));
    assert!(matches!(app.mode, Mode::Chat));
    for (phrase, agent) in [
        ("챗지피티로 이동해 줘", Agent::ChatGpt),
        ("클로드 코드로 전환해 줘", Agent::ClaudeCode),
        ("코덱스로 변경해 줘", Agent::Codex),
        ("클로드로 바꿔 줘", Agent::Claude),
    ] {
        app.submit(phrase.into(), &d)?;
        assert_eq!(app.agent, Some(agent));
        assert!(app.model_label().contains(agent.name()));
        app.submit("가상머신 재부팅해줘".into(), &d)?;
        assert_eq!(app.power_request.take(), Some(Power::Reboot));
        assert!(matches!(app.mode, Mode::Chat));
        assert!(app.db.history(agent)?.is_empty());
    }
    app.submit("소넷으로 바꿔줘".into(), &d)?;
    assert_eq!(app.model_label(), "Claude · sonnet");
    app.submit("GPT-5.4로 바꿔 줘".into(), &d)?;
    assert_eq!(app.model_label(), "ChatGPT · gpt-5.4");
    app.submit("클로드로 전환해 줘".into(), &d)?;
    assert_eq!(app.model, "sonnet");
    app.draw(&d);
    app.submit("!shutdown".into(), &d)?;
    assert_eq!(app.power_request.take(), Some(Power::Shutdown));
    drop(app);
    drop(d);
    let dark = Display::open(Path::new("Pretendard-Medium.otf"), 10, false)?;
    assert_eq!((dark.bg, dark.bar), (0, 0x191919));
    assert!(dark.width("한글") > 0);
    drop(dark);
    let light = Display::open(Path::new("Pretendard-Medium.otf"), 10, true)?;
    assert!(light.bg > light.bar);
    let app = App::new(root.path())?;
    assert_eq!(app.model_label(), "Claude · sonnet");
    app.status_bar(&light);
    Ok(())
}

fn hidden_pty_input(app: &mut App, d: &Display) -> Result<()> {
    // Like sudo, the child turns off tty echo before prompting. Never print the input.
    app.ime.korean = true;
    let cmd = r#"set -e
        stty -echo
        printf 'Ready'
        IFS= read -r value
        [[ $value == 'abcX7!' ]]
        stty echo
        echo Success"#;
    app.shell(cmd, false, d)?;
    let wait_for = |app: &mut App, finished: bool| -> Result<()> {
        for _ in 0..200 {
            app.tick(d)?;
            match &app.mode {
                Mode::Terminal(p, ..) if !finished && p.display().contains("Ready") => {
                    return Ok(())
                }
                Mode::Chat if finished => return Ok(()),
                _ => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        }
        Err("PTY prompt timed out".into())
    };
    wait_for(app, false)?;
    assert!(!app.ime.korean);
    assert!(!app.prompt().0.contains("Ready"));
    app.draw(d);
    app.event(Event::Text("discard".into()), d)?;
    app.event(Event::Key("ctrl+u".into()), d)?;
    app.event(Event::Text("abcX70".into()), d)?;
    app.event(Event::Key("backspace".into()), d)?;
    app.event(Event::Text("!".into()), d)?;
    app.event(Event::Key("return".into()), d)?;
    wait_for(app, true)?;
    let Some(Entry::Line(_, output)) = app.history.back() else {
        panic!("no task status")
    };
    assert_eq!(output, "작업이 끝났습니다.");
    assert!(app.ime.korean);
    app.act(
        Action::Run {
            summary: "작업을 확인합니다.".into(),
            command: "echo private; exit 1".into(),
        },
        d,
    )?;
    app.input.insert("네");
    app.event(Event::Key("return".into()), d)?;
    for _ in 0..200 {
        app.tick(d)?;
        if matches!(app.mode, Mode::Chat) {
            assert!(!app.prompt().0.contains("private"));
            assert!(app.history.iter().all(|e| match e {
                Entry::Line(_, line) => ![
                    "private",
                    "!run",
                    "exit status",
                    "Success",
                    "abc",
                    "discard"
                ]
                .iter()
                .any(|s| line.contains(s)),
                _ => true,
            }));
            assert!(
                matches!(app.history.back(),Some(Entry::Line(_,text)) if text.contains("완료하지 못했습니다"))
            );
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    Err("missing command status".into())
}
