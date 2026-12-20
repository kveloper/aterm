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
    drop(app);
    drop(d);
    let light = Display::open(Path::new("Pretendard-Medium.otf"), 18, true)?;
    assert!(light.bg > light.bar);
    Ok(())
}
