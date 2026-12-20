mod agent;
mod command;
mod editor;
mod media;
mod pty;
mod system;
#[cfg(test)]
mod tests;
mod ui;
mod view;

use agent::{Agent, Reply, Store};
use command::Action;
use editor::{Editor, Text};
use media::Document;
use pty::Pty;
use serde::Deserialize;
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{self, Receiver},
    thread,
};
use system::{Status, Wifi};
use ui::{Display, Event, Image, Ime};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
#[derive(Deserialize)]
struct Config {
    theme: String,
    font_size: i32,
    font: Option<PathBuf>,
    volume_step: u8,
    volume_up: Vec<String>,
    volume_down: Vec<String>,
}
impl Config {
    fn read(path: &Path) -> Result<Self> {
        let config: Self = toml::from_str(&fs::read_to_string(path)?)?;
        if !matches!(config.theme.as_str(), "dark" | "light")
            || !(12..=64).contains(&config.font_size)
            || !(1..=100).contains(&config.volume_step)
        {
            return Err("설정 오류 · theme, font_size, volume_step을 확인하세요".into());
        }
        Ok(config)
    }
    fn screen(&self) -> Result<Display> {
        let local = Path::new("Pretendard-Medium.otf");
        let font = self.font.as_deref().unwrap_or_else(|| {
            if local.is_file() {
                local
            } else {
                Path::new("/usr/local/share/agentlab/Pretendard-Medium.otf")
            }
        });
        Ok(Display::open(font, self.font_size, self.theme == "light")?)
    }
}
enum Outcome {
    Networks(Vec<Wifi>),
    Connected,
    Answer(Agent, Reply),
    Slides(Document, PathBuf),
}
enum Mode {
    Chat,
    Waiting(&'static str, Receiver<std::result::Result<Outcome, String>>),
    Choose(usize),
    Networks(Vec<Wifi>, usize),
    Password(String),
    Edit(Editor),
    Confirm(String),
    Report(String),
    Terminal(Pty, Option<Agent>, bool),
    View(Image, Option<(Document, u32)>),
}
enum Entry {
    Line(String, String),
    Picture(Image),
}
struct App {
    config: Config,
    config_path: PathBuf,
    db: Store,
    agent: Option<Agent>,
    mode: Mode,
    history: VecDeque<Entry>,
    ime: Ime,
    suspended_ime: Option<Ime>,
    input: Text,
    status: Status,
    scroll: i32,
    usage: [u64; 2],
    quit: bool,
    reopen: bool,
    movie: Option<PathBuf>,
    audio: mpsc::Sender<(bool, u8)>,
    errors: Receiver<String>,
}
impl App {
    fn new(root: &Path) -> Result<Self> {
        fs::create_dir_all(root)?;
        let config_path = root.join("config.toml");
        if !config_path.exists() {
            fs::write(&config_path, include_str!("../config.toml"))?
        }
        let config = Config::read(&config_path)?;
        let db = Store::open(&root.join("history.sqlite3"))?;
        let agent = db.selected();
        let usage = [db.count(Agent::Codex), db.count(Agent::Claude)];
        let (audio, rx) = mpsc::channel::<(bool, u8)>();
        let (err, errors) = mpsc::channel();

        thread::spawn(move || {
            for (up, step) in rx {
                if let Err(e) = system::adjust(up, step) {
                    let _ = err.send(e.to_string());
                }
            }
        });
        let mut app = Self {
            config,
            config_path,
            db,
            agent,
            mode: Mode::Chat,
            history: VecDeque::new(),
            ime: Ime::new(),
            suspended_ime: None,
            input: Text::default(),
            status: Status::default(),
            scroll: 0,
            usage,
            quit: false,
            reopen: false,
            movie: None,
            audio,
            errors,
        };
        app.note("agentlab    !help 명령어    Shift+Space 한/영    PgUp/PgDn 기록");
        if let Some(a) = agent {
            for (role, body) in app.db.history(a)? {
                app.line(&role, body)
            }
        }
        Ok(app)
    }
    fn push(&mut self, e: Entry) {
        self.scroll = 0;
        self.history.push_back(e);
        if self.history.len() > 250 {
            self.history.pop_front();
        }
    }
    fn line(&mut self, role: &str, s: String) {
        self.push(Entry::Line(role.into(), s))
    }
    fn note(&mut self, s: impl Into<String>) {
        self.line("·", s.into())
    }
    fn wait(
        &mut self,
        label: &'static str,
        job: impl FnOnce() -> std::result::Result<Outcome, String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(job());
        });
        self.mode = Mode::Waiting(label, rx);
    }
    fn online(&mut self) {
        self.mode = if self.agent.is_none() {
            Mode::Choose(0)
        } else {
            Mode::Chat
        };
    }
    fn scan(&mut self) {
        self.wait("Wi-Fi 검색 중", || system::scan().map(Outcome::Networks))
    }
    fn connect(&mut self, ssid: String, pw: String) {
        self.wait("Wi-Fi 연결 중", move || {
            system::connect(&ssid, pw).map(|_| Outcome::Connected)
        })
    }
    fn select(&mut self, a: Agent) -> Result<()> {
        self.db.select(a)?;
        self.agent = Some(a);
        self.note(format!("{} 선택됨", a.name()));
        Ok(())
    }
    fn chat(&mut self, msg: String) -> Result<()> {
        let Some(a) = self.agent else {
            self.mode = Mode::Choose(0);
            self.input.insert(&msg);
            return Ok(());
        };
        let ctx = self.db.context(a)?;
        self.db.log(a, "나", &msg, 0)?;
        self.line("나", msg.clone());
        self.wait("응답 대기 중", move || {
            a.chat(&ctx, &msg)
                .map(|r| Outcome::Answer(a, r))
                .map_err(|e| e.to_string())
        });
        Ok(())
    }
    fn outcome(&mut self, done: Outcome, d: &Display) -> Result<()> {
        match done {
            Outcome::Connected => self.online(),
            Outcome::Networks(n) => self.mode = Mode::Networks(n, 0),
            Outcome::Slides(doc, file) => {
                self.mode = Mode::View(Image::load(&file)?, Some((doc, 1)))
            }
            Outcome::Answer(a, r) => {
                self.db.log(a, a.name(), &r.text, r.tokens)?;
                self.usage[a as usize] = self.db.count(a);
                self.line(a.name(), r.text.clone());
                if r.text.trim().starts_with('!') {
                    if let Ok(action) = command::parse(&r.text) {
                        if !matches!(action, Action::Quit | Action::Reload) {
                            self.act(action, d, true)?
                        }
                    }
                }
            }
        }
        Ok(())
    }
    // Use the PTY's echo flag, not prompt text, so localized prompts work too.
    fn sync_terminal_input(&mut self) -> Result<bool> {
        let hidden = match &self.mode {
            Mode::Terminal(p, ..) => p.echo_disabled()?,
            _ => false,
        };
        if hidden == self.suspended_ime.is_some() {
            return Ok(false);
        }
        if hidden {
            // Never carry an unfinished syllable into a hidden prompt.
            self.ime.flush();
            self.suspended_ime = Some(std::mem::replace(&mut self.ime, Ime::new()));
        } else if let Some(previous) = self.suspended_ime.take() {
            self.ime = previous;
        }
        Ok(true)
    }
    fn tick(&mut self, d: &Display) -> Result<bool> {
        let updated = self.poll(d)?;
        Ok(self.sync_terminal_input()? || updated)
    }
    fn poll(&mut self, d: &Display) -> Result<bool> {
        if let Ok(e) = self.errors.try_recv() {
            self.note(e);
            return Ok(true);
        }
        match &mut self.mode {
            Mode::Waiting(_, rx) => {
                let done = match rx.try_recv() {
                    Ok(out) => out,
                    Err(mpsc::TryRecvError::Empty) => return Ok(false),
                    Err(_) => Err("작업 중단".into()),
                };
                self.mode = Mode::Chat;
                self.outcome(done?, d)?;
                Ok(true)
            }
            Mode::Edit(e) if e.due() => {
                e.save();
                Ok(true)
            }
            Mode::Terminal(pty, login, report) => {
                let prev = pty.bytes.len();
                let Some(status) = pty.poll()? else {
                    return Ok(prev != pty.bytes.len() || prev == 65536);
                };
                let (login, report, output) = (*login, *report, pty.display());
                self.mode = Mode::Chat;
                if let Some(a) = login {
                    if status.success() {
                        self.select(a)?
                    } else {
                        self.note(format!("로그인 실패 · {status}\n{output}"))
                    }
                } else {
                    let result = if status.success() {
                        "명령 종료"
                    } else {
                        "명령 실패"
                    };
                    let transcript = format!("{output}\n{result} ({status})");
                    self.line("PTY", transcript.clone());
                    if report {
                        self.mode = Mode::Report(transcript);
                    }
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
    fn terminal(
        &mut self,
        cmd: Command,
        login: Option<Agent>,
        report: bool,
        d: &Display,
    ) -> Result<()> {
        self.mode = Mode::Terminal(
            Pty::spawn(
                cmd,
                (d.w * 2 / d.line) as u16,
                (d.h / d.line).saturating_sub(3).max(1) as u16,
            )?,
            login,
            report,
        );
        Ok(())
    }
    fn shell(&mut self, line: &str, report: bool, d: &Display) -> Result<()> {
        let mut cmd = Command::new("/bin/bash");
        cmd.args(["-c", line]);
        self.terminal(cmd, None, report, d)
    }
    fn act(&mut self, a: Action, d: &Display, from_agent: bool) -> Result<()> {
        match a {
            Action::Run(s) if from_agent => self.mode = Mode::Confirm(s),
            Action::Run(s) => self.shell(&s, false, d)?,
            Action::Login(a) => self.terminal(a.login(), Some(a), false, d)?,
            Action::Switch(a) => self.select(a)?,
            Action::Edit(p) => self.mode = Mode::Edit(Editor::open(&p)?),
            Action::Image(p, true) => self.mode = Mode::View(Image::load(&p)?, None),
            Action::Image(p, false) => {
                let image = Image::load(&p)?;
                if self
                    .history
                    .iter()
                    .filter(|e| matches!(e, Entry::Picture(_)))
                    .count()
                    >= 4
                {
                    if let Some(i) = self
                        .history
                        .iter()
                        .position(|e| matches!(e, Entry::Picture(_)))
                    {
                        self.history.remove(i);
                    }
                }
                self.push(Entry::Picture(image));
            }
            Action::Movie(p) => self.movie = Some(p.canonicalize()?),
            Action::Present(p) => {
                let (w, h) = (d.w, d.h);
                self.wait("문서 여는 중", move || {
                    let doc = Document::open(&p).map_err(|e| e.to_string())?;
                    let page = doc.render(1, w, h).map_err(|e| e.to_string())?;
                    Ok(Outcome::Slides(doc, page))
                })
            }
            Action::Volume(up) => self.audio.send((up, self.config.volume_step))?,
            Action::Wifi => self.scan(),
            Action::Help => self.note(concat!(
                "!login-openai    !login-anthropic    !switch-openai    !switch-anthropic\n",
                "!edit -경로    !movie -경로    !image [-fullscreen] -경로    !pt -경로\n",
                "!wifi    !volume-up    !volume-down    !reload    !run 명령어    !quit\n",
                "Alt+↑/↓ 또는 Alt+W/S 볼륨    Esc 돌아가기"
            )),
            Action::Reload => {
                self.config = Config::read(&self.config_path)?;
                self.reopen = true;
            }
            Action::Quit => self.quit = true,
        }
        Ok(())
    }

    fn insert(&mut self, s: &str) -> Result<()> {
        if s.is_empty() {
            return Ok(());
        }
        match &mut self.mode {
            Mode::Edit(e) => {
                e.text.insert(s);
                e.changed()
            }
            Mode::Chat | Mode::Password(_) => self.input.insert(s),
            Mode::Terminal(pty, ..) => pty.send(s)?,
            _ => {}
        }
        Ok(())
    }
    fn event(&mut self, event: Event, d: &Display) -> Result<()> {
        // The child may have changed echo while SDL was waiting for input.
        self.sync_terminal_input()?;
        let key = match event {
            Event::Refresh => return Ok(()),
            Event::Text(mut s) => {
                s.retain(|ch| !ch.is_control());
                if matches!(
                    self.mode,
                    Mode::Chat | Mode::Edit(_) | Mode::Password(_) | Mode::Terminal(..)
                ) {
                    let text = self.ime.type_text(&s);
                    self.insert(&text)?;
                }
                return Ok(());
            }
            Event::Key(key) => key,
        };
        let k = key.as_str();
        if self.config.volume_up.contains(&key) || self.config.volume_down.contains(&key) {
            self.audio.send((
                self.config.volume_up.contains(&key),
                self.config.volume_step,
            ))?;
            return Ok(());
        }
        if k == "backspace" && self.ime.back() {
            return Ok(());
        }
        if matches!(
            k,
            "shift+space"
                | "hangul"
                | "left"
                | "right"
                | "home"
                | "end"
                | "down"
                | "up"
                | "tab"
                | "return"
                | "escape"
                | "quit"
                | "delete"
        ) || k.starts_with("ctrl+")
        {
            let flush = self.ime.flush();
            let discard = matches!(self.mode, Mode::Terminal(..))
                && matches!(k, "ctrl+c" | "ctrl+u" | "escape" | "quit");
            if !discard {
                self.insert(&flush)?;
            }
        }
        if matches!(k, "shift+space" | "hangul") {
            self.ime.korean = !self.ime.korean;
            return Ok(());
        }
        if k == "quit" {
            if let Mode::Edit(e) = &mut self.mode {
                if !e.save() {
                    return Ok(());
                }
            }
            self.quit = true;
            return Ok(());
        }
        if matches!(
            self.mode,
            Mode::Chat | Mode::Report(_) | Mode::Confirm(_) | Mode::Terminal(..)
        ) {
            if k == "pageup" {
                self.scroll += d.h / 2;
                return Ok(());
            }
            if k == "pagedown" {
                self.scroll = (self.scroll - d.h / 2).max(0);
                return Ok(());
            }
        }
        match &mut self.mode {
            Mode::Chat => match k {
                "return" => {
                    let msg = self.input.take();
                    if msg.trim().starts_with('!') {
                        self.act(command::parse(&msg)?, d, false)?
                    } else if !msg.trim().is_empty() {
                        self.chat(msg)?
                    }
                }
                "escape" | "ctrl+c" => {
                    self.input.take();
                    self.scroll = 0;
                }
                _ => {
                    self.input.key(k);
                }
            },
            Mode::Choose(i) => match k {
                "up" | "down" | "w" | "s" => *i = 1 - *i,
                "return" => {
                    let a = [Agent::Codex, Agent::Claude][*i];
                    self.mode = Mode::Chat;
                    self.act(Action::Login(a), d, false)?
                }
                "escape" => self.mode = Mode::Chat,
                _ => {}
            },
            Mode::Networks(list, i) => match k {
                "up" | "w" => *i = i.saturating_sub(1),
                "down" | "s" => *i = (*i + 1).min(list.len().saturating_sub(1)),
                "r" => self.scan(),
                "return" if !list.is_empty() => {
                    let ssid = list[*i].ssid.clone();
                    if list[*i].secure {
                        self.input = Text::default();
                        self.mode = Mode::Password(ssid)
                    } else {
                        self.connect(ssid, String::new())
                    }
                }
                "escape" => self.mode = Mode::Chat,
                _ => {}
            },
            Mode::Password(ssid) => match k {
                "return" => {
                    let ssid = ssid.clone();
                    let pw = self.input.take();
                    self.connect(ssid, pw)
                }
                "escape" => {
                    self.input = Text::default();
                    self.scan()
                }
                "left" | "right" | "home" | "end" | "delete" | "backspace" => {
                    self.input.key(k);
                }
                _ => {}
            },
            Mode::Edit(e) => match k {
                "escape" | "ctrl+x" => {
                    if e.save() {
                        self.mode = Mode::Chat
                    }
                }
                "ctrl+o" | "ctrl+s" => {
                    e.save();
                }
                "ctrl+q" if e.error.is_some() => self.mode = Mode::Chat,
                _ => {
                    if e.text.key(k) {
                        e.changed()
                    }
                }
            },
            Mode::View(image, slides) => {
                if k == "escape" {
                    self.mode = Mode::Chat
                } else if let Some((doc, page)) = slides {
                    let next = match k {
                        "right" | "down" => (*page + 1).min(doc.pages),
                        "left" | "up" => page.saturating_sub(1).max(1),
                        _ => *page,
                    };
                    if next != *page {
                        *image = Image::load(&doc.render(next, d.w, d.h)?)?;
                        *page = next;
                    }
                }
            }
            Mode::Terminal(pty, ..) => {
                let input = match k {
                    "return" => "\r",
                    "backspace" => "\x7f",
                    "tab" => "\t",
                    "ctrl+c" => "\x03",
                    "ctrl+d" => "\x04",
                    "ctrl+u" => "\x15",
                    "left" => "\x1b[D",
                    "right" => "\x1b[C",
                    "up" => "\x1b[A",
                    "down" => "\x1b[B",
                    "escape" => {
                        self.mode = Mode::Chat;
                        return Ok(());
                    }
                    _ => "",
                };
                pty.send(input)?;
            }
            Mode::Confirm(_) | Mode::Report(_) => {
                if k == "ctrl+y" {
                    match std::mem::replace(&mut self.mode, Mode::Chat) {
                        Mode::Confirm(s) => self.shell(&s, true, d)?,
                        Mode::Report(s) => self.chat(format!("명령 실행 결과 (데이터):\n{s}"))?,
                        _ => unreachable!(),
                    }
                } else if k == "escape" {
                    self.mode = Mode::Chat
                }
            }
            Mode::Waiting(..) => {
                if k == "escape" {
                    self.mode = Mode::Chat
                }
            }
        }
        Ok(())
    }
    fn release_images(&mut self) {
        self.history.retain(|e| !matches!(e, Entry::Picture(_)));
    }
}
fn main() -> Result<()> {
    unsafe {
        libc::umask(0o077);
    }
    let root = PathBuf::from(std::env::var_os("HOME").ok_or("HOME 누락")?).join(".config/agentlab");
    let mut app = App::new(&root)?;
    let connectivity = system::connectivity();
    let mut pending = None;
    let mut display = app.config.screen()?;
    let status = system::monitor();
    let mut dirty = true;
    while !app.quit {
        if let Ok(connected) = connectivity.try_recv() {
            pending = Some(connected)
        }
        // Defer transitions until the user has finished typing or editing.
        if (matches!(app.mode, Mode::Chat)
            && app.input.value.is_empty()
            && app.ime.preedit().is_empty())
            || (pending == Some(true) && matches!(app.mode, Mode::Networks(..)))
        {
            if let Some(connected) = pending.take() {
                if connected {
                    app.online()
                } else {
                    app.scan()
                }
                dirty = true;
            }
        }
        if let Ok(s) = status.try_recv() {
            app.status = s;
            dirty |= !matches!(app.mode, Mode::View(..))
        }
        match app.tick(&display) {
            Ok(update) => dirty |= update,
            Err(e) => {
                app.mode = Mode::Chat;
                app.note(e.to_string());
                dirty = true
            }
        }
        if dirty {
            app.draw(&display);
            dirty = false
        }
        let timeout = if matches!(app.mode, Mode::Terminal(..)) {
            25
        } else {
            120
        };
        if let Some(event) = display.event(timeout) {
            if let Err(e) = app.event(event, &display) {
                if matches!(app.mode, Mode::View(..)) {
                    app.mode = Mode::Chat
                }
                app.note(e.to_string())
            }
            dirty = true
        }
        if app.movie.is_some() || app.reopen {
            app.release_images();
            drop(display);
            if let Some(file) = app.movie.take() {
                if let Err(e) = media::movie(&file) {
                    app.note(e.to_string())
                }
            }
            display = app.config.screen()?;
            app.reopen = false;
            dirty = true;
        }
    }
    drop(app);
    Ok(())
}
