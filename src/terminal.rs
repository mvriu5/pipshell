use crate::pty::{Event, Session};
use crate::workspace::SavedTab;
use vt100::{Callbacks, Parser, Screen};

#[derive(Default)]
struct Replies(Vec<u8>);

impl Callbacks for Replies {
    fn unhandled_csi(
        &mut self,
        screen: &mut Screen,
        prefix: Option<u8>,
        _: Option<u8>,
        params: &[&[u16]],
        command: char,
    ) {
        let param = params.first().and_then(|p| p.first()).copied().unwrap_or(0);
        match (prefix, command, param) {
            (None, 'n', 6) => {
                let (r, c) = screen.cursor_position();
                self.0.extend(format!("\x1b[{};{}R", r + 1, c + 1).bytes());
            }
            (None, 'n', 5) => self.0.extend(b"\x1b[0n"),
            (None, 'c', 0) => self.0.extend(b"\x1b[?1;2c"),
            _ => {}
        }
    }
}

pub struct Tab {
    pub accepted: Option<String>,
    pub id: usize,
    pub name: String,
    location: Option<tempfile::TempPath>,
    initial: Option<std::path::PathBuf>,
    pub status: Option<String>,
    parser: Parser<Replies>,
    session: Option<Session>,
}

impl Tab {
    pub fn new(
        id: usize,
        saved: SavedTab,
        (rows, cols): (u16, u16),
    ) -> (Self, Option<async_channel::Receiver<Event>>) {
        let mut tab = Self {
            accepted: None,
            id,
            name: if saved.name.is_empty() {
                format!("PowerShell {id}")
            } else {
                saved.name
            },
            initial: saved.cwd,
            location: None,
            status: None,
            parser: Parser::new_with_callbacks(rows, cols, 5000, Replies::default()),
            session: None,
        };
        let launch = (|| -> anyhow::Result<_> {
            let file = tempfile::NamedTempFile::new()?.into_temp_path();
            let result = Session::start(tab.initial.as_deref(), &file, rows, cols)?;
            tab.location = Some(file);
            Ok(result)
        })();
        match launch {
            Ok((session, rx)) => {
                tab.session = Some(session);
                (tab, Some(rx))
            }
            Err(error) => {
                tab.parser
                    .process(format!("\x1b[91m{error:#}\x1b[0m").as_bytes());
                tab.status = Some("Start fehlgeschlagen".into());
                (tab, None)
            }
        }
    }
    pub fn snapshot(&self) -> SavedTab {
        let cwd = self
            .location
            .as_ref()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| self.initial.clone());
        SavedTab {
            name: self.name.clone(),
            cwd,
        }
    }
    pub fn screen(&self) -> &Screen {
        self.parser.screen()
    }
    pub fn scroll(&mut self, n: usize) {
        self.parser.screen_mut().set_scrollback(n)
    }
    pub fn resize(&mut self, (r, c): (u16, u16)) {
        if self.screen().size() != (r, c) {
            self.parser.screen_mut().set_size(r, c);
            if let Some(s) = &self.session {
                s.resize(r, c)
            }
        }
    }
    pub fn receive(&mut self, event: Event) {
        match event {
            Event::Output(bytes) => {
                self.parser.process(&bytes);
                let replies = &mut self.parser.callbacks_mut().0;
                if !replies.is_empty()
                    && let Some(s) = &self.session
                {
                    s.write(std::mem::take(replies));
                }
            }
            Event::Exit(msg) => {
                self.status = Some(msg);
                self.session = None;
            }
        }
    }
    pub fn send(&mut self, bytes: Vec<u8>) {
        self.scroll(0);
        if let Some(s) = &self.session {
            s.write(bytes)
        }
    }
    pub fn paste(&mut self, text: String) {
        self.accepted = None;
        let mut text = text
            .replace("\r\n", "\r")
            .replace('\n', "\r")
            .replace('\x1b', "");
        if self.screen().bracketed_paste() {
            text = format!("\x1b[200~{text}\x1b[201~")
        }
        self.send(text.into_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_last_directory_without_output() {
        fn wait_for(tab: &mut Tab, rx: &async_channel::Receiver<Event>, prompt: &str) {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(12);
            while std::time::Instant::now() < deadline {
                if let Ok(event) = rx.try_recv() {
                    tab.receive(event)
                }
                if tab.screen().contents().trim_end().ends_with(prompt) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("Expected {prompt:?}, got {:?}", tab.screen().contents());
        }
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Work Space").join("Projects");
        std::fs::create_dir_all(&folder).unwrap();
        let prompt = format!(
            r"{}\…\Work Space\Projects>",
            folder
                .components()
                .next()
                .unwrap()
                .as_os_str()
                .to_string_lossy()
        );
        let (mut tab, rx) = Tab::new(
            1,
            SavedTab {
                name: "Build".into(),
                cwd: Some(dir.path().into()),
            },
            (24, 120),
        );
        let rx = rx.unwrap();
        tab.send(
            b"Write-Output 'OLD_LOG'; Set-Location -LiteralPath 'Work Space\\Projects'\r".to_vec(),
        );
        wait_for(&mut tab, &rx, &prompt);
        let saved = tab.snapshot();
        assert_eq!(saved.cwd.as_ref(), Some(&folder));
        drop(tab);
        let (mut fresh, rx) = Tab::new(2, saved, (24, 120));
        wait_for(&mut fresh, &rx.unwrap(), &prompt);
        assert_eq!(fresh.name, "Build");
        assert_eq!(fresh.screen().contents().trim(), prompt);
    }

    #[cfg(windows)]
    #[test]
    fn concurrent_shells_keep_separate_live_output() {
        use std::time::{Duration, Instant};
        let (mut ps, ps_rx) = Tab::new(1, Default::default(), (24, 100));
        let (mut second, second_rx) = Tab::new(2, Default::default(), (24, 100));
        let ps_rx = ps_rx.expect("PowerShell");
        let second_rx = second_rx.expect("PowerShell");
        ps.send(b"Write-Output ('PS_' + 'READY')\r".to_vec());
        second.send(b"Write-Output ('SECOND_' + 'READY')\r".to_vec());
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            while let Ok(event) = ps_rx.try_recv() {
                ps.receive(event);
            }
            while let Ok(event) = second_rx.try_recv() {
                second.receive(event);
            }
            let a = ps.screen().contents();
            let b = second.screen().contents();
            if a.contains("PS_READY") && b.contains("SECOND_READY") {
                assert!(!a.contains("SECOND_READY") && !b.contains("PS_READY"));
                assert!(ps.status.is_none() && second.status.is_none());
                return;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        panic!(
            "PowerShell: {:?}, CMD: {:?}",
            ps.screen().contents(),
            second.screen().contents()
        );
    }

    #[test]
    fn scrollback_is_retained_while_new_logs_arrive() {
        let mut p = Parser::new(3, 10, 100);
        p.process(b"one\r\ntwo\r\nthree\r\nfour");
        p.screen_mut().set_scrollback(1);
        assert!(p.screen().contents().starts_with("one"));
        p.process(b"\r\nfive");
        assert!(p.screen().contents().starts_with("one"));
        p.screen_mut().set_scrollback(0);
        assert!(p.screen().contents().ends_with("five"));
    }

    #[test]
    fn split_stream_and_cursor_query() {
        let mut p = Parser::new_with_callbacks(4, 40, 50, Replies::default());
        for b in "\x1b[32mGrün\x1b[6n".bytes() {
            p.process(&[b]);
        }
        assert_eq!(p.screen().contents(), "Grün");
        assert_eq!(
            p.screen().cell(0, 0).unwrap().fgcolor(),
            vt100::Color::Idx(2)
        );
        assert_eq!(p.callbacks().0, b"\x1b[1;5R");
    }
}
