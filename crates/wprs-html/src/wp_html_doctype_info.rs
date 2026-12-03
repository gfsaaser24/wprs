//! wp-includes/html-api/class-wp-html-doctype-info.php.
//!
//! Byte-oriented port of WP_HTML_Doctype_Info: parses a DOCTYPE token and
//! derives the indicated compatibility mode.

const WS: &[u8] = b" \t\n\x0c\r";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompatibilityMode {
    Quirks,
    LimitedQuirks,
    NoQuirks,
}

impl CompatibilityMode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Quirks => "quirks",
            Self::LimitedQuirks => "limited-quirks",
            Self::NoQuirks => "no-quirks",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoctypeInfo {
    pub name: Option<Vec<u8>>,
    pub public_identifier: Option<Vec<u8>>,
    pub system_identifier: Option<Vec<u8>>,
    pub indicated_compatibility_mode: CompatibilityMode,
}

const QUIRKS_PREFIXES: &[&str] = &[
    "+//silmaril//dtd html pro v0r11 19970101//",
    "-//as//dtd html 3.0 aswedit + extensions//",
    "-//advasoft ltd//dtd html 3.0 aswedit + extensions//",
    "-//ietf//dtd html 2.0 level 1//",
    "-//ietf//dtd html 2.0 level 2//",
    "-//ietf//dtd html 2.0 strict level 1//",
    "-//ietf//dtd html 2.0 strict level 2//",
    "-//ietf//dtd html 2.0 strict//",
    "-//ietf//dtd html 2.0//",
    "-//ietf//dtd html 2.1e//",
    "-//ietf//dtd html 3.0//",
    "-//ietf//dtd html 3.2 final//",
    "-//ietf//dtd html 3.2//",
    "-//ietf//dtd html 3//",
    "-//ietf//dtd html level 0//",
    "-//ietf//dtd html level 1//",
    "-//ietf//dtd html level 2//",
    "-//ietf//dtd html level 3//",
    "-//ietf//dtd html strict level 0//",
    "-//ietf//dtd html strict level 1//",
    "-//ietf//dtd html strict level 2//",
    "-//ietf//dtd html strict level 3//",
    "-//ietf//dtd html strict//",
    "-//ietf//dtd html//",
    "-//metrius//dtd metrius presentational//",
    "-//microsoft//dtd internet explorer 2.0 html strict//",
    "-//microsoft//dtd internet explorer 2.0 html//",
    "-//microsoft//dtd internet explorer 2.0 tables//",
    "-//microsoft//dtd internet explorer 3.0 html strict//",
    "-//microsoft//dtd internet explorer 3.0 html//",
    "-//microsoft//dtd internet explorer 3.0 tables//",
    "-//netscape comm. corp.//dtd html//",
    "-//netscape comm. corp.//dtd strict html//",
    "-//o'reilly and associates//dtd html 2.0//",
    "-//o'reilly and associates//dtd html extended 1.0//",
    "-//o'reilly and associates//dtd html extended relaxed 1.0//",
    "-//sq//dtd html 2.0 hotmetal + extensions//",
    "-//softquad software//dtd hotmetal pro 6.0::19990601::extensions to html 4.0//",
    "-//softquad//dtd hotmetal pro 4.0::19971010::extensions to html 4.0//",
    "-//spyglass//dtd html 2.0 extended//",
    "-//sun microsystems corp.//dtd hotjava html//",
    "-//sun microsystems corp.//dtd hotjava strict html//",
    "-//w3c//dtd html 3 1995-03-24//",
    "-//w3c//dtd html 3.2 draft//",
    "-//w3c//dtd html 3.2 final//",
    "-//w3c//dtd html 3.2//",
    "-//w3c//dtd html 3.2s draft//",
    "-//w3c//dtd html 4.0 frameset//",
    "-//w3c//dtd html 4.0 transitional//",
    "-//w3c//dtd html experimental 19960712//",
    "-//w3c//dtd html experimental 970421//",
    "-//w3c//dtd w3 html//",
    "-//w3o//dtd w3 html 3.0//",
    "-//webtechs//dtd mozilla html 2.0//",
    "-//webtechs//dtd mozilla html//",
];

fn lower(s: &[u8]) -> Vec<u8> {
    s.to_ascii_lowercase()
}

fn starts_with_any(haystack: &[u8], prefixes: &[&str]) -> bool {
    prefixes.iter().any(|p| haystack.starts_with(p.as_bytes()))
}

fn replace_nul(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for &c in s {
        if c == 0 {
            out.extend_from_slice("\u{fffd}".as_bytes());
        } else {
            out.push(c);
        }
    }
    out
}

/// strspn( $s, $mask, $at, $len ): bytes of `mask` at `at`, within `len` when given.
fn strspn(s: &[u8], mask: &[u8], at: usize, len: Option<usize>) -> usize {
    let Some(rest) = s.get(at..) else { return 0 };
    let rest = len.map_or(rest, |l| &rest[..l.min(rest.len())]);
    rest.iter().take_while(|c| mask.contains(c)).count()
}

fn strcspn(s: &[u8], mask: &[u8], at: usize, len: Option<usize>) -> usize {
    let Some(rest) = s.get(at..) else { return 0 };
    let rest = len.map_or(rest, |l| &rest[..l.min(rest.len())]);
    rest.iter().take_while(|c| !mask.contains(c)).count()
}

fn compare_ci(s: &[u8], at: usize, needle: &[u8]) -> bool {
    s.get(at..at + needle.len())
        .is_some_and(|w| w.eq_ignore_ascii_case(needle))
}

