//! `SimplePie\Sanitize` (`wp-includes/SimplePie/src/Sanitize.php`): the configuration setters and
//! URL settings, and non-DOM content sanitization.
//!
//! The oracle calls these methods from a weak-mode file; the library's own calls are strict.
use super::misc::{absolutize_url, entities_decode};
use super::parser::html_escape_compat;
use crate::requests::{Thrown, zend_type};
use crate::simplepie::registry::Registry;
use crate::simplepie::registry_aware::RegistryAware;
use base64::Engine as _;
use base64::alphabet;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use wprs_php::functions::trim_default;
use wprs_php::{Key, PhpArray, Value};

pub const CLASS: &str = "SimplePie\\Sanitize";
const NAME_FILTER: &str = "SimplePie\\Cache\\NameFilter";
const CALLABLE_NAME_FILTER: &str = "SimplePie\\Cache\\CallableNameFilter";

fn key(bytes: &[u8]) -> Key {
    Key::from_bytes(bytes.to_vec())
}

fn string(v: &str) -> Value {
    Value::String(v.as_bytes().to_vec())
}

fn list_of(items: &[&str]) -> Value {
    let mut a = PhpArray::new();
    for (i, s) in items.iter().enumerate() {
        a.insert(Key::Int(i as i64), string(s));
    }
    Value::Array(a)
}

fn type_error(method: &str, pos: usize, name: &str, expected: &str, v: &Value) -> Thrown {
    Thrown {
        class: "TypeError",
        message: format!(
            "{CLASS}::{method}(): Argument #{pos} (${name}) must be of type {expected}, {} given",
            zend_type(v)
        ),
    }
}

fn str_arg(method: &str, pos: usize, name: &str, v: &Value) -> Result<Vec<u8>, Thrown> {
    match v {
        Value::Null | Value::Array(_) | Value::Object { .. } => {
            Err(type_error(method, pos, name, "string", v))
        }
        other => Ok(other.to_string_bytes()),
    }
}

fn bool_arg(method: &str, pos: usize, name: &str, v: &Value) -> Result<bool, Thrown> {
    match v {
        Value::Null | Value::Array(_) | Value::Object { .. } => {
            Err(type_error(method, pos, name, "bool", v))
        }
        other => Ok(other.to_bool()),
    }
}

fn int_arg(method: &str, pos: usize, name: &str, v: &Value) -> Result<i64, Thrown> {
    // `misc::int_param` prefixes its messages with the Misc class; the argument belongs to Sanitize.
    super::misc::int_param(&format!("{CLASS}::{method}"), pos, name, v).map_err(|mut e| {
        e.message = e.message.replace(
            "SimplePie\\Misc::SimplePie\\Sanitize::",
            "SimplePie\\Sanitize::",
        );
        e
    })
}

/// Function names `is_callable()` accepts in the programs.
const CALLABLE_FUNCTIONS: &[&str] = &[
    "md5",
    "sha1",
    "crc32",
    "strtolower",
    "strtoupper",
    "trim",
    "strrev",
    "base64_encode",
    "urlencode",
    "rawurlencode",
];

fn default_strip_htmltags() -> Value {
    list_of(&[
        "base", "blink", "body", "doctype", "embed", "font", "form", "frame", "frameset", "html",
        "iframe", "input", "marquee", "meta", "noscript", "object", "param", "script", "style",
    ])
}

fn default_strip_attributes() -> Value {
    list_of(&[
        "bgsound",
        "expr",
        "id",
        "style",
        "onclick",
        "onerror",
        "onfinish",
        "onmouseover",
        "onmouseout",
        "onfocus",
        "onblur",
        "lowsrc",
        "dynsrc",
    ])
}

fn nested(pairs: &[(&str, &[(&str, &str)])]) -> Value {
    let mut out = PhpArray::new();
    for (tag, attrs) in pairs {
        let mut inner = PhpArray::new();
        for (k, v) in *attrs {
            inner.insert(key(k.as_bytes()), string(v));
        }
        out.insert(key(tag.as_bytes()), Value::Array(inner));
    }
    Value::Array(out)
}

