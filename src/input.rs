use gpui::Keystroke;

/// Encode a GPUI key-down event for the PTY using xterm key sequences.
pub fn encode(key: &Keystroke, app_cursor: bool) -> Option<Vec<u8>> {
    let m = key.modifiers;
    if m.platform {
        return None;
    }

    let name = key.key.as_str();
    let modifier = 1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.control);
    let sequence = match name {
        "up" => "A",
        "down" => "B",
        "right" => "C",
        "left" => "D",
        "home" => "H",
        "end" => "F",
        "f1" => "P",
        "f2" => "Q",
        "f3" => "R",
        "f4" => "S",
        "insert" => "2~",
        "delete" => "3~",
        "pageup" => "5~",
        "pagedown" => "6~",
        "f5" => "15~",
        "f6" => "17~",
        "f7" => "18~",
        "f8" => "19~",
        "f9" => "20~",
        "f10" => "21~",
        "f11" => "23~",
        "f12" => "24~",
        _ => "",
    };
    if !sequence.is_empty() {
        let encoded = if let Some(number) = sequence.strip_suffix('~') {
            if modifier == 1 {
                format!("\x1b[{sequence}")
            } else {
                format!("\x1b[{number};{modifier}~")
            }
        } else if modifier != 1 {
            format!("\x1b[1;{modifier}{sequence}")
        } else if app_cursor || name.starts_with('f') {
            format!("\x1bO{sequence}")
        } else {
            format!("\x1b[{sequence}")
        };
        return Some(encoded.into_bytes());
    }

    // Windows reports AltGr as Ctrl+Alt. Preserve the translated character
    // (e.g. @, | or \ on a German layout) instead of emitting a Meta chord.
    if m.control
        && m.alt
        && let Some(text) = &key.key_char
    {
        return Some(text.as_bytes().to_vec());
    }
    let mut bytes = match name {
        "enter" => vec![b'\r'],
        "escape" => vec![0x1b],
        "backspace" if m.control => vec![0x08],
        "backspace" => vec![0x7f],
        "tab" if m.shift => b"\x1b[Z".to_vec(),
        "tab" => vec![b'\t'],
        _ if m.control => vec![match name.as_bytes() {
            b"space" | b"@" | b"2" => 0,
            [ch @ (b'a'..=b'z' | b'A'..=b'Z')] => ch & 0x1f,
            b"[" | b"3" => 0x1b,
            b"\\" | b"4" => 0x1c,
            b"]" | b"5" => 0x1d,
            b"^" | b"6" => 0x1e,
            b"_" | b"7" | b"/" | b"-" => 0x1f,
            b"?" | b"8" => 0x7f,
            _ => return None,
        }],
        "space" => vec![b' '],
        _ => key.key_char.as_ref()?.as_bytes().to_vec(),
    };
    if m.alt {
        bytes.insert(0, 0x1b);
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(binding: &'static str) -> Keystroke {
        Keystroke::parse(binding).unwrap()
    }

    #[test]
    fn shell_controls() {
        for (binding, byte) in [
            ("ctrl-c", 3),
            ("ctrl-d", 4),
            ("ctrl-space", 0),
            ("backspace", 127),
            ("enter", 13),
            ("tab", 9),
        ] {
            assert_eq!(encode(&key(binding), false), Some(vec![byte]));
        }
    }

    #[test]
    fn translated_text() {
        for (binding, text) in [("ctrl-alt-q", "@"), ("a", "ä"), ("alt-b", "b")] {
            let mut k = key(binding);
            k.key_char = Some(text.into());
            let expected = if binding == "alt-b" { "\x1bb" } else { text };
            assert_eq!(encode(&k, false).unwrap(), expected.as_bytes());
        }
    }

    #[test]
    fn navigation() {
        for (binding, application, bytes) in [
            ("up", false, "\x1b[A"),
            ("up", true, "\x1bOA"),
            ("ctrl-left", true, "\x1b[1;5D"),
            ("shift-tab", false, "\x1b[Z"),
            ("ctrl-delete", false, "\x1b[3;5~"),
            ("f1", false, "\x1bOP"),
            ("f12", true, "\x1b[24~"),
        ] {
            assert_eq!(
                encode(&key(binding), application).unwrap(),
                bytes.as_bytes()
            );
        }
    }
}
