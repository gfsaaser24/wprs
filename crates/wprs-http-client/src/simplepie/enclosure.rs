//! `SimplePie\Enclosure` (`wp-includes/SimplePie/src/Enclosure.php`).
use crate::requests::{Thrown, zend_type};
use crate::simplepie::misc;
use wprs_php::{Key, PhpArray, Value};

const CLASS: &str = "SimplePie\\Enclosure";

const TYPES_FLASH: &[&[u8]] = &[
    b"application/x-shockwave-flash",
    b"application/futuresplash",
];
const TYPES_FMEDIA: &[&[u8]] = &[
    b"video/flv",
    b"video/x-flv",
    b"flv-application/octet-stream",
];
const TYPES_QUICKTIME: &[&[u8]] = &[
    b"audio/3gpp",
    b"audio/3gpp2",
    b"audio/aac",
    b"audio/x-aac",
    b"audio/aiff",
    b"audio/x-aiff",
    b"audio/mid",
    b"audio/midi",
    b"audio/x-midi",
    b"audio/mp4",
    b"audio/m4a",
    b"audio/x-m4a",
    b"audio/wav",
    b"audio/x-wav",
    b"video/3gpp",
    b"video/3gpp2",
    b"video/m4v",
    b"video/x-m4v",
    b"video/mp4",
    b"video/mpeg",
    b"video/x-mpeg",
    b"video/quicktime",
    b"video/sd-video",
];
const TYPES_WMEDIA: &[&[u8]] = &[
    b"application/asx",
    b"application/x-mplayer2",
    b"audio/x-ms-wma",
    b"audio/x-ms-wax",
    b"video/x-ms-asf-plugin",
    b"video/x-ms-asf",
    b"video/x-ms-wm",
    b"video/x-ms-wmv",
    b"video/x-ms-wvx",
];
const TYPES_MP3: &[&[u8]] = &[b"audio/mp3", b"audio/x-mp3", b"audio/mpeg", b"audio/x-mpeg"];

fn key(bytes: &[u8]) -> Key {
    Key::from_bytes(bytes.to_vec())
}

fn type_error(method: &str, pos: usize, name: &str, expected: &str, value: &Value) -> Thrown {
    Thrown {
        class: "TypeError",
        message: format!(
            "{CLASS}::{method}(): Argument #{pos} (${name}) must be of type {expected}, {} given",
            zend_type(value)
        ),
    }
}

fn opt_string(
    method: &str,
    pos: usize,
    name: &str,
    arg: Option<&Value>,
) -> Result<Option<Vec<u8>>, Thrown> {
    match arg {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(_) | Value::Object { .. }) => {
            Err(type_error(method, pos, name, "?string", arg.unwrap()))
        }
        Some(other) => Ok(Some(other.to_string_bytes())),
    }
}

fn opt_int(
    method: &str,
    pos: usize,
    name: &str,
    arg: Option<&Value>,
) -> Result<Option<i64>, Thrown> {
    let Some(v) = arg else {
        return Ok(None);
    };
    if matches!(v, Value::Null) {
        return Ok(None);
    }
    let fail = || type_error(method, pos, name, "?int", v);
    match v {
        Value::Int(i) => Ok(Some(*i)),
        Value::Bool(b) => Ok(Some(i64::from(*b))),
        Value::Float(f) if f.is_finite() && f.abs() < 9.0e18 => Ok(Some(f.trunc() as i64)),
        Value::String(_) => match v.numeric_value() {
            Some(Value::Int(i)) => Ok(Some(i)),
            Some(Value::Float(f)) if f.is_finite() && f.abs() < 9.0e18 => {
                Ok(Some(f.trunc() as i64))
            }
            _ => Err(fail()),
        },
        _ => Err(fail()),
    }
}

fn req_int(method: &str, pos: usize, name: &str, value: &Value) -> Result<i64, Thrown> {
    let fail = || type_error(method, pos, name, "int", value);
    match value {
        Value::Int(i) => Ok(*i),
        Value::Bool(b) => Ok(i64::from(*b)),
        Value::Float(f) if f.is_finite() && f.abs() < 9.0e18 => Ok(f.trunc() as i64),
        Value::String(_) => match value.numeric_value() {
            Some(Value::Int(i)) => Ok(i),
            Some(Value::Float(f)) if f.is_finite() && f.abs() < 9.0e18 => Ok(f.trunc() as i64),
            _ => Err(fail()),
        },
        _ => Err(fail()),
    }
}

fn req_bool(method: &str, pos: usize, name: &str, value: &Value) -> Result<bool, Thrown> {
    match value {
        Value::Array(_) | Value::Object { .. } => Err(type_error(method, pos, name, "bool", value)),
        other => Ok(other.to_bool()),
    }
}