fn default_add_attributes() -> Value {
    nested(&[
        ("audio", &[("preload", "none")]),
        ("iframe", &[("sandbox", "allow-scripts allow-same-origin")]),
        ("video", &[("preload", "none")]),
    ])
}

fn default_url_replacements() -> Value {
    let mut a = PhpArray::new();
    let single =
        |a: &mut PhpArray, tag: &str, attr: &str| a.insert(key(tag.as_bytes()), string(attr));
    single(&mut a, "a", "href");
    single(&mut a, "area", "href");
    single(&mut a, "audio", "src");
    single(&mut a, "blockquote", "cite");
    single(&mut a, "del", "cite");
    single(&mut a, "form", "action");
    a.insert(key(b"img"), list_of(&["longdesc", "src"]));
    single(&mut a, "input", "src");
    single(&mut a, "ins", "cite");
    single(&mut a, "q", "cite");
    single(&mut a, "source", "src");
    a.insert(key(b"video"), list_of(&["poster", "src"]));
    Value::Array(a)
}

/// `trim( $s, $chars )` with an explicit character list.
fn trim_chars(bytes: &[u8], chars: &[u8]) -> Vec<u8> {
    let start = bytes
        .iter()
        .position(|b| !chars.contains(b))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !chars.contains(b))
        .map_or(start, |i| i + 1);
    bytes[start..end].to_vec()
}

#[derive(Clone, Debug)]
pub struct Sanitize {
    pub base: Value,
    pub remove_div: bool,
    pub image_handler: Value,
    pub strip_htmltags: Value,
    pub encode_instead_of_strip: bool,
    pub strip_attributes: Value,
    pub rename_attributes: Value,
    pub add_attributes: Value,
    pub strip_comments: bool,
    pub output_encoding: Value,
    pub enable_cache: bool,
    pub cache_location: Value,
    pub cache_name_function: Value,
    pub cache_namefilter: Value,
    pub timeout: i64,
    pub useragent: Value,
    pub force_fsockopen: bool,
    pub replace_url_attributes: Value,
    pub curl_options: Value,
    pub registry: Value,
    pub cache: Value,
    pub cache_duration: i64,
    pub https_domains: Value,
    pub http_client: Value,
}

impl Sanitize {
    /// `__construct()`.
    pub fn new() -> Self {
        let mut s = Self {
            base: string(""),
            remove_div: true,
            image_handler: string(""),
            strip_htmltags: default_strip_htmltags(),
            encode_instead_of_strip: false,
            strip_attributes: default_strip_attributes(),
            rename_attributes: Value::Array(PhpArray::new()),
            add_attributes: default_add_attributes(),
            strip_comments: false,
            output_encoding: string("UTF-8"),
            enable_cache: true,
            cache_location: string("./cache"),
            cache_name_function: string("md5"),
            cache_namefilter: Value::Null,
            timeout: 10,
            useragent: string(""),
            force_fsockopen: false,
            replace_url_attributes: Value::Array(PhpArray::new()),
            curl_options: Value::Array(PhpArray::new()),
            registry: Value::Null,
            cache: Value::Null,
            cache_duration: 3600,
            https_domains: Value::Array(PhpArray::new()),
            http_client: Value::Null,
        };
        s.replace_url_attributes = default_url_replacements();
        s
    }

    pub fn remove_div(&mut self, args: &[Value]) -> Result<(), Thrown> {
        self.remove_div = match args.first() {
            None => true,
            Some(v) => bool_arg("remove_div", 1, "enable", v)?,
        };
        Ok(())
    }

    pub fn set_image_handler(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let page = args.first().cloned().unwrap_or(Value::Bool(false));
        self.image_handler = if page.to_bool() {
            Value::String(page.to_string_bytes())
        } else {
            string("")
        };
        Ok(())
    }

    pub fn set_registry(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let a0 = args.first().unwrap_or(&Value::Null);
        let Some(registry) = Registry::from_value(a0) else {
            return Err(type_error(
                "set_registry",
                1,
                "registry",
                "SimplePie\\Registry",
                a0,
            ));
        };
        RegistryAware::set_registry(self, &registry);
        Ok(())
    }

