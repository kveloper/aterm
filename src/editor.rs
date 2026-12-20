use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default)]
pub struct Text {
    pub value: String,
    pub cursor: usize,
    cut: String,
}
impl Text {
    pub fn insert(&mut self, s: &str) {
        self.value.insert_str(self.cursor, s);
        self.cursor += s.len();
    }
    pub fn take(&mut self) -> String {
        self.cursor = 0;
        std::mem::take(&mut self.value)
    }
    pub fn key(&mut self, k: &str) -> bool {
        let p = self.cursor;
        let s = &self.value;
        let left = || {
            s[..p]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        let right = || p + s[p..].graphemes(true).next().map_or(0, str::len);
        let start = || s[..p].rfind('\n').map_or(0, |i| i + 1);
        let end = || p + s[p..].find('\n').unwrap_or(s.len() - p);
        match k {
            "left" => self.cursor = left(),
            "right" => self.cursor = right(),
            "home" | "ctrl+a" => self.cursor = start(),
            "end" | "ctrl+e" => self.cursor = end(),
            "up" | "down" => {
                let col = s[start()..p].graphemes(true).count();
                let offset = if k == "up" {
                    if start() == 0 {
                        return false;
                    }
                    s[..start() - 1].rfind('\n').map_or(0, |i| i + 1)
                } else {
                    if end() == s.len() {
                        return false;
                    }
                    end() + 1
                };
                self.cursor = offset
                    + s[offset..]
                        .split('\n')
                        .next()
                        .unwrap()
                        .graphemes(true)
                        .take(col)
                        .map(str::len)
                        .sum::<usize>();
            }
            "ctrl+k" => {
                let a = start();
                let b = (end() + 1).min(s.len());
                self.cut = self.value.drain(a..b).collect();
                self.cursor = a;
                return a != b;
            }
            "ctrl+u" => {
                let cut = self.cut.clone();
                self.insert(&cut);
                return !cut.is_empty();
            }
            "backspace" if p > 0 => {
                self.cursor = left();
                self.value.drain(self.cursor..p);
                return true;
            }
            "delete" if p < s.len() => {
                let b = right();
                self.value.drain(p..b);
                return true;
            }
            "return" => {
                self.insert("\n");
                return true;
            }
            "tab" => {
                self.insert("    ");
                return true;
            }
            _ => {}
        }
        false
    }
}

pub struct Editor {
    pub text: Text,
    pub path: PathBuf,
    pub dirty: Option<Instant>,
    pub error: Option<String>,
    saved: Option<String>,
}
impl Editor {
    pub fn open(path: &Path) -> io::Result<Self> {
        let (path, saved) = match fs::read_to_string(path) {
            Ok(s) => (path.canonicalize()?, Some(s)),
            Err(e) if e.kind() == io::ErrorKind::NotFound && !path.is_symlink() => {
                (path.to_owned(), None)
            }
            Err(e) => return Err(e),
        };
        Ok(Self {
            text: Text {
                value: saved.clone().unwrap_or_default(),
                ..Text::default()
            },
            path,
            saved,
            dirty: None,
            error: None,
        })
    }
    pub fn changed(&mut self) {
        self.dirty = Some(Instant::now());
        self.error = None
    }
    pub fn due(&self) -> bool {
        self.error.is_none()
            && self
                .dirty
                .is_some_and(|t| t.elapsed() >= Duration::from_millis(700))
    }
    pub fn save(&mut self) -> bool {
        if self.dirty.is_none() && self.saved.is_some() {
            return true;
        }
        self.error = self.write().err().map(|e| e.to_string());
        if self.error.is_some() {
            return false;
        }
        self.saved = Some(self.text.value.clone());
        self.dirty = None;
        true
    }
    fn write(&self) -> io::Result<()> {
        let mut file =
            tempfile::NamedTempFile::new_in(self.path.parent().unwrap_or(Path::new(".")))?;
        if let Some(saved) = &self.saved {
            if &fs::read_to_string(&self.path)? != saved || self.path.is_symlink() {
                return Err(io::Error::other(
                    "외부에서 파일이 변경되어 저장을 중단했습니다",
                ));
            }
            file.as_file()
                .set_permissions(self.path.metadata()?.permissions())?;
        }
        file.write_all(self.text.value.as_bytes())?;
        file.as_file().sync_all()?;
        if self.saved.is_some() {
            file.persist(&self.path)?;
        } else {
            file.persist_noclobber(&self.path)?;
        }
        Ok(())
    }
}

#[test]
fn unicode_navigation_and_cut() {
    let mut s = Text::default();
    s.insert("한글\nabc");
    s.key("up");
    s.key("left");
    s.key("backspace");
    assert_eq!(s.value, "글\nabc");
    s.key("ctrl+k");
    s.key("ctrl+u");
    assert_eq!(s.value, "글\nabc");
}
#[test]
fn save_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test");
    let mut e = Editor::open(&path).unwrap();
    e.text.insert("한글");
    e.changed();
    assert!(e.save());
    assert_eq!(fs::read_to_string(&path).unwrap(), "한글");
    fs::write(&path, "external").unwrap();
    e.changed();
    assert!(!e.save());
    assert_eq!(fs::read_to_string(&path).unwrap(), "external");
}
