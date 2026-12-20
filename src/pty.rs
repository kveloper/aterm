use std::{
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::process::CommandExt,
    },
    process::{Child, Command, ExitStatus},
    ptr,
};

pub struct Pty {
    master: File,
    child: Child,
    pub bytes: Vec<u8>,
}
impl Pty {
    pub fn spawn(mut cmd: Command, cols: u16, rows: u16) -> io::Result<Self> {
        let (mut m, mut s) = (-1, -1);
        let size = libc::winsize {
            ws_col: cols,
            ws_row: rows,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        // Each fd is transferred to one File. Only the slave is inherited as stdio.
        let (master, slave) = unsafe {
            if libc::openpty(&mut m, &mut s, ptr::null_mut(), ptr::null(), &size) < 0 {
                return Err(io::Error::last_os_error());
            }
            (File::from_raw_fd(m), File::from_raw_fd(s))
        };
        unsafe {
            if libc::fcntl(m, libc::F_SETFD, libc::FD_CLOEXEC) < 0
                || libc::fcntl(s, libc::F_SETFD, libc::FD_CLOEXEC) < 0
                || libc::fcntl(m, libc::F_SETFL, libc::O_NONBLOCK) < 0
            {
                return Err(io::Error::last_os_error());
            }
            cmd.pre_exec(|| {
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = cmd
            .env("TERM", "dumb")
            .env("NO_COLOR", "1")
            .stdin(slave.try_clone()?)
            .stdout(slave.try_clone()?)
            .stderr(slave)
            .spawn()?;
        Ok(Self {
            master,
            child,
            bytes: vec![],
        })
    }
    pub fn send(&mut self, s: &str) -> io::Result<()> {
        self.master.write_all(s.as_bytes())
    }
    pub fn echo_disabled(&self) -> io::Result<bool> {
        let mut attrs = std::mem::MaybeUninit::<libc::termios>::uninit();
        // On Linux the PTY master exposes the slave's terminal settings.
        if unsafe { libc::tcgetattr(self.master.as_raw_fd(), attrs.as_mut_ptr()) } < 0 {
            return Err(io::Error::last_os_error());
        }
        // tcgetattr initialized attrs on success.
        Ok(unsafe { attrs.assume_init() }.c_lflag & libc::ECHO == 0)
    }
    fn drain(&mut self) -> io::Result<()> {
        let mut b = [0; 8192];
        for _ in 0..32 {
            match self.master.read(&mut b) {
                Ok(0) => break,
                Ok(n) => self.bytes.extend_from_slice(&b[..n]),
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock
                        || e.raw_os_error() == Some(libc::EIO) =>
                {
                    break
                }
                Err(e) => return Err(e),
            }
        }
        if self.bytes.len() > 65536 {
            self.bytes.drain(..self.bytes.len() - 65536);
        }
        Ok(())
    }
    pub fn poll(&mut self) -> io::Result<Option<ExitStatus>> {
        self.drain()?;
        let status = self.child.try_wait()?;
        if status.is_some() {
            self.drain()?
        }
        Ok(status)
    }
    pub fn display(&self) -> String {
        let data = String::from_utf8_lossy(&self.bytes);
        let mut chars = data.chars();
        let mut s = String::new();
        while let Some(c) = chars.next() {
            match c {
                '\x1b' => match chars.next() {
                    Some('[') => {
                        chars.by_ref().find(|c| ('@'..='~').contains(c));
                    }
                    Some(']') => {
                        chars.by_ref().find(|c| *c == '\x07' || *c == '\x1b');
                    }
                    _ => {}
                },
                '\n' => s.push('\n'),
                '\t' => s.push_str("    "),
                '\x08' => {
                    s.pop();
                }
                c if !c.is_control() => s.push(c),
                _ => {}
            }
        }
        s
    }
}
impl Drop for Pty {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            unsafe {
                libc::kill(-(self.child.id() as i32), libc::SIGHUP);
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[test]
fn tty_input_output() {
    let mut cmd = Command::new("sh");
    cmd.args([
        "-c",
        "test -t 0 && read line && printf '\\033[32mresult=%s\\033[0m' \"$line\"",
    ]);
    let mut p = Pty::spawn(cmd, 80, 24).unwrap();
    p.send("한글\n").unwrap();
    for _ in 0..100 {
        if let Some(status) = p.poll().unwrap() {
            assert!(status.success());
            assert!(p.display().contains("result=한글"));
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("timeout")
}
