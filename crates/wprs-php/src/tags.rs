//! PHP 8.3.20 ext/standard/string.c::php_strip_tags_ex, no allowed tags.
//! Works on bytes; quoted attributes, declarations, PHP/XML and nested '<'
//! follow the source state machine rather than an HTML DOM parser.
pub fn strip_tags(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut state = 0;
    let mut depth = 0_usize;
    let mut quote = 0;
    let mut last = 0;
    let mut brackets = 0_i64;
    let mut xml = false;
    for (i, &byte) in input.iter().enumerate() {
        let previous = i.checked_sub(1).map_or(0, |at| input[at]);
        let next_space = input
            .get(i + 1)
            .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n' | 11 | 12));
        match state {
            0 => match byte {
                0 => (),
                b'<' if quote == 0 => {
                    if next_space {
                        out.push(byte);
                    } else {
                        last = b'<';
                        state = 1;
                    }
                }
                b'>' if depth != 0 => depth -= 1,
                b'<' | b'>' if quote != 0 => (),
                _ => out.push(byte),
            },
            1 => match byte {
                b'<' if quote == 0 && !next_space => depth += 1,
                b'>' if depth != 0 => depth -= 1,
                b'>' if quote == 0 => {
                    last = b'>';
                    if !(xml && previous == b'-') {
                        quote = 0;
                        state = 0;
                        xml = false;
                    }
                }
                b'\'' | b'"' => {
                    if quote == 0 {
                        quote = byte;
                    } else if quote == byte {
                        quote = 0;
                    }
                }
                b'!' if previous == b'<' => {
                    state = 3;
                    last = byte;
                }
                b'?' if previous == b'<' => {
                    brackets = 0;
                    state = 2;
                }
                _ => (),
            },
            2 => match byte {
                b'(' if last != b'"' && last != b'\'' => {
                    last = byte;
                    brackets += 1;
                }
                b')' if last != b'"' && last != b'\'' => {
                    last = byte;
                    brackets -= 1;
                }
                b'>' if depth != 0 => depth -= 1,
                b'>' if quote == 0 && brackets == 0 && last != b'"' && previous == b'?' => {
                    quote = 0;
                    state = 0;
                }
                b'\'' | b'"' if previous != b'\\' => {
                    if last == byte {
                        last = 0;
                    } else if last != b'\\' {
                        last = byte;
                    }
                    if quote == 0 {
                        quote = byte;
                    } else if quote == byte {
                        quote = 0;
                    }
                }
                b'l' | b'L' if i > 4 && input[i - 4..i].eq_ignore_ascii_case(b"<?xm") => {
                    state = 1;
                    xml = true;
                }
                _ => (),
            },
            3 => match byte {
                b'>' if depth != 0 => depth -= 1,
                b'>' if quote == 0 => {
                    quote = 0;
                    state = 0;
                }
                b'\'' | b'"' if previous != b'\\' => {
                    if quote == 0 {
                        quote = byte;
                    } else if quote == byte {
                        quote = 0;
                    }
                }
                b'-' if i >= 2 && input[i - 2..i] == *b"!-" => state = 4,
                b'e' | b'E' if i > 6 && input[i - 6..i].eq_ignore_ascii_case(b"doctyp") => {
                    state = 1
                }
                _ => (),
            },
            4 => {
                if byte == b'>' && quote == 0 && i >= 2 && input[i - 2..i] == *b"--" {
                    state = 0;
                }
            }
            _ => unreachable!("internal tag state"),
        }
    }
    out
}
