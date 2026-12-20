use crate::pty::{Event, Session};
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
    pub id: usize,
    pub name: &'static str,
    pub status: Option<String>,
    pub unread: bool,
    parser: Parser<Replies>,
    session: Option<Session>,
}

impl Tab {
    pub fn new(
        id: usize,
        (name, program): (&'static str, &str),
        (rows, cols): (u16, u16),
    ) -> (Self, Option<async_channel::Receiver<Event>>) {
        let mut tab = Self {
            id,
            name,
            status: None,
            unread: false,
            parser: Parser::new_with_callbacks(rows, cols, 5000, Replies::default()),
            session: None,
        };
        match Session::start(program, rows, cols) {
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

    #[cfg(windows)]
    #[test]
    fn concurrent_shells_keep_separate_live_output() {
        use std::time::{Duration, Instant};
        let (mut ps, ps_rx) = Tab::new(1, crate::PS, (24, 100));
        let (mut cmd, cmd_rx) = Tab::new(2, crate::CMD, (24, 100));
        let ps_rx = ps_rx.expect("PowerShell");
        let cmd_rx = cmd_rx.expect("CMD");
        ps.send(b"Write-Output ('PS_' + 'READY')\r".to_vec());
        cmd.send(b"echo CMD_^READY\r".to_vec());
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            while let Ok(event) = ps_rx.try_recv() {
                ps.receive(event);
            }
            while let Ok(event) = cmd_rx.try_recv() {
                cmd.receive(event);
            }
            let a = ps.screen().contents();
            let b = cmd.screen().contents();
            if a.contains("PS_READY") && b.contains("CMD_READY") {
                assert!(!a.contains("CMD_READY") && !b.contains("PS_READY"));
                assert!(ps.status.is_none() && cmd.status.is_none());
                return;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        panic!(
            "PowerShell: {:?}, CMD: {:?}",
            ps.screen().contents(),
            cmd.screen().contents()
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
