//! Port of `SimplePie\Item` (`wp-includes/SimplePie/src/Item.php`).

use crate::requests::{Thrown, zend_type};
use crate::simplepie::date::ParseDate;
use crate::simplepie::enclosure::Enclosure;
use crate::simplepie::misc::{
    absolutize_url, atom_03_construct_type, atom_10_construct_type, atom_10_content_construct_type,
    is_isegment_nz_nc,
};
use crate::simplepie::registry::{CLASS as REGISTRY_CLASS, Registry};
use crate::simplepie::registry_aware::RegistryAware;
use crate::simplepie::sanitize::{CLASS as SANITIZE_CLASS, Sanitize};
use crate::simplepie::source::{
    CONSTRUCT_HTML, CONSTRUCT_IRI, CONSTRUCT_MAYBE_HTML, CONSTRUCT_TEXT,
    IANA_LINK_RELATIONS_REGISTRY, NAMESPACE_ATOM_03, NAMESPACE_ATOM_10, NAMESPACE_DC_10,
    NAMESPACE_DC_11, NAMESPACE_GEORSS, NAMESPACE_ITUNES, NAMESPACE_MEDIARSS, NAMESPACE_RSS_10,
    NAMESPACE_RSS_20, NAMESPACE_RSS_090, NAMESPACE_W3C_BASIC_GEO, Source,
};
use crate::simplepie::value_classes;
use wprs_php::{Key, PhpArray, Value};

pub const ITEM_CLASS: &str = "SimplePie\\Item";
pub const DUMMY_FEED_CLASS: &str = "WprsDummySpFeed";
pub const NAMESPACE_RDF: &[u8] = b"http://www.w3.org/1999/02/22-rdf-syntax-ns#";
pub const NAMESPACE_RSS_10_MODULES_CONTENT: &[u8] = b"http://purl.org/rss/1.0/modules/content/";

fn key(b: &[u8]) -> Key {
    Key::from_bytes(b.to_vec())
}

fn type_err(func: &str, pos: usize, name: &str, expected: &str, v: &Value) -> Thrown {
    Thrown {
        class: "TypeError",
        message: format!(
            "{func}(): Argument #{pos} (${name}) must be of type {expected}, {} given",
            zend_type(v)
        ),
    }
}

fn string_param(func: &str, pos: usize, name: &str, v: &Value) -> Result<Vec<u8>, Thrown> {
    match v {
        Value::String(b) => Ok(b.clone()),
        Value::Int(n) => Ok(n.to_string().into_bytes()),
        Value::Float(f) => Ok(Value::Float(*f).to_string_bytes()),
        Value::Bool(b) => Ok(if *b { b"1".to_vec() } else { Vec::new() }),
        _ => Err(type_err(func, pos, name, "string", v)),
    }
}

fn int_param(func: &str, pos: usize, name: &str, v: &Value) -> Result<i64, Thrown> {
    match v {
        Value::Int(n) => Ok(*n),
        Value::Float(f) => Ok(*f as i64),
        Value::Bool(b) => Ok(i64::from(*b)),
        Value::String(b) => {
            if let Ok(s) = std::str::from_utf8(b)
                && let Ok(n) = s.trim().parse::<i64>()
            {
                return Ok(n);
            }
            Err(type_err(func, pos, name, "int", v))
        }
        _ => Err(type_err(func, pos, name, "int", v)),
    }
}

fn bool_param(func: &str, pos: usize, name: &str, v: &Value) -> Result<bool, Thrown> {
    match v {
        Value::Null | Value::Array(_) | Value::Object { .. } => {
            Err(type_err(func, pos, name, "bool", v))
        }
        other => Ok(other.to_bool()),
    }
}

pub fn new_dummy_feed(args: &[Value]) -> Value {
    let base = args
        .first()
        .and_then(|v| match v {
            Value::Null => None,
            _ => Some(v.to_string_bytes()),
        })
        .unwrap_or_else(|| b"https://example.com/feed/".to_vec());
    let mut props = PhpArray::new();
    props.insert(key(b"base"), Value::String(base));
    Value::Object {
        class: DUMMY_FEED_CLASS.to_owned(),
        properties: props,
    }
}

fn feed_base(feed: &Value) -> Vec<u8> {
    if let Value::Object { properties, .. } = feed
        && let Some(v) = properties.get(&key(b"base"))
    {
        return v.to_string_bytes();
    }
    b"https://example.com/feed/".to_vec()
}

fn dummy_feed_get_base(feed: &Value, element: &PhpArray) -> Vec<u8> {
    if let Some(v) = element.get(&key(b"xml_base"))
        && !matches!(v, Value::Null)
    {
        return v.to_string_bytes();
    }
    feed_base(feed)
}

fn dummy_feed_sanitize(feed: &Value, data: &[u8], kind: i64, base: &[u8]) -> Vec<u8> {
    if (kind & CONSTRUCT_IRI) != 0 {
        let b = if base.is_empty() {
            feed_base(feed)
        } else {
            base.to_vec()
        };
        return match absolutize_url(&Value::String(data.to_vec()), &Value::String(b)) {
            Ok(Value::String(s)) => s,
            _ => Vec::new(),
        };
    }
    let s = String::from_utf8_lossy(data);
    s.trim().as_bytes().to_vec()
}

fn get_arr<'a>(a: &'a PhpArray, k: &[u8]) -> Option<&'a PhpArray> {
    match a.get(&key(k)) {
        Some(Value::Array(inner)) => Some(inner),
        _ => None,
    }
}

fn get_bytes(a: &PhpArray, k: &[u8]) -> Option<Vec<u8>> {
    match a.get(&key(k)) {
        Some(Value::Null) | None => None,
        Some(v) => Some(v.to_string_bytes()),
    }
}

fn first_elem(tags: &PhpArray) -> Option<&PhpArray> {
    match tags.get(&Key::Int(0)) {
        Some(Value::Array(inner)) => Some(inner),
        _ => None,
    }
}

fn value_obj(class_name: &str, args: &[Value]) -> Value {
    let cls = value_classes::class(class_name).expect("simplepie value class");
    let obj = value_classes::Object::new(cls, args).expect("value object");
    Value::Object {
        class: class_name.to_owned(),
        properties: obj.properties(),
    }
}

fn value_obj_to_string(v: &Value) -> Vec<u8> {
    let serialized = wprs_php::storage::php_serialize(v).unwrap_or_default();
    wprs_php::functions::md5_hex(&serialized).into_bytes()
}

fn array_unique_objects(items: Vec<Value>) -> PhpArray {
    let mut seen: Vec<Vec<u8>> = Vec::new();
    let mut out = PhpArray::new();
    for (i, item) in items.into_iter().enumerate() {
        let key_s = value_obj_to_string(&item);
        if !seen.contains(&key_s) {
            seen.push(key_s);
            out.insert(Key::Int(i as i64), item);
        }
    }
    out
}

fn array_unique_objects_reindexed(items: Vec<Value>) -> PhpArray {
    let mut seen: Vec<Vec<u8>> = Vec::new();
    let mut out = PhpArray::new();
    let mut idx = 0i64;
    for item in items {
        let key_s = value_obj_to_string(&item);
        if !seen.contains(&key_s) {
            seen.push(key_s);
            out.insert(Key::Int(idx), item);
            idx += 1;
        }
    }
    out
}

