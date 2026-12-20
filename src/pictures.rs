use crate::{command, routine, Action};
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
};

fn supported(path: &Path) -> bool {
    path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "png"
                | "jpg"
                | "jpeg"
                | "webp"
                | "bmp"
                | "gif"
                | "avif"
                | "tif"
                | "tiff"
                | "svg"
                | "qoi"
        )
    })
}

pub fn normalize(path: PathBuf) -> PathBuf {
    let Some(raw) = path.to_str() else {
        return path;
    };
    let name = raw.trim().trim_matches(['"', '\'', '\x60', '“', '”']);
    let name = name.strip_prefix("file://").unwrap_or(name);
    let name = name
        .strip_prefix("$HOME/")
        .map(|p| format!("~/{p}"))
        .unwrap_or_else(|| name.into());
    let path = command::resolve(name.into());
    if let Some(home) = std::env::var_os("HOME") {
        PathBuf::from(home).join(path)
    } else {
        path
    }
}

pub fn local(message: &str) -> Option<Action> {
    let s = message.trim().trim_end_matches(['.', '!', '?']);
    let full = s.contains("전체 화면") || s.contains("전체화면");
    let s = s
        .replace("전체 화면으로", "")
        .replace("전체화면으로", "")
        .replace("전체화면", "")
        .replace("전체 화면", "");
    let s = s.trim();
    let name = [
        "보여 줘",
        "보여줘",
        "보여 주세요",
        "보여주세요",
        "띄워 줘",
        "띄워줘",
        "열어 줘",
        "열어줘",
        "열어",
        "열기",
        "보여",
        "띄워",
    ]
    .iter()
    .find_map(|suffix| s.strip_suffix(suffix))?;
    let name = name
        .trim()
        .trim_end_matches(['을', '를'])
        .trim()
        .trim_end_matches("파일")
        .trim()
        .trim_matches(['"', '\'', '“', '”']);
    let name = [
        "사진 폴더에 있는 ",
        "사진 폴더의 ",
        "다운로드 폴더에 있는 ",
        "바탕화면에 있는 ",
        "이미지 ",
        "그림 ",
        "사진 ",
        "파일 ",
    ]
    .iter()
    .find_map(|prefix| name.strip_prefix(prefix))
    .unwrap_or(name);
    let name = name
        .trim()
        .trim_end_matches("터미널에")
        .trim()
        .trim_end_matches(['을', '를'])
        .trim()
        .trim_matches(['"', '\'', '“', '”']);
    if !supported(Path::new(name)) || name.contains("://") {
        return None;
    }
    Some(Action::Image {
        path: name.into(),
        fullscreen: full,
    })
}

// Search by name, never upload local pixels or follow directory symlinks.
pub fn locate(home: &Path, requested: &Path) -> Result<PathBuf, String> {
    let file = requested
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("그림 파일 이름을 알려 주세요.")?;
    let target = Path::new(file)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(file)
        .to_lowercase();
    let wanted = file.to_lowercase();
    if target.is_empty() || wanted.contains("://") {
        return Err("그림 파일 이름을 알려 주세요.".into());
    }
    let mut dirs = VecDeque::from([(home.to_path_buf(), 0)]);
    if let Some(parent) = requested
        .parent()
        .filter(|p| *p != home && p.starts_with(home) && p.is_dir() && !routine::sensitive_file(p))
    {
        dirs = VecDeque::from([(parent.to_owned(), 0)]);
    }
    let mut found = Vec::new();
    let mut rank = 0;
    let mut left = 20000;
    'search: while let Some((dir, depth)) = dirs.pop_front() {
        let Ok(items) = fs::read_dir(dir) else {
            continue;
        };
        for item in items.flatten() {
            if left == 0 {
                break 'search;
            }
            left -= 1;
            let path = item.path();
            let name = item.file_name().to_string_lossy().to_lowercase();
            if name.starts_with('.') || routine::protected(path.strip_prefix(home).unwrap_or(&path))
            {
                continue;
            }
            let Ok(kind) = item.file_type() else { continue };
            if kind.is_dir()
                && depth < 5
                && !matches!(name.as_str(), "node_modules" | "target" | "__pycache__")
            {
                if matches!(
                    name.as_str(),
                    "pictures" | "사진" | "downloads" | "다운로드" | "desktop" | "바탕화면"
                ) {
                    dirs.push_front((path, depth + 1));
                } else {
                    dirs.push_back((path, depth + 1));
                }
                continue;
            }
            if !kind.is_file() || !supported(&path) {
                continue;
            }
            let stem = Path::new(&name)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy();
            let score = if name == wanted {
                3
            } else if stem == target {
                2
            } else if !supported(requested) && stem.contains(&target) {
                1
            } else {
                continue;
            };
            if score > rank {
                found.clear();
                rank = score;
            }
            if score == rank && found.len() < 4 {
                found.push(path);
            }
        }
    }
    match found.len() {
        0 => Err("그림을 찾지 못했습니다. 파일 이름이나 폴더를 알려 주세요.".into()),
        1 => Ok(found.pop().unwrap()),
        _ => {
            let names = found
                .iter()
                .filter_map(|p| p.strip_prefix(home).ok()?.to_str())
                .filter(|n| command::prose(n))
                .collect::<Vec<_>>()
                .join(", ");
            Err(format!(
                "그림이 여러 개입니다. 폴더와 파일 이름을 함께 알려 주세요. {names}"
            ))
        }
    }
}

#[test]
fn local_files() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    fs::create_dir(home.join("사진")).unwrap();
    let file = home.join("사진/푸른 바다.JPG");
    fs::write(&file, []).unwrap();
    assert_eq!(
        local("푸른 바다.JPG를 전체 화면으로 보여 줘"),
        Some(Action::Image {
            path: "푸른 바다.JPG".into(),
            fullscreen: true
        })
    );
    for name in ["푸른 바다.jpg", "바다", "Pictures/푸른 바다.JPG"] {
        assert_eq!(locate(home, Path::new(name)).unwrap(), file);
    }
    fs::create_dir(home.join(".config")).unwrap();
    fs::write(home.join(".config/private.jpg"), []).unwrap();
    assert!(locate(home, Path::new("private.jpg")).is_err());
    fs::write(home.join("바다2.png"), []).unwrap();
    assert!(locate(home, Path::new("바다")).is_err());
}
