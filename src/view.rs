use super::*;

fn token_count(n: u64) -> String {
    if n < 10000 {
        format!("{n}t")
    } else if n < 1000000 {
        format!("{:.1}kt", n as f64 / 1000.)
    } else {
        format!("{:.1}Mt", n as f64 / 1000000.)
    }
}
fn cursor(d: &Display, x: i32, y: i32, pre: &str) {
    d.rect(x, y + 2, 2, d.line - 5, d.accent);
    if !pre.is_empty() {
        d.rect(x, y + d.line - 4, d.width(pre), 2, d.accent)
    }
}

impl App {
    fn status_bar(&self, d: &Display) -> i32 {
        let s = &self.status;
        let lang = if self.ime.korean { "한" } else { "EN" };
        let net: String = s.network.chars().take(22).collect();
        let fields = [
            s.time.clone(),
            format!("VOL {}", s.volume),
            net,
            format!("Codex {}", token_count(self.usage[0])),
            format!("Claude {}", token_count(self.usage[1])),
            format!("RAM {}%", s.ram),
            format!("CPU {}%", s.cpu),
            lang.into(),
        ];
        let mut lines = vec![String::new()];
        for field in fields {
            let line = lines.last_mut().unwrap();
            let next = if line.is_empty() {
                field.clone()
            } else {
                format!("{line}    {field}")
            };
            if d.width(&next) > d.w - 32 && !line.is_empty() {
                lines.push(field)
            } else {
                *line = next
            }
        }
        let top = d.h - d.line * lines.len() as i32 - 12;
        d.rect(0, top, d.w, d.h - top, d.bar);
        for (i, s) in lines.iter().enumerate() {
            d.text(16, top + 6 + i as i32 * d.line, s, d.fg);
        }
        top
    }
    fn menu(
        &self,
        d: &Display,
        top: i32,
        title: &str,
        list: &[String],
        selected: usize,
        help: &str,
    ) {
        let cap = ((top / d.line) - 6).max(1) as usize;
        let start = (selected + 1).saturating_sub(cap);
        let left = (d.w / 8).min(120);
        d.text(left, d.line, title, d.accent);
        for (i, item) in list.iter().enumerate().skip(start).take(cap) {
            let y = (3 + (i - start) as i32) * d.line;
            if i == selected {
                d.rect(left - 12, y - 2, d.w - 2 * left + 24, d.line, d.bar)
            }
            d.text(left, y, item, if i == selected { d.accent } else { d.fg });
        }
        d.text(left, top - d.line * 2, help, d.muted);
    }
    fn edit_view(&self, d: &Display, top: i32, e: &Editor) {
        let state = if e.dirty.is_some() {
            "수정 중"
        } else {
            "저장됨"
        };
        d.rect(0, 0, d.w, d.line + 8, d.bar);
        d.text(16, 4, &format!("{state}    {}", e.path.display()), d.accent);
        let help = if let Some(err) = &e.error {
            format!("저장 실패 · Ctrl+Q 저장 없이 닫기    {err}")
        } else {
            "Ctrl+O 저장    Ctrl+K 잘라내기    Ctrl+U 붙여넣기    Esc 닫기    자동 저장".into()
        };
        d.text(16, top - d.line - 6, &help, d.muted);
        let t = &e.text;
        let pre = self.ime.preedit();
        let mut body = t.value.clone();
        body.insert_str(t.cursor, &pre);
        let rows = d.wrap(&body, d.w - 36);
        let (row, col) = rows
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, s)| {
                let offset = s.as_ptr() as usize - body.as_ptr() as usize;
                (offset <= t.cursor).then(|| (i, (t.cursor - offset).min(s.len())))
            })
            .unwrap_or_default();
        let cap = (top / d.line - 3).max(1) as usize;
        let first = row.saturating_sub(cap - 1);
        for (i, s) in rows.iter().enumerate().skip(first).take(cap) {
            let y = (1 + (i - first) as i32) * d.line + 12;
            d.text(16, y, s, d.fg);
            if i == row {
                cursor(d, 16 + d.width(&s[..col]), y, &pre)
            }
        }
    }
    fn transcript(&mut self, d: &Display, bottom: i32, extra: &str) {
        let mut y = bottom + self.scroll - 8;
        for row in d.wrap(extra, d.w - 40).into_iter().rev() {
            if extra.is_empty() {
                break;
            }
            y -= d.line;
            if y < bottom {
                d.text(20, y, row, d.accent);
            }
            if y < 0 {
                return;
            }
        }
        for entry in self.history.iter().rev() {
            match entry {
                Entry::Picture(img) => {
                    let (w, h) = img.size(d.w - 40, (bottom / 3).max(1), false);
                    y -= h + 8;
                    if y < bottom {
                        img.draw(20, y, w, h)
                    }
                }
                Entry::Line(role, s) => {
                    let text = format!("{role}   {s}");
                    for row in d.wrap(&text, d.w - 40).into_iter().rev() {
                        y -= d.line;
                        if y < bottom {
                            d.text(
                                20,
                                y,
                                row,
                                match role.as_str() {
                                    "나" => d.accent,
                                    "·" => d.muted,
                                    _ => d.fg,
                                },
                            );
                        }
                        if y < 0 {
                            return;
                        }
                    }
                    y -= 8;
                }
            }
            if y < 0 {
                return;
            }
        }
        if y > 0 && self.scroll > 0 {
            self.scroll = (self.scroll - y).max(0)
        }
    }
    pub fn draw(&mut self, d: &Display) {
        d.rect(0, 0, d.w, d.h, d.bg);
        if let Mode::View(img, _) = &self.mode {
            let (w, h) = img.size(d.w, d.h, true);
            img.draw((d.w - w) / 2, (d.h - h) / 2, w, h);
            d.present();
            return;
        }
        let top = self.status_bar(d);
        match &self.mode {
            Mode::Edit(e) => self.edit_view(d, top, e),
            Mode::Choose(i) => self.menu(
                d,
                top,
                "로그인할 에이전트를 선택하세요",
                &["Codex".into(), "Claude Code".into()],
                *i,
                "↑ ↓ 선택    Enter 로그인    Esc 건너뛰기",
            ),
            Mode::Networks(n, i) => {
                let items = n
                    .iter()
                    .map(|w| format!("{}    {}", w.ssid, if w.secure { "잠금" } else { "공개" }))
                    .collect::<Vec<_>>();
                self.menu(
                    d,
                    top,
                    if items.is_empty() {
                        "검색된 Wi-Fi가 없습니다"
                    } else {
                        "Wi-Fi 연결"
                    },
                    &items,
                    *i,
                    "↑ ↓ 또는 W/S 선택    Enter 연결    R 다시 검색    Esc 건너뛰기",
                )
            }
            Mode::View(..) => unreachable!(),
            _ => {
                let mut extra = String::new();
                let footer = match &self.mode {
                    Mode::Chat => format!("{}  ›  ", self.agent.map_or("agentlab", Agent::name)),
                    Mode::Password(ssid) => format!("{ssid} 비밀번호  ›  "),
                    Mode::Waiting(label, _) => format!("{label} …    Esc 돌아가기"),
                    Mode::Confirm(cmd) => {
                        extra = cmd.clone();
                        "위 명령을 실행할까요?    Ctrl+Y 실행    Esc 거절".into()
                    }
                    Mode::Report(_) => {
                        "실행 결과를 에이전트에게 보낼까요?    Ctrl+Y 전송    Esc 건너뛰기".into()
                    }
                    Mode::Terminal(p, ..) => {
                        extra = p.display();
                        if self.suspended_ime.is_some() {
                            let lang = if self.ime.korean { "한" } else { "EN" };
                            format!("PTY    입력 숨김 [{lang}]    Shift+Space 한/영    Ctrl+U 줄 지우기    Esc 닫기")
                        } else {
                            "PTY    Ctrl+C 중단    Esc 닫기".into()
                        }
                    }
                    _ => unreachable!(),
                };
                let y = top - d.line - 12;
                let mut bottom = y - 8;
                if matches!(self.mode, Mode::Chat | Mode::Password(_)) {
                    let masked = matches!(self.mode, Mode::Password(_));
                    let pre = self.ime.preedit();
                    let t = &self.input;
                    let show = |s: &str| {
                        if masked {
                            "•".repeat(s.chars().count())
                        } else {
                            s.to_owned()
                        }
                    };
                    let before = show(&t.value[..t.cursor]);
                    let x = 16 + d.width(&footer);
                    let start = x.min(d.w / 2);
                    let shift = (start + d.width(&before) + d.line * 2 - d.w).max(0);
                    let text = format!("{before}{}{}", show(&pre), show(&t.value[t.cursor..]));
                    d.text(start - shift, y, &text, d.fg);
                    cursor(d, start - shift + d.width(&before), y, &show(&pre));
                    d.rect(0, y, start, d.line, d.bg);
                    d.text(16, y, &footer, d.accent);
                } else {
                    let rows = d.wrap(&footer, d.w - 32);
                    bottom -= (rows.len() as i32 - 1) * d.line;
                    for (i, row) in rows.iter().enumerate() {
                        d.text(16, bottom + 8 + i as i32 * d.line, row, d.accent);
                    }
                }
                self.transcript(d, bottom, &extra);
                d.rect(0, bottom, d.w, 1, d.bar);
            }
        }
        d.present()
    }
}