fn opt_array(
    method: &str,
    pos: usize,
    name: &str,
    arg: Option<&Value>,
) -> Result<Option<PhpArray>, Thrown> {
    match arg {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(a)) => Ok(Some(a.clone())),
        Some(other) => Err(type_error(method, pos, name, "?array", other)),
    }
}

fn opt_copyright(arg: Option<&Value>) -> Result<Option<Value>, Thrown> {
    match arg {
        None | Some(Value::Null) => Ok(None),
        Some(v @ Value::Object { class, .. }) if class == "SimplePie\\Copyright" => {
            Ok(Some(v.clone()))
        }
        Some(other) => Err(type_error(
            "__construct",
            9,
            "copyright",
            "?SimplePie\\Copyright",
            other,
        )),
    }
}

fn rawurlencode(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for &b in bytes {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b);
        } else {
            out.extend(format!("%{b:02X}").bytes());
        }
    }
    out
}

fn pathinfo_extension(path: &[u8]) -> Vec<u8> {
    let end = path.iter().rposition(|&b| b != b'/').map_or(0, |i| i + 1);
    let trimmed = &path[..end];
    let base = match trimmed.iter().rposition(|&b| b == b'/') {
        Some(i) => &trimmed[i + 1..],
        None => trimmed,
    };
    match base.iter().rposition(|&b| b == b'.') {
        Some(i) => base[i + 1..].to_vec(),
        None => Vec::new(),
    }
}

fn trim_php_ws(bytes: &[u8]) -> Vec<u8> {
    let is_ws = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x00 | 0x0b);
    let start = bytes.iter().position(|b| !is_ws(b)).unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !is_ws(b))
        .map_or(start, |i| i + 1);
    bytes[start..end].to_vec()
}

fn php_round_int(val: f64) -> Value {
    let r = val.round();
    Value::Float(if r == 0.0 { 0.0 } else { r })
}

fn add_to_numeric(v: &Value, delta: i64) -> Value {
    match v {
        Value::Int(i) => Value::Int(i + delta),
        Value::Float(f) => Value::Float(f + delta as f64),
        Value::String(_) => match v.numeric_value() {
            Some(Value::Int(i)) => Value::Int(i + delta),
            Some(Value::Float(f)) => Value::Float(f + delta as f64),
            _ => v.clone(),
        },
        _ => v.clone(),
    }
}

fn is_php_numeric(v: &Value) -> bool {
    match v {
        Value::Int(_) | Value::Float(_) => true,
        Value::String(_) => v.numeric_value().is_some(),
        _ => false,
    }
}

/// `SimplePie\Enclosure`.
#[derive(Clone, Debug)]
pub struct Enclosure {
    pub bitrate: Option<Vec<u8>>,
    pub captions: Option<PhpArray>,
    pub categories: Option<PhpArray>,
    pub channels: Option<i64>,
    pub copyright: Option<Value>,
    pub credits: Option<PhpArray>,
    pub description: Option<Vec<u8>>,
    pub duration: Option<i64>,
    pub expression: Option<Vec<u8>>,
    pub framerate: Option<Vec<u8>>,
    pub handler: Option<Vec<u8>>,
    pub hashes: Option<PhpArray>,
    pub height: Option<Vec<u8>>,
    pub keywords: Option<PhpArray>,
    pub lang: Option<Vec<u8>>,
    pub length: Option<i64>,
    pub link: Option<Vec<u8>>,
    pub medium: Option<Vec<u8>>,
    pub player: Option<Vec<u8>>,
    pub ratings: Option<PhpArray>,
    pub restrictions: Option<PhpArray>,
    pub samplingrate: Option<Vec<u8>>,
    pub thumbnails: Option<PhpArray>,
    pub title: Option<Vec<u8>>,
    pub media_type: Option<Vec<u8>>,
    pub width: Option<Vec<u8>>,
}

