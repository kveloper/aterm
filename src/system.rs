use std::{
    collections::HashSet,
    fs,
    io::{self, Write},
    path::Path,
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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Network {
    pub label: String,
    pub connected: bool,
}

// Default routes also cover interfaces managed by ifupdown or systemd-networkd.
// Skip loopback, reject routes and disconnected links, then prefer the lowest metric.
fn routes(v4: &str, v6: &str) -> Vec<(u64, String)> {
    let v4 = v4.lines().filter_map(|row| {
        let f: Vec<_> = row.split_whitespace().collect();
        let flags = u32::from_str_radix(f.get(3)?, 16).ok()?;
        if f.get(1)? != &"00000000" || f.get(7)? != &"00000000" || flags & 0x201 != 1 {
            return None;
        }
        Some((f[6].parse().ok()?, f[0].to_owned()))
    });
    let v6 = v6.lines().filter_map(|row| {
        let f: Vec<_> = row.split_whitespace().collect();
        let flags = u32::from_str_radix(f.get(8)?, 16).ok()?;
        if f[0] != "00000000000000000000000000000000" || f[1] != "00" || flags & 0x201 != 1 {
            return None;
        }
        Some((u64::from_str_radix(f[5], 16).ok()?, f.get(9)?.to_string()))
    });
    let mut all: Vec<_> = v4.chain(v6).filter(|(_, dev)| dev != "lo").collect();
    all.sort_by_key(|(metric, _)| *metric);
    all
}

fn connection(active: &str, defaults: &[(u64, String)], links: &[String], portal: bool) -> Network {
    let profiles: Vec<_> = active
        .lines()
        .filter_map(|s| {
            let mut parts = s.splitn(3, ':');
            let (dev, kind, name) = (parts.next()?, parts.next()?, parts.next()?);
            if dev.is_empty() || dev == "lo" || kind == "loopback" {
                return None;
            }
            Some((dev, kind, name))
        })
        .collect();
    if let Some((_, dev)) = defaults.iter().find(|(_, dev)| links.contains(dev)) {
        let profile = profiles.iter().find(|(iface, _, _)| iface == dev);
        let label = match profile {
            Some((_, _, name)) if !name.is_empty() && *name != "--" => name.to_string(),
            _ if dev.starts_with("wl") => format!("Wi-Fi ({dev})"),
            _ if dev.starts_with("en") || dev.starts_with("eth") => format!("이더넷 ({dev})"),
            _ => format!("네트워크 ({dev})"),
        };
        return Network {
            label,
            connected: !portal,
        };
    }
    // A plugged-in cable without a gateway is a local link, not internet access.
    let label = if let Some((_, _, name)) = profiles.iter().find(|(dev, kind, _)| {
        links.iter().any(|link| link == dev)
            && matches!(
                *kind,
                "ethernet" | "802-3-ethernet" | "wifi" | "802-11-wireless"
            )
    }) {
        format!("{name} · 로컬")
    } else if let Some(dev) = links
        .iter()
        .find(|dev| dev.starts_with("en") || dev.starts_with("eth"))
    {
        format!("이더넷 ({dev}) · 로컬")
    } else {
        "오프라인".to_owned()
    };
    Network {
        label,
        connected: false,
    }
}

fn network() -> Network {
    let active = output(
        "nmcli",
        &[
            "-t",
            "--escape",
            "no",
            "-f",
            "DEVICE,TYPE,NAME",
            "connection",
            "show",
            "--active",
        ],
    )
    .unwrap_or_default();
    let connectivity = output("nmcli", &["networking", "connectivity"]);
    let v4 = fs::read_to_string("/proc/net/route").unwrap_or_default();
    let v6 = fs::read_to_string("/proc/net/ipv6_route").unwrap_or_default();
    let links = fs::read_dir("/sys/class/net")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let dev = entry.file_name().into_string().ok()?;
            let state = fs::read_to_string(entry.path().join("operstate")).ok()?;
            let carrier = fs::read_to_string(entry.path().join("carrier")).unwrap_or_default();
            (dev != "lo" && matches!(state.trim(), "up" | "unknown") && carrier.trim() != "0")
                .then_some(dev)
        })
        .collect::<Vec<_>>();
    let mut net = connection(
        &active,
        &routes(&v4, &v6),
        &links,
        connectivity.as_deref() == Some("portal"),
    );
    if !net.connected && connectivity.as_deref() == Some("full") {
        net.connected = true;
        net.label = if net.label == "오프라인" {
            "네트워크 연결됨".to_owned()
        } else {
            net.label.trim_end_matches(" · 로컬").to_owned()
        };
    }
    net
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
    if child.wait().map_err(|e| e.to_string())?.success() && network().connected {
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

fn battery(root: &Path) -> Option<Battery> {
    let mut levels = Vec::new();
    let mut charging = false;
    for supply in fs::read_dir(root).ok()?.flatten() {
        let path = supply.path();
        let read = |key: &str| fs::read_to_string(path.join(key)).unwrap_or_default();
        if read("type").trim() != "Battery"
            || read("present").trim() == "0"
            || read("scope").trim() == "Device"
        {
            continue;
        }
        let number = |key: &str| read(key).trim().parse::<u64>().ok();
        let pair = |now, full| {
            let full = number(full).filter(|&n| n > 0)?;
            Some((number(now)?.min(full) as f64, full as f64))
        };
        let energy = pair("energy_now", "energy_full");
        let percent = number("capacity")
            .filter(|&n| n <= 100)
            .map(|n| n as f64)
            .or_else(|| {
                energy
                    .or_else(|| pair("charge_now", "charge_full"))
                    .map(|(now, full)| 100.0 * now / full)
            });
        if let Some(level) = percent {
            levels.push((level, energy));
            charging |= read("status").trim() == "Charging";
        }
    }
    if levels.is_empty() {
        return None;
    }
    // Weight multiple packs by energy only when all report the same unit.
    let percent = if levels.len() > 1 && levels.iter().all(|(_, e)| e.is_some()) {
        let (now, full) = levels
            .iter()
            .filter_map(|(_, e)| *e)
            .fold((0.0, 0.0), |(a, b), (c, d)| (a + c, b + d));
        100.0 * now / full
    } else {
        levels.iter().map(|(level, _)| level).sum::<f64>() / levels.len() as f64
    };
    Some(Battery {
        percent: percent.round() as u8,
        charging,
    })
}

#[derive(Default)]
pub struct Status {
    pub time: String,
    pub network: Network,
    pub volume: String,
    pub battery: Option<Battery>,
    pub ram: u64,
    pub cpu: u64,
}
pub fn monitor() -> Receiver<Status> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut last = cpu();
        let mut net = Network::default();
        let mut power = None;
        for i in 0.. {
            if i % 5 == 0 {
                net = network();
                power = battery(Path::new("/sys/class/power_supply"));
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
                battery: power,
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
fn system_battery_only() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let pack = root.path().join("BAT0");
    fs::create_dir(&pack)?;
    assert_eq!(battery(root.path()), None);
    fs::write(pack.join("type"), "Battery\n")?;
    fs::write(pack.join("scope"), "Device\n")?;
    fs::write(pack.join("capacity"), "78\n")?;
    assert_eq!(battery(root.path()), None);
    fs::write(pack.join("scope"), "System\n")?;
    fs::write(pack.join("status"), "Charging\n")?;
    assert_eq!(
        battery(root.path()),
        Some(Battery {
            percent: 78,
            charging: true
        })
    );
    fs::write(pack.join("capacity"), "0\n")?;
    fs::write(pack.join("status"), "Discharging\n")?;
    assert_eq!(
        battery(root.path()),
        Some(Battery {
            percent: 0,
            charging: false
        })
    );
    fs::write(pack.join("present"), "0\n")?;
    assert_eq!(battery(root.path()), None);
    Ok(())
}

#[test]
fn battery_fallback_and_weighting() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    for (name, now, full) in [("battery-A", "10", "20"), ("battery-B", "80", "80")] {
        let pack = root.path().join(name);
        fs::create_dir(&pack)?;
        fs::write(pack.join("type"), "Battery")?;
        fs::write(pack.join("energy_now"), now)?;
        fs::write(pack.join("energy_full"), full)?;
    }
    assert_eq!(battery(root.path()).unwrap().percent, 90);
    let a = root.path().join("battery-A");
    fs::write(root.path().join("battery-B/present"), "0")?;
    fs::write(a.join("capacity"), "unknown")?;
    fs::write(a.join("energy_full"), "0")?;
    assert_eq!(battery(root.path()), None);
    fs::write(a.join("charge_now"), "2")?;
    fs::write(a.join("charge_full"), "3")?;
    assert_eq!(battery(root.path()).unwrap().percent, 67);
    Ok(())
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

#[test]
fn ethernet_without_network_manager() {
    let route = routes(
        "enp1s0 00000000 0100A8C0 0003 0 0 100 00000000\nlo 00000000 0 0001 0 0 0 00000000",
        "",
    );
    let links = ["enp1s0".to_string()];
    let n = connection("lo:loopback:lo", &route, &links, false);
    assert_eq!(n.label, "이더넷 (enp1s0)");
    assert!(n.connected);
    assert!(!connection("", &route, &[], false).connected);
    assert!(!connection("", &[], &links, false).connected);
    assert!(!connection("", &route, &links, true).connected);
}
#[test]
fn primary_route_and_ipv6() {
    let v6 = "00000000000000000000000000000000 00 0 00 0 0000000a 0 0 00000003 eth0";
    let all = routes("wlan0 00000000 0 0003 0 0 600 00000000", v6);
    let active = "wlan0:wifi:Office\neth0:802-3-ethernet:Lab:LAN";
    assert_eq!(
        connection(active, &all, &["wlan0".into(), "eth0".into()], false).label,
        "Lab:LAN"
    );
    assert_eq!(
        connection(active, &all, &["wlan0".into()], false).label,
        "Office"
    );
}
