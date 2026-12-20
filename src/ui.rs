use std::{
    ffi::{c_char, c_void, CStr, CString},
    path::Path,
};
use unicode_segmentation::UnicodeSegmentation;

extern "C" {
    fn ui_open(file: *const c_char, size: i32, width: *mut i32, height: *mut i32) -> *const c_char;
    fn ui_close();
    fn ui_event(out: *mut c_char, capacity: i32, timeout: i32) -> i32;
    fn ui_rect(x: i32, y: i32, w: i32, h: i32, color: u32);
    fn ui_text(s: *const u8, len: i32, x: i32, y: i32, color: u32, draw: bool) -> i32;
    fn ui_present();
    fn ui_image(file: *const c_char, w: *mut i32, h: *mut i32) -> *mut c_void;
    fn ui_icon(bytes: *const u8, length: usize, tint: u32) -> *mut c_void;
    fn ui_blit(texture: *mut c_void, x: i32, y: i32, w: i32, h: i32);
    fn SDL_DestroyTexture(t: *mut c_void);
    fn SDL_GetError() -> *const c_char;
    fn hangul_ic_new(keyboard: *const c_char) -> *mut c_void;
    fn hangul_ic_delete(ic: *mut c_void);
    fn hangul_ic_process(ic: *mut c_void, c: i32) -> bool;
    fn hangul_ic_backspace(ic: *mut c_void) -> bool;
    fn hangul_ic_get_preedit_string(ic: *mut c_void) -> *const u32;
    fn hangul_ic_get_commit_string(ic: *mut c_void) -> *const u32;
    fn hangul_ic_flush(ic: *mut c_void) -> *const u32;
}

pub struct Ime {
    ic: *mut c_void,
    pub korean: bool,
}
impl Ime {
    pub fn new() -> Self {
        let ic = unsafe { hangul_ic_new(c"2".as_ptr()) };
        assert!(!ic.is_null());
        Self { ic, korean: false }
    }
    // libhangul owns these NUL-terminated UCS-4 buffers until the next edit.
    unsafe fn read(mut p: *const u32) -> String {
        let mut s = String::new();
        while !p.is_null() && *p != 0 {
            s.push(char::from_u32(*p).unwrap_or(char::REPLACEMENT_CHARACTER));
            p = p.add(1);
        }
        s
    }
    pub fn preedit(&self) -> String {
        unsafe { Self::read(hangul_ic_get_preedit_string(self.ic)) }
    }
    pub fn flush(&mut self) -> String {
        unsafe { Self::read(hangul_ic_flush(self.ic)) }
    }
    pub fn back(&mut self) -> bool {
        unsafe { hangul_ic_backspace(self.ic) }
    }
    pub fn type_text(&mut self, s: &str) -> String {
        if !self.korean {
            return s.to_owned();
        }
        let mut out = String::new();
        for ch in s.chars() {
            if ch.is_ascii_alphabetic() && unsafe { hangul_ic_process(self.ic, ch as i32) } {
                out += &unsafe { Self::read(hangul_ic_get_commit_string(self.ic)) };
            } else {
                out += &self.flush();
                out.push(ch);
            }
        }
        out
    }
}
impl Drop for Ime {
    fn drop(&mut self) {
        unsafe { hangul_ic_delete(self.ic) }
    }
}

pub enum Event {
    Key(String),
    Text(String),
    Refresh,
}

// Textures are tied to the renderer and recreated with it after video playback.
pub struct Icon(*mut c_void);
impl Icon {
    fn load(bytes: &[u8], tint: u32) -> Result<Self, String> {
        let texture = unsafe { ui_icon(bytes.as_ptr(), bytes.len(), tint) };
        if texture.is_null() {
            return Err(unsafe { CStr::from_ptr(SDL_GetError()) }
                .to_string_lossy()
                .into());
        }
        Ok(Self(texture))
    }
    pub fn draw(&self, x: i32, y: i32, size: i32) {
        unsafe { ui_blit(self.0, x, y, size, size) }
    }
}