impl DoctypeInfo {
    /// The private constructor.
    fn new(
        name: Option<Vec<u8>>,
        public_identifier: Option<Vec<u8>>,
        system_identifier: Option<Vec<u8>>,
        force_quirks_flag: bool,
    ) -> Self {
        let mode = Self::mode(
            name.as_deref(),
            public_identifier.as_deref(),
            system_identifier.as_deref(),
            force_quirks_flag,
        );
        Self {
            name,
            public_identifier,
            system_identifier,
            indicated_compatibility_mode: mode,
        }
    }

    fn mode(
        name: Option<&[u8]>,
        public_identifier: Option<&[u8]>,
        system_identifier: Option<&[u8]>,
        force_quirks_flag: bool,
    ) -> CompatibilityMode {
        use CompatibilityMode::*;
        if force_quirks_flag {
            return Quirks;
        }
        if name == Some(b"html") && public_identifier.is_none() && system_identifier.is_none() {
            return NoQuirks;
        }
        if name != Some(b"html") {
            return Quirks;
        }
        let public = lower(public_identifier.unwrap_or(b""));
        let system = lower(system_identifier.unwrap_or(b""));
        if public == b"-//w3o//dtd w3 html strict 3.0//en//"
            || public == b"-/w3c/dtd html 4.0 transitional/en"
            || public == b"html"
        {
            return Quirks;
        }
        if system == b"http://www.ibm.com/data/dtd/v11/ibmxhtml1-transitional.dtd" {
            return Quirks;
        }
        if public.is_empty() {
            return NoQuirks;
        }
        if starts_with_any(&public, QUIRKS_PREFIXES) {
            return Quirks;
        }
        let frameset_or_transitional = starts_with_any(
            &public,
            &[
                "-//w3c//dtd html 4.01 frameset//",
                "-//w3c//dtd html 4.01 transitional//",
            ],
        );
        if system.is_empty() && frameset_or_transitional {
            return Quirks;
        }
        if starts_with_any(
            &public,
            &[
                "-//w3c//dtd xhtml 1.0 frameset//",
                "-//w3c//dtd xhtml 1.0 transitional//",
            ],
        ) {
            return LimitedQuirks;
        }
        if !system.is_empty() && frameset_or_transitional {
            return LimitedQuirks;
        }
        NoQuirks
    }

    /// WP_HTML_Doctype_Info::from_doctype_token
    pub fn from_doctype_token(doctype_html: &[u8]) -> Option<Self> {
        if doctype_html.is_empty() {
            return None;
        }
        let end = doctype_html.len() - 1;
        if end < 9 || !compare_ci(doctype_html, 0, b"<!DOCTYPE") {
            return None;
        }
        let mut at = 9;
        if doctype_html[end] != b'>' || strcspn(doctype_html, b">", at, None) + at < end {
            return None;
        }
        // Newline normalization.
        let mut html = Vec::with_capacity(doctype_html.len());
        let mut i = 0;
        while i < doctype_html.len() {
            if doctype_html[i] == b'\r' {
                html.push(b'\n');
                if doctype_html.get(i + 1) == Some(&b'\n') {
                    i += 1;
                }
            } else {
                html.push(doctype_html[i]);
            }
            i += 1;
        }
        let doctype_html = html;
        let end = doctype_html.len() - 1;
        at += strspn(&doctype_html, WS, at, None);
        let mut name: Option<Vec<u8>> = None;
        let mut public_id: Option<Vec<u8>> = None;
        let mut system_id: Option<Vec<u8>> = None;
        if at >= end {
            return Some(Self::new(name, public_id, system_id, true));
        }
        let name_length = strcspn(&doctype_html, WS, at, Some(end - at));
        name = Some(replace_nul(&lower(&doctype_html[at..at + name_length])));
        at += name_length;
        at += strspn(&doctype_html, WS, at, Some(end - at));
        if at >= end {
            return Some(Self::new(name, public_id, system_id, false));
        }
        if at + 6 >= end {
            return Some(Self::new(name, public_id, system_id, true));
        }
        // 0: public identifier next, 1: system identifier next.
        let mut stage;
        if compare_ci(&doctype_html, at, b"PUBLIC") {
            at += 6;
            at += strspn(&doctype_html, WS, at, Some(end - at));
            if at >= end {
                return Some(Self::new(name, public_id, system_id, true));
            }
            stage = 0;
        } else if compare_ci(&doctype_html, at, b"SYSTEM") {
            at += 6;
            at += strspn(&doctype_html, WS, at, Some(end - at));
            if at >= end {
                return Some(Self::new(name, public_id, system_id, true));
            }
            stage = 1;
        } else {
            return Some(Self::new(name, public_id, system_id, true));
        }
        if stage == 0 {
            let closer = doctype_html[at];
            if closer != b'"' && closer != b'\'' {
                return Some(Self::new(name, public_id, system_id, true));
            }
            at += 1;
            let len = strcspn(&doctype_html, &[closer], at, Some(end - at));
            public_id = Some(replace_nul(&doctype_html[at..at + len]));
            at += len;
            if at >= end || doctype_html[at] != closer {
                return Some(Self::new(name, public_id, system_id, true));
            }
            at += 1;
            at += strspn(&doctype_html, WS, at, Some(end - at));
            if at >= end {
                return Some(Self::new(name, public_id, system_id, false));
            }
            stage = 1;
        }
        debug_assert_eq!(stage, 1);
        let closer = doctype_html[at];
        if closer != b'"' && closer != b'\'' {
            return Some(Self::new(name, public_id, system_id, true));
        }
        at += 1;
        let len = strcspn(&doctype_html, &[closer], at, Some(end - at));
        system_id = Some(replace_nul(&doctype_html[at..at + len]));
        at += len;
        if at >= end || doctype_html[at] != closer {
            return Some(Self::new(name, public_id, system_id, true));
        }
        Some(Self::new(name, public_id, system_id, false))
    }
}
