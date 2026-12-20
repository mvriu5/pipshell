use crate::terminal::Tab;
use std::collections::{HashMap, VecDeque};
use vt100::{Color, Screen};

#[derive(Default)]
pub struct History(VecDeque<(usize, String)>);

// Only read the editable line following the colored delimiter from prompt.ps1.
fn input(screen: &Screen) -> Option<String> {
    if screen.alternate_screen() || screen.hide_cursor() || screen.scrollback() != 0 {
        return None;
    }
    let (row, end) = screen.cursor_position();
    let cols = screen.size().1;
    if end >= cols
        || !screen
            .contents_between(row, end, row, cols)
            .trim()
            .is_empty()
    {
        return None;
    }
    let marker = (0..end.saturating_sub(1)).rev().find(|&col| {
        screen
            .cell(row, col)
            .is_some_and(|c| c.contents() == ">" && c.fgcolor() == Color::Rgb(220, 227, 238))
    })?;
    let mut line = String::new();
    for col in marker + 2..end {
        let c = screen.cell(row, col)?;
        if !c.is_wide_continuation() {
            line.push_str(if c.has_contents() { c.contents() } else { " " });
        }
    }
    (!line.starts_with(' ')).then_some(line)
}

impl History {
    pub fn load() -> Self {
        let mut history = Self::default();
        if let Some(root) = std::env::var_os("APPDATA") {
            let path = std::path::PathBuf::from(root)
                .join(r"Microsoft\Windows\PowerShell\PSReadLine\ConsoleHost_history.txt");
            if let Ok(text) = std::fs::read_to_string(path) {
                history.seed(&text);
            }
        }
        history
    }

    fn seed(&mut self, text: &str) {
        // PSReadLine encodes multiline commands with a trailing backtick.
        // Skip the entire block, including its last line. Tab IDs start at 1.
        let mut continued = false;
        for line in text.trim_start_matches('\u{feff}').lines() {
            let tail = continued;
            continued = line.ends_with('`');
            if !tail && !continued {
                self.add(0, line.to_owned());
            }
        }
    }

    pub fn handle(&mut self, tab: &mut Tab, keys: Vec<u8>) {
        // ConPTY can echo an accepted suffix after the next key arrives.
        let accepted = tab.accepted.take();
        if keys == b"\r" {
            if let Some(line) = accepted.or_else(|| input(tab.screen())) {
                self.add(tab.id, line);
            }
        } else if keys == b"\t" {
            if let Some(line) = accepted
                && input(tab.screen())
                    .is_some_and(|typed| typed != line && line.starts_with(&typed))
            {
                tab.accepted = Some(line);
                return;
            }
            if let Some(mut line) = input(tab.screen())
                && let Some(rest) = self.completion(tab, &line)
            {
                line.push_str(rest);
                tab.accepted = Some(line);
                tab.send(rest.as_bytes().to_vec());
                return;
            }
        }
        tab.send(keys);
    }
    fn add(&mut self, id: usize, line: String) {
        if line.is_empty() || line.starts_with(char::is_whitespace) || line.len() > 4096 {
            return;
        }
        let lower = line.to_lowercase();
        if line.chars().any(char::is_control)
            || [
                "password",
                "secret",
                "token",
                "apikey",
                "api_key",
                "api-key",
                "credential",
                "asplaintext",
                "connectionstring",
                "authorization",
                "bearer ",
                "://",
                "sk-",
                "ghp_",
                "github_pat_",
                "$env:",
                "--key",
                "--auth",
            ]
            .iter()
            .any(|key| lower.contains(key))
        {
            return;
        }
        self.0.push_back((id, line));
        if self.0.len() > 500 {
            self.0.pop_front();
        }
    }

    fn best(&self, id: usize, prefix: &str, available: usize) -> Option<&str> {
        let mut scores = HashMap::new();
        for (index, (owner, line)) in self.0.iter().enumerate() {
            // Never show imported or other tabs' commands on a blank prompt.
            if prefix.is_empty() && *owner != id {
                continue;
            }
            if let Some(start) = line.get(..prefix.len())
                && start.eq_ignore_ascii_case(prefix)
                && line.len() > prefix.len()
                && line[prefix.len()..].chars().count() <= available
            {
                let rest = &line[prefix.len()..];
                let score = scores.entry(rest).or_insert((0usize, 0usize, 0usize));
                if *owner == id {
                    score.0 += 1;
                    score.2 = index;
                } else if score.0 == 0 {
                    score.2 = index;
                }
                score.1 += 1;
            }
        }
        scores
            .into_iter()
            .max_by_key(|&(_, (local, total, recent))| {
                (local > 0, if local > 0 { local } else { total }, recent)
            })
            .map(|(rest, _)| rest)
    }

