//! Port of `SimplePie_Decode_HTML_Entities`
//! (`wp-includes/SimplePie/library/SimplePie/Decode/HTML/Entities.php`).
use crate::ai_client::{key, weak_string};
use crate::requests::Thrown;
use crate::simplepie::misc::codepoint_to_utf8;
use wprs_php::{PhpArray, Value};

pub const CLASS: &str = "SimplePie_Decode_HTML_Entities";

fn kv(pairs: &[(&str, Value)]) -> PhpArray {
    let mut a = PhpArray::new();
    for (k, v) in pairs {
        a.insert(key(k.as_bytes()), v.clone());
    }
    a
}

fn get<'a>(arr: &'a PhpArray, name: &str) -> Option<&'a Value> {
    arr.get(&key(name.as_bytes()))
}

fn windows_1252_special(cp: i64) -> Option<&'static [u8]> {
    Some(match cp {
        0x0D => b"\x0A",
        0x80 => b"\xE2\x82\xAC",
        0x81 | 0x8D | 0x8F | 0x90 | 0x9D => b"\xEF\xBF\xBD",
        0x82 => b"\xE2\x80\x9A",
        0x83 => b"\xC6\x92",
        0x84 => b"\xE2\x80\x9E",
        0x85 => b"\xE2\x80\xA6",
        0x86 => b"\xE2\x80\xA0",
        0x87 => b"\xE2\x80\xA1",
        0x88 => b"\xCB\x86",
        0x89 => b"\xE2\x80\xB0",
        0x8A => b"\xC5\xA0",
        0x8B => b"\xE2\x80\xB9",
        0x8C => b"\xC5\x92",
        0x8E => b"\xC5\xBD",
        0x91 => b"\xE2\x80\x98",
        0x92 => b"\xE2\x80\x99",
        0x93 => b"\xE2\x80\x9C",
        0x94 => b"\xE2\x80\x9D",
        0x95 => b"\xE2\x80\xA2",
        0x96 => b"\xE2\x80\x93",
        0x97 => b"\xE2\x80\x94",
        0x98 => b"\xCB\x9C",
        0x99 => b"\xE2\x84\xA2",
        0x9A => b"\xC5\xA1",
        0x9B => b"\xE2\x80\xBA",
        0x9C => b"\xC5\x93",
        0x9E => b"\xC5\xBE",
        0x9F => b"\xC5\xB8",
        _ => return None,
    })
}