impl Enclosure {
    /// `new SimplePie\Enclosure( ...26 optional params )`.
    pub fn new(args: &[Value]) -> Result<Enclosure, Thrown> {
        let g = |i: usize| args.get(i);
        let link = opt_string("__construct", 1, "link", g(0))?;
        let media_type = opt_string("__construct", 2, "type", g(1))?;
        let length = opt_int("__construct", 3, "length", g(2))?;
        let _javascript = g(3);
        let bitrate = opt_string("__construct", 5, "bitrate", g(4))?;
        let captions = opt_array("__construct", 6, "captions", g(5))?;
        let categories = opt_array("__construct", 7, "categories", g(6))?;
        let channels = opt_int("__construct", 8, "channels", g(7))?;
        let copyright = opt_copyright(g(8))?;
        let credits = opt_array("__construct", 10, "credits", g(9))?;
        let description = opt_string("__construct", 11, "description", g(10))?;
        let duration = opt_int("__construct", 12, "duration", g(11))?;
        let expression = opt_string("__construct", 13, "expression", g(12))?;
        let framerate = opt_string("__construct", 14, "framerate", g(13))?;
        let hashes = opt_array("__construct", 15, "hashes", g(14))?;
        let height = opt_string("__construct", 16, "height", g(15))?;
        let keywords = opt_array("__construct", 17, "keywords", g(16))?;
        let lang = opt_string("__construct", 18, "lang", g(17))?;
        let medium = opt_string("__construct", 19, "medium", g(18))?;
        let player = opt_string("__construct", 20, "player", g(19))?;
        let ratings = opt_array("__construct", 21, "ratings", g(20))?;
        let restrictions = opt_array("__construct", 22, "restrictions", g(21))?;
        let samplingrate = opt_string("__construct", 23, "samplingrate", g(22))?;
        let thumbnails = opt_array("__construct", 24, "thumbnails", g(23))?;
        let title = opt_string("__construct", 25, "title", g(24))?;
        let width = opt_string("__construct", 26, "width", g(25))?;

        let mut enc = Enclosure {
            bitrate,
            captions,
            categories,
            channels,
            copyright,
            credits,
            description,
            duration,
            expression,
            framerate,
            handler: None,
            hashes,
            height,
            keywords,
            lang,
            length,
            link,
            medium,
            player,
            ratings,
            restrictions,
            samplingrate,
            thumbnails,
            title,
            media_type,
            width,
        };
        enc.handler = enc.get_handler();
        Ok(enc)
    }

    /// `get_object_vars( $this )` in exact PHP declaration order.
    pub fn properties(&self) -> PhpArray {
        let mut out = PhpArray::new();
        let opt_s = |o: &Option<Vec<u8>>| o.clone().map_or(Value::Null, Value::String);
        let opt_i = |o: Option<i64>| o.map_or(Value::Null, Value::Int);
        let opt_a = |o: &Option<PhpArray>| o.clone().map_or(Value::Null, Value::Array);
        out.insert(key(b"bitrate"), opt_s(&self.bitrate));
        out.insert(key(b"captions"), opt_a(&self.captions));
        out.insert(key(b"categories"), opt_a(&self.categories));
        out.insert(key(b"channels"), opt_i(self.channels));
        out.insert(
            key(b"copyright"),
            self.copyright.clone().unwrap_or(Value::Null),
        );
        out.insert(key(b"credits"), opt_a(&self.credits));
        out.insert(key(b"description"), opt_s(&self.description));
        out.insert(key(b"duration"), opt_i(self.duration));
        out.insert(key(b"expression"), opt_s(&self.expression));
        out.insert(key(b"framerate"), opt_s(&self.framerate));
        out.insert(key(b"handler"), opt_s(&self.handler));
        out.insert(key(b"hashes"), opt_a(&self.hashes));
        out.insert(key(b"height"), opt_s(&self.height));
        out.insert(key(b"javascript"), Value::Null);
        out.insert(key(b"keywords"), opt_a(&self.keywords));
        out.insert(key(b"lang"), opt_s(&self.lang));
        out.insert(key(b"length"), opt_i(self.length));
        out.insert(key(b"link"), opt_s(&self.link));
        out.insert(key(b"medium"), opt_s(&self.medium));
        out.insert(key(b"player"), opt_s(&self.player));
        out.insert(key(b"ratings"), opt_a(&self.ratings));
        out.insert(key(b"restrictions"), opt_a(&self.restrictions));
        out.insert(key(b"samplingrate"), opt_s(&self.samplingrate));
        out.insert(key(b"thumbnails"), opt_a(&self.thumbnails));
        out.insert(key(b"title"), opt_s(&self.title));
        out.insert(key(b"type"), opt_s(&self.media_type));
        out.insert(key(b"width"), opt_s(&self.width));
        out
    }

    pub fn to_string_value(&self) -> Value {
        let obj = Value::Object {
            class: CLASS.to_owned(),
            properties: self.properties(),
        };
        let serialized = wprs_php::storage::php_serialize(&obj).unwrap_or_default();
        Value::String(wprs_php::functions::md5_hex(&serialized).into_bytes())
    }

    fn get_indexed(method: &str, list: Option<&PhpArray>, args: &[Value]) -> Result<Value, Thrown> {
        let idx = match args.first() {
            None => 0,
            Some(v) => req_int(method, 1, "key", v)?,
        };
        Ok(match list.and_then(|a| a.get(&Key::Int(idx))) {
            Some(v) if !matches!(v, Value::Null) => v.clone(),
            _ => Value::Null,
        })
    }