    /// `pass_cache_data( bool $enable_cache = true, string $cache_location = './cache', $cache_name_function = 'md5', string $cache_class = Cache::class, ?DataCache $cache = null )`.
    pub fn pass_cache_data(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let m = "pass_cache_data";
        let enable = match args.first() {
            None => true,
            Some(v) => bool_arg(m, 1, "enable_cache", v)?,
        };
        let location = match args.get(1) {
            None => b"./cache".to_vec(),
            Some(v) => str_arg(m, 2, "cache_location", v)?,
        };
        let name_function = args.get(2).cloned().unwrap_or_else(|| string("md5"));
        if let Some(v) = args.get(3) {
            str_arg(m, 4, "cache_class", v)?;
        }
        match args.get(4) {
            None | Some(Value::Null) => {}
            Some(other) => {
                return Err(type_error(
                    m,
                    5,
                    "cache",
                    "?SimplePie\\Cache\\DataCache",
                    other,
                ));
            }
        }
        self.enable_cache = enable;
        if Value::String(location.clone()).to_bool() {
            self.cache_location = Value::String(location);
        }
        let is_filter = matches!(&name_function, Value::Object { class, .. } if class == CALLABLE_NAME_FILTER || class == NAME_FILTER);
        if !matches!(name_function, Value::String(_)) && !is_filter {
            return Err(Thrown {
                class: "InvalidArgumentException",
                message: format!(
                    "{CLASS}::pass_cache_data(): Argument #3 ($cache_name_function) must be of type {NAME_FILTER}"
                ),
            });
        }
        let filter = if let Value::String(name) = &name_function {
            self.cache_name_function = name_function.clone();
            let lower = String::from_utf8_lossy(&name.to_ascii_lowercase()).into_owned();
            if !CALLABLE_FUNCTIONS.contains(&lower.as_str()) {
                return Err(Thrown {
                    class: "TypeError",
                    message: format!(
                        "{CALLABLE_NAME_FILTER}::__construct(): Argument #1 ($callable) must be of type callable, string given"
                    ),
                });
            }
            let mut props = PhpArray::new();
            props.insert(key(b"callable"), name_function);
            Value::Object {
                class: CALLABLE_NAME_FILTER.to_owned(),
                properties: props,
            }
        } else {
            name_function
        };
        self.cache_namefilter = filter;
        Ok(())
    }

    /// `pass_file_data( string $file_class, int $timeout = 10, string $useragent = '', bool $force_fsockopen = false, array $curl_options = [] )`.
    pub fn pass_file_data(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let m = "pass_file_data";
        if let Some(v) = args.first() {
            str_arg(m, 1, "file_class", v)?;
        }
        let timeout = match args.get(1) {
            None => 10,
            Some(v) => int_arg(m, 2, "timeout", v)?,
        };
        let useragent = match args.get(2) {
            None => Vec::new(),
            Some(v) => str_arg(m, 3, "useragent", v)?,
        };
        let force = match args.get(3) {
            None => false,
            Some(v) => bool_arg(m, 4, "force_fsockopen", v)?,
        };
        let curl = match args.get(4) {
            None => Value::Array(PhpArray::new()),
            Some(v @ Value::Array(_)) => v.clone(),
            Some(other) => return Err(type_error(m, 5, "curl_options", "array", other)),
        };
        if timeout != 0 {
            self.timeout = timeout;
        }
        if Value::String(useragent.clone()).to_bool() {
            self.useragent = Value::String(useragent);
        }
        if force {
            self.force_fsockopen = true;
        }
        self.curl_options = curl;
        self.http_client = Value::Null;
        Ok(())
    }

    /// `if ( $x ) { is_array ? $x : explode( ',', $x ) } else []`.
    fn list_setting(method: &str, arg: Option<&Value>, default: Value) -> Result<Value, Thrown> {
        let value = arg.cloned().unwrap_or(default);
        if !value.to_bool() {
            return Ok(Value::Array(PhpArray::new()));
        }
        match value {
            Value::Array(_) => Ok(value),
            Value::String(s) => {
                let mut out = PhpArray::new();
                for (i, part) in s.split(|b| *b == b',').enumerate() {
                    out.insert(Key::Int(i as i64), Value::String(part.to_vec()));
                }
                Ok(Value::Array(out))
            }
            other => {
                let _ = method;
                Err(Thrown {
                    class: "TypeError",
                    message: format!(
                        "explode(): Argument #2 ($string) must be of type string, {} given",
                        zend_type(&other)
                    ),
                })
            }
        }
    }