pub struct Icons {
    pub volume: Icon,
    pub internet: Icon,
    pub openai: Icon,
    pub claude: Icon,
    pub ram: Icon,
    pub cpu: Icon,
    pub battery: Icon,
}
impl Icons {
    fn load(tint: u32, light: bool) -> Result<Self, String> {
        Ok(Self {
            volume: Icon::load(include_bytes!("../icons/volume.png"), tint)?,
            internet: Icon::load(include_bytes!("../icons/internet.png"), tint)?,
            openai: Icon::load(
                include_bytes!("../icons/openai.png"),
                if light { 0 } else { 0xb895ff },
            )?,
            claude: Icon::load(include_bytes!("../icons/claude.png"), 0)?,
            ram: Icon::load(include_bytes!("../icons/ram.png"), tint)?,
            cpu: Icon::load(include_bytes!("../icons/cpu.png"), tint)?,
            battery: Icon::load(include_bytes!("../icons/battery.png"), tint)?,
        })
    }
}
pub struct Display {
    pub w: i32,
    pub h: i32,
    pub line: i32,
    pub bg: u32,
    pub fg: u32,
    pub bar: u32,
    pub accent: u32,
    pub muted: u32,
    pub icons: Icons,
}
impl Display {
    pub fn open(path: &Path, size: i32, light: bool) -> Result<Self, String> {
        let mut w = 0;
        let mut h = 0;
        let path = CString::new(path.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
        let err = unsafe { ui_open(path.as_ptr(), size, &mut w, &mut h) };
        if !err.is_null() {
            return Err(unsafe { CStr::from_ptr(err) }.to_string_lossy().into());
        }
        let (bg, fg, bar, accent, muted) = if light {
            (0xf9faf7, 0x182321, 0xdde6e2, 0x006653, 0x435b57)
        } else {
            (0x000000, 0xe8efeb, 0x191919, 0x7ce4bf, 0xa0b5bb)
        };
        let icons = Icons::load(fg, light).inspect_err(|_| unsafe { ui_close() })?;
        Ok(Self {
            w,
            h,
            line: size * 3 / 2,
            bg,
            fg,
            bar,
            accent,
            muted,
            icons,
        })
    }
    pub fn event(&self, ms: i32) -> Option<Event> {
        let mut out = [0; 4096];
        let kind = unsafe { ui_event(out.as_mut_ptr(), out.len() as i32, ms) };
        let s = unsafe { CStr::from_ptr(out.as_ptr()) }.to_string_lossy();
        match kind {
            1 => Some(Event::Key(s.to_ascii_lowercase())),
            2 => Some(Event::Text(s.into())),
            3 => Some(Event::Refresh),
            _ => None,
        }
    }
    pub fn rect(&self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        unsafe { ui_rect(x, y, w, h, color) }
    }
    pub fn text(&self, x: i32, y: i32, s: &str, color: u32) -> i32 {
        unsafe { ui_text(s.as_ptr(), s.len() as i32, x, y, color, true) }
    }
    pub fn width(&self, s: &str) -> i32 {
        unsafe { ui_text(s.as_ptr(), s.len() as i32, 0, 0, 0, false) }
    }
    pub fn wrap<'a>(&self, s: &'a str, w: i32) -> Vec<&'a str> {
        let mut rows = vec![];
        for mut line in s.split('\n') {
            while !line.is_empty() {
                let mut n = 0;
                let mut width = 0;
                for g in line.graphemes(true) {
                    width += self.width(g);
                    if width > w && n > 0 {
                        break;
                    }
                    n += g.len();
                }
                if n == line.len() {
                    break;
                }
                rows.push(&line[..n]);
                line = &line[n..];
            }
            rows.push(line);
        }
        rows
    }
    pub fn present(&self) {
        unsafe { ui_present() }
    }
}
impl Drop for Display {
    fn drop(&mut self) {
        unsafe { ui_close() }
    }
}

pub struct Image {
    texture: *mut c_void,
    w: i32,
    h: i32,
}
impl Image {
    pub fn load(p: &Path) -> Result<Self, String> {
        let path = CString::new(p.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
        let (mut w, mut h) = (0, 0);
        let texture = unsafe { ui_image(path.as_ptr(), &mut w, &mut h) };
        if texture.is_null() {
            return Err(unsafe { CStr::from_ptr(SDL_GetError()) }
                .to_string_lossy()
                .into());
        }
        Ok(Self { texture, w, h })
    }
    pub fn size(&self, w: i32, h: i32, full: bool) -> (i32, i32) {
        let ratio = (w as f64 / self.w as f64).min(h as f64 / self.h as f64);
        let ratio = if full { ratio } else { ratio.min(1.) };
        (
            ((self.w as f64 * ratio) as i32).max(1),
            ((self.h as f64 * ratio) as i32).max(1),
        )
    }
    pub fn draw(&self, x: i32, y: i32, w: i32, h: i32) {
        unsafe { ui_blit(self.texture, x, y, w, h) }
    }
}
impl Drop for Image {
    fn drop(&mut self) {
        unsafe { SDL_DestroyTexture(self.texture) }
    }
}

#[test]
fn korean() {
    let mut i = Ime::new();
    i.korean = true;
    assert_eq!(i.type_text("gksrmf") + &i.flush(), "한글");
    i.type_text("rk");
    assert!(i.back());
    assert_eq!(i.preedit(), "ㄱ");
}
