use super::*;

#[test]
fn default_settings() {
    let cfg = Config::read(Path::new("config.toml")).unwrap();
    assert!(cfg.volume_up.contains(&"alt+w".to_owned()));
    assert!(cfg.volume_down.contains(&"volumedown".to_owned()));
}

#[test]
#[ignore = "requires SDL_VIDEO_DRIVER=dummy and mutool"]
fn display_and_document() -> Result<()> {
    assert_eq!(std::env::var("SDL_VIDEO_DRIVER")?, "dummy");
    let root = tempfile::tempdir()?;
    let d = Display::open(Path::new("Pretendard-Medium.otf"), 22, false)?;
    let mut app = App::new(root.path())?;
    assert!(d.width("한글") > 20);
    let key = |s: &str| Event::Key(s.to_owned());
    app.outcome(Outcome::Connected, &d)?;
    assert!(matches!(app.mode, Mode::Choose(0)));
    app.draw(&d);
    app.event(key("escape"), &d)?;
    app.act(Action::Run("exit 77".into()), &d, true)?;
    assert!(matches!(app.mode, Mode::Confirm(_)));
    app.draw(&d);
    app.event(key("escape"), &d)?;
    let file = root.path().join("한 글.txt");
    app.act(Action::Edit(file.clone()), &d, false)?;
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
    let image = Image::load(&png)?;
    assert!(image.size(d.w, d.h / 3, false).1 <= d.h / 3);
    app.act(Action::Image(png, false), &d, false)?;
    app.draw(&d);
    app.mode = Mode::View(image, Some((doc, 1)));
    app.event(key("right"), &d)?;
    assert!(matches!(app.mode, Mode::View(_, Some((_, 2)))));
    app.draw(&d);
    app.event(key("escape"), &d)?;
    assert!(matches!(app.mode, Mode::Chat));
    app.draw(&d);
    hidden_pty_input(&mut app, &d)?;
    drop(app);
    drop(d);
    let light = Display::open(Path::new("Pretendard-Medium.otf"), 18, true)?;
    assert!(light.bg > light.bar);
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
    app.draw(d);
    app.event(Event::Text("discard".into()), d)?;
    app.event(Event::Key("ctrl+u".into()), d)?;
    app.event(Event::Text("abcX70".into()), d)?;
    app.event(Event::Key("backspace".into()), d)?;
    app.event(Event::Text("!".into()), d)?;
    app.event(Event::Key("return".into()), d)?;
    wait_for(app, true)?;
    let Some(Entry::Line(_, output)) = app.history.back() else {
        panic!("missing PTY output")
    };
    assert!(output.contains("Success"), "English input was altered");
    assert!(!output.contains("abc"));
    assert!(!output.contains("discard"));
    assert!(app.ime.korean);
    app.shell("exit 1", true, d)?;
    for _ in 0..200 {
        app.tick(d)?;
        if let Mode::Report(result) = &app.mode {
            assert!(result.contains("명령 실패"));
            assert!(result.contains("exit status: 1"));
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    Err("missing command status".into())
}
