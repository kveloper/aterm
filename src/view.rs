use super::*;

fn cursor(d: &Display, x: i32, y: i32, pre: &str) {
    d.rect(x, y + 2, 2, d.line - 5, d.accent);
    if !pre.is_empty() {
        d.rect(x, y + d.line - 4, d.width(pre), 2, d.accent)
    }
}

struct BarItem<'a> {
    icon: Option<&'a ui::Icon>,
    value: String,
    width: i32,
    color: u32,
}

impl App {
    pub(crate) fn status_bar<'a>(&self, d: &'a Display) -> i32 {
        let s = &self.status;
        let icons = &d.icons;
        let edge = (d.line / 2).max(8);
        let available = d.w - 2 * edge;
        let size = d.line * 3 / 4;
        let inset = size + (d.line / 5).max(4);
        let gap = (d.line * 2 / 3).max(10);
        let item = |icon: Option<&'a ui::Icon>, value: String, color| {
            let width = d.width(&value) + if icon.is_some() { inset } else { 0 };
            BarItem {
                icon,
                value,
                width,
                color,
            }
        };
        let mut fields = vec![
            item(None, s.time.clone(), d.fg),
            item(Some(&icons.volume), s.volume.clone(), d.fg),
            item(Some(&icons.internet), s.network.label.clone(), d.fg),
            item(Some(&icons.openai), self.usage[0].label(), d.fg),
            item(Some(&icons.claude), self.usage[1].label(), d.fg),
            item(Some(&icons.ram), format!("{}%", s.ram), d.fg),
            item(Some(&icons.cpu), format!("{}%", s.cpu), d.fg),
        ];
        if self.agent.is_some() {
            fields.insert(3, item(None, self.model_label(), d.accent));
        }
        if let Some(power) = s.battery {
            let label = if power.charging {
                format!("{}% 충전 중", power.percent)
            } else {
                format!("{}%", power.percent)
            };
            fields.push(item(
                Some(&icons.battery),
                label,
                if power.charging { d.accent } else { d.fg },
            ));
        }
        fields.push(item(
            None,
            if self.ime.korean { "한" } else { "EN" }.into(),
            d.accent,
        ));

        // Shorten a long profile name before wrapping whole icon/value pairs.
        let width = |row: &[BarItem]| {
            row.iter().map(|f| f.width).sum::<i32>() + gap * (row.len() as i32 - 1)
        };
        let spare = available - width(&fields) + fields[2].width - inset;
        let limit = if spare >= 4 * d.line {
            spare
        } else {
            available / 2
        };
        let network = &mut fields[2];
        if network.width - inset > limit {
            let ellipsis = d.width("…");
            while !network.value.is_empty() && d.width(&network.value) + ellipsis > limit {
                network.value.pop();
            }
            network.value.push('…');
            network.width = inset + d.width(&network.value);
        }
        let mut rows = Vec::new();
        let mut rest = fields.as_slice();
        while !rest.is_empty() {
            let mut n = rest.len();
            while n > 1 && width(&rest[..n]) > available {
                n -= 1
            }
            if rest.len() == fields.len()
                && n < rest.len()
                && n >= 3
                && width(&rest[3..]) <= available
            {
                n = 3;
            }
            rows.push(&rest[..n]);
            rest = &rest[n..];
        }
        let top = d.h - d.line * rows.len() as i32 - 12;
        d.rect(0, top, d.w, d.h - top, d.bar);
        for (i, row) in rows.iter().enumerate() {
            let y = top + 6 + i as i32 * d.line;
            let mut x = edge;
            for (j, field) in row.iter().enumerate() {
                if rows.len() == 1 && j == 3 {
                    x = d.w - edge - width(&row[j..]);
                }
                let mut tx = x;
                if let Some(icon) = field.icon {
                    icon.draw(x, y + (d.line - size) / 2, size);
                    tx += inset;
                }
                d.text(tx, y + d.line / 14, &field.value, field.color);
                x += field.width + gap;
            }
        }
        top
    }
    fn edit_view(&self, d: &Display, top: i32, e: &Editor) {
        let state = if e.dirty.is_some() {
            "수정 중"
        } else {
            "저장됨"
        };
        d.rect(0, 0, d.w, d.line + 8, d.bar);
        d.text(16, 4, &format!("{state}    {}", e.path.display()), d.accent);
        if e.error.is_some() {
            d.text(
                16,
                top - d.line - 6,
                "저장하지 못했습니다. 변경을 버리려면 Ctrl+Q를 누르세요.",
                d.muted,
            );
        }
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
                Entry::Picture(_, None) => continue,
                Entry::Picture(_, Some(img)) => {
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
    pub(crate) fn prompt(&self) -> (String, String) {
        let input = String::from("나  ›  ");
        match &self.mode {
            Mode::Chat => (String::new(), input),
            Mode::Password(ssid) => (
                format!("{ssid}의 비밀번호를 입력해 주세요."),
                "비밀번호  ›  ".into(),
            ),
            Mode::Waiting(label, _) => (String::new(), label.to_string()),
            Mode::Networks(list) => {
                let mut choices = list
                    .iter()
                    .enumerate()
                    .map(|(i, w)| format!("{}. {}", i + 1, w.ssid))
                    .collect::<Vec<_>>()
                    .join("\n");
                choices.push_str("\n어느 와이파이에 연결할까요? 이름이나 번호를 알려 주세요.");
                (choices, input)
            }
            Mode::Confirm { summary, action } => {
                let admin = if matches!(action, Action::Run{command,..} if command.split(|c:char| !c.is_ascii_alphanumeric()).any(|w| matches!(w,"sudo"|"su"|"pkexec")))
                {
                    "\n관리자 권한을 요청하는 작업입니다."
                } else {
                    ""
                };
                (format!("{summary}{admin}\n이 작업을 진행할까요?"), input)
            }
            Mode::Terminal(p, login, _) => {
                let extra = login
                    .map(|a| a.login_prompt(&p.display()))
                    .unwrap_or_default();
                let footer = if self.suspended_ime.is_some() {
                    let lang = if self.ime.korean { "한" } else { "EN" };
                    format!("입력 내용이 화면에 표시되지 않습니다. [{lang}]")
                } else if login.is_some() {
                    "로그인 중입니다.".into()
                } else {
                    "요청하신 작업을 진행하고 있습니다.".into()
                };
                (extra, footer)
            }
            _ => unreachable!(),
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
            Mode::View(..) => unreachable!(),
            _ => {
                let (extra, footer) = self.prompt();
                let y = top - d.line - 12;
                let mut bottom = y - 8;
                if matches!(
                    self.mode,
                    Mode::Chat | Mode::Networks(_) | Mode::Password(_) | Mode::Confirm { .. }
                ) {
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