    pub fn suggest(&self, tab: &Tab) -> Option<String> {
        let prefix = input(tab.screen())?;
        if tab
            .accepted
            .as_ref()
            .is_some_and(|line| line != &prefix && line.starts_with(&prefix))
        {
            return None;
        }
        self.completion(tab, &prefix).map(str::to_owned)
    }

    fn completion(&self, tab: &Tab, prefix: &str) -> Option<&str> {
        let screen = tab.screen();
        let available = usize::from(screen.size().1 - screen.cursor_position().1);
        self.best(tab.id, prefix, available)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seeded_history_on_first_key_and_local_on_blank() {
        let mut h = History::default();
        h.seed("git status\r\ngit status\r\ngit log\r\nnpm run build\nfoo `\nbar\n hidden\n");
        assert_eq!(h.best(1, "", 80), None);
        assert_eq!(h.best(1, "G", 80), Some("it status"));
        assert_eq!(h.best(1, "git ", 4), Some("log"));
        assert_eq!(h.best(1, "n", 80), Some("pm run build"));
        assert_eq!(h.best(1, "b", 80), None);
        h.add(1, "git show".into());
        assert_eq!(h.best(1, "", 80), Some("git show"));
        assert_eq!(h.best(1, "git ", 80), Some("show"));
    }
    #[test]
    fn local_frequency_recency_and_rematching() {
        let mut h = History::default();
        for (id, line) in [
            (1, "git status"),
            (1, "git status"),
            (1, "git stash"),
            (2, "git show"),
        ] {
            h.add(id, line.into());
        }
        assert_eq!(h.best(1, "git s", 80), Some("tatus"));
        assert_eq!(h.best(2, "git s", 80), Some("how"));
        assert_eq!(h.best(1, "git stas", 80), Some("h"));
        assert_eq!(h.best(1, "git sh", 80), Some("ow"));
        assert_eq!(h.best(1, "git status", 80), None);
        h.add(1, "git stash".into());
        assert_eq!(h.best(1, "git s", 80), Some("tash"));
        h.add(1, "set token=hidden".into());
        assert_eq!(h.best(1, "set", 80), None);
    }
    #[test]
    fn only_at_the_end_of_a_marked_prompt() {
        let mut parser = vt100::Parser::new(10, 80, 10);
        parser.process(b"app> git");
        assert_eq!(input(parser.screen()), None);
        parser.process(b"\r\nC:\\\x1b[38;2;220;227;238m>\x1b[0m git ");
        assert_eq!(input(parser.screen()).as_deref(), Some("git "));
        parser.process(b"sta\x1b[D");
        assert_eq!(input(parser.screen()), None);
    }
}

#[cfg(test)]
#[test]
fn live_prompt_completion() {
    use std::time::{Duration, Instant};
    let (mut tab, rx) = Tab::new(1, Default::default(), (24, 120));
    let rx = rx.unwrap();
    let mut history = History::default();
    let wait = |tab: &mut Tab, expected: &str| {
        let until = Instant::now() + Duration::from_secs(12);
        while Instant::now() < until {
            if let Ok(event) = rx.try_recv() {
                tab.receive(event);
                if input(tab.screen()).as_deref() == Some(expected) {
                    return;
                }
            } else {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        panic!(
            "Expected {expected:?}, got {:?}, screen {:?}",
            input(tab.screen()),
            tab.screen().contents()
        );
    };
    history.seed("echo apple\r\n");
    tab.send(b"echo a".to_vec());
    wait(&mut tab, "echo a");
    assert_eq!(history.suggest(&tab).as_deref(), Some("pple"));
    history.handle(&mut tab, b"\t".to_vec());
    wait(&mut tab, "echo apple");
    history.handle(&mut tab, b"\r".to_vec());
    wait(&mut tab, "");
    assert_eq!(history.suggest(&tab).as_deref(), Some("echo apple"));
    tab.send(b"echo apricot".to_vec());
    wait(&mut tab, "echo apricot");
    history.handle(&mut tab, b"\r".to_vec());
    tab.send(b"echo ap".to_vec());
    wait(&mut tab, "echo ap");
    assert_eq!(history.suggest(&tab).as_deref(), Some("ricot"));
    tab.send(b"p".to_vec());
    wait(&mut tab, "echo app");
    let rest = history.suggest(&tab).unwrap();
    assert_eq!(rest, "le");
    history.handle(&mut tab, b"\t".to_vec());
    wait(&mut tab, "echo apple");
    assert!(history.suggest(&tab).is_none());
    tab.send(b"\recho app".to_vec());
    wait(&mut tab, "echo app");
    history.handle(&mut tab, b"\t".to_vec());
    history.handle(&mut tab, b"\r".to_vec());
    assert_eq!(history.0.back().unwrap().1, "echo apple");
}
