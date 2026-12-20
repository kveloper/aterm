use std::{
    collections::HashSet,
    fs,
    io::{self, Write},
    net::{SocketAddr, TcpStream},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

fn output(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd)
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim_end().to_owned())
}
pub fn online() -> bool {
    match output("nmcli", &["networking", "connectivity"]).as_deref() {
        Some("full") => true,
        Some("none" | "portal") => false,
        _ => [[1, 1, 1, 1], [8, 8, 8, 8]].iter().any(|ip| {
            TcpStream::connect_timeout(&SocketAddr::from((*ip, 443)), Duration::from_secs(2))
                .is_ok()
        }),
    }
}

pub fn connectivity() -> Receiver<bool> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut last = None;
        loop {
            let current = online();
            if last != Some(current) && tx.send(current).is_err() {
                break;
            }
            last = Some(current);
            thread::sleep(Duration::from_secs(15));
        }
    });
    rx
}

#[derive(Debug, PartialEq)]
pub struct Wifi {
    pub ssid: String,
    pub secure: bool,
}
fn networks(lines: &str) -> Vec<Wifi> {
    let mut seen = HashSet::new();
    lines
        .lines()
        .filter_map(|line| {
            let (ssid, auth) = line.rsplit_once(':')?;
            if ssid.is_empty() || !seen.insert(ssid) {
                return None;
            }
            Some(Wifi {
                ssid: ssid.to_owned(),
                secure: !matches!(auth, "" | "--"),
            })
        })
        .collect()
}
pub fn scan() -> Result<Vec<Wifi>, String> {
    let _ = output("nmcli", &["radio", "wifi", "on"]);
    let data = output(
        "nmcli",
        &[
            "-t",
            "--escape",
            "no",
            "-f",
            "SSID,SECURITY",
            "dev",
            "wifi",
            "list",
            "--rescan",
            "yes",
        ],
    )
    .ok_or("Wi-Fi 검색 실패 · NetworkManager와 장치를 확인하세요")?;
    Ok(networks(&data))
}
pub fn connect(ssid: &str, password: String) -> Result<(), String> {
    let mut child = Command::new("nmcli")
        .args(["--wait", "35", "--ask", "device", "wifi", "connect", ssid])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut input) = child.stdin.take() {
        if !password.is_empty() {
            let _ = writeln!(input, "{password}");
        }
    }
    drop(password);
    if child.wait().map_err(|e| e.to_string())?.success() && online() {
        Ok(())
    } else {
        Err("연결 실패 · 비밀번호 또는 인터넷 상태를 확인하세요".into())
    }
}

fn volume() -> String {
    if let Some(s) = output("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]) {
        if s.contains("MUTED") {
            return "0%".into();
        }
        if let Some(n) = s
            .split_whitespace()
            .nth(1)
            .and_then(|n| n.parse::<f32>().ok())
        {
            return format!("{:.0}%", n * 100.);
        }
    }
    output("amixer", &["get", "Master"])
        .and_then(|s| {
            s.split_whitespace()
                .find(|t| t.ends_with("%]"))
                .map(|v| v.trim_matches(['[', ']']).to_owned())
        })
        .unwrap_or("—".into())
}
pub fn adjust(up: bool, step: u8) -> io::Result<()> {
    let delta = format!("{step}%{}", if up { "+" } else { "-" });
    if output(
        "wpctl",
        &["set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", &delta],
    )
    .is_none()
        && output("amixer", &["set", "Master", &delta, "unmute"]).is_none()
    {
        return Err(io::Error::other("오디오 장치가 없습니다"));
    }
    let _ = output("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "0"]);
    let mut beep = Command::new("aplay")
        .args(["-q", "-t", "raw", "-f", "S16_LE", "-c", "1", "-r", "24000"])
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let samples: Vec<u8> = (0..1800)
        .flat_map(|i| {
            let t = i as f32 / 24000.;
            (((t * 880. * std::f32::consts::TAU).sin() * 5000. * (1. - t / 0.075)) as i16)
                .to_le_bytes()
        })
        .collect();
    beep.stdin.take().unwrap().write_all(&samples)?;
    if !beep.wait()?.success() {
        return Err(io::Error::other("비프음 재생 실패"));
    }
    Ok(())
}

fn cpu() -> Option<(u64, u64)> {
    let proc = fs::read_to_string("/proc/stat").ok()?;
    let fields: Vec<u64> = proc
        .lines()
        .next()?
        .split_whitespace()
        .skip(1)
        .take(8)
        .filter_map(|s| s.parse().ok())
        .collect();
    Some((fields.iter().sum(), fields.get(3)? + fields.get(4)?))
}
fn ram() -> Option<u64> {
    let data = fs::read_to_string("/proc/meminfo").ok()?;
    let kb = |name: &str| {
        data.lines()
            .find(|s| s.starts_with(name))?
            .split_whitespace()
            .nth(1)?
            .parse::<u64>()
            .ok()
    };
    let total = kb("MemTotal:")?;
    Some(100 - total.min(kb("MemAvailable:")?) * 100 / total.max(1))
}
#[derive(Default)]
pub struct Status {
    pub time: String,
    pub network: String,
    pub volume: String,
    pub ram: u64,
    pub cpu: u64,
}
pub fn monitor() -> Receiver<Status> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut last = cpu();
        let mut net = String::new();
        for i in 0.. {
            if i % 5 == 0 {
                net = output(
                    "nmcli",
                    &[
                        "-t",
                        "--escape",
                        "no",
                        "-f",
                        "TYPE,NAME",
                        "connection",
                        "show",
                        "--active",
                    ],
                )
                .and_then(|s| {
                    s.lines().find_map(|l| {
                        let (kind, name) = l.split_once(':')?;
                        (kind != "loopback" && kind != "bridge").then(|| name.to_owned())
                    })
                })
                .unwrap_or_else(|| "오프라인".into());
            }
            let now = cpu();
            let used = match (last, now) {
                (Some((t, idle)), Some((n, new_idle))) => {
                    100 - (new_idle.saturating_sub(idle) * 100 / n.saturating_sub(t).max(1))
                        .min(100)
                }
                _ => 0,
            };
            last = now;
            let status = Status {
                time: output("date", &["+%Y-%m-%d %H:%M"]).unwrap_or_default(),
                network: net.clone(),
                volume: volume(),
                ram: ram().unwrap_or(0),
                cpu: used,
            };
            if tx.send(status).is_err() {
                break;
            }
            thread::sleep(Duration::from_secs(1))
        }
    });
    rx
}

#[test]
fn ssid_and_security() {
    assert_eq!(
        networks("lab:5G:WPA2\nlab:5G:WPA2\npublic:\n:WPA3")
            .into_iter()
            .map(|w| (w.ssid, w.secure))
            .collect::<Vec<_>>(),
        vec![("lab:5G".into(), true), ("public".into(), false)]
    );
}