    pub fn strip_htmltags(&mut self, args: &[Value]) -> Result<(), Thrown> {
        self.strip_htmltags =
            Self::list_setting("strip_htmltags", args.first(), default_strip_htmltags())?;
        Ok(())
    }

    pub fn encode_instead_of_strip(&mut self, args: &[Value]) -> Result<(), Thrown> {
        self.encode_instead_of_strip = match args.first() {
            None => false,
            Some(v) => bool_arg("encode_instead_of_strip", 1, "encode", v)?,
        };
        Ok(())
    }

    pub fn rename_attributes(&mut self, args: &[Value]) -> Result<(), Thrown> {
        self.rename_attributes = Self::list_setting(
            "rename_attributes",
            args.first(),
            Value::Array(PhpArray::new()),
        )?;
        Ok(())
    }

    pub fn strip_attributes(&mut self, args: &[Value]) -> Result<(), Thrown> {
        self.strip_attributes =
            Self::list_setting("strip_attributes", args.first(), default_strip_attributes())?;
        Ok(())
    }

    pub fn add_attributes(&mut self, args: &[Value]) -> Result<(), Thrown> {
        self.add_attributes = match args.first() {
            None => default_add_attributes(),
            Some(v @ Value::Array(_)) => v.clone(),
            Some(other) => return Err(type_error("add_attributes", 1, "attribs", "array", other)),
        };
        Ok(())
    }

    pub fn strip_comments(&mut self, args: &[Value]) -> Result<(), Thrown> {
        self.strip_comments = match args.first() {
            None => false,
            Some(v) => bool_arg("strip_comments", 1, "strip", v)?,
        };
        Ok(())
    }

    pub fn set_output_encoding(&mut self, args: &[Value]) -> Result<(), Thrown> {
        self.output_encoding = match args.first() {
            None => string("UTF-8"),
            Some(v) => Value::String(str_arg("set_output_encoding", 1, "encoding", v)?),
        };
        Ok(())
    }

    pub fn set_url_replacements(&mut self, args: &[Value]) -> Result<(), Thrown> {
        self.replace_url_attributes = match args.first() {
            None | Some(Value::Null) => default_url_replacements(),
            Some(v @ Value::Array(_)) => v.clone(),
            Some(other) => {
                return Err(type_error(
                    "set_url_replacements",
                    1,
                    "element_attribute",
                    "?array",
                    other,
                ));
            }
        };
        Ok(())
    }

    /// `set_https_domains( array $domains )`.
    pub fn set_https_domains(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let Some(Value::Array(domains)) = args.first() else {
            return Err(type_error(
                "set_https_domains",
                1,
                "domains",
                "array",
                args.first().unwrap_or(&Value::Null),
            ));
        };
        // `$this->https_domains = []` first: a later TypeError keeps what was already added.
        self.https_domains = Value::Array(PhpArray::new());
        for (_, domain) in domains.iter() {
            let Value::String(d) = domain else {
                return Err(Thrown {
                    class: "TypeError",
                    message: format!(
                        "trim(): Argument #1 ($string) must be of type string, {} given",
                        zend_type(domain)
                    ),
                });
            };
            let d = trim_chars(d, b". \t\n\r\0\x0B");
            let mut segments: Vec<Vec<u8>> = d.split(|b| *b == b'.').map(<[u8]>::to_vec).collect();
            segments.reverse();
            Self::insert_domain(&mut self.https_domains, &segments);
        }
        Ok(())
    }