    pub fn get_bitrate(&self) -> Value {
        self.bitrate.clone().map_or(Value::Null, Value::String)
    }
    pub fn get_caption(&self, args: &[Value]) -> Result<Value, Thrown> {
        Self::get_indexed("get_caption", self.captions.as_ref(), args)
    }
    pub fn get_captions(&self) -> Value {
        self.captions.clone().map_or(Value::Null, Value::Array)
    }
    pub fn get_category(&self, args: &[Value]) -> Result<Value, Thrown> {
        Self::get_indexed("get_category", self.categories.as_ref(), args)
    }
    pub fn get_categories(&self) -> Value {
        self.categories.clone().map_or(Value::Null, Value::Array)
    }
    pub fn get_channels(&self) -> Value {
        self.channels.map_or(Value::Null, Value::Int)
    }
    pub fn get_copyright(&self) -> Value {
        self.copyright.clone().unwrap_or(Value::Null)
    }
    pub fn get_credit(&self, args: &[Value]) -> Result<Value, Thrown> {
        Self::get_indexed("get_credit", self.credits.as_ref(), args)
    }
    pub fn get_credits(&self) -> Value {
        self.credits.clone().map_or(Value::Null, Value::Array)
    }
    pub fn get_description(&self) -> Value {
        self.description.clone().map_or(Value::Null, Value::String)
    }

    pub fn get_duration(&self, args: &[Value]) -> Result<Value, Thrown> {
        let convert = match args.first() {
            None => false,
            Some(v) => req_bool("get_duration", 1, "convert", v)?,
        };
        Ok(match self.duration {
            Some(d) if convert => Value::String(misc::time_hms(d)),
            Some(d) => Value::Int(d),
            None => Value::Null,
        })
    }

    pub fn get_expression(&self) -> Value {
        Value::String(self.expression.clone().unwrap_or_else(|| b"full".to_vec()))
    }

    pub fn get_extension(&self) -> Option<Vec<u8>> {
        let link = self.link.as_ref()?;
        let Ok(Value::Array(url)) = misc::parse_url(&Value::String(link.clone())) else {
            return None;
        };
        let path = url
            .get(&key(b"path"))
            .map(Value::to_string_bytes)
            .unwrap_or_default();
        if path.is_empty() {
            None
        } else {
            Some(pathinfo_extension(&path))
        }
    }

    pub fn get_framerate(&self) -> Value {
        self.framerate.clone().map_or(Value::Null, Value::String)
    }

    pub fn get_handler(&self) -> Option<Vec<u8>> {
        self.get_real_type_inner(true)
    }

    pub fn get_hash(&self, args: &[Value]) -> Result<Value, Thrown> {
        Self::get_indexed("get_hash", self.hashes.as_ref(), args)
    }
    pub fn get_hashes(&self) -> Value {
        self.hashes.clone().map_or(Value::Null, Value::Array)
    }
    pub fn get_height(&self) -> Value {
        self.height.clone().map_or(Value::Null, Value::String)
    }
    pub fn get_language(&self) -> Value {
        self.lang.clone().map_or(Value::Null, Value::String)
    }
    pub fn get_keyword(&self, args: &[Value]) -> Result<Value, Thrown> {
        Self::get_indexed("get_keyword", self.keywords.as_ref(), args)
    }
    pub fn get_keywords(&self) -> Value {
        self.keywords.clone().map_or(Value::Null, Value::Array)
    }
    pub fn get_length(&self) -> Value {
        self.length.map_or(Value::Null, Value::Int)
    }
    pub fn get_link(&self) -> Value {
        self.link.clone().map_or(Value::Null, Value::String)
    }
    pub fn get_medium(&self) -> Value {
        self.medium.clone().map_or(Value::Null, Value::String)
    }
    pub fn get_player(&self) -> Value {
        self.player.clone().map_or(Value::Null, Value::String)
    }
    pub fn get_rating(&self, args: &[Value]) -> Result<Value, Thrown> {
        Self::get_indexed("get_rating", self.ratings.as_ref(), args)
    }
    pub fn get_ratings(&self) -> Value {
        self.ratings.clone().map_or(Value::Null, Value::Array)
    }
    pub fn get_restriction(&self, args: &[Value]) -> Result<Value, Thrown> {
        Self::get_indexed("get_restriction", self.restrictions.as_ref(), args)
    }
    pub fn get_restrictions(&self) -> Value {
        self.restrictions.clone().map_or(Value::Null, Value::Array)
    }
    pub fn get_sampling_rate(&self) -> Value {
        self.samplingrate.clone().map_or(Value::Null, Value::String)
    }

    pub fn get_size(&self) -> Value {
        match self.length {
            Some(length) => {
                let raw = (length as f64) / 1_048_576.0;
                let rounded = (raw * 100.0).round() / 100.0;
                Value::Float(rounded)
            }
            None => Value::Null,
        }
    }