fn lookup_entity(name: &[u8]) -> Option<&'static [u8]> {
    Some(match name {
        b"Aacute" | b"Aacute;" => b"\xC3\x81",
        b"aacute" | b"aacute;" => b"\xC3\xA1",
        b"Acirc" | b"Acirc;" => b"\xC3\x82",
        b"acirc" | b"acirc;" => b"\xC3\xA2",
        b"acute" | b"acute;" => b"\xC2\xB4",
        b"AElig" | b"AElig;" => b"\xC3\x86",
        b"aelig" | b"aelig;" => b"\xC3\xA6",
        b"Agrave" | b"Agrave;" => b"\xC3\x80",
        b"agrave" | b"agrave;" => b"\xC3\xA0",
        b"alefsym;" => b"\xE2\x84\xB5",
        b"Alpha;" => b"\xCE\x91",
        b"alpha;" => b"\xCE\xB1",
        b"AMP" | b"amp" | b"AMP;" | b"amp;" => b"\x26",
        b"and;" => b"\xE2\x88\xA7",
        b"ang;" => b"\xE2\x88\xA0",
        b"apos;" => b"\x27",
        b"Aring" | b"Aring;" => b"\xC3\x85",
        b"aring" | b"aring;" => b"\xC3\xA5",
        b"asymp;" => b"\xE2\x89\x88",
        b"Atilde" | b"Atilde;" => b"\xC3\x83",
        b"atilde" | b"atilde;" => b"\xC3\xA3",
        b"Auml" | b"Auml;" => b"\xC3\x84",
        b"auml" | b"auml;" => b"\xC3\xA4",
        b"bdquo;" => b"\xE2\x80\x9E",
        b"Beta;" => b"\xCE\x92",
        b"beta;" => b"\xCE\xB2",
        b"brvbar" | b"brvbar;" => b"\xC2\xA6",
        b"bull;" => b"\xE2\x80\xA2",
        b"cap;" => b"\xE2\x88\xA9",
        b"Ccedil" | b"Ccedil;" => b"\xC3\x87",
        b"ccedil" | b"ccedil;" => b"\xC3\xA7",
        b"cedil" | b"cedil;" => b"\xC2\xB8",
        b"cent" | b"cent;" => b"\xC2\xA2",
        b"Chi;" => b"\xCE\xA7",
        b"chi;" => b"\xCF\x87",
        b"circ;" => b"\xCB\x86",
        b"clubs;" => b"\xE2\x99\xA3",
        b"cong;" => b"\xE2\x89\x85",
        b"COPY" | b"copy" | b"COPY;" | b"copy;" => b"\xC2\xA9",
        b"crarr;" => b"\xE2\x86\xB5",
        b"cup;" => b"\xE2\x88\xAA",
        b"curren" | b"curren;" => b"\xC2\xA4",
        b"Dagger;" => b"\xE2\x80\xA1",
        b"dagger;" => b"\xE2\x80\xA0",
        b"dArr;" => b"\xE2\x87\x93",
        b"darr;" => b"\xE2\x86\x93",
        b"deg" | b"deg;" => b"\xC2\xB0",
        b"Delta;" => b"\xCE\x94",
        b"delta;" => b"\xCE\xB4",
        b"diams;" => b"\xE2\x99\xA6",
        b"divide" | b"divide;" => b"\xC3\xB7",
        b"Eacute" | b"Eacute;" => b"\xC3\x89",
        b"eacute" | b"eacute;" => b"\xC3\xA9",
        b"Ecirc" | b"Ecirc;" => b"\xC3\x8A",
        b"ecirc" | b"ecirc;" => b"\xC3\xAA",
        b"Egrave" | b"Egrave;" => b"\xC3\x88",
        b"egrave" | b"egrave;" => b"\xC3\xA8",
        b"empty;" => b"\xE2\x88\x85",
        b"emsp;" => b"\xE2\x80\x83",
        b"ensp;" => b"\xE2\x80\x82",
        b"Epsilon;" => b"\xCE\x95",
        b"epsilon;" => b"\xCE\xB5",
        b"equiv;" => b"\xE2\x89\xA1",
        b"Eta;" => b"\xCE\x97",
        b"eta;" => b"\xCE\xB7",
        b"ETH" | b"ETH;" => b"\xC3\x90",
        b"eth" | b"eth;" => b"\xC3\xB0",
        b"Euml" | b"Euml;" => b"\xC3\x8B",
        b"euml" | b"euml;" => b"\xC3\xAB",
        b"euro;" => b"\xE2\x82\xAC",
        b"exist;" => b"\xE2\x88\x83",
        b"fnof;" => b"\xC6\x92",
        b"forall;" => b"\xE2\x88\x80",
        b"frac12" | b"frac12;" => b"\xC2\xBD",
        b"frac14" | b"frac14;" => b"\xC2\xBC",
        b"frac34" | b"frac34;" => b"\xC2\xBE",
        b"frasl;" => b"\xE2\x81\x84",
        b"Gamma;" => b"\xCE\x93",
        b"gamma;" => b"\xCE\xB3",
        b"ge;" => b"\xE2\x89\xA5",
        b"GT" | b"gt" | b"GT;" | b"gt;" => b"\x3E",
        b"hArr;" => b"\xE2\x87\x94",
        b"harr;" => b"\xE2\x86\x94",
        b"hearts;" => b"\xE2\x99\xA5",
        b"hellip;" => b"\xE2\x80\xA6",
        b"Iacute" | b"Iacute;" => b"\xC3\x8D",
        b"iacute" | b"iacute;" => b"\xC3\xAD",
        b"Icirc" | b"Icirc;" => b"\xC3\x8E",
        b"icirc" | b"icirc;" => b"\xC3\xAE",
        b"iexcl" | b"iexcl;" => b"\xC2\xA1",
        b"Igrave" | b"Igrave;" => b"\xC3\x8C",
        b"igrave" | b"igrave;" => b"\xC3\xAC",
        b"image;" => b"\xE2\x84\x91",
        b"infin;" => b"\xE2\x88\x9E",
        b"int;" => b"\xE2\x88\xAB",
        b"Iota;" => b"\xCE\x99",
        b"iota;" => b"\xCE\xB9",
        b"iquest" | b"iquest;" => b"\xC2\xBF",
        b"isin;" => b"\xE2\x88\x88",
        b"Iuml" | b"Iuml;" => b"\xC3\x8F",
        b"iuml" | b"iuml;" => b"\xC3\xAF",
        b"Kappa;" => b"\xCE\x9A",
        b"kappa;" => b"\xCE\xBA",
        b"Lambda;" => b"\xCE\x9B",
        b"lambda;" => b"\xCE\xBB",
        b"lang;" => b"\xE3\x80\x88",
        b"laquo" | b"laquo;" => b"\xC2\xAB",
        b"lArr;" => b"\xE2\x87\x90",
        b"larr;" => b"\xE2\x86\x90",
        b"lceil;" => b"\xE2\x8C\x88",
        b"ldquo;" => b"\xE2\x80\x9C",
        b"le;" => b"\xE2\x89\xA4",
        b"lfloor;" => b"\xE2\x8C\x8A",
        b"lowast;" => b"\xE2\x88\x97",
        b"loz;" => b"\xE2\x97\x8A",
        b"lrm;" => b"\xE2\x80\x8E",
        b"lsaquo;" => b"\xE2\x80\xB9",
        b"lsquo;" => b"\xE2\x80\x98",
        b"LT" | b"lt" | b"LT;" | b"lt;" => b"\x3C",
        b"macr" | b"macr;" => b"\xC2\xAF",
        b"mdash;" => b"\xE2\x80\x94",
        b"micro" | b"micro;" => b"\xC2\xB5",
        b"middot" | b"middot;" => b"\xC2\xB7",
        b"minus;" => b"\xE2\x88\x92",
        b"Mu;" => b"\xCE\x9C",
        b"mu;" => b"\xCE\xBC",
        b"nabla;" => b"\xE2\x88\x87",
        b"nbsp" | b"nbsp;" => b"\xC2\xA0",
        b"ndash;" => b"\xE2\x80\x93",
        b"ne;" => b"\xE2\x89\xA0",
        b"ni;" => b"\xE2\x88\x8B",
        b"not" | b"not;" => b"\xC2\xAC",
        b"notin;" => b"\xE2\x88\x89",
        b"nsub;" => b"\xE2\x8A\x84",
        b"Ntilde" | b"Ntilde;" => b"\xC3\x91",
        b"ntilde" | b"ntilde;" => b"\xC3\xB1",
        b"Nu;" => b"\xCE\x9D",
        b"nu;" => b"\xCE\xBD",
        b"Oacute" | b"Oacute;" => b"\xC3\x93",
        b"oacute" | b"oacute;" => b"\xC3\xB3",
        b"Ocirc" | b"Ocirc;" => b"\xC3\x94",
        b"ocirc" | b"ocirc;" => b"\xC3\xB4",
        b"OElig;" => b"\xC5\x92",
        b"oelig;" => b"\xC5\x93",
        b"Ograve" | b"Ograve;" => b"\xC3\x92",
        b"ograve" | b"ograve;" => b"\xC3\xB2",
        b"oline;" => b"\xE2\x80\xBE",
        b"Omega;" => b"\xCE\xA9",
        b"omega;" => b"\xCF\x89",
        b"Omicron;" => b"\xCE\x9F",
        b"omicron;" => b"\xCE\xBF",
        b"oplus;" => b"\xE2\x8A\x95",
        b"or;" => b"\xE2\x88\xA8",
        b"ordf" | b"ordf;" => b"\xC2\xAA",
        b"ordm" | b"ordm;" => b"\xC2\xBA",
        b"Oslash" | b"Oslash;" => b"\xC3\x98",
        b"oslash" | b"oslash;" => b"\xC3\xB8",
        b"Otilde" | b"Otilde;" => b"\xC3\x95",
        b"otilde" | b"otilde;" => b"\xC3\xB5",
        b"otimes;" => b"\xE2\x8A\x97",
        b"Ouml" | b"Ouml;" => b"\xC3\x96",
        b"ouml" | b"ouml;" => b"\xC3\xB6",
        b"para" | b"para;" => b"\xC2\xB6",
        b"part;" => b"\xE2\x88\x82",
        b"permil;" => b"\xE2\x80\xB0",
        b"perp;" => b"\xE2\x8A\xA5",
        b"Phi;" => b"\xCE\xA6",
        b"phi;" => b"\xCF\x86",
        b"Pi;" => b"\xCE\xA0",
        b"pi;" => b"\xCF\x80",
        b"piv;" => b"\xCF\x96",
        b"plusmn" | b"plusmn;" => b"\xC2\xB1",
        b"pound" | b"pound;" => b"\xC2\xA3",
        b"Prime;" => b"\xE2\x80\xB3",
        b"prime;" => b"\xE2\x80\xB2",
        b"prod;" => b"\xE2\x88\x8F",
        b"prop;" => b"\xE2\x88\x9D",
        b"Psi;" => b"\xCE\xA8",
        b"psi;" => b"\xCF\x88",
        b"QUOT" | b"quot" | b"QUOT;" | b"quot;" => b"\x22",
        b"radic;" => b"\xE2\x88\x9A",
        b"rang;" => b"\xE3\x80\x89",
        b"raquo" | b"raquo;" => b"\xC2\xBB",
        b"rArr;" => b"\xE2\x87\x92",
        b"rarr;" => b"\xE2\x86\x92",
        b"rceil;" => b"\xE2\x8C\x89",
        b"rdquo;" => b"\xE2\x80\x9D",
        b"real;" => b"\xE2\x84\x9C",
        b"REG" | b"reg" | b"REG;" | b"reg;" => b"\xC2\xAE",
        b"rfloor;" => b"\xE2\x8C\x8B",
        b"Rho;" => b"\xCE\xA1",
        b"rho;" => b"\xCF\x81",
        b"rlm;" => b"\xE2\x80\x8F",
        b"rsaquo;" => b"\xE2\x80\xBA",
        b"rsquo;" => b"\xE2\x80\x99",
        b"sbquo;" => b"\xE2\x80\x9A",
        b"Scaron;" => b"\xC5\xA0",
        b"scaron;" => b"\xC5\xA1",
        b"sdot;" => b"\xE2\x8B\x85",
        b"sect" | b"sect;" => b"\xC2\xA7",
        b"shy" | b"shy;" => b"\xC2\xAD",
        b"Sigma;" => b"\xCE\xA3",
        b"sigma;" => b"\xCF\x83",
        b"sigmaf;" => b"\xCF\x82",
        b"sim;" => b"\xE2\x88\xBC",
        b"spades;" => b"\xE2\x99\xA0",
        b"sub;" => b"\xE2\x8A\x82",
        b"sube;" => b"\xE2\x8A\x86",
        b"sum;" => b"\xE2\x88\x91",
        b"sup;" => b"\xE2\x8A\x83",
        b"sup1" | b"sup1;" => b"\xC2\xB9",
        b"sup2" | b"sup2;" => b"\xC2\xB2",
        b"sup3" | b"sup3;" => b"\xC2\xB3",
        b"supe;" => b"\xE2\x8A\x87",
        b"szlig" | b"szlig;" => b"\xC3\x9F",
        b"Tau;" => b"\xCE\xA4",
        b"tau;" => b"\xCF\x84",
        b"there4;" => b"\xE2\x88\xB4",
        b"Theta;" => b"\xCE\x98",
        b"theta;" => b"\xCE\xB8",
        b"thetasym;" => b"\xCF\x91",
        b"thinsp;" => b"\xE2\x80\x89",
        b"THORN" | b"THORN;" => b"\xC3\x9E",
        b"thorn" | b"thorn;" => b"\xC3\xBE",
        b"tilde;" => b"\xCB\x9C",
        b"times" | b"times;" => b"\xC3\x97",
        b"TRADE;" | b"trade;" => b"\xE2\x84\xA2",
        b"Uacute" | b"Uacute;" => b"\xC3\x9A",
        b"uacute" | b"uacute;" => b"\xC3\xBA",
        b"uArr;" => b"\xE2\x87\x91",
        b"uarr;" => b"\xE2\x86\x91",
        b"Ucirc" | b"Ucirc;" => b"\xC3\x9B",
        b"ucirc" | b"ucirc;" => b"\xC3\xBB",
        b"Ugrave" | b"Ugrave;" => b"\xC3\x99",
        b"ugrave" | b"ugrave;" => b"\xC3\xB9",
        b"uml" | b"uml;" => b"\xC2\xA8",
        b"upsih;" => b"\xCF\x92",
        b"Upsilon;" => b"\xCE\xA5",
        b"upsilon;" => b"\xCF\x85",
        b"Uuml" | b"Uuml;" => b"\xC3\x9C",
        b"uuml" | b"uuml;" => b"\xC3\xBC",
        b"weierp;" => b"\xE2\x84\x98",
        b"Xi;" => b"\xCE\x9E",
        b"xi;" => b"\xCE\xBE",
        b"Yacute" | b"Yacute;" => b"\xC3\x9D",
        b"yacute" | b"yacute;" => b"\xC3\xBD",
        b"yen" | b"yen;" => b"\xC2\xA5",
        b"yuml" | b"yuml;" => b"\xC3\xBF",
        b"Yuml;" => b"\xC5\xB8",
        b"Zeta;" => b"\xCE\x96",
        b"zeta;" => b"\xCE\xB6",
        b"zwj;" => b"\xE2\x80\x8D",
        b"zwnj;" => b"\xE2\x80\x8C",
        _ => return None,
    })
}

