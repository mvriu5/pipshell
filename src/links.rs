use crate::Pos;
use regex::Regex;
use std::sync::LazyLock;
use vt100::Screen;

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub start: Pos,
    pub end: Pos,
    pub url: String,
}

static HTTP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)\bhttps?://[^\s<>"'`‘’“”]+"#).unwrap());

fn trim_tail(mut text: &str) -> &str {
    loop {
        text = text.trim_end_matches(['.', ',', ';', ':', '!', '?', '…']);
        let Some(close) = text.chars().last() else {
            return text;
        };
        let open = match close {
            ')' => '(',
            ']' => '[',
            '}' => '{',
            _ => return text,
        };
        if text.matches(open).count() >= text.matches(close).count() {
            return text;
        }
        text = &text[..text.len() - 1];
    }
}

/// Search the logical line under the pointer. Byte offsets must map back to
/// terminal cells even with UTF-8, wide glyphs and ANSI style changes.
pub fn at(screen: &Screen, pos: Pos) -> Option<Link> {
    let cell = screen.cell(pos.0, pos.1)?;
    if !cell.is_wide_continuation() && cell.contents().trim().is_empty() {
        return None;
    }
    let (rows, cols) = screen.size();
    let (mut first, mut last) = (pos.0, pos.0);
    while first > 0 && screen.row_wrapped(first - 1) {
        first -= 1;
    }
    while last + 1 < rows && screen.row_wrapped(last) {
        last += 1;
    }
    let mut line = String::new();
    let mut cells = Vec::new();
    for row in first..=last {
        for col in 0..cols {
            let cell = screen.cell(row, col)?;
            if cell.is_wide_continuation() {
                continue;
            }
            cells.push((line.len(), (row, col)));
            line.push_str(if cell.has_contents() {
                cell.contents()
            } else {
                " "
            });
        }
    }
    for hit in HTTP.find_iter(&line) {
        let raw = trim_tail(hit.as_str());
        let start = cells[cells.partition_point(|(i, _)| *i < hit.start())].1;
        let mut end = cells[cells.partition_point(|(i, _)| *i < hit.start() + raw.len()) - 1].1;
        if screen.cell(end.0, end.1)?.is_wide() {
            end.1 += 1
        }
        if (start..=end).contains(&pos) {
            let url = url::Url::parse(raw).ok()?;
            if url.has_host() && matches!(url.scheme(), "http" | "https") {
                return Some(Link {
                    start,
                    end,
                    url: url.into(),
                });
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wrapped_url_and_wide_prefix() {
        let mut p = vt100::Parser::new(6, 18, 0);
        p.process("界 ä \x1b[34mhttps://example.org/a_(b)?x=1&y=2\x1b[0m.".as_bytes());
        let link = at(p.screen(), (1, 2)).unwrap();
        assert_eq!(link.start, (0, 5));
        assert_eq!(link.url, "https://example.org/a_(b)?x=1&y=2");
        assert_eq!(at(p.screen(), (0, 5)), Some(link.clone()));
        assert!(at(p.screen(), (link.end.0, link.end.1 + 1)).is_none());
    }
    #[test]
    fn only_web_links_and_no_surrounding_punctuation() {
        let mut p = vt100::Parser::new(5, 100, 0);
        p.process(
            b"(HTTP://localhost:3000/test), https://[::1]:8080/ file:///foo ftp://x\r\nhttps://",
        );
        let s = p.screen();
        assert_eq!(at(s, (0, 5)).unwrap().url, "http://localhost:3000/test");
        assert_eq!(at(s, (0, 34)).unwrap().url, "https://[::1]:8080/");
        for point in [(0, 0), (0, 27), (0, 55), (0, 63), (1, 4)] {
            assert!(at(s, point).is_none())
        }
    }
}