    pub fn get_thumbnail(&self, args: &[Value]) -> Result<Value, Thrown> {
        Self::get_indexed("get_thumbnail", self.thumbnails.as_ref(), args)
    }
    pub fn get_thumbnails(&self) -> Value {
        self.thumbnails.clone().map_or(Value::Null, Value::Array)
    }
    pub fn get_title(&self) -> Value {
        self.title.clone().map_or(Value::Null, Value::String)
    }
    pub fn get_type(&self) -> Value {
        self.media_type.clone().map_or(Value::Null, Value::String)
    }
    pub fn get_width(&self) -> Value {
        self.width.clone().map_or(Value::Null, Value::String)
    }

    pub fn get_real_type(&self, args: &[Value]) -> Result<Value, Thrown> {
        let find_handler = match args.first() {
            None => false,
            Some(v) => req_bool("get_real_type", 1, "find_handler", v)?,
        };
        Ok(self
            .get_real_type_inner(find_handler)
            .map_or(Value::Null, Value::String))
    }

    fn get_real_type_inner(&self, find_handler: bool) -> Option<Vec<u8>> {
        let mut t = self.media_type.as_ref().map(|s| s.to_ascii_lowercase());
        let known = |s: &[u8]| {
            TYPES_FLASH.contains(&s)
                || TYPES_FMEDIA.contains(&s)
                || TYPES_QUICKTIME.contains(&s)
                || TYPES_WMEDIA.contains(&s)
                || TYPES_MP3.contains(&s)
        };
        if !t.as_deref().is_some_and(known) {
            let ext = self.get_extension()?;
            let lower_ext = ext.to_ascii_lowercase();
            let guessed: Option<&[u8]> = match lower_ext.as_slice() {
                b"aac" | b"adts" => Some(b"audio/acc"),
                b"aif" | b"aifc" | b"aiff" | b"cdda" => Some(b"audio/aiff"),
                b"bwf" | b"wav" => Some(b"audio/wav"),
                b"kar" | b"mid" | b"midi" | b"smf" => Some(b"audio/midi"),
                b"m4a" => Some(b"audio/x-m4a"),
                b"mp3" | b"swa" => Some(b"audio/mp3"),
                b"wax" => Some(b"audio/x-ms-wax"),
                b"wma" => Some(b"audio/x-ms-wma"),
                b"3gp" | b"3gpp" => Some(b"video/3gpp"),
                b"3g2" | b"3gp2" => Some(b"video/3gpp2"),
                b"asf" => Some(b"video/x-ms-asf"),
                b"flv" => Some(b"video/x-flv"),
                b"m1a" | b"m1s" | b"m1v" | b"m15" | b"m75" | b"mp2" | b"mpa" | b"mpeg" | b"mpg"
                | b"mpm" | b"mpv" => Some(b"video/mpeg"),
                b"m4v" => Some(b"video/x-m4v"),
                b"mov" | b"qt" => Some(b"video/quicktime"),
                b"mp4" | b"mpg4" => Some(b"video/mp4"),
                b"sdv" => Some(b"video/sd-video"),
                b"wm" => Some(b"video/x-ms-wm"),
                b"wmv" => Some(b"video/x-ms-wmv"),
                b"wvx" => Some(b"video/x-ms-wvx"),
                b"spl" => Some(b"application/futuresplash"),
                b"swf" => Some(b"application/x-shockwave-flash"),
                _ => None,
            };
            if let Some(g) = guessed {
                t = Some(g.to_vec());
            }
        }
        if find_handler {
            let s = t.as_deref()?;
            if TYPES_FLASH.contains(&s) {
                return Some(b"flash".to_vec());
            }
            if TYPES_FMEDIA.contains(&s) {
                return Some(b"fmedia".to_vec());
            }
            if TYPES_QUICKTIME.contains(&s) {
                return Some(b"quicktime".to_vec());
            }
            if TYPES_WMEDIA.contains(&s) {
                return Some(b"wmedia".to_vec());
            }
            if TYPES_MP3.contains(&s) {
                return Some(b"mp3".to_vec());
            }
            return None;
        }
        t
    }

    pub fn native_embed(&self, args: &[Value]) -> Result<Value, Thrown> {
        let options = args
            .first()
            .cloned()
            .unwrap_or_else(|| Value::String(Vec::new()));
        self.embed_inner(&options, true)
    }

    pub fn embed(&self, args: &[Value]) -> Result<Value, Thrown> {
        let options = args
            .first()
            .cloned()
            .unwrap_or_else(|| Value::String(Vec::new()));
        let native = match args.get(1) {
            None => false,
            Some(v) => req_bool("embed", 2, "native", v)?,
        };
        self.embed_inner(&options, native)
    }