fn substr_replace(data: &mut Vec<u8>, repl: &[u8], start: i64, len: usize) {
    let dlen = data.len() as i64;
    let s = if start < 0 {
        (dlen + start).max(0) as usize
    } else {
        (start as usize).min(data.len())
    };
    let e = s.saturating_add(len).min(data.len());
    data.splice(s..e, repl.iter().copied());
}

#[derive(Clone, Debug, Default)]
pub struct DecodeHtmlEntities {
    pub data: Vec<u8>,
    pub consumed: Vec<u8>,
    pub position: i64,
}

impl DecodeHtmlEntities {
    pub const CLASS: &'static str = CLASS;

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{CLASS}::__construct");
        let data = weak_string(&f, 1, "data", args.first().unwrap_or(&Value::Null))?;
        Ok(Self {
            data,
            consumed: Vec::new(),
            position: 0,
        })
    }

    pub fn from_bytes(data: Vec<u8>) -> Self {
        Self {
            data,
            consumed: Vec::new(),
            position: 0,
        }
    }

    pub fn parse(&mut self) -> Vec<u8> {
        loop {
            let dlen = self.data.len() as i64;
            let start_i64 = if self.position < 0 {
                dlen + self.position
            } else {
                self.position
            };
            if start_i64 < 0 || start_i64 >= dlen {
                break;
            }
            let start = start_i64 as usize;
            let Some(rel) = self.data[start..].iter().position(|&b| b == b'&') else {
                break;
            };
            self.position = (start + rel) as i64;
            self.consume_byte();
            self.entity();
            self.consumed.clear();
        }
        self.data.clone()
    }

    pub fn consume_byte(&mut self) -> Option<u8> {
        if self.position >= 0 && (self.position as usize) < self.data.len() {
            let b = self.data[self.position as usize];
            self.consumed.push(b);
            self.position += 1;
            Some(b)
        } else {
            None
        }
    }

    pub fn consume(&mut self) -> Value {
        match self.consume_byte() {
            Some(b) => Value::String(vec![b]),
            None => Value::Bool(false),
        }
    }

    pub fn consume_range_bytes(&mut self, chars: &[u8]) -> Option<Vec<u8>> {
        if self.position < 0 || (self.position as usize) >= self.data.len() {
            return None;
        }
        let start = self.position as usize;
        let len = self.data[start..]
            .iter()
            .take_while(|b| chars.contains(b))
            .count();
        if len > 0 {
            let out = self.data[start..start + len].to_vec();
            self.consumed.extend_from_slice(&out);
            self.position += len as i64;
            Some(out)
        } else {
            None
        }
    }

    pub fn consume_range(&mut self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{CLASS}::consume_range");
        let chars = weak_string(&f, 1, "chars", args.first().unwrap_or(&Value::Null))?;
        Ok(match self.consume_range_bytes(&chars) {
            Some(v) => Value::String(v),
            None => Value::Bool(false),
        })
    }

    pub fn unconsume(&mut self) {
        self.consumed.pop();
        self.position -= 1;
    }

    pub fn entity(&mut self) {
        match self.consume_byte() {
            Some(0x09 | 0x0A | 0x0B | 0x0C | 0x20 | 0x3C | 0x26) | None => {}
            Some(0x23) => {
                let (range, hex): (&[u8], bool) = match self.consume_byte() {
                    Some(0x78 | 0x58) => (b"0123456789ABCDEFabcdef", true),
                    _ => {
                        self.unconsume();
                        (b"0123456789", false)
                    }
                };
                if let Some(cp_bytes) = self.consume_range_bytes(range)
                    && !cp_bytes.is_empty()
                    && cp_bytes != b"0"
                {
                    let cp: i64 = if hex {
                        let mut acc: f64 = 0.0;
                        for &b in &cp_bytes {
                            let d = match b {
                                b'0'..=b'9' => (b - b'0') as f64,
                                b'a'..=b'f' => (b - b'a' + 10) as f64,
                                b'A'..=b'F' => (b - b'A' + 10) as f64,
                                _ => 0.0,
                            };
                            acc = acc * 16.0 + d;
                        }
                        if acc >= i64::MAX as f64 {
                            i64::MAX
                        } else {
                            acc as i64
                        }
                    } else {
                        String::from_utf8_lossy(&cp_bytes)
                            .parse::<i64>()
                            .unwrap_or(i64::MAX)
                    };
                    let replacement: Vec<u8> = if let Some(sp) = windows_1252_special(cp) {
                        sp.to_vec()
                    } else {
                        codepoint_to_utf8(cp).unwrap_or_default()
                    };
                    let next = self.consume_byte();
                    if !matches!(next, Some(b';') | None) {
                        self.unconsume();
                    }
                    let consumed_len = self.consumed.len();
                    let start = self.position - consumed_len as i64;
                    substr_replace(&mut self.data, &replacement, start, consumed_len);
                    self.position += replacement.len() as i64 - consumed_len as i64;
                }
            }
            Some(_) => {
                let mut matched: Option<&'static [u8]> = None;
                let mut matched_len: usize = 0;
                let mut last_consumed_len: usize = 0;
                for _ in 0..9 {
                    if self.consume_byte().is_none() {
                        break;
                    }
                    let sub = if self.consumed.is_empty() {
                        &[][..]
                    } else {
                        &self.consumed[1..]
                    };
                    last_consumed_len = sub.len();
                    if let Some(val) = lookup_entity(sub) {
                        matched = Some(val);
                        matched_len = sub.len();
                    }
                }
                if let Some(repl) = matched {
                    let start = self.position - last_consumed_len as i64 - 1;
                    substr_replace(&mut self.data, repl, start, matched_len + 1);
                    self.position += repl.len() as i64 - last_consumed_len as i64 - 1;
                }
            }
        }
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: CLASS.to_owned(),
            properties: kv(&[
                ("data", Value::String(self.data.clone())),
                ("consumed", Value::String(self.consumed.clone())),
                ("position", Value::Int(self.position)),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != CLASS {
            return None;
        }
        let Value::String(data) = get(properties, "data")? else {
            return None;
        };
        let Value::String(consumed) = get(properties, "consumed")? else {
            return None;
        };
        let Value::Int(position) = get(properties, "position")? else {
            return None;
        };
        Some(Self {
            data: data.clone(),
            consumed: consumed.clone(),
            position: *position,
        })
    }
}
