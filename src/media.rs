use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::TempDir;

fn run(c: &mut Command) -> io::Result<String> {
    let o = c.output()?;
    if !o.status.success() {
        return Err(io::Error::other(format!(
            "{}: {}",
            c.get_program().to_string_lossy(),
            String::from_utf8_lossy(&o.stderr)
        )));
    }
    Ok(String::from_utf8_lossy(&o.stdout).into())
}

pub struct Document {
    dir: TempDir,
    pdf: PathBuf,
    pub pages: u32,
}
impl Document {
    pub fn open(path: &Path) -> io::Result<Self> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let source = path.canonicalize()?;
        let ext = source
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let pdf = match ext.as_str() {
            "pdf" => source,
            "md" | "doc" | "docx" => {
                let input = if ext == "md" {
                    let odt = root.join("slides.odt");
                    run(Command::new("pandoc")
                        .arg("--sandbox")
                        .arg(&source)
                        .arg("-o")
                        .arg(&odt))?;
                    odt
                } else {
                    let local = root.join(format!("slides.{ext}"));
                    fs::copy(source, &local)?;
                    local
                };
                run(Command::new("libreoffice")
                    .arg("--headless")
                    .arg(format!(
                        "-env:UserInstallation=file://{}/profile",
                        root.display()
                    ))
                    .args(["--convert-to", "pdf", "--outdir"])
                    .arg(root)
                    .arg(input))?;
                root.join("slides.pdf")
            }
            _ => return Err(io::Error::other("PDF, MD, DOCX, DOC만 지원합니다")),
        };
        let count = run(Command::new("mutool")
            .arg("show")
            .arg(&pdf)
            .arg("trailer/Root/Pages/Count"))?;
        let pages = count
            .trim()
            .parse()
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(|| io::Error::other("PDF 페이지 수를 읽지 못했습니다"))?;
        Ok(Self { dir, pdf, pages })
    }
    pub fn render(&self, page: u32, w: i32, h: i32) -> io::Result<PathBuf> {
        let frame = self.dir.path().join("page.png");
        run(Command::new("mutool")
            .args([
                "draw",
                "-q",
                "-w",
                &w.to_string(),
                "-h",
                &h.to_string(),
                "-o",
            ])
            .arg(&frame)
            .arg(&self.pdf)
            .arg(page.to_string()))?;
        Ok(frame)
    }
}

// The caller releases SDL before mpv takes DRM master on the same VT.
pub fn movie(path: &Path, font_size: i32) -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let config = dir.path().join("input.conf");
    let script = dir.path().join("time.lua");
    fs::write(&config, include_str!("../mpv/input.conf"))?;
    fs::write(&script, include_str!("../mpv/time.lua"))?;
    let status = Command::new("mpv")
        .args([
            "--no-config",
            "--fullscreen",
            "--vo=drm",
            "--input-terminal=yes",
            "--no-osc",
            "--osd-level=0",
            "--really-quiet",
        ])
        .arg(format!("--input-conf={}", config.display()))
        .arg(format!("--script={}", script.display()))
        .arg(format!("--osd-font-size={font_size}"))
        .arg("--")
        .arg(path)
        .status()?;
    if !status.success() {
        return Err(io::Error::other(format!("mpv {status}")));
    }
    Ok(())
}