    fn embed_inner(&self, options: &Value, native: bool) -> Result<Value, Thrown> {
        let mut audio = Value::String(Vec::new());
        let mut video = Value::String(Vec::new());
        let mut alt = Value::String(Vec::new());
        let mut altclass = Value::String(Vec::new());
        let mut loop_val = Value::String(b"false".to_vec());
        let mut width = Value::String(b"auto".to_vec());
        let mut height = Value::String(b"auto".to_vec());
        let mut bgcolor = Value::String(b"#ffffff".to_vec());
        let mut mediaplayer = Value::String(Vec::new());
        let mut widescreen = Value::Bool(false);
        let mut handler = self.get_handler().map_or(Value::Null, Value::String);
        let mut rtype = self
            .get_real_type_inner(false)
            .map_or(Value::Null, Value::String);
        let mut placeholder = Value::String(Vec::new());
        let mut native = Value::Bool(native);

        match options {
            Value::Array(map) => {
                for (k, v) in map.iter() {
                    let Key::String(name) = k else {
                        continue;
                    };
                    match name.as_slice() {
                        b"audio" => audio = v.clone(),
                        b"video" => video = v.clone(),
                        b"alt" => alt = v.clone(),
                        b"altclass" => altclass = v.clone(),
                        b"loop" => loop_val = v.clone(),
                        b"width" => width = v.clone(),
                        b"height" => height = v.clone(),
                        b"bgcolor" => bgcolor = v.clone(),
                        b"mediaplayer" => mediaplayer = v.clone(),
                        b"widescreen" => widescreen = v.clone(),
                        b"handler" => handler = v.clone(),
                        b"type" => rtype = v.clone(),
                        b"placeholder" => placeholder = v.clone(),
                        b"native" => native = v.clone(),
                        _ => {}
                    }
                }
            }
            Value::String(s) => {
                for option in s.split(|&b| b == b',') {
                    if let Some(colon) = option.iter().position(|&b| b == b':') {
                        let k = trim_php_ws(&option[..colon]);
                        let v = Value::String(trim_php_ws(&option[colon + 1..]));
                        match k.as_slice() {
                            b"audio" => audio = v,
                            b"video" => video = v,
                            b"alt" => alt = v,
                            b"altclass" => altclass = v,
                            b"loop" => loop_val = v,
                            b"width" => width = v,
                            b"height" => height = v,
                            b"bgcolor" => bgcolor = v,
                            b"mediaplayer" => mediaplayer = v,
                            b"widescreen" => widescreen = v,
                            _ => {}
                        }
                    }
                }
            }
            other => {
                return Err(Thrown {
                    class: "TypeError",
                    message: format!(
                        "explode(): Argument #2 ($string) must be of type string, {} given",
                        zend_type(other)
                    ),
                });
            }
        }

        let rtype_bytes = rtype.to_string_bytes();
        let mime = rtype_bytes.split(|&b| b == b'/').next().unwrap_or(&[]);

        if matches!(&width, Value::String(s) if s == b"auto") {
            if mime == b"video" {
                if matches!(&height, Value::String(s) if s == b"auto") {
                    width = Value::Int(480);
                } else if widescreen.to_bool() {
                    width = php_round_int((height.to_int() as f64 / 9.0) * 16.0);
                } else {
                    width = php_round_int((height.to_int() as f64 / 3.0) * 4.0);
                }
            } else {
                width = Value::String(b"100%".to_vec());
            }
        }

        if matches!(&height, Value::String(s) if s == b"auto") {
            if mime == b"audio" {
                height = Value::Int(0);
            } else if mime == b"video" {
                if matches!(&width, Value::String(s) if s == b"auto") {
                    height = Value::Int(if widescreen.to_bool() { 270 } else { 360 });
                } else if widescreen.to_bool() {
                    height = php_round_int((width.to_int() as f64 / 16.0) * 9.0);
                } else {
                    height = php_round_int((width.to_int() as f64 / 4.0) * 3.0);
                }
            } else {
                height = Value::Int(376);
            }
        } else if mime == b"audio" {
            height = Value::Int(0);
        }

        if mime == b"audio" {
            placeholder = audio;
        } else if mime == b"video" {
            placeholder = video;
        }

        let is_native = native.to_bool();
        let link = self.link.clone().unwrap_or_default();
        let ext = self.get_extension().unwrap_or_default();
        let mut enc_file_in = Vec::with_capacity(link.len() + 17 + ext.len());
        enc_file_in.extend_from_slice(&link);
        enc_file_in.extend_from_slice(b"?file_extension=.");
        enc_file_in.extend_from_slice(&ext);
        let enc_file = rawurlencode(&enc_file_in);

        let handler_str = match &handler {
            Value::String(s) => Some(s.as_slice()),
            _ => None,
        };
        let mediaplayer_is_empty = matches!(&mediaplayer, Value::String(s) if s.is_empty());

        let mut out = Vec::new();
        if handler_str == Some(b"flash") {
            let w = width.to_string_bytes();
            let h = height.to_string_bytes();
            let bg = bgcolor.to_string_bytes();
            let lp = loop_val.to_string_bytes();
            if is_native {
                out.extend_from_slice(b"<embed src=\"");
                out.extend_from_slice(&link);
                out.extend_from_slice(
                    b"\" pluginspage=\"http://adobe.com/go/getflashplayer\" type=\"",
                );
                out.extend_from_slice(&rtype_bytes);
                out.extend_from_slice(b"\" quality=\"high\" width=\"");
                out.extend_from_slice(&w);
                out.extend_from_slice(b"\" height=\"");
                out.extend_from_slice(&h);
                out.extend_from_slice(b"\" bgcolor=\"");
                out.extend_from_slice(&bg);
                out.extend_from_slice(b"\" loop=\"");
                out.extend_from_slice(&lp);
                out.extend_from_slice(b"\"></embed>");
            } else {
                out.extend_from_slice(b"<script type='text/javascript'>embed_flash('");
                out.extend_from_slice(&bg);
                out.extend_from_slice(b"', '");
                out.extend_from_slice(&w);
                out.extend_from_slice(b"', '");
                out.extend_from_slice(&h);
                out.extend_from_slice(b"', '");
                out.extend_from_slice(&link);
                out.extend_from_slice(b"', '");
                out.extend_from_slice(&lp);
                out.extend_from_slice(b"', '");
                out.extend_from_slice(&rtype_bytes);
                out.extend_from_slice(b"');</script>");
            }
        } else if handler_str == Some(b"fmedia")
            || (handler_str == Some(b"mp3") && !mediaplayer_is_empty)
        {
            if is_php_numeric(&height) {
                height = add_to_numeric(&height, 20);
            }
            let w = width.to_string_bytes();
            let h = height.to_string_bytes();
            let lp = loop_val.to_string_bytes();
            let mp = mediaplayer.to_string_bytes();
            let ph = placeholder.to_string_bytes();
            if is_native {
                out.extend_from_slice(b"<embed src=\"");
                out.extend_from_slice(&mp);
                out.extend_from_slice(b"\" pluginspage=\"http://adobe.com/go/getflashplayer\" type=\"application/x-shockwave-flash\" quality=\"high\" width=\"");
                out.extend_from_slice(&w);
                out.extend_from_slice(b"\" height=\"");
                out.extend_from_slice(&h);
                out.extend_from_slice(b"\" wmode=\"transparent\" flashvars=\"file=");
                out.extend_from_slice(&enc_file);
                out.extend_from_slice(b"&autostart=false&repeat=");
                out.extend_from_slice(&lp);
                out.extend_from_slice(b"&showdigits=true&showfsbutton=false\"></embed>");
            } else {
                out.extend_from_slice(b"<script type='text/javascript'>embed_flv('");
                out.extend_from_slice(&w);
                out.extend_from_slice(b"', '");
                out.extend_from_slice(&h);
                out.extend_from_slice(b"', '");
                out.extend_from_slice(&enc_file);
                out.extend_from_slice(b"', '");
                out.extend_from_slice(&ph);
                out.extend_from_slice(b"', '");
                out.extend_from_slice(&lp);
                out.extend_from_slice(b"', '");
                out.extend_from_slice(&mp);
                out.extend_from_slice(b"');</script>");
            }
        } else if handler_str == Some(b"quicktime")
            || (handler_str == Some(b"mp3") && mediaplayer_is_empty)
        {
            if is_php_numeric(&height) {
                height = add_to_numeric(&height, 16);
            }
            let w = width.to_string_bytes();
            let h = height.to_string_bytes();
            let bg = bgcolor.to_string_bytes();
            let lp = loop_val.to_string_bytes();
            let ph = placeholder.to_string_bytes();
            let ph_is_empty = matches!(&placeholder, Value::String(s) if s.is_empty());
            if is_native {
                out.extend_from_slice(b"<embed type=\"");
                out.extend_from_slice(&rtype_bytes);
                out.extend_from_slice(b"\" style=\"cursor:hand; cursor:pointer;\" ");
                if !ph_is_empty {
                    out.extend_from_slice(b"href=\"");
                    out.extend_from_slice(&link);
                    out.extend_from_slice(b"\" src=\"");
                    out.extend_from_slice(&ph);
                    out.extend_from_slice(b"\" width=\"");
                    out.extend_from_slice(&w);
                    out.extend_from_slice(b"\" height=\"");
                    out.extend_from_slice(&h);
                    out.extend_from_slice(
                        b"\" autoplay=\"false\" target=\"myself\" controller=\"false\" loop=\"",
                    );
                } else {
                    out.extend_from_slice(b"src=\"");
                    out.extend_from_slice(&link);
                    out.extend_from_slice(b"\" width=\"");
                    out.extend_from_slice(&w);
                    out.extend_from_slice(b"\" height=\"");
                    out.extend_from_slice(&h);
                    out.extend_from_slice(
                        b"\" autoplay=\"false\" target=\"myself\" controller=\"true\" loop=\"",
                    );
                }
                out.extend_from_slice(&lp);
                out.extend_from_slice(b"\" scale=\"aspect\" bgcolor=\"");
                out.extend_from_slice(&bg);
                out.extend_from_slice(
                    b"\" pluginspage=\"http://apple.com/quicktime/download/\"></embed>",
                );
            } else {
                out.extend_from_slice(b"<script type='text/javascript'>embed_quicktime('");
                out.extend_from_slice(&rtype_bytes);
                out.extend_from_slice(b"', '");
                out.extend_from_slice(&bg);
                out.extend_from_slice(b"', '");
                out.extend_from_slice(&w);
                out.extend_from_slice(b"', '");
                out.extend_from_slice(&h);
                out.extend_from_slice(b"', '");
                out.extend_from_slice(&link);
                out.extend_from_slice(b"', '");
                out.extend_from_slice(&ph);
                out.extend_from_slice(b"', '");
                out.extend_from_slice(&lp);
                out.extend_from_slice(b"');</script>");
            }
        } else if handler_str == Some(b"wmedia") {
            if is_php_numeric(&height) {
                height = add_to_numeric(&height, 45);
            }
            let w = width.to_string_bytes();
            let h = height.to_string_bytes();
            if is_native {
                out.extend_from_slice(b"<embed type=\"application/x-mplayer2\" src=\"");
                out.extend_from_slice(&link);
                out.extend_from_slice(b"\" autosize=\"1\" width=\"");
                out.extend_from_slice(&w);
                out.extend_from_slice(b"\" height=\"");
                out.extend_from_slice(&h);
                out.extend_from_slice(b"\" showcontrols=\"1\" showstatusbar=\"0\" showdisplay=\"0\" autostart=\"0\"></embed>");
            } else {
                out.extend_from_slice(b"<script type='text/javascript'>embed_wmedia('");
                out.extend_from_slice(&w);
                out.extend_from_slice(b"', '");
                out.extend_from_slice(&h);
                out.extend_from_slice(b"', '");
                out.extend_from_slice(&link);
                out.extend_from_slice(b"');</script>");
            }
        } else {
            out.extend_from_slice(b"<a href=\"");
            out.extend_from_slice(&link);
            out.extend_from_slice(b"\" class=\"");
            out.extend_from_slice(&altclass.to_string_bytes());
            out.extend_from_slice(b"\">");
            out.extend_from_slice(&alt.to_string_bytes());
            out.extend_from_slice(b"</a>");
        }
        Ok(Value::String(out))
    }

