use crate::Report;
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
    process::Command,
};

fn protected(path: &Path) -> bool {
    path.components().any(|c| {
        let name = c.as_os_str().to_string_lossy().to_lowercase();
        matches!(
            name.as_str(),
            ".." | ".config"
                | ".ssh"
                | ".gnupg"
                | ".claude"
                | ".codex"
                | ".aws"
                | ".local"
                | ".env"
                | ".git"
                | ".bashrc"
                | ".profile"
                | "aterm"
                | "agentlab"
                | "agentlab.service"
        ) || name.starts_with(".env.")
    }) || path.starts_with("/etc")
        || path.starts_with("/usr/local")
        || path.starts_with("/proc")
        || path.starts_with("/sys")
        || path.starts_with("/dev")
}

pub fn sensitive_file(path: &Path) -> bool {
    if protected(path) {
        return true;
    }
    match path.canonicalize() {
        Ok(real) => {
            protected(&real) || fs::metadata(real).is_ok_and(|m| m.is_file() && m.nlink() > 1)
        }
        Err(_) => {
            path.is_symlink()
                || path
                    .ancestors()
                    .skip(1)
                    .find_map(|p| p.canonicalize().ok())
                    .is_some_and(|p| protected(&p))
        }
    }
}

pub struct Routine {
    pub cmd: Command,
    pub report: Report,
}

// Run a single known program directly. Never pass auto-approved input to a shell.
pub fn plan(line: &str, home: &Path) -> Option<Routine> {
    if line.contains([
        ';', '|', '&', '>', '<', '$', '\x60', '*', '?', '[', ']', '\n', '\r',
    ]) {
        return None;
    }
    let args = shlex::split(line)?;
    let args = if args.first()?.as_str() == "sudo" {
        &args[1..]
    } else {
        &args[..]
    };
    let (program, args) = args.split_first()?;
    let program = program
        .strip_prefix("/usr/bin/")
        .or_else(|| program.strip_prefix("/bin/"))
        .unwrap_or(program);
    let mut cmd = Command::new(format!("/usr/bin/{program}"));
    cmd.current_dir(home);
    let (flags, min, max, report) = match program {
        "pwd" | "whoami" | "id" | "date" | "uptime" | "nproc" | "arch" | "hostname" => {
            ("", 0, 0, Report::Automatic)
        }
        "uname" => ("asnrvmpio", 0, 0, Report::Automatic),
        "free" => ("hmgkt", 0, 0, Report::Automatic),
        "df" => ("hHTi", 0, 1, Report::Automatic),
        "ls" => ("lhtrS1dF", 0, 1, Report::Automatic),
        "du" => ("sh", 1, 1, Report::Automatic),
        "stat" => ("", 1, 1, Report::Automatic),
        "wc" => ("clwm", 1, 1, Report::Automatic),
        "cat" | "head" | "tail" => ("", 1, 1, Report::Ask),
        "mkdir" => ("p", 1, 1, Report::None),
        "touch" => ("", 1, 1, Report::None),
        "cp" | "mv" => ("n", 2, 2, Report::None),
        _ => return None,
    };
    let mut paths: Vec<PathBuf> = vec![];
    let transfer = matches!(program, "cp" | "mv");
    if program == "du"
        && !args
            .iter()
            .any(|arg| arg.starts_with('-') && arg.contains('s'))
    {
        return None;
    }
    for arg in args {
        if arg == "--" {
            continue;
        }
        if let Some(opts) = arg.strip_prefix('-') {
            if opts.is_empty() || !opts.chars().all(|c| flags.contains(c)) {
                return None;
            }
            if !transfer {
                cmd.arg(arg);
            }
            continue;
        }
        if program == "df" && arg == "/" {
            paths.push("/".into());
            continue;
        }
        let path = Path::new(arg);
        let mut path = home.join(path.strip_prefix("~").unwrap_or(path));
        if transfer && paths.len() == 1 && path.is_dir() {
            path.push(paths.first()?.file_name()?);
        }
        let relative = path.strip_prefix(home).ok()?;
        if protected(relative)
            || relative.components().any(|c| {
                !matches!(c, Component::Normal(_) | Component::CurDir)
                    || c.as_os_str().as_encoded_bytes().starts_with(b".")
            })
        {
            return None;
        }
        if !matches!(report, Report::Automatic) && relative.file_name().is_none() {
            return None;
        }
        for p in path.ancestors().take_while(|p| *p != home) {
            if p.is_symlink() {
                return None;
            }
        }
        if let Ok(m) = fs::metadata(&path) {
            if !(m.is_dir() || m.is_file() && m.nlink() == 1) {
                return None;
            }
            if transfer && (!m.is_file() || !paths.is_empty()) {
                return None;
            }
        }
        paths.push(path);
    }
    if !(min..=max).contains(&paths.len()) {
        return None;
    }
    if transfer {
        cmd.args(["--update=none", "-T"]);
    }
    if !paths.is_empty() {
        cmd.arg("--").args(paths);
    }
    Some(Routine { cmd, report })
}

#[test]
fn ordinary_operations_are_scoped() {
    let home = tempfile::tempdir().unwrap();
    let run = |line| plan(line, home.path());
    let mut job = run("sudo mkdir -p '내 문서'").unwrap();
    assert_eq!(job.cmd.get_program(), "/usr/bin/mkdir");
    assert!(job.cmd.status().unwrap().success());
    assert!(run("touch '내 문서/메모'")
        .unwrap()
        .cmd
        .status()
        .unwrap()
        .success());
    assert!(run("cp '내 문서/메모' copy")
        .unwrap()
        .cmd
        .status()
        .unwrap()
        .success());
    assert!(matches!(run("head copy").unwrap().report, Report::Ask));
    assert!(run("mkdir new").unwrap().cmd.status().unwrap().success());
    assert!(run("cp copy new/").unwrap().cmd.status().unwrap().success());
    assert!(home.path().join("new/copy").is_file());
    assert!(run("mv copy '내 문서/메모'").is_none());
    std::os::unix::fs::symlink("/etc", home.path().join("link")).unwrap();
    for line in ["ls -lh ~", "df -h /", "free -h", "date", "uname -a"] {
        assert!(matches!(run(line).unwrap().report, Report::Automatic));
    }
    for line in [
        "touch link/file",
        "ls ~/.config/agentlab",
        "touch ../x",
        "ls /etc",
        "cat ~/.config/agentlab/config.toml",
        "du ~",
        "mv ~ foo",
        "sudo apt install gnome",
        "bash -c id",
        "date -s now",
        "ls; id",
        "pwd | bash",
        "rm foo",
        "touch .bashrc",
        "ls ./aterm",
        "ls -la",
        "cp a /tmp/b",
    ] {
        assert!(run(line).is_none(), "{line}");
    }
}