    /// Walks the tree like `$node = &$node[$segment]`, stopping at a `true` node, then sets the leaf.
    fn insert_domain(node: &mut Value, segments: &[Vec<u8>]) {
        match segments.split_first() {
            None => *node = Value::Bool(true),
            Some(_) if matches!(node, Value::Bool(true)) => {}
            Some((first, rest)) => {
                if let Value::Array(a) = node {
                    let k = key(first);
                    let mut child = a
                        .get(&k)
                        .cloned()
                        .unwrap_or_else(|| Value::Array(PhpArray::new()));
                    if !matches!(child, Value::Array(_) | Value::Bool(true)) {
                        child = Value::Array(PhpArray::new());
                    }
                    Self::insert_domain(&mut child, rest);
                    a.insert(k, child);
                }
            }
        }
    }

    /// The protected `is_https_domain( string $domain )`.
    pub fn is_https_domain(&self, args: &[Value]) -> Result<bool, Thrown> {
        let d = str_arg(
            "is_https_domain",
            1,
            "domain",
            args.first().unwrap_or(&Value::Null),
        )?;
        Ok(self.domain_in_tree(&d))
    }

    fn domain_in_tree(&self, domain: &[u8]) -> bool {
        let d = trim_chars(domain, b". ");
        let mut segments: Vec<Vec<u8>> = d.split(|b| *b == b'.').map(<[u8]>::to_vec).collect();
        segments.reverse();
        let mut node = &self.https_domains;
        for segment in &segments {
            match node {
                Value::Array(a) => match a.get(&key(segment)) {
                    Some(next) if !matches!(next, Value::Null) => node = next,
                    _ => break,
                },
                _ => break,
            }
        }
        matches!(node, Value::Bool(true))
    }

    /// `https_url( string $url )`.
    pub fn https_url(&self, args: &[Value]) -> Result<Vec<u8>, Thrown> {
        let url = str_arg("https_url", 1, "url", args.first().unwrap_or(&Value::Null))?;
        let prefix: Vec<u8> = url.iter().take(7).map(u8::to_ascii_lowercase).collect();
        if prefix != b"http://" {
            return Ok(url);
        }
        let host = match wprs_formatting::url_parse::php_parse_url(&url) {
            Value::Array(parts) => parts.get(&key(b"host")).cloned().unwrap_or(Value::Null),
            other => other,
        };
        let Value::String(host) = host else {
            return Ok(url);
        };
        if !self.domain_in_tree(&host) {
            return Ok(url);
        }
        let mut out = url[..4].to_vec();
        out.push(b's');
        out.extend_from_slice(&url[4..]);
        Ok(out)
    }