    pub fn call(&self, method: &str, args: &[Value]) -> Result<Value, Thrown> {
        match method {
            "__toString" => Ok(self.to_string_value()),
            "get_bitrate" => Ok(self.get_bitrate()),
            "get_caption" => self.get_caption(args),
            "get_captions" => Ok(self.get_captions()),
            "get_category" => self.get_category(args),
            "get_categories" => Ok(self.get_categories()),
            "get_channels" => Ok(self.get_channels()),
            "get_copyright" => Ok(self.get_copyright()),
            "get_credit" => self.get_credit(args),
            "get_credits" => Ok(self.get_credits()),
            "get_description" => Ok(self.get_description()),
            "get_duration" => self.get_duration(args),
            "get_expression" => Ok(self.get_expression()),
            "get_extension" => Ok(self.get_extension().map_or(Value::Null, Value::String)),
            "get_framerate" => Ok(self.get_framerate()),
            "get_handler" => Ok(self.get_handler().map_or(Value::Null, Value::String)),
            "get_hash" => self.get_hash(args),
            "get_hashes" => Ok(self.get_hashes()),
            "get_height" => Ok(self.get_height()),
            "get_language" => Ok(self.get_language()),
            "get_keyword" => self.get_keyword(args),
            "get_keywords" => Ok(self.get_keywords()),
            "get_length" => Ok(self.get_length()),
            "get_link" => Ok(self.get_link()),
            "get_medium" => Ok(self.get_medium()),
            "get_player" => Ok(self.get_player()),
            "get_rating" => self.get_rating(args),
            "get_ratings" => Ok(self.get_ratings()),
            "get_restriction" => self.get_restriction(args),
            "get_restrictions" => Ok(self.get_restrictions()),
            "get_sampling_rate" => Ok(self.get_sampling_rate()),
            "get_size" => Ok(self.get_size()),
            "get_thumbnail" => self.get_thumbnail(args),
            "get_thumbnails" => Ok(self.get_thumbnails()),
            "get_title" => Ok(self.get_title()),
            "get_type" => Ok(self.get_type()),
            "get_width" => Ok(self.get_width()),
            "native_embed" => self.native_embed(args),
            "embed" => self.embed(args),
            "get_real_type" => self.get_real_type(args),
            other => Err(Thrown {
                class: "Error",
                message: format!("Call to undefined method {CLASS}::{other}()"),
            }),
        }
    }
}
