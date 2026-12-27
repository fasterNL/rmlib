//! Printing text from files, servers and the game so that it cannot control the terminal.

use std::borrow::Cow;
use std::fmt::Display;

/// One line without escape sequences, control or text direction characters;
/// tabs become spaces.
pub(crate) fn sanitize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut column = 0;
    let mut endless = false;
    while let Some(c) = rest.chars().next() {
        let mut len = c.len_utf8();
        match c {
            '\u{1b}' | '\u{9b}' => len = sequence(rest).unwrap_or(rest.len()),
            // Also a letter in a wrong encoding: then no end follows, and the text stays
            '\u{90}' | '\u{98}' | '\u{9d}'..='\u{9f}' if !endless => match sequence(rest) {
                Some(end) => len = end,
                None => endless = true,
            },
            '\t' => {
                let spaces = 4 - column % 4;
                out.extend(std::iter::repeat_n(' ', spaces));
                column += spaces;
            }
            c if c.is_control() => {}
            '\u{200e}'
            | '\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}' => {}
            c => {
                out.push(c);
                column += 1;
            }
        }
        rest = &rest[len..];
    }
    out
}

/// [`sanitize`] for errors, paths and other things that print themselves.
pub(crate) fn printable(value: impl Display) -> String {
    sanitize(&value.to_string())
}

/// Text from a pipe. On Windows it can be in the code page of the system: Java writes in
/// it when its output is not a console.
#[cfg_attr(not(any(feature = "neoforge", feature = "server")), allow(dead_code))]
pub(crate) fn decode(bytes: &[u8]) -> Cow<'_, str> {
    #[cfg(windows)]
    if std::str::from_utf8(bytes).is_err()
        && let Ok(len) = i32::try_from(bytes.len())
    {
        use windows_sys::Win32::Globalization::{CP_ACP, MultiByteToWideChar};
        // No code page gives more than one unit for a byte
        let mut wide = vec![0; bytes.len()];
        // SAFETY: both buffers have `len` elements
        let written =
            unsafe { MultiByteToWideChar(CP_ACP, 0, bytes.as_ptr(), len, wide.as_mut_ptr(), len) };
        return String::from_utf16_lossy(&wide[..written as usize]).into();
    }
    String::from_utf8_lossy(bytes)
}

/// Length of the escape sequence `text` starts with, `None` without its end.
fn sequence(text: &str) -> Option<usize> {
    let mut chars = text.char_indices().map(|(at, c)| (c, at + c.len_utf8()));
    let (mut kind, _) = chars.next()?;
    if kind == '\u{1b}' {
        let (second, end) = chars.next()?;
        kind = match second {
            '[' => '\u{9b}',
            // OSC and the other sequences that carry a string, ended by BEL or ST
            ']' | 'P' | 'X' | '^' | '_' => '\u{9d}',
            ' '..='/' => second,
            _ => return Some(end),
        };
    }
    let mut escaped = false;
    let last = chars.find(|(c, _)| match kind {
        '\u{9b}' => matches!(c, '@'..='~'),
        ' '..='/' => !matches!(c, ' '..='/'),
        _ => {
            let ends = matches!(c, '\u{7}' | '\u{9c}') || (escaped && *c == '\\');
            escaped = *c == '\u{1b}';
            ends
        }
    });
    last.map(|(_, end)| end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_that_controls_the_terminal_is_left() {
        for (text, clean) in [
            ("\u{1b}[31mred\u{1b}[0m \u{1b}[2J\u{9b}5Aup", "red up"),
            (
                "\u{1b}]0;title\u{7}a\u{1b}]8;;url\u{1b}\\b\u{9d}2;c\u{9c}",
                "ab",
            ),
            ("\u{1b}(Bx\u{1b}7y\u{1b}", "xy"),
            ("a\rb\u{8}c\u{0}\nd", "abcd"),
            ("\u{202e}evil\u{2066}\u{feff}\u{200f}", "evil"),
            ("a\tb", "a   b"),
            ("Привет, 世界", "Привет, 世界"),
            // Without an end
            ("a\u{1b}]b", "a"),
            ("a\u{1b}[1;2", "a"),
            // A letter in a wrong encoding, not a sequence
            ("Ð\u{9f}Ñ\u{80}Ð¸Ð²ÐµÑ\u{82}", "ÐÑÐ¸Ð²ÐµÑ"),
        ] {
            assert_eq!(sanitize(text), clean, "{text:?}");
        }
        assert_eq!(printable(format_args!("{}\u{7}", 5)), "5");
    }

    #[test]
    fn a_line_of_unfinished_sequences_takes_no_time() {
        let started = std::time::Instant::now();
        assert_eq!(sanitize(&"\u{9d}".repeat(300_000)), "");
        assert!(started.elapsed().as_secs() < 10);
    }

    #[cfg(windows)]
    #[test]
    fn letters_in_the_code_page_of_the_system() {
        // SAFETY: only asks for a number
        let letter = match unsafe { windows_sys::Win32::Globalization::GetACP() } {
            1251 => 'й',
            1252 => 'é',
            _ => return,
        };
        assert_eq!(decode(b"caf\xe9"), format!("caf{letter}"));
        assert_eq!(decode("Привет é".as_bytes()), "Привет é");
    }
}