fn array_unique_strings(items: &PhpArray) -> PhpArray {
    let mut seen: Vec<Vec<u8>> = Vec::new();
    let mut out = PhpArray::new();
    for (k, v) in items.iter() {
        let s = v.to_string_bytes();
        if !seen.contains(&s) {
            seen.push(s);
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

pub(super) fn parse_georss_point(raw: &[u8]) -> Option<(f64, f64)> {
    let s = std::str::from_utf8(wprs_php::functions::trim_default(raw)).ok()?;
    let (a, b) = s.split_once(' ')?;
    if !is_georss_decimal(a) || !is_georss_decimal(b) {
        return None;
    }
    Some((a.parse::<f64>().ok()?, b.parse::<f64>().ok()?))
}

fn is_georss_decimal(s: &str) -> bool {
    let s = s.strip_prefix('-').unwrap_or(s);
    let Some((int_part, frac_part)) = s.split_once('.') else {
        return false;
    };
    !int_part.is_empty()
        && !frac_part.is_empty()
        && int_part.bytes().all(|b| b.is_ascii_digit())
        && frac_part.bytes().all(|b| b.is_ascii_digit())
}

fn php_gmdate_full(fmt: &str, ts: i64) -> String {
    const DAYS_SHORT: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const DAYS_FULL: [&str; 7] = [
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
    ];
    const MONTHS_SHORT: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const MONTHS_FULL: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let mysql = wprs_php::date::gmdate_mysql(ts);
    let mut sp = mysql.splitn(2, ' ');
    let date_part = sp.next().unwrap_or("1970-01-01");
    let time_part = sp.next().unwrap_or("00:00:00");
    let mut dp = date_part.split('-');
    let y = dp.next().unwrap_or("1970");
    let mo = dp.next().unwrap_or("01");
    let d = dp.next().unwrap_or("01");
    let mut tp = time_part.split(':');
    let h = tp.next().unwrap_or("00");
    let i = tp.next().unwrap_or("00");
    let s = tp.next().unwrap_or("00");
    let month: usize = mo.parse().unwrap_or(1).clamp(1, 12);
    let hour24: u32 = h.parse().unwrap_or(0);
    let hour12 = match hour24 % 12 {
        0 => 12,
        n => n,
    };
    let wd = ts.div_euclid(86_400).rem_euclid(7) as usize;
    let mut out = String::new();
    let mut chars = fmt.chars();
    while let Some(c) = chars.next() {
        match c {
            'D' => out.push_str(DAYS_SHORT[wd]),
            'l' => out.push_str(DAYS_FULL[wd]),
            'd' => out.push_str(d),
            'j' => out.push_str(d.trim_start_matches('0')),
            'M' => out.push_str(MONTHS_SHORT[month - 1]),
            'F' => out.push_str(MONTHS_FULL[month - 1]),
            'm' => out.push_str(mo),
            'n' => out.push_str(&month.to_string()),
            'Y' => out.push_str(y),
            'y' => out.push_str(&y[y.len().saturating_sub(2)..]),
            'H' => out.push_str(h),
            'G' => out.push_str(&hour24.to_string()),
            'h' => out.push_str(&format!("{hour12:02}")),
            'g' => out.push_str(&hour12.to_string()),
            'a' => out.push_str(if hour24 < 12 { "am" } else { "pm" }),
            'A' => out.push_str(if hour24 < 12 { "AM" } else { "PM" }),
            'i' => out.push_str(i),
            's' => out.push_str(s),
            'U' => out.push_str(&ts.to_string()),
            'r' => out.push_str(&php_gmdate_full("D, d M Y H:i:s +0000", ts)),
            '\\' => {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            }
            other => out.push(other),
        }
    }
    out
}

fn php_strftime_utc(fmt: &str, ts: i64) -> Vec<u8> {
    let mut out = String::new();
    let mut chars = fmt.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let Some(spec) = chars.next() else {
            out.push('%');
            break;
        };
        let piece: String = match spec {
            '%' => "%".to_owned(),
            'Y' => wprs_php::date::gmdate("Y", ts).unwrap_or_default(),
            'y' => wprs_php::date::gmdate("y", ts).unwrap_or_default(),
            'm' => wprs_php::date::gmdate("m", ts).unwrap_or_default(),
            'd' => wprs_php::date::gmdate("d", ts).unwrap_or_default(),
            'e' => {
                let d = wprs_php::date::gmdate("j", ts).unwrap_or_default();
                if d.len() == 1 { format!(" {d}") } else { d }
            }
            'H' => wprs_php::date::gmdate("H", ts).unwrap_or_default(),
            'I' => wprs_php::date::gmdate("h", ts).unwrap_or_default(),
            'M' => wprs_php::date::gmdate("i", ts).unwrap_or_default(),
            'S' => wprs_php::date::gmdate("s", ts).unwrap_or_default(),
            'p' => wprs_php::date::gmdate("A", ts).unwrap_or_default(),
            'P' => wprs_php::date::gmdate("a", ts).unwrap_or_default(),
            'A' => wprs_php::date::gmdate("l", ts).unwrap_or_default(),
            'a' => wprs_php::date::gmdate("D", ts).unwrap_or_default(),
            'B' => wprs_php::date::gmdate("F", ts).unwrap_or_default(),
            'b' | 'h' => wprs_php::date::gmdate("M", ts).unwrap_or_default(),
            'F' => wprs_php::date::gmdate("Y-m-d", ts).unwrap_or_default(),
            'T' => wprs_php::date::gmdate("H:i:s", ts).unwrap_or_default(),
            'c' => {
                // POSIX C locale: "Mon Jan  1 00:00:00 2024"
                let a = wprs_php::date::gmdate("D", ts).unwrap_or_default();
                let b = wprs_php::date::gmdate("M", ts).unwrap_or_default();
                let d = wprs_php::date::gmdate("j", ts).unwrap_or_default();
                let e = if d.len() == 1 { format!(" {d}") } else { d };
                let t = wprs_php::date::gmdate("H:i:s", ts).unwrap_or_default();
                let y = wprs_php::date::gmdate("Y", ts).unwrap_or_default();
                format!("{a} {b} {e} {t} {y}")
            }
            other => format!("%{other}"),
        };
        out.push_str(&piece);
    }
    out.into_bytes()
}

fn php_is_truthy_str(b: &[u8]) -> bool {
    !b.is_empty() && b != b"0"
}

fn sha1_hex(data: &[u8]) -> String {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    format!(
        "{:08x}{:08x}{:08x}{:08x}{:08x}",
        h[0], h[1], h[2], h[3], h[4]
    )
}

#[derive(Clone, Debug)]
pub struct Item {
    pub feed: Value,
    pub data: PhpArray,
    pub registry: Option<Value>,
    pub sanitize: Option<Value>,
}

impl Item {
    pub const CLASS: &'static str = ITEM_CLASS;

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{ITEM_CLASS}::__construct");
        let null = Value::Null;
        let a0 = args.first().unwrap_or(&null);
        let is_feed = matches!(
            a0,
            Value::Object { class, .. } if class == DUMMY_FEED_CLASS || class == "SimplePie\\SimplePie"
        );
        if !is_feed {
            return Err(type_err(&f, 1, "feed", "SimplePie\\SimplePie", a0));
        }
        let a1 = args.get(1).unwrap_or(&null);
        let Value::Array(data) = a1 else {
            return Err(type_err(&f, 2, "data", "array", a1));
        };
        Ok(Self {
            feed: a0.clone(),
            data: data.clone(),
            registry: None,
            sanitize: None,
        })
    }

    pub fn set_registry(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{ITEM_CLASS}::set_registry");
        let a0 = args.first().unwrap_or(&Value::Null);
        let Some(registry) = Registry::from_value(a0) else {
            return Err(type_err(&f, 1, "registry", REGISTRY_CLASS, a0));
        };
        RegistryAware::set_registry(self, &registry);
        Ok(())
    }

    pub fn set_sanitize(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{ITEM_CLASS}::set_sanitize");
        let a0 = args.first().unwrap_or(&Value::Null);
        if Sanitize::from_value(a0).is_none() {
            return Err(type_err(&f, 1, "sanitize", SANITIZE_CLASS, a0));
        }
        self.sanitize = Some(a0.clone());
        Ok(())
    }

    pub fn get_sanitize(&mut self) -> Value {
        if self.sanitize.is_none() {
            self.sanitize = Some(Sanitize::new().to_value());
        }
        self.sanitize.clone().unwrap()
    }

    pub fn to_string_value(&self) -> Vec<u8> {
        let serialized =
            wprs_php::storage::php_serialize(&Value::Array(self.data.clone())).unwrap_or_default();
        wprs_php::functions::md5_hex(&serialized).into_bytes()
    }

    pub fn get_item_tags(&self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{ITEM_CLASS}::get_item_tags");
        let null = Value::Null;
        let ns = string_param(&f, 1, "namespace", args.first().unwrap_or(&null))?;
        let tag = string_param(&f, 2, "tag", args.get(1).unwrap_or(&null))?;
        Ok(self
            .get_item_tags_inner(&ns, &tag)
            .cloned()
            .map_or(Value::Null, Value::Array))
    }

    fn get_item_tags_inner(&self, ns: &[u8], tag: &[u8]) -> Option<&PhpArray> {
        let child = get_arr(&self.data, b"child")?;
        let ns_arr = get_arr(child, ns)?;
        get_arr(ns_arr, tag)
    }

    fn get_own_base(&self, element: &PhpArray) -> Vec<u8> {
        let exp = element
            .get(&key(b"xml_base_explicit"))
            .is_some_and(Value::to_bool);
        if exp && let Some(b) = get_bytes(element, b"xml_base") {
            return b;
        }
        feed_base(&self.feed)
    }

    pub fn get_base(&mut self, args: &[Value]) -> Result<Vec<u8>, Thrown> {
        let f = format!("{ITEM_CLASS}::get_base");
        let elem = match args.first() {
            None => PhpArray::new(),
            Some(Value::Array(a)) => a.clone(),
            Some(other) => return Err(type_err(&f, 1, "element", "array", other)),
        };
        Ok(self.get_base_inner(&elem))
    }

    fn get_base_inner(&mut self, elem: &PhpArray) -> Vec<u8> {
        let exp = elem
            .get(&key(b"xml_base_explicit"))
            .is_some_and(Value::to_bool);
        if exp && let Some(b) = get_bytes(elem, b"xml_base") {
            return b;
        }
        if let Value::String(link) = self.get_permalink() {
            return link;
        }
        dummy_feed_get_base(&self.feed, elem)
    }

    pub fn sanitize(&self, args: &[Value]) -> Result<Vec<u8>, Thrown> {
        let f = format!("{ITEM_CLASS}::sanitize");
        let null = Value::Null;
        let data = string_param(&f, 1, "data", args.first().unwrap_or(&null))?;
        let kind = int_param(&f, 2, "type", args.get(1).unwrap_or(&null))?;
        let base = match args.get(2) {
            None => Vec::new(),
            Some(v) => string_param(&f, 3, "base", v)?,
        };
        Ok(self.sanitize_inner(&data, kind, &base))
    }

    fn sanitize_inner(&self, data: &[u8], kind: i64, base: &[u8]) -> Vec<u8> {
        dummy_feed_sanitize(&self.feed, data, kind, base)
    }

    pub fn get_feed(&self) -> Value {
        self.feed.clone()
    }

    pub fn get_id(&mut self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{ITEM_CLASS}::get_id");
        let hash = match args.first() {
            None => false,
            Some(v) => bool_param(&f, 1, "hash", v)?,
        };
        let fn_arg = args.get(1);

        if !hash {
            for (ns, tag) in [
                (NAMESPACE_ATOM_10, b"id".as_slice()),
                (NAMESPACE_ATOM_03, b"id".as_slice()),
                (NAMESPACE_RSS_20, b"guid".as_slice()),
                (NAMESPACE_DC_11, b"identifier".as_slice()),
                (NAMESPACE_DC_10, b"identifier".as_slice()),
            ] {
                if let Some(el) = self.get_item_tags_inner(ns, tag).and_then(first_elem) {
                    let data = get_bytes(el, b"data").unwrap_or_default();
                    return Ok(Value::String(self.sanitize_inner(
                        &data,
                        CONSTRUCT_TEXT,
                        b"",
                    )));
                }
            }
            if let Some(about) = get_arr(&self.data, b"attribs")
                .and_then(|a| get_arr(a, NAMESPACE_RDF))
                .and_then(|a| get_bytes(a, b"about"))
            {
                return Ok(Value::String(self.sanitize_inner(
                    &about,
                    CONSTRUCT_TEXT,
                    b"",
                )));
            }
        }

        if matches!(fn_arg, Some(Value::Bool(false))) {
            return Ok(Value::Null);
        }

        let mut payload = Vec::new();
        if let Value::String(p) = self.get_permalink() {
            payload.extend_from_slice(&p);
        }
        if let Value::String(t) = self.get_title() {
            payload.extend_from_slice(&t);
        }
        if let Value::String(c) = self.get_content_inner(false) {
            payload.extend_from_slice(&c);
        }

        let fn_name = match fn_arg {
            None => b"md5".to_vec(),
            Some(Value::String(s)) => s.to_ascii_lowercase(),
            _ => b"md5".to_vec(),
        };
        let out = match fn_name.as_slice() {
            b"sha1" => Value::String(sha1_hex(&payload).into_bytes()),
            b"strlen" => Value::Int(payload.len() as i64),
            _ => Value::String(wprs_php::functions::md5_hex(&payload).into_bytes()),
        };
        Ok(out)
    }

    pub fn get_title(&mut self) -> Value {
        if self.data.get(&key(b"title")).is_none() {
            let val = if let Some(el) = self
                .get_item_tags_inner(NAMESPACE_ATOM_10, b"title")
                .and_then(first_elem)
                .cloned()
            {
                let data = get_bytes(&el, b"data").unwrap_or_default();
                let attribs = get_arr(&el, b"attribs").cloned().unwrap_or_default();
                let kind = atom_10_construct_type(&attribs);
                let base = self.get_base_inner(&el);
                Value::String(self.sanitize_inner(&data, kind, &base))
            } else if let Some(el) = self
                .get_item_tags_inner(NAMESPACE_ATOM_03, b"title")
                .and_then(first_elem)
                .cloned()
            {
                let data = get_bytes(&el, b"data").unwrap_or_default();
                let attribs = get_arr(&el, b"attribs").cloned().unwrap_or_default();
                let kind = atom_03_construct_type(&attribs);
                let base = self.get_base_inner(&el);
                Value::String(self.sanitize_inner(&data, kind, &base))
            } else if let Some(el) = [NAMESPACE_RSS_10, NAMESPACE_RSS_090, NAMESPACE_RSS_20]
                .into_iter()
                .find_map(|ns| {
                    self.get_item_tags_inner(ns, b"title")
                        .and_then(first_elem)
                        .cloned()
                })
            {
                let data = get_bytes(&el, b"data").unwrap_or_default();
                let base = self.get_base_inner(&el);
                Value::String(self.sanitize_inner(&data, CONSTRUCT_MAYBE_HTML, &base))
            } else if let Some(el) = [NAMESPACE_DC_11, NAMESPACE_DC_10]
                .into_iter()
                .find_map(|ns| {
                    self.get_item_tags_inner(ns, b"title")
                        .and_then(first_elem)
                        .cloned()
                })
            {
                let data = get_bytes(&el, b"data").unwrap_or_default();
                Value::String(self.sanitize_inner(&data, CONSTRUCT_TEXT, b""))
            } else {
                Value::Null
            };
            self.data.insert(key(b"title"), val);
        }
        self.data
            .get(&key(b"title"))
            .cloned()
            .unwrap_or(Value::Null)
    }

    pub fn get_description(&mut self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{ITEM_CLASS}::get_description");
        let desc_only = match args.first() {
            None => false,
            Some(v) => bool_param(&f, 1, "description_only", v)?,
        };
        Ok(self.get_description_inner(desc_only))
    }

    fn get_description_inner(&mut self, description_only: bool) -> Value {
        if let Some(el) = self
            .get_item_tags_inner(NAMESPACE_ATOM_10, b"summary")
            .and_then(first_elem)
            .cloned()
        {
            let data = get_bytes(&el, b"data").unwrap_or_default();
            let attribs = get_arr(&el, b"attribs").cloned().unwrap_or_default();
            let kind = atom_10_construct_type(&attribs);
            let base = self.get_base_inner(&el);
            let s = self.sanitize_inner(&data, kind, &base);
            if php_is_truthy_str(&s) {
                return Value::String(s);
            }
        }
        if let Some(el) = self
            .get_item_tags_inner(NAMESPACE_ATOM_03, b"summary")
            .and_then(first_elem)
            .cloned()
        {
            let data = get_bytes(&el, b"data").unwrap_or_default();
            let attribs = get_arr(&el, b"attribs").cloned().unwrap_or_default();
            let kind = atom_03_construct_type(&attribs);
            let base = self.get_base_inner(&el);
            let s = self.sanitize_inner(&data, kind, &base);
            if php_is_truthy_str(&s) {
                return Value::String(s);
            }
        }
        for (ns, tag, kind, use_base) in [
            (
                NAMESPACE_RSS_10,
                b"description".as_slice(),
                CONSTRUCT_MAYBE_HTML,
                true,
            ),
            (
                NAMESPACE_RSS_20,
                b"description".as_slice(),
                CONSTRUCT_HTML,
                true,
            ),
            (
                NAMESPACE_DC_11,
                b"description".as_slice(),
                CONSTRUCT_TEXT,
                false,
            ),
            (
                NAMESPACE_DC_10,
                b"description".as_slice(),
                CONSTRUCT_TEXT,
                false,
            ),
            (
                NAMESPACE_ITUNES,
                b"summary".as_slice(),
                CONSTRUCT_HTML,
                true,
            ),
            (
                NAMESPACE_ITUNES,
                b"subtitle".as_slice(),
                CONSTRUCT_TEXT,
                false,
            ),
            (
                NAMESPACE_RSS_090,
                b"description".as_slice(),
                CONSTRUCT_HTML,
                false,
            ),
        ] {
            if let Some(el) = self
                .get_item_tags_inner(ns, tag)
                .and_then(first_elem)
                .cloned()
            {
                let data = get_bytes(&el, b"data").unwrap_or_default();
                let base = if use_base {
                    self.get_base_inner(&el)
                } else {
                    Vec::new()
                };
                let s = self.sanitize_inner(&data, kind, &base);
                if php_is_truthy_str(&s) {
                    return Value::String(s);
                }
            }
        }
        if !description_only {
            return self.get_content_inner(true);
        }
        Value::Null
    }

    pub fn get_content(&mut self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{ITEM_CLASS}::get_content");
        let content_only = match args.first() {
            None => false,
            Some(v) => bool_param(&f, 1, "content_only", v)?,
        };
        Ok(self.get_content_inner(content_only))
    }

    fn get_content_inner(&mut self, content_only: bool) -> Value {
        if let Some(el) = self
            .get_item_tags_inner(NAMESPACE_ATOM_10, b"content")
            .and_then(first_elem)
            .cloned()
        {
            let data = get_bytes(&el, b"data").unwrap_or_default();
            let attribs = get_arr(&el, b"attribs").cloned().unwrap_or_default();
            let kind =
                atom_10_content_construct_type(&Value::Array(attribs)).unwrap_or(CONSTRUCT_TEXT);
            let base = self.get_base_inner(&el);
            let s = self.sanitize_inner(&data, kind, &base);
            if php_is_truthy_str(&s) {
                return Value::String(s);
            }
        }
        if let Some(el) = self
            .get_item_tags_inner(NAMESPACE_ATOM_03, b"content")
            .and_then(first_elem)
            .cloned()
        {
            let data = get_bytes(&el, b"data").unwrap_or_default();
            let attribs = get_arr(&el, b"attribs").cloned().unwrap_or_default();
            let kind = atom_03_construct_type(&attribs);
            let base = self.get_base_inner(&el);
            let s = self.sanitize_inner(&data, kind, &base);
            if php_is_truthy_str(&s) {
                return Value::String(s);
            }
        }
        if let Some(el) = self
            .get_item_tags_inner(NAMESPACE_RSS_10_MODULES_CONTENT, b"encoded")
            .and_then(first_elem)
            .cloned()
        {
            let data = get_bytes(&el, b"data").unwrap_or_default();
            let base = self.get_base_inner(&el);
            let s = self.sanitize_inner(&data, CONSTRUCT_HTML, &base);
            if php_is_truthy_str(&s) {
                return Value::String(s);
            }
        }
        if !content_only {
            return self.get_description_inner(true);
        }
        Value::Null
    }

    pub fn get_thumbnail(&mut self) -> Value {
        if self.data.get(&key(b"thumbnail")).is_none() {
            let val = if let Some(el) = self
                .get_item_tags_inner(NAMESPACE_MEDIARSS, b"thumbnail")
                .and_then(first_elem)
                .cloned()
            {
                let mut thumb = get_arr(&el, b"attribs")
                    .and_then(|a| get_arr(a, b""))
                    .cloned()
                    .unwrap_or_default();
                let url = thumb.get(&key(b"url")).map(Value::to_string_bytes);
                match url {
                    Some(u) if php_is_truthy_str(&u) => {
                        let base = self.get_base_inner(&el);
                        let sanitized = self.sanitize_inner(&u, CONSTRUCT_IRI, &base);
                        thumb.insert(key(b"url"), Value::String(sanitized));
                        Value::Array(thumb)
                    }
                    _ => Value::Null,
                }
            } else {
                Value::Null
            };
            self.data.insert(key(b"thumbnail"), val);
        }
        self.data
            .get(&key(b"thumbnail"))
            .cloned()
            .unwrap_or(Value::Null)
    }

    pub fn get_category(&self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{ITEM_CLASS}::get_category");
        let idx = match args.first() {
            None => 0,
            Some(v) => int_param(&f, 1, "key", v)?,
        };
        let Value::Array(cats) = self.get_categories() else {
            return Ok(Value::Null);
        };
        Ok(cats.get(&Key::Int(idx)).cloned().unwrap_or(Value::Null))
    }

    pub fn get_categories(&self) -> Value {
        let mut categories: Vec<Value> = Vec::new();
        let ty_cat = Value::String(b"category".to_vec());
        if let Some(tags) = self.get_item_tags_inner(NAMESPACE_ATOM_10, b"category") {
            for (_, v) in tags.iter() {
                let Value::Array(cat) = v else { continue };
                let empty_attribs = get_arr(cat, b"attribs").and_then(|a| get_arr(a, b""));
                let term = empty_attribs
                    .and_then(|a| get_bytes(a, b"term"))
                    .map_or(Value::Null, |b| {
                        Value::String(self.sanitize_inner(&b, CONSTRUCT_TEXT, b""))
                    });
                let scheme = empty_attribs
                    .and_then(|a| get_bytes(a, b"scheme"))
                    .map_or(Value::Null, |b| {
                        Value::String(self.sanitize_inner(&b, CONSTRUCT_TEXT, b""))
                    });
                let label = empty_attribs
                    .and_then(|a| get_bytes(a, b"label"))
                    .map_or(Value::Null, |b| {
                        Value::String(self.sanitize_inner(&b, CONSTRUCT_TEXT, b""))
                    });
                categories.push(value_obj(
                    "SimplePie\\Category",
                    &[term, scheme, label, ty_cat.clone()],
                ));
            }
        }
        if let Some(tags) = self.get_item_tags_inner(NAMESPACE_RSS_20, b"category") {
            for (_, v) in tags.iter() {
                let Value::Array(cat) = v else { continue };
                let data = get_bytes(cat, b"data").unwrap_or_default();
                let term = Value::String(self.sanitize_inner(&data, CONSTRUCT_TEXT, b""));
                let scheme = get_arr(cat, b"attribs")
                    .and_then(|a| get_arr(a, b""))
                    .and_then(|a| get_bytes(a, b"domain"))
                    .map_or(Value::Null, |b| {
                        Value::String(self.sanitize_inner(&b, CONSTRUCT_TEXT, b""))
                    });
                categories.push(value_obj(
                    "SimplePie\\Category",
                    &[term, scheme, Value::Null, ty_cat.clone()],
                ));
            }
        }
        let ty_sub = Value::String(b"subject".to_vec());
        for ns in [NAMESPACE_DC_11, NAMESPACE_DC_10] {
            if let Some(tags) = self.get_item_tags_inner(ns, b"subject") {
                for (_, v) in tags.iter() {
                    let Value::Array(cat) = v else { continue };
                    let data = get_bytes(cat, b"data").unwrap_or_default();
                    let term = Value::String(self.sanitize_inner(&data, CONSTRUCT_TEXT, b""));
                    categories.push(value_obj(
                        "SimplePie\\Category",
                        &[term, Value::Null, Value::Null, ty_sub.clone()],
                    ));
                }
            }
        }
        if categories.is_empty() {
            Value::Null
        } else {
            Value::Array(array_unique_objects(categories))
        }
    }

    fn extract_person(&mut self, person: &PhpArray, ns: &[u8], uri_tag: &[u8]) -> Option<Value> {
        let child = get_arr(person, b"child").and_then(|c| get_arr(c, ns));
        let name = child
            .and_then(|c| get_arr(c, b"name"))
            .and_then(first_elem)
            .and_then(|e| get_bytes(e, b"data"))
            .map(|b| self.sanitize_inner(&b, CONSTRUCT_TEXT, b""));
        let uri_el = child
            .and_then(|c| get_arr(c, uri_tag))
            .and_then(first_elem)
            .cloned();
        let uri = uri_el.and_then(|e| {
            let d = get_bytes(&e, b"data")?;
            let base = self.get_base_inner(&e);
            Some(self.sanitize_inner(&d, CONSTRUCT_IRI, &base))
        });
        let email = child
            .and_then(|c| get_arr(c, b"email"))
            .and_then(first_elem)
            .and_then(|e| get_bytes(e, b"data"))
            .map(|b| self.sanitize_inner(&b, CONSTRUCT_TEXT, b""));
        if name.is_some() || email.is_some() || uri.is_some() {
            Some(value_obj(
                "SimplePie\\Author",
                &[
                    name.map_or(Value::Null, Value::String),
                    uri.map_or(Value::Null, Value::String),
                    email.map_or(Value::Null, Value::String),
                ],
            ))
        } else {
            None
        }
    }

    pub fn get_author(&mut self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{ITEM_CLASS}::get_author");
        let idx = match args.first() {
            None => 0,
            Some(v) => int_param(&f, 1, "key", v)?,
        };
        let Value::Array(authors) = self.get_authors() else {
            return Ok(Value::Null);
        };
        Ok(authors.get(&Key::Int(idx)).cloned().unwrap_or(Value::Null))
    }

    pub fn get_authors(&mut self) -> Value {
        let mut authors: Vec<Value> = Vec::new();
        if let Some(tags) = self
            .get_item_tags_inner(NAMESPACE_ATOM_10, b"author")
            .cloned()
        {
            for (_, v) in tags.iter() {
                if let Value::Array(a) = v
                    && let Some(obj) = self.extract_person(a, NAMESPACE_ATOM_10, b"uri")
                {
                    authors.push(obj);
                }
            }
        }
        if let Some(a0) = self
            .get_item_tags_inner(NAMESPACE_ATOM_03, b"author")
            .and_then(first_elem)
            .cloned()
            && let Some(obj) = self.extract_person(&a0, NAMESPACE_ATOM_03, b"url")
        {
            authors.push(obj);
        }
        if let Some(a0) = self
            .get_item_tags_inner(NAMESPACE_RSS_20, b"author")
            .and_then(first_elem)
        {
            let data = get_bytes(a0, b"data").unwrap_or_default();
            let email = Value::String(self.sanitize_inner(&data, CONSTRUCT_TEXT, b""));
            authors.push(value_obj(
                "SimplePie\\Author",
                &[Value::Null, Value::Null, email],
            ));
        }
        for (ns, tag) in [
            (NAMESPACE_DC_11, b"creator".as_slice()),
            (NAMESPACE_DC_10, b"creator".as_slice()),
            (NAMESPACE_ITUNES, b"author".as_slice()),
        ] {
            if let Some(tags) = self.get_item_tags_inner(ns, tag) {
                for (_, v) in tags.iter() {
                    let Value::Array(a) = v else { continue };
                    let data = get_bytes(a, b"data").unwrap_or_default();
                    let name = Value::String(self.sanitize_inner(&data, CONSTRUCT_TEXT, b""));
                    authors.push(value_obj(
                        "SimplePie\\Author",
                        &[name, Value::Null, Value::Null],
                    ));
                }
            }
        }
        if !authors.is_empty() {
            return Value::Array(array_unique_objects(authors));
        }
        if let Some(src_val) = self.get_source_inner()
            && let Some(src) = Source::from_value(&src_val)
        {
            let sa = src.get_authors();
            if !matches!(sa, Value::Null) {
                return sa;
            }
        }
        Value::Null
    }

    pub fn get_contributor(&mut self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{ITEM_CLASS}::get_contributor");
        let idx = match args.first() {
            None => 0,
            Some(v) => int_param(&f, 1, "key", v)?,
        };
        let Value::Array(contribs) = self.get_contributors() else {
            return Ok(Value::Null);
        };
        Ok(contribs.get(&Key::Int(idx)).cloned().unwrap_or(Value::Null))
    }

    pub fn get_contributors(&mut self) -> Value {
        let mut contribs: Vec<Value> = Vec::new();
        for (ns, uri_tag) in [
            (NAMESPACE_ATOM_10, b"uri".as_slice()),
            (NAMESPACE_ATOM_03, b"url".as_slice()),
        ] {
            if let Some(tags) = self.get_item_tags_inner(ns, b"contributor").cloned() {
                for (_, v) in tags.iter() {
                    if let Value::Array(c) = v
                        && let Some(obj) = self.extract_person(c, ns, uri_tag)
                    {
                        contribs.push(obj);
                    }
                }
            }
        }
        if contribs.is_empty() {
            Value::Null
        } else {
            Value::Array(array_unique_objects(contribs))
        }
    }

    pub fn get_copyright(&mut self) -> Value {
        if let Some(el) = self
            .get_item_tags_inner(NAMESPACE_ATOM_10, b"rights")
            .and_then(first_elem)
            .cloned()
        {
            let data = get_bytes(&el, b"data").unwrap_or_default();
            let attribs = get_arr(&el, b"attribs").cloned().unwrap_or_default();
            let kind = atom_10_construct_type(&attribs);
            let base = self.get_base_inner(&el);
            return Value::String(self.sanitize_inner(&data, kind, &base));
        }
        for ns in [NAMESPACE_DC_11, NAMESPACE_DC_10] {
            if let Some(el) = self.get_item_tags_inner(ns, b"rights").and_then(first_elem) {
                let data = get_bytes(el, b"data").unwrap_or_default();
                return Value::String(self.sanitize_inner(&data, CONSTRUCT_TEXT, b""));
            }
        }
        Value::Null
    }

    fn ensure_date_parsed(&mut self, cache_key: &[u8], sources: &[(&[u8], &[u8])]) {
        if self.data.get(&key(cache_key)).is_some() {
            return;
        }
        let mut raw: Option<Vec<u8>> = None;
        for &(ns, tag) in sources {
            if let Some(el) = self.get_item_tags_inner(ns, tag).and_then(first_elem)
                && let Some(d) = get_bytes(el, b"data")
            {
                raw = Some(d);
                break;
            }
        }
        match raw {
            Some(r) if php_is_truthy_str(&r) => {
                let parser = ParseDate::get_singleton();
                let parsed = match parser.parse(&[Value::String(r.clone())]) {
                    Ok(Value::Int(ts)) if ts != 0 => Value::Int(ts),
                    _ => Value::Null,
                };
                let mut entry = PhpArray::new();
                entry.insert(key(b"raw"), Value::String(r));
                entry.insert(key(b"parsed"), parsed);
                self.data.insert(key(cache_key), Value::Array(entry));
            }
            _ => {
                self.data.insert(key(cache_key), Value::Null);
            }
        }
    }

    fn format_cached_date(&self, cache_key: &[u8], fmt: &[u8]) -> Value {
        let Some(Value::Array(entry)) = self.data.get(&key(cache_key)) else {
            return Value::Null;
        };
        if fmt.is_empty() {
            let raw = get_bytes(entry, b"raw").unwrap_or_default();
            return Value::String(self.sanitize_inner(&raw, CONSTRUCT_TEXT, b""));
        }
        let parsed = entry.get(&key(b"parsed")).cloned().unwrap_or(Value::Null);
        if fmt == b"U" {
            return parsed;
        }
        let ts = match parsed {
            Value::Int(n) => n,
            _ => 0,
        };
        let fmt_str = String::from_utf8_lossy(fmt);
        let formatted = php_gmdate_full(&fmt_str, ts);
        Value::String(formatted.into_bytes())
    }

    pub fn get_date(&mut self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{ITEM_CLASS}::get_date");
        let fmt = match args.first() {
            None => b"j F Y, g:i a".to_vec(),
            Some(v) => string_param(&f, 1, "date_format", v)?,
        };
        self.ensure_date_parsed(
            b"date",
            &[
                (NAMESPACE_ATOM_10, b"published"),
                (NAMESPACE_RSS_20, b"pubDate"),
                (NAMESPACE_DC_11, b"date"),
                (NAMESPACE_DC_10, b"date"),
                (NAMESPACE_ATOM_10, b"updated"),
                (NAMESPACE_ATOM_03, b"issued"),
                (NAMESPACE_ATOM_03, b"created"),
                (NAMESPACE_ATOM_03, b"modified"),
            ],
        );
        Ok(self.format_cached_date(b"date", &fmt))
    }

    pub fn get_updated_date(&mut self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{ITEM_CLASS}::get_updated_date");
        let fmt = match args.first() {
            None => b"j F Y, g:i a".to_vec(),
            Some(v) => string_param(&f, 1, "date_format", v)?,
        };
        self.ensure_date_parsed(b"updated", &[(NAMESPACE_ATOM_10, b"updated")]);
        Ok(self.format_cached_date(b"updated", &fmt))
    }

    pub fn get_local_date(&mut self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{ITEM_CLASS}::get_local_date");
        let fmt = match args.first() {
            None => b"%c".to_vec(),
            Some(v) => string_param(&f, 1, "date_format", v)?,
        };
        if fmt.is_empty() {
            let raw = self.get_date(&[Value::String(Vec::new())])?;
            return Ok(match raw {
                Value::Null => Value::Null,
                Value::String(s) => Value::String(self.sanitize_inner(&s, CONSTRUCT_TEXT, b"")),
                other => other,
            });
        }
        let ts_val = self.get_date(&[Value::String(b"U".to_vec())])?;
        if let Value::Int(ts) = ts_val {
            let fmt_str = String::from_utf8_lossy(&fmt);
            return Ok(Value::String(php_strftime_utc(&fmt_str, ts)));
        }
        Ok(Value::Null)
    }

    pub fn get_gmdate(&mut self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{ITEM_CLASS}::get_gmdate");
        let fmt = match args.first() {
            None => b"j F Y, g:i a".to_vec(),
            Some(v) => string_param(&f, 1, "date_format", v)?,
        };
        let ts_val = self.get_date(&[Value::String(b"U".to_vec())])?;
        let Value::Int(ts) = ts_val else {
            return Ok(Value::Null);
        };
        let fmt_str = String::from_utf8_lossy(&fmt);
        let formatted = php_gmdate_full(&fmt_str, ts);
        Ok(Value::String(formatted.into_bytes()))
    }

    pub fn get_updated_gmdate(&mut self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{ITEM_CLASS}::get_updated_gmdate");
        let fmt = match args.first() {
            None => b"j F Y, g:i a".to_vec(),
            Some(v) => string_param(&f, 1, "date_format", v)?,
        };
        let ts_val = self.get_updated_date(&[Value::String(b"U".to_vec())])?;
        let Value::Int(ts) = ts_val else {
            return Ok(Value::Null);
        };
        let fmt_str = String::from_utf8_lossy(&fmt);
        let formatted = php_gmdate_full(&fmt_str, ts);
        Ok(Value::String(formatted.into_bytes()))
    }

    pub fn get_permalink(&mut self) -> Value {
        let link = self.get_link(&[]).unwrap_or(Value::Null);
        let enc = self.get_enclosure(&[Value::Int(0)]).unwrap_or(Value::Null);
        if !matches!(link, Value::Null) {
            return link;
        }
        if let Value::Object { properties, .. } = enc
            && let Some(l) = properties.get(&key(b"link"))
            && !matches!(l, Value::Null)
        {
            return l.clone();
        }
        Value::Null
    }

    pub fn get_link(&mut self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{ITEM_CLASS}::get_link");
        let idx = match args.first() {
            None => 0,
            Some(v) => int_param(&f, 1, "key", v)?,
        };
        let rel = match args.get(1) {
            None => b"alternate".to_vec(),
            Some(v) => string_param(&f, 2, "rel", v)?,
        };
        let Value::Array(links) = self.get_links_inner(&rel) else {
            return Ok(Value::Null);
        };
        Ok(links.get(&Key::Int(idx)).cloned().unwrap_or(Value::Null))
    }

    pub fn get_links(&mut self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{ITEM_CLASS}::get_links");
        let rel = match args.first() {
            None => b"alternate".to_vec(),
            Some(v) => string_param(&f, 1, "rel", v)?,
        };
        Ok(self.get_links_inner(&rel))
    }

    fn get_links_inner(&mut self, rel: &[u8]) -> Value {
        if self.data.get(&key(b"links")).is_none() {
            let mut links = PhpArray::new();
            let push_link = |links: &mut PhpArray, rel_key: &[u8], href: Vec<u8>| {
                let k = key(rel_key);
                let mut list = match links.get(&k) {
                    Some(Value::Array(a)) => a.clone(),
                    _ => PhpArray::new(),
                };
                let next_i = list.iter().count() as i64;
                list.insert(Key::Int(next_i), Value::String(href));
                links.insert(k, Value::Array(list));
            };

            for ns in [NAMESPACE_ATOM_10, NAMESPACE_ATOM_03] {
                if let Some(tags) = self.get_item_tags_inner(ns, b"link").cloned() {
                    for (_, v) in tags.iter() {
                        let Value::Array(link) = v else { continue };
                        let empty_attribs = get_arr(link, b"attribs").and_then(|a| get_arr(a, b""));
                        if let Some(href) = empty_attribs.and_then(|a| get_bytes(a, b"href")) {
                            let link_rel = empty_attribs
                                .and_then(|a| get_bytes(a, b"rel"))
                                .unwrap_or_else(|| b"alternate".to_vec());
                            let base = self.get_own_base(link);
                            let sanitized = self.sanitize_inner(&href, CONSTRUCT_IRI, &base);
                            push_link(&mut links, &link_rel, sanitized);
                        }
                    }
                }
            }
            for ns in [NAMESPACE_RSS_10, NAMESPACE_RSS_090, NAMESPACE_RSS_20] {
                if let Some(el) = self
                    .get_item_tags_inner(ns, b"link")
                    .and_then(first_elem)
                    .cloned()
                {
                    let data = get_bytes(&el, b"data").unwrap_or_default();
                    let base = self.get_own_base(&el);
                    let sanitized = self.sanitize_inner(&data, CONSTRUCT_IRI, &base);
                    push_link(&mut links, b"alternate", sanitized);
                }
            }
            if let Some(el) = self
                .get_item_tags_inner(NAMESPACE_RSS_20, b"guid")
                .and_then(first_elem)
                .cloned()
            {
                let is_perm = get_arr(&el, b"attribs")
                    .and_then(|a| get_arr(a, b""))
                    .and_then(|a| get_bytes(a, b"isPermaLink"));
                let ok = match is_perm {
                    None => true,
                    Some(v) => String::from_utf8_lossy(&v)
                        .trim()
                        .eq_ignore_ascii_case("true"),
                };
                if ok {
                    let data = get_bytes(&el, b"data").unwrap_or_default();
                    let base = self.get_own_base(&el);
                    let sanitized = self.sanitize_inner(&data, CONSTRUCT_IRI, &base);
                    push_link(&mut links, b"alternate", sanitized);
                }
            }

            let keys: Vec<Vec<u8>> = links
                .iter()
                .map(|(k, _)| match k {
                    Key::String(b) => b.clone(),
                    Key::Int(n) => n.to_string().into_bytes(),
                })
                .collect();
            for k_bytes in keys {
                let is_nz_nc = is_isegment_nz_nc(&Value::String(k_bytes.clone())).unwrap_or(false);
                if is_nz_nc {
                    let mut full = IANA_LINK_RELATIONS_REGISTRY.to_vec();
                    full.extend_from_slice(&k_bytes);
                    let cur = match links.get(&key(&k_bytes)) {
                        Some(Value::Array(a)) => a.clone(),
                        _ => PhpArray::new(),
                    };
                    let merged = if let Some(Value::Array(existing)) = links.get(&key(&full)) {
                        let mut m = PhpArray::new();
                        let mut idx = 0i64;
                        for (_, v) in cur.iter() {
                            m.insert(Key::Int(idx), v.clone());
                            idx += 1;
                        }
                        for (_, v) in existing.iter() {
                            m.insert(Key::Int(idx), v.clone());
                            idx += 1;
                        }
                        m
                    } else {
                        cur
                    };
                    let uniq = array_unique_strings(&merged);
                    links.insert(key(&full), Value::Array(uniq.clone()));
                    links.insert(key(&k_bytes), Value::Array(uniq));
                } else if k_bytes.starts_with(IANA_LINK_RELATIONS_REGISTRY) {
                    let short = k_bytes[IANA_LINK_RELATIONS_REGISTRY.len()..].to_vec();
                    let cur = match links.get(&key(&k_bytes)) {
                        Some(Value::Array(a)) => a.clone(),
                        _ => PhpArray::new(),
                    };
                    let uniq = array_unique_strings(&cur);
                    links.insert(key(&short), Value::Array(uniq.clone()));
                    links.insert(key(&k_bytes), Value::Array(uniq));
                } else if let Some(Value::Array(cur)) = links.get(&key(&k_bytes)).cloned() {
                    let uniq = array_unique_strings(&cur);
                    links.insert(key(&k_bytes), Value::Array(uniq));
                }
            }
            self.data.insert(key(b"links"), Value::Array(links));
        }

        if let Some(Value::Array(links)) = self.data.get(&key(b"links"))
            && let Some(v) = links.get(&key(rel))
        {
            return v.clone();
        }
        Value::Null
    }

    pub fn get_enclosure(&mut self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{ITEM_CLASS}::get_enclosure");
        let idx = match args.first() {
            None => 0,
            Some(v) => int_param(&f, 1, "key", v)?,
        };
        let Value::Array(encs) = self.get_enclosures() else {
            return Ok(Value::Null);
        };
        Ok(encs.get(&Key::Int(idx)).cloned().unwrap_or(Value::Null))
    }

    fn make_enclosure_val(&self, args: &[Value]) -> Value {
        let enc = Enclosure::new(args).expect("enclosure");
        Value::Object {
            class: "SimplePie\\Enclosure".to_owned(),
            properties: enc.properties(),
        }
    }

    pub fn get_enclosures(&mut self) -> Value {
        if self.data.get(&key(b"enclosures")).is_none() {
            let mut encs: Vec<Value> = Vec::new();
            let title_parent: Value = self
                .get_item_tags_inner(NAMESPACE_MEDIARSS, b"title")
                .and_then(first_elem)
                .and_then(|el| get_bytes(el, b"data"))
                .map_or(Value::Null, |d| {
                    Value::String(self.sanitize_inner(&d, CONSTRUCT_TEXT, b""))
                });
            let mut rest_arr = PhpArray::new();
            rest_arr.insert(
                Key::Int(0),
                value_obj(
                    "SimplePie\\Restriction",
                    &[
                        Value::String(b"allow".to_vec()),
                        Value::Null,
                        Value::String(b"default".to_vec()),
                    ],
                ),
            );
            let restrictions_parent = Value::Array(rest_arr);
            let mut thumbs_arr = PhpArray::new();
            if let Some(tags) = self
                .get_item_tags_inner(NAMESPACE_MEDIARSS, b"thumbnail")
                .cloned()
            {
                let mut ti = 0i64;
                for (_, v) in tags.iter() {
                    if let Value::Array(t) = v
                        && let Some(u) = get_arr(t, b"attribs")
                            .and_then(|a| get_arr(a, b""))
                            .and_then(|a| get_bytes(a, b"url"))
                    {
                        let base = self.get_own_base(t);
                        let su = self.sanitize_inner(&u, CONSTRUCT_IRI, &base);
                        thumbs_arr.insert(Key::Int(ti), Value::String(su));
                        ti += 1;
                    }
                }
            }
            let thumbnails_parent = if thumbs_arr.iter().next().is_some() {
                Value::Array(thumbs_arr)
            } else {
                Value::Null
            };

            // Atom 1.0 <link rel="enclosure">
            if let Some(tags) = self
                .get_item_tags_inner(NAMESPACE_ATOM_10, b"link")
                .cloned()
            {
                for (_, v) in tags.iter() {
                    let Value::Array(link) = v else { continue };
                    let Some(ea) = get_arr(link, b"attribs").and_then(|a| get_arr(a, b"")) else {
                        continue;
                    };
                    let Some(href) = get_bytes(ea, b"href") else {
                        continue;
                    };
                    let rel = get_bytes(ea, b"rel").unwrap_or_default();
                    if rel != b"enclosure"
                        && rel != b"http://www.iana.org/assignments/relation/enclosure"
                    {
                        continue;
                    }
                    let base = self.get_own_base(link);
                    let url = Value::String(self.sanitize_inner(&href, CONSTRUCT_IRI, &base));
                    let ty = get_bytes(ea, b"type").map_or(Value::Null, |b| {
                        Value::String(self.sanitize_inner(&b, CONSTRUCT_TEXT, b""))
                    });
                    let len = get_bytes(ea, b"length")
                        .map_or(Value::Null, |b| Value::Int(Value::String(b).to_int()));
                    let title = get_bytes(ea, b"title").map_or_else(
                        || title_parent.clone(),
                        |b| Value::String(self.sanitize_inner(&b, CONSTRUCT_TEXT, b"")),
                    );
                    encs.push(self.make_enclosure_val(&[
                        url,
                        ty,
                        len,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        restrictions_parent.clone(),
                        Value::Null,
                        thumbnails_parent.clone(),
                        title,
                        Value::Null,
                    ]));
                }
            }

            // Atom 0.3 <link rel="enclosure">
            if let Some(tags) = self
                .get_item_tags_inner(NAMESPACE_ATOM_03, b"link")
                .cloned()
            {
                for (_, v) in tags.iter() {
                    let Value::Array(link) = v else { continue };
                    let Some(ea) = get_arr(link, b"attribs").and_then(|a| get_arr(a, b"")) else {
                        continue;
                    };
                    let Some(href) = get_bytes(ea, b"href") else {
                        continue;
                    };
                    if get_bytes(ea, b"rel").as_deref() != Some(b"enclosure") {
                        continue;
                    }
                    let base = self.get_own_base(link);
                    let url = Value::String(self.sanitize_inner(&href, CONSTRUCT_IRI, &base));
                    let ty = get_bytes(ea, b"type").map_or(Value::Null, |b| {
                        Value::String(self.sanitize_inner(&b, CONSTRUCT_TEXT, b""))
                    });
                    let len = get_bytes(ea, b"length")
                        .map_or(Value::Null, |b| Value::Int(Value::String(b).to_int()));
                    encs.push(self.make_enclosure_val(&[
                        url,
                        ty,
                        len,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        restrictions_parent.clone(),
                        Value::Null,
                        thumbnails_parent.clone(),
                        title_parent.clone(),
                        Value::Null,
                    ]));
                }
            }

            // RSS 2.0 <enclosure>
            if let Some(tags) = self
                .get_item_tags_inner(NAMESPACE_RSS_20, b"enclosure")
                .cloned()
            {
                let san_val = self.get_sanitize();
                let san = Sanitize::from_value(&san_val).unwrap_or_default();
                for (_, v) in tags.iter() {
                    let Value::Array(enc) = v else { continue };
                    let Some(ea) = get_arr(enc, b"attribs").and_then(|a| get_arr(a, b"")) else {
                        continue;
                    };
                    let Some(raw_url) = get_bytes(ea, b"url") else {
                        continue;
                    };
                    let base = self.get_own_base(enc);
                    let mut url_bytes = self.sanitize_inner(&raw_url, CONSTRUCT_IRI, &base);
                    if let Ok(u2) = san.https_url(&[Value::String(url_bytes.clone())]) {
                        url_bytes = u2;
                    }
                    let ty = get_bytes(ea, b"type").map_or(Value::Null, |b| {
                        Value::String(self.sanitize_inner(&b, CONSTRUCT_TEXT, b""))
                    });
                    let len = get_bytes(ea, b"length")
                        .map_or(Value::Null, |b| Value::Int(Value::String(b).to_int()));
                    encs.push(self.make_enclosure_val(&[
                        Value::String(url_bytes),
                        ty,
                        len,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        restrictions_parent.clone(),
                        Value::Null,
                        thumbnails_parent.clone(),
                        title_parent.clone(),
                        Value::Null,
                    ]));
                }
            }

            if encs.is_empty()
                && (!matches!(thumbnails_parent, Value::Null)
                    || !matches!(title_parent, Value::Null))
            {
                encs.push(self.make_enclosure_val(&[
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    restrictions_parent.clone(),
                    Value::Null,
                    thumbnails_parent,
                    title_parent,
                    Value::Null,
                ]));
            }

            let uniq = array_unique_objects_reindexed(encs);
            self.data.insert(key(b"enclosures"), Value::Array(uniq));
        }

        if let Some(Value::Array(encs)) = self.data.get(&key(b"enclosures"))
            && encs.iter().next().is_some()
        {
            return Value::Array(encs.clone());
        }
        Value::Null
    }

    pub fn get_latitude(&self) -> Value {
        if let Some(el) = self
            .get_item_tags_inner(NAMESPACE_W3C_BASIC_GEO, b"lat")
            .and_then(first_elem)
        {
            let data = get_bytes(el, b"data").unwrap_or_default();
            return Value::Float(Value::String(data).to_float());
        }
        if let Some(el) = self
            .get_item_tags_inner(NAMESPACE_GEORSS, b"point")
            .and_then(first_elem)
        {
            let data = get_bytes(el, b"data").unwrap_or_default();
            if let Some((lat, _)) = parse_georss_point(&data) {
                return Value::Float(lat);
            }
        }
        Value::Null
    }

    pub fn get_longitude(&self) -> Value {
        for tag in [b"long".as_slice(), b"lon".as_slice()] {
            if let Some(el) = self
                .get_item_tags_inner(NAMESPACE_W3C_BASIC_GEO, tag)
                .and_then(first_elem)
            {
                let data = get_bytes(el, b"data").unwrap_or_default();
                return Value::Float(Value::String(data).to_float());
            }
        }
        if let Some(el) = self
            .get_item_tags_inner(NAMESPACE_GEORSS, b"point")
            .and_then(first_elem)
        {
            let data = get_bytes(el, b"data").unwrap_or_default();
            if let Some((_, lon)) = parse_georss_point(&data) {
                return Value::Float(lon);
            }
        }
        Value::Null
    }

    pub fn get_source(&self) -> Value {
        self.get_source_inner().unwrap_or(Value::Null)
    }

    fn get_source_inner(&self) -> Option<Value> {
        let el = self
            .get_item_tags_inner(NAMESPACE_ATOM_10, b"source")
            .and_then(first_elem)?;
        let mut src = Source {
            item: self.to_value(),
            data: el.clone(),
            registry: self.registry.clone(),
        };
        if src.registry.is_none() {
            src.registry = Some(Registry::default().to_value());
        }
        Some(src.to_value())
    }

    pub fn to_value(&self) -> Value {
        let mut props = PhpArray::new();
        props.insert(key(b"feed"), self.feed.clone());
        props.insert(key(b"data"), Value::Array(self.data.clone()));
        props.insert(
            key(b"registry"),
            self.registry.clone().unwrap_or(Value::Null),
        );
        props.insert(
            key(b"sanitize"),
            self.sanitize.clone().unwrap_or(Value::Null),
        );
        Value::Object {
            class: ITEM_CLASS.to_owned(),
            properties: props,
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != ITEM_CLASS {
            return None;
        }
        let feed = properties
            .get(&key(b"feed"))
            .cloned()
            .unwrap_or(Value::Null);
        let data = match properties.get(&key(b"data")) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        let registry = match properties.get(&key(b"registry")) {
            Some(Value::Null) | None => None,
            Some(r) => Some(r.clone()),
        };
        let sanitize = match properties.get(&key(b"sanitize")) {
            Some(Value::Null) | None => None,
            Some(s) => Some(s.clone()),
        };
        Some(Self {
            feed,
            data,
            registry,
            sanitize,
        })
    }
}

impl RegistryAware for Item {
    fn set_registry(&mut self, registry: &Registry) {
        self.registry = Some(registry.to_value());
    }
}