    /// `SimplePie\Sanitize::sanitize()` for UTF-8 text and IRI constructs.
    pub fn sanitize(
        &self,
        data: &[u8],
        mut construct_type: i64,
        base: &[u8],
    ) -> Result<Vec<u8>, Thrown> {
        const TEXT: i64 = 1;
        const HTML: i64 = 2;
        const XHTML: i64 = 4;
        const BASE64: i64 = 8;
        const IRI: i64 = 16;
        const MAYBE_HTML: i64 = 32;

        let mut data = trim_default(data).to_vec();
        if data.is_empty() && construct_type & IRI == 0 {
            return Ok(data);
        }
        if construct_type & MAYBE_HTML != 0 {
            const PATTERN: &[u8] = br#"/(&(#(x[0-9a-fA-F]+|[0-9]+)|[a-zA-Z0-9]+)|<\/[A-Za-z][^\x09\x0A\x0B\x0C\x0D\x20\x2F\x3E]*((?:[\x09\x0A\x0B\x0C\x0D\x20]+[^\x09\x0A\x0B\x0C\x0D\x20\x2F\x3E][^\x09\x0A\x0B\x0C\x0D\x20\x2F\x3D\x3E]*(?:[\x09\x0A\x0B\x0C\x0D\x20]*=[\x09\x0A\x0B\x0C\x0D\x20]*(?:"(?:[^"]*)"|'(?:[^']*)'|(?:[^\x09\x0A\x0B\x0C\x0D\x20\x22\x27\x3E][^\x09\x0A\x0B\x0C\x0D\x20\x3E]*)?))?)*)[\x09\x0A\x0B\x0C\x0D\x20]*>)/"#;
            construct_type |= if matches!(wprs_php::pcre::preg_match(PATTERN, &data), Ok(Some(_))) {
                HTML
            } else {
                TEXT
            };
        }
        if construct_type & BASE64 != 0 {
            data.retain(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/'));
            if data.len() % 4 == 1 {
                data.pop();
            }
            let engine = GeneralPurpose::new(
                &alphabet::STANDARD,
                GeneralPurposeConfig::new()
                    .with_decode_padding_mode(DecodePaddingMode::Indifferent)
                    .with_decode_allow_trailing_bits(true),
            );
            data = engine.decode(&data).expect("filtered PHP base64 alphabet");
        }
        if construct_type & (HTML | XHTML) != 0 {
            if construct_type & XHTML != 0
                || data.contains(&b'<')
                || data.contains(&0)
                || std::str::from_utf8(&data).is_err()
            {
                return Err(Thrown {
                    class: "Unsupported",
                    message: "SimplePie DOM sanitization is not ported".into(),
                });
            }
            // A plain HTML wrapper contains one text node. Decode only complete
            // references as libxml's HTML parser does, then serialize that node.
            let (decoded, _) = wprs_php::pcre::preg_replace_callback(
                br"/&(?:#[0-9]+|#[xX][0-9a-fA-F]+|[a-zA-Z][a-zA-Z0-9]*);/",
                &data,
                None,
                |subject, groups, output| {
                    if let Some(Some((start, end))) = groups.first() {
                        let reference = &subject[*start..*end];
                        output.extend(
                            entities_decode(&Value::String(reference.to_vec()))
                                .unwrap_or_else(|_| reference.to_vec()),
                        );
                    }
                },
            )
            .expect("valid HTML text reference pattern");
            let mut html = if self.remove_div {
                Vec::new()
            } else {
                b"<div>".to_vec()
            };
            for byte in decoded {
                match byte {
                    b'&' => html.extend(b"&amp;"),
                    b'<' => html.extend(b"&lt;"),
                    b'>' => html.extend(b"&gt;"),
                    _ => html.push(byte),
                }
            }
            if !self.remove_div {
                html.extend(b"</div>");
            }
            data = html;
        }
        if construct_type & IRI != 0
            && let Value::String(absolute) =
                absolutize_url(&Value::String(data.clone()), &Value::String(base.to_vec()))?
        {
            data = absolute;
        }
        if construct_type & (TEXT | IRI) != 0 {
            data = escape_compat(&data);
        }
        if !matches!(&self.output_encoding, Value::String(output) if output == b"UTF-8") {
            return Err(Thrown {
                class: "Unsupported",
                message: "SimplePie sanitizer output conversion is not ported".into(),
            });
        }
        Ok(data)
    }

    /// `SimplePie::Sanitize::preprocess()` prepares the source passed to DOMDocument.
    pub fn preprocess(html: &[u8], construct_type: i64) -> Vec<u8> {
        const XHTML: i64 = 4;
        let (html, _) =
            wprs_php::pcre::preg_replace(b"%</?(?:html|body)[^>]*?>%is", b"", html, None)
                .expect("valid SimplePie wrapper pattern");
        let wrap = construct_type & !XHTML != 0;
        let (doctype, mime): (&[u8], &[u8]) = if wrap {
            (b"<!DOCTYPE html>", b"text/html")
        } else {
            (b"<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Strict//EN\" \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd\">", b"application/xhtml+xml")
        };
        let mut document = Vec::new();
        document.extend(doctype);
        document.extend(b"<html><head><meta http-equiv=\"Content-Type\" content=\"");
        document.extend(mime);
        document.extend(b"; charset=utf-8\" /></head><body>");
        if wrap {
            document.extend(b"<div>");
        }
        document.extend(html);
        if wrap {
            document.extend(b"</div>");
        }
        document.extend(b"</body></html>");
        document
    }

    /// `SimplePie::Sanitize::do_strip_htmltags()`, the legacy regex callback.
    pub fn do_strip_htmltags(&self, captures: &PhpArray) -> Vec<u8> {
        let group = |index| {
            captures
                .get(&Key::Int(index))
                .cloned()
                .unwrap_or(Value::Null)
                .to_string_bytes()
        };
        let element = group(1);
        let content = captures
            .get(&Key::Int(4))
            .filter(|value| !matches!(value, Value::Null));
        let keep_content = content.is_some()
            && !matches!(
                element.to_ascii_lowercase().as_slice(),
                b"script" | b"style"
            );
        if !self.encode_instead_of_strip {
            return if keep_content { group(4) } else { Vec::new() };
        }
        if !keep_content {
            return escape_compat(&group(0));
        }
        let tag = escape_compat(&element);
        let mut out = b"&lt;".to_vec();
        out.extend(&tag);
        out.extend(escape_compat(&group(2)));
        out.extend(b"&gt;");
        out.extend(group(3));
        out.extend(b"&lt;/");
        out.extend(tag);
        out.extend(b"&gt;");
        out
    }

    pub fn to_value(&self) -> Value {
        let mut p = PhpArray::new();
        let mut put = |k: &str, v: Value| p.insert(key(k.as_bytes()), v);
        put("base", self.base.clone());
        put("remove_div", Value::Bool(self.remove_div));
        put("image_handler", self.image_handler.clone());
        put("strip_htmltags", self.strip_htmltags.clone());
        put(
            "encode_instead_of_strip",
            Value::Bool(self.encode_instead_of_strip),
        );
        put("strip_attributes", self.strip_attributes.clone());
        put("rename_attributes", self.rename_attributes.clone());
        put("add_attributes", self.add_attributes.clone());
        put("strip_comments", Value::Bool(self.strip_comments));
        put("output_encoding", self.output_encoding.clone());
        put("enable_cache", Value::Bool(self.enable_cache));
        put("cache_location", self.cache_location.clone());
        put("cache_name_function", self.cache_name_function.clone());
        put("cache_namefilter", self.cache_namefilter.clone());
        put("timeout", Value::Int(self.timeout));
        put("useragent", self.useragent.clone());
        put("force_fsockopen", Value::Bool(self.force_fsockopen));
        put(
            "replace_url_attributes",
            self.replace_url_attributes.clone(),
        );
        put("curl_options", self.curl_options.clone());
        put("registry", self.registry.clone());
        put("cache", self.cache.clone());
        put("cache_duration", Value::Int(self.cache_duration));
        put("https_domains", self.https_domains.clone());
        put("http_client", self.http_client.clone());
        Value::Object {
            class: CLASS.to_owned(),
            properties: p,
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != CLASS {
            return None;
        }
        let g = |n: &str| properties.get(&key(n.as_bytes())).cloned();
        let b = |n: &str| matches!(properties.get(&key(n.as_bytes())), Some(Value::Bool(true)));
        let i = |n: &str| match properties.get(&key(n.as_bytes())) {
            Some(Value::Int(x)) => Some(*x),
            _ => None,
        };
        Some(Self {
            base: g("base")?,
            remove_div: b("remove_div"),
            image_handler: g("image_handler")?,
            strip_htmltags: g("strip_htmltags")?,
            encode_instead_of_strip: b("encode_instead_of_strip"),
            strip_attributes: g("strip_attributes")?,
            rename_attributes: g("rename_attributes")?,
            add_attributes: g("add_attributes")?,
            strip_comments: b("strip_comments"),
            output_encoding: g("output_encoding")?,
            enable_cache: b("enable_cache"),
            cache_location: g("cache_location")?,
            cache_name_function: g("cache_name_function")?,
            cache_namefilter: g("cache_namefilter")?,
            timeout: i("timeout")?,
            useragent: g("useragent")?,
            force_fsockopen: b("force_fsockopen"),
            replace_url_attributes: g("replace_url_attributes")?,
            curl_options: g("curl_options")?,
            registry: g("registry")?,
            cache: g("cache")?,
            cache_duration: i("cache_duration")?,
            https_domains: g("https_domains")?,
            http_client: g("http_client")?,
        })
    }
}

impl Default for Sanitize {
    fn default() -> Self {
        Self::new()
    }
}

impl RegistryAware for Sanitize {
    fn set_registry(&mut self, registry: &Registry) {
        self.registry = registry.to_value();
    }
}

pub(super) fn escape_compat(bytes: &[u8]) -> Vec<u8> {
    if std::str::from_utf8(bytes).is_err() {
        Vec::new()
    } else {
        html_escape_compat(bytes)
    }
}
