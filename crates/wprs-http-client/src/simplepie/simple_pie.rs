//! Parsed feed state from `wp-includes/SimplePie/src/SimplePie.php`.

use super::cache::CallableNameFilter;
use super::cache::data_cache::DataCache;
use super::cache::name_filter::NameFilter;
use super::http::client::{Client, METHOD_GET};
use super::http_client::CLIENT_EXCEPTION_CLASS;
use super::item::{Item, NAMESPACE_RDF, parse_georss_point};
use super::locator;
use super::misc::{atom_03_construct_type, atom_10_construct_type};
use super::misc::{fix_protocol, is_remote_uri, transcode_to_utf8, xml_encoding};
use super::parser::Parser;
use super::registry::Registry;
use super::registry_aware::RegistryAware;
use super::sanitize::Sanitize;
use super::sniffer::Sniffer;
use super::source::{
    NAMESPACE_ATOM_03, NAMESPACE_ATOM_10, NAMESPACE_RSS_10, NAMESPACE_RSS_20, NAMESPACE_RSS_090,
};
use super::source::{NAMESPACE_DC_10, NAMESPACE_DC_11, NAMESPACE_GEORSS, NAMESPACE_W3C_BASIC_GEO};
use super::strings::truthy;
use crate::requests::Thrown;
use wprs_php::functions::{md5_hex, trim_default};
use wprs_php::{Key, PhpArray, Value};

pub const TYPE_NONE: i64 = 0;
const TYPE_RSS_090: i64 = 1;
const TYPE_RSS_091_NETSCAPE: i64 = 2;
const TYPE_RSS_091_USERLAND: i64 = 4;
const TYPE_RSS_091: i64 = 6;
const TYPE_RSS_092: i64 = 8;
const TYPE_RSS_093: i64 = 16;
const TYPE_RSS_094: i64 = 32;
const TYPE_RSS_10: i64 = 64;
const TYPE_RSS_20: i64 = 128;
const TYPE_RSS_RDF: i64 = 65;
const TYPE_RSS_SYNDICATION: i64 = 190;
const TYPE_RSS_ALL: i64 = 255;
const TYPE_ATOM_03: i64 = 256;
const TYPE_ATOM_10: i64 = 512;
const TYPE_ATOM_ALL: i64 = 768;
const TYPE_ALL: i64 = 1023;

const DEFAULT_CACHE_DURATION: i64 = 3600;
const DEFAULT_HTTP_ACCEPT_HEADER: &str = "application/atom+xml, application/rss+xml, application/rdf+xml;q=0.9, application/xml;q=0.8, text/xml;q=0.8, text/html;q=0.7, unknown/unknown;q=0.1, application/unknown;q=0.1, */*;q=0.1";

pub struct SimplePie {
    pub data: PhpArray,
    raw_data: Value,
    feed_url: Option<String>,
    permanent_url: Option<String>,
    status_code: u16,
    check_modified: bool,
    pub force_feed: bool,
    pub force_cache_fallback: bool,
    pub cache_duration: i64,
    pub cache_name_function: Vec<u8>,
    cache_namefilter: Option<Box<dyn NameFilter>>,
    order_by_date: bool,
    items: Option<Vec<Item>>,
    ordered_items: Option<Vec<Item>>,
    sanitizer: Sanitize,
    input_encoding: Option<Vec<u8>>,
    error: Option<Vec<u8>>,
}

impl Default for SimplePie {
    fn default() -> Self {
        Self {
            data: PhpArray::new(),
            raw_data: Value::Null,
            feed_url: None,
            permanent_url: None,
            input_encoding: None,
            error: None,
            status_code: 0,
            check_modified: false,
            force_feed: false,
            force_cache_fallback: false,
            cache_duration: DEFAULT_CACHE_DURATION,
            cache_name_function: b"md5".to_vec(),
            cache_namefilter: None,
            order_by_date: true,
            items: None,
            ordered_items: None,
            sanitizer: Sanitize::new(),
        }
    }
}

fn array(value: &Value) -> Option<&PhpArray> {
    match value {
        Value::Array(array) => Some(array),
        _ => None,
    }
}

fn array_at<'a>(mut root: &'a PhpArray, path: &[&[u8]]) -> Option<&'a PhpArray> {
    for key in path {
        root = root.get_bytes(key).and_then(array)?;
    }
    Some(root)
}

fn tags<'a>(root: &'a PhpArray, namespace: &[u8], tag: &[u8]) -> Option<&'a PhpArray> {
    array_at(root, &[b"child", namespace, tag])
}

fn first(elements: &PhpArray) -> Option<&PhpArray> {
    elements.get(&Key::Int(0)).and_then(array)
}

const FEED_ELEMENTS: &[(i64, &[u8], &[u8])] = &[
    (TYPE_ATOM_10, NAMESPACE_ATOM_10, b"feed"),
    (TYPE_ATOM_03, NAMESPACE_ATOM_03, b"feed"),
    (TYPE_RSS_RDF, NAMESPACE_RDF, b"RDF"),
    (TYPE_RSS_SYNDICATION, NAMESPACE_RSS_20, b"rss"),
];

const RSS_ELEMENTS: &[(i64, &[u8])] = &[
    (TYPE_RSS_10, NAMESPACE_RSS_10),
    (TYPE_RSS_090, NAMESPACE_RSS_090),
    (TYPE_RSS_SYNDICATION, NAMESPACE_RSS_20),
];

impl SimplePie {
    pub fn from_parsed_data(data: PhpArray) -> Self {
        Self {
            data,
            ..Self::default()
        }
    }

    /// `SimplePie::get_type()` caches the result in the public feed data.
    pub fn get_type(&mut self) -> i64 {
        if let Some(Value::Int(feed_type)) = self.data.get_bytes(b"type") {
            return *feed_type;
        }
        let feed_type = self.detect_type();
        self.data
            .insert(Key::from_bytes(b"type".to_vec()), Value::Int(feed_type));
        feed_type
    }

    fn detect_type(&self) -> i64 {
        if tags(&self.data, NAMESPACE_ATOM_10, b"feed").is_some() {
            return TYPE_ATOM_10;
        }
        if tags(&self.data, NAMESPACE_ATOM_03, b"feed").is_some() {
            return TYPE_ATOM_03;
        }
        if let Some(rdf) = tags(&self.data, NAMESPACE_RDF, b"RDF") {
            let mut feed_type = TYPE_ALL;
            if let Some(node) = first(rdf) {
                for (kind, ns) in [
                    (TYPE_RSS_10, NAMESPACE_RSS_10),
                    (TYPE_RSS_090, NAMESPACE_RSS_090),
                ] {
                    if [b"channel".as_slice(), b"image", b"item", b"textinput"]
                        .iter()
                        .any(|tag| tags(node, ns, tag).is_some())
                    {
                        feed_type &= kind;
                    }
                }
            }
            return feed_type;
        }
        let Some(rss) = tags(&self.data, NAMESPACE_RSS_20, b"rss") else {
            return TYPE_NONE;
        };
        let Some(node) = first(rss) else {
            return TYPE_RSS_ALL;
        };
        match array_at(node, &[b"attribs", b""])
            .and_then(|attributes| attributes.get_bytes(b"version"))
        {
            Some(Value::String(version)) => {
                let version = Value::String(trim_default(version).to_vec());
                let feed_type = [
                    (&b"0.91"[..], TYPE_RSS_091),
                    (b"0.92", TYPE_RSS_092),
                    (b"0.93", TYPE_RSS_093),
                    (b"0.94", TYPE_RSS_094),
                    (b"2.0", TYPE_RSS_20),
                ]
                .into_iter()
                .find_map(|(text, kind)| {
                    version
                        .loose_eq(&Value::String(text.to_vec()))
                        .then_some(kind)
                })
                .unwrap_or(TYPE_RSS_ALL);
                if feed_type != TYPE_RSS_091 {
                    return feed_type;
                }
                match array_at(node, &[b"child", b"", b"skiphours", b"hour", b"0"])
                    .and_then(|hour| hour.get_bytes(b"data"))
                {
                    Some(Value::String(hour)) => {
                        let hour = Value::String(trim_default(hour).to_vec());
                        if hour.loose_eq(&Value::String(b"0".to_vec())) {
                            TYPE_RSS_091_NETSCAPE
                        } else if hour.loose_eq(&Value::String(b"24".to_vec())) {
                            TYPE_RSS_091_USERLAND
                        } else {
                            TYPE_RSS_091
                        }
                    }
                    _ => TYPE_RSS_091,
                }
            }
            _ => TYPE_RSS_ALL,
        }
    }

    /// `SimplePie::get_feed_tags()` finds children of the outer feed element.
    pub fn get_feed_tags(&mut self, namespace: &[u8], tag: &[u8]) -> Option<&PhpArray> {
        let feed_type = self.get_type();
        FEED_ELEMENTS.iter().find_map(|&(kind, root_ns, root_tag)| {
            if feed_type & kind == 0 {
                return None;
            }
            let feed = first(tags(&self.data, root_ns, root_tag)?)?;
            tags(feed, namespace, tag)
        })
    }

    /// `SimplePie::get_channel_tags()` also searches within each RSS channel.
    pub fn get_channel_tags(&mut self, namespace: &[u8], tag: &[u8]) -> Option<PhpArray> {
        let feed_type = self.get_type();
        if feed_type & TYPE_ATOM_ALL != 0
            && let Some(value) = self.get_feed_tags(namespace, tag)
            && !value.is_empty()
        {
            return Some(value.clone());
        }
        for &(kind, ns) in RSS_ELEMENTS {
            if feed_type & kind != 0
                && let Some(channel) = self.get_feed_tags(ns, b"channel").and_then(first)
                && let Some(value) = tags(channel, namespace, tag)
            {
                return Some(value.clone());
            }
        }
        None
    }

    /// `SimplePie::get_image_tags()` looks in the RSS image element.
    pub fn get_image_tags(&mut self, namespace: &[u8], tag: &[u8]) -> Option<PhpArray> {
        let feed_type = self.get_type();
        for &(kind, ns) in RSS_ELEMENTS {
            if feed_type & kind == 0 {
                continue;
            }
            let image = if kind == TYPE_RSS_SYNDICATION {
                self.get_channel_tags(ns, b"image")
            } else {
                self.get_feed_tags(ns, b"image").cloned()
            };
            if let Some(value) = image
                .as_ref()
                .and_then(first)
                .and_then(|image| tags(image, namespace, tag))
            {
                return Some(value.clone());
            }
        }
        None
    }
}

impl SimplePie {
    /// `SimplePie::set_raw_data()`.
    pub fn set_raw_data(&mut self, data: Vec<u8>) {
        self.raw_data = Value::String(data);
    }

    /// `SimplePie::get_raw_data()`.
    pub fn get_raw_data(&self) -> &Value {
        &self.raw_data
    }

    /// `SimplePie::set_input_encoding()`.
    pub fn set_input_encoding(&mut self, encoding: &Value) {
        self.input_encoding = encoding.to_bool().then(|| encoding.to_string_bytes());
    }

    /// `SimplePie::error()` for the single raw-data initialization path.
    pub fn error(&self) -> Option<&[u8]> {
        self.error.as_deref()
    }

    /// The raw-data path of `SimplePie::init()` without a configured feed URL.
    /// Cache metadata uses the request's clock and the caller's build timestamp.
    pub fn init_raw_data(&mut self, now: i64, build: i64) -> Result<bool, Thrown> {
        if matches!(self.raw_data, Value::Null) {
            return Ok(false);
        }
        self.reset();
        self.parse_data(now, build, None, None)
    }

    fn reset(&mut self) {
        self.error = None;
        self.data = PhpArray::new();
        self.check_modified = false;
        self.items = None;
        self.ordered_items = None;
    }

    fn parse_data(
        &mut self,
        now: i64,
        build: i64,
        headers: Option<PhpArray>,
        sniffed: Option<&[u8]>,
    ) -> Result<bool, Thrown> {
        let url = self.feed_url.as_deref().unwrap_or_default();
        let raw = self.raw_data.to_string_bytes();
        if !truthy(&raw) {
            self.error =
                Some(format!("A feed could not be found at `{url}`. Empty body.").into_bytes());
            return Ok(false);
        }

        let mut encodings = Vec::new();
        if let Some(input_encoding) = &self.input_encoding {
            encodings.push(input_encoding.to_ascii_uppercase());
        }
        let xml_encodings = xml_encoding(&raw);
        if let Some(mime) = sniffed {
            let application_xml = matches!(
                mime,
                b"application/xml"
                    | b"application/xml-dtd"
                    | b"application/xml-external-parsed-entity"
            ) || mime.starts_with(b"application/") && mime.ends_with(b"+xml");
            let text_xml = matches!(mime, b"text/xml" | b"text/xml-external-parsed-entity")
                || mime.starts_with(b"text/") && mime.ends_with(b"+xml");
            if application_xml || text_xml {
                if let Some(Value::String(content_type)) = headers
                    .as_ref()
                    .and_then(|headers| headers.get_bytes(b"content-type"))
                    && let Ok(Some(charset)) =
                        wprs_php::pcre::preg_match(b"/;\x20?charset=([^;]*)/i", content_type)
                    && let Some(Some((start, end))) = charset.get(1)
                {
                    encodings.push(content_type[*start..*end].to_ascii_uppercase());
                }
                if application_xml {
                    encodings.extend(xml_encodings.iter().cloned());
                    encodings.push(b"UTF-8".to_vec());
                } else {
                    encodings.push(b"US-ASCII".to_vec());
                }
            } else if mime.starts_with(b"text/") {
                encodings.push(b"UTF-8".to_vec());
            }
        }
        encodings.extend(xml_encodings);
        encodings.extend([b"UTF-8".to_vec(), b"ISO-8859-1".to_vec()]);
        let mut attempted = Vec::new();
        let mut last_parser = None;
        for encoding in encodings {
            if attempted.contains(&encoding) {
                continue;
            }
            let decoded = transcode_to_utf8(&raw, &encoding);
            attempted.push(encoding);
            let Some(decoded) = decoded.filter(|data| truthy(data)) else {
                continue;
            };
            let mut parser = Parser::new();
            let permanent = self.permanent_url.as_deref().unwrap_or_default();
            if !parser.parse(&[
                Value::String(decoded),
                Value::String(b"UTF-8".to_vec()),
                Value::String(permanent.as_bytes().to_vec()),
            ])? {
                last_parser = Some(parser);
                continue;
            }
            self.data = parser.get_data();
            if self.get_type() == TYPE_NONE {
                let url = self.feed_url.as_deref().unwrap_or_default();
                self.error = Some(format!("A feed could not be found at `{url}`. This does not appear to be a valid RSS or Atom feed.").into_bytes());
                return Ok(false);
            }
            if let Some(headers) = headers {
                self.data
                    .insert(Key::from_bytes(b"headers".to_vec()), Value::Array(headers));
            }
            self.data
                .insert(Key::from_bytes(b"build".to_vec()), Value::Int(build));
            self.set_expiration(now);
            return Ok(true);
        }

        self.error = Some(match last_parser {
            Some(parser) => {
                let mut error = self
                    .feed_url
                    .as_deref()
                    .unwrap_or_default()
                    .as_bytes()
                    .to_vec();
                error.extend(b" is invalid XML, likely due to invalid characters. XML error: ");
                error.extend(parser.get_error_string().to_string_bytes());
                error.extend(b" at line ");
                error.extend(
                    parser
                        .get_current_line()
                        .numeric_value()
                        .unwrap_or(Value::Int(0))
                        .to_string_bytes(),
                );
                error.extend(b", column ");
                error.extend(
                    parser
                        .get_current_column()
                        .numeric_value()
                        .unwrap_or(Value::Int(0))
                        .to_string_bytes(),
                );
                error
            }
            None => {
                b"The data could not be converted to UTF-8. Try installing/enabling the  extension."
                    .to_vec()
            }
        });
        Ok(false)
    }
}

impl SimplePie {
    /// The single-URL path of `SimplePie::set_feed_url()`.
    pub fn set_feed_url(&mut self, url: &[u8]) -> Result<(), Thrown> {
        let url = fix_protocol(&Value::String(url.to_vec()), None)?.to_string_bytes();
        let url = String::from_utf8(url).map_err(|_| Thrown {
            class: "InvalidArgumentException",
            message: "Feed URL must be valid UTF-8".into(),
        })?;
        self.permanent_url = Some(url.clone());
        self.feed_url = Some(url);
        Ok(())
    }

    /// `SimplePie::status_code()`.
    pub fn status_code(&self) -> u16 {
        self.status_code
    }

    pub fn checked_modified(&self) -> bool {
        self.check_modified
    }

    /// `SimplePie::set_cache_namefilter()`.
    pub fn set_cache_namefilter(&mut self, filter: Box<dyn NameFilter>) {
        self.cache_namefilter = Some(filter);
    }

    /// `SimplePie::set_cache_name_function()` for compiled callbacks.
    pub fn set_cache_name_function(&mut self, function: Option<&[u8]>) -> Result<(), Thrown> {
        self.cache_name_function = function.unwrap_or(b"md5").to_vec();
        let filter = CallableNameFilter::new(&[Value::String(self.cache_name_function.clone())])?;
        self.set_cache_namefilter(Box::new(filter));
        Ok(())
    }

    /// `SimplePie::get_cache_filename()` for the current feed mode and name filter.
    pub fn get_cache_filename(&self, url: &[u8]) -> Result<Vec<u8>, Thrown> {
        let mut name = url.to_vec();
        if self.force_feed {
            name.extend(b"#force_feed");
        }
        match &self.cache_namefilter {
            Some(filter) => filter.filter(&name),
            None => Ok(md5_hex(&name).into_bytes()),
        }
    }

    fn set_expiration(&mut self, now: i64) {
        let expiration = now.checked_add(self.cache_duration).map_or_else(
            || Value::Float(now as f64 + self.cache_duration as f64),
            Value::Int,
        );
        self.data.insert(
            Key::from_bytes(b"cache_expiration_time".to_vec()),
            expiration,
        );
    }

    /// Initialize a configured single feed URL through the supplied client and
    /// cache. With no URL, use the raw data previously supplied by the caller.
    pub fn init(
        &mut self,
        client: &mut dyn Client,
        mut cache: Option<&mut dyn DataCache>,
        now: i64,
        build: i64,
    ) -> Result<bool, Thrown> {
        let Some(url) = self.feed_url.clone() else {
            return self.init_raw_data(now, build);
        };
        self.reset();

        let key = self.get_cache_filename(url.as_bytes())?;
        let mut collision = false;
        let mut request_headers =
            vec![("Accept".to_owned(), DEFAULT_HTTP_ACCEPT_HEADER.to_owned())];
        if let Some(backend) = cache.as_deref_mut()
            && let Value::Array(data) = backend.get_data(&key, Value::Array(PhpArray::new()))?
            && !data.is_empty()
        {
            if data.get_bytes(b"build") != Some(&Value::Int(build)) {
                backend.delete_data(&key)?;
            } else if data.get_bytes(b"url").is_some_and(|value| {
                !matches!(value, Value::Null) && value != &Value::String(url.as_bytes().to_vec())
            }) {
                collision = true;
            } else if data
                .get_bytes(b"feed_url")
                .is_some_and(|value| !matches!(value, Value::Null))
            {
                return Err(Thrown {
                    class: "Unsupported",
                    message: "Cached SimplePie autodiscovery aliases are not ported".into(),
                });
            } else {
                self.data = data;
                if let Some(Value::Int(expiration)) = self.data.get_bytes(b"cache_expiration_time")
                    && *expiration >= now
                {
                    self.raw_data = Value::Bool(false);
                    return Ok(true);
                }
                self.check_modified = true;
                if let Some(headers) = self.data.get_bytes(b"headers").and_then(array) {
                    for (header, conditional) in [
                        ("last-modified", "if-modified-since"),
                        ("etag", "if-none-match"),
                    ] {
                        if let Some(Value::String(value)) = headers.get_bytes(header.as_bytes()) {
                            request_headers.push((
                                conditional.to_owned(),
                                String::from_utf8_lossy(value).into_owned(),
                            ));
                        }
                    }
                }
            }
        }
        if collision {
            cache = None;
        }

        let revalidating = request_headers.len() > 1;
        let file = match client.request(METHOD_GET, &url, &request_headers) {
            Ok(file) => file,
            Err(error) if error.class == CLIENT_EXCEPTION_CLASS => {
                if revalidating {
                    self.check_modified = false;
                    self.status_code = 0;
                    if self.force_cache_fallback
                        && let Some(cache) = cache
                    {
                        self.set_expiration(now);
                        cache.set_data(&key, self.data.clone(), Some(self.cache_duration))?;
                        return Ok(true);
                    }
                }
                self.error = Some(error.message.into_bytes());
                return Ok(!self.data.is_empty());
            }
            Err(error) => return Err(error),
        };
        let status = file.http.response.code;
        self.status_code = status;
        if revalidating
            && status == 304
            && let Some(cache) = cache
        {
            self.raw_data = Value::Bool(false);
            self.set_expiration(now);
            cache.set_data(&key, self.data.clone(), Some(self.cache_duration))?;
            return Ok(true);
        }
        if is_remote_uri(file.requested_uri.as_bytes()) && !matches!(status, 200 | 207..=299) {
            self.error =
                Some(format!("Retrieved unsupported status code \"{status}\"").into_bytes());
            return Ok(!self.data.is_empty());
        }

        if !self.force_feed {
            if !locator::is_feed(&file, file.requested_uri.as_bytes(), false) {
                return Err(Thrown {
                    class: "Unsupported",
                    message: "SimplePie feed autodiscovery is not ported".into(),
                });
            }
            self.feed_url = Some(file.requested_uri.clone());
        }
        let sniffed = Sniffer { file: &file }.get_type();
        self.raw_data = Value::String(file.http.body);
        self.permanent_url = Some(file.permanent_uri);
        let mut headers = PhpArray::new();
        for (name, value) in file.http.headers.iter() {
            headers.insert(
                Key::from_bytes(name.as_bytes().to_vec()),
                Value::String(value.as_vec().join(", ").into_bytes()),
            );
        }
        let parsed = self.parse_data(now, build, Some(headers), sniffed.as_deref())?;
        if parsed && let Some(cache) = cache {
            let final_url = self.feed_url.as_deref().unwrap_or_default();
            let final_key = self.get_cache_filename(final_url.as_bytes())?;
            cache.set_data(&final_key, self.data.clone(), Some(self.cache_duration))?;
        }
        Ok(parsed)
    }
}

impl SimplePie {
    /// `SimplePie::get_latitude()`.
    pub fn get_latitude(&mut self) -> Option<f64> {
        if let Some(tags) = self.get_channel_tags(NAMESPACE_W3C_BASIC_GEO, b"lat")
            && let Some(tag) = first(&tags)
        {
            return Some(tag.get_bytes(b"data").unwrap_or(&Value::Null).to_float());
        }
        self.georss_point().map(|(latitude, _)| latitude)
    }

    /// `SimplePie::get_longitude()`.
    pub fn get_longitude(&mut self) -> Option<f64> {
        for tag in [b"long".as_slice(), b"lon"] {
            if let Some(tags) = self.get_channel_tags(NAMESPACE_W3C_BASIC_GEO, tag)
                && let Some(tag) = first(&tags)
            {
                return Some(tag.get_bytes(b"data").unwrap_or(&Value::Null).to_float());
            }
        }
        self.georss_point().map(|(_, longitude)| longitude)
    }

    fn georss_point(&mut self) -> Option<(f64, f64)> {
        let tags = self.get_channel_tags(NAMESPACE_GEORSS, b"point")?;
        let Value::String(data) = first(&tags)?.get_bytes(b"data")? else {
            return None;
        };
        parse_georss_point(data)
    }
}

impl SimplePie {
    /// `SimplePie::enable_order_by_date()`.
    pub fn enable_order_by_date(&mut self, enable: bool) {
        self.order_by_date = enable;
    }

    /// `SimplePie::make_item()` for the built-in item factory.
    fn make_item(&self, data: PhpArray) -> Result<Item, Thrown> {
        let mut properties = PhpArray::new();
        properties.insert(
            Key::from_bytes(b"base".to_vec()),
            Value::String(
                self.feed_url
                    .as_deref()
                    .unwrap_or_default()
                    .as_bytes()
                    .to_vec(),
            ),
        );
        let feed = Value::Object {
            class: "SimplePie\\SimplePie".to_owned(),
            properties,
        };
        let mut item = Item::new(&[feed, Value::Array(data)])?;
        RegistryAware::set_registry(&mut item, &Registry::default());
        item.set_sanitize(&[self.sanitizer.to_value()])?;
        Ok(item)
    }

    /// `SimplePie::get_items()` for one feed. Offsets and lengths follow PHP array_slice.
    pub fn get_items(&mut self, start: i64, end: i64) -> Result<Vec<Item>, Thrown> {
        if self.items.is_none() {
            let mut nodes = Vec::new();
            for (ns, tag) in [
                (NAMESPACE_ATOM_10, b"entry".as_slice()),
                (NAMESPACE_ATOM_03, b"entry"),
                (NAMESPACE_RSS_10, b"item"),
                (NAMESPACE_RSS_090, b"item"),
            ] {
                if let Some(tags) = self.get_feed_tags(ns, tag) {
                    nodes.extend(tags.iter().filter_map(|(_, node)| array(node).cloned()));
                }
            }
            if let Some(tags) = self.get_channel_tags(NAMESPACE_RSS_20, b"item") {
                nodes.extend(tags.iter().filter_map(|(_, node)| array(node).cloned()));
            }
            self.items = Some(
                nodes
                    .into_iter()
                    .map(|node| self.make_item(node))
                    .collect::<Result<_, _>>()?,
            );
        }
        let items = self.items.as_deref().expect("feed items initialized");
        if self.order_by_date && self.ordered_items.is_none() {
            let mut dated = Vec::with_capacity(items.len());
            let mut date_set = std::collections::HashSet::new();
            for mut item in items.iter().cloned() {
                let date = date_key(&mut item)?;
                if let Some(date) = date
                    && !date_set.insert(date)
                {
                    return Err(Thrown {
                        class: "Unsupported",
                        message: "SimplePie ordering of items with equal dates is not ported"
                            .into(),
                    });
                }
                dated.push((date.map(std::cmp::Reverse), item));
            }
            dated.sort_by_key(|(date, _)| *date);
            self.ordered_items = Some(dated.into_iter().map(|(_, item)| item).collect());
        }
        let selected = if self.order_by_date {
            self.ordered_items
                .as_deref()
                .expect("ordered items initialized")
        } else {
            items
        };
        let len = selected.len();
        let start = if start < 0 {
            len.saturating_sub(start.unsigned_abs().try_into().unwrap_or(usize::MAX))
        } else {
            usize::try_from(start).unwrap_or(usize::MAX).min(len)
        };
        let end = match end {
            0 => len,
            negative if negative < 0 => {
                len.saturating_sub(negative.unsigned_abs().try_into().unwrap_or(usize::MAX))
            }
            positive => start
                .saturating_add(positive.try_into().unwrap_or(usize::MAX))
                .min(len),
        };
        Ok(selected[start..end.max(start)].to_vec())
    }

    /// `SimplePie::get_item()`.
    pub fn get_item(&mut self, key: i64) -> Result<Option<Item>, Thrown> {
        if key < 0 {
            return Ok(None);
        }
        Ok(self.get_items(key, 1)?.into_iter().next())
    }

    /// `SimplePie::get_item_quantity()`.
    pub fn get_item_quantity(&mut self, max: i64) -> Result<i64, Thrown> {
        let quantity = self.get_items(0, 0)?.len() as i64;
        Ok(if max == 0 {
            quantity
        } else {
            max.min(quantity)
        })
    }

    /// `SimplePie::sort_items()`: undated items sort before dated items, newest first.
    pub fn sort_items(a: &mut Item, b: &mut Item) -> Result<i8, Thrown> {
        Ok(match (date_key(a)?, date_key(b)?) {
            (Some(a), Some(b)) if a > b => -1,
            (Some(_), _) => 1,
            (None, Some(_)) => -1,
            (None, None) => 0,
        })
    }
}

fn date_key(item: &mut Item) -> Result<Option<i64>, Thrown> {
    Ok(match item.get_date(&[Value::String(b"U".to_vec())])? {
        Value::Int(date) if date != 0 => Some(date),
        _ => None,
    })
}

impl SimplePie {
    /// `SimplePie::get_encoding()`.
    pub fn get_encoding(&self) -> Vec<u8> {
        self.sanitizer.output_encoding.to_string_bytes()
    }

    /// `SimplePie::set_output_encoding()`.
    pub fn set_output_encoding(&mut self, encoding: &[u8]) -> Result<(), Thrown> {
        self.sanitizer
            .set_output_encoding(&[Value::String(encoding.to_vec())])
    }

    /// `SimplePie::get_title()` with the currently supported sanitizer constructs.
    pub fn get_title(&mut self) -> Result<Option<Vec<u8>>, Thrown> {
        for (namespace, default_construct) in [
            (NAMESPACE_ATOM_10, 1),
            (NAMESPACE_ATOM_03, 1),
            (NAMESPACE_RSS_10, 32),
            (NAMESPACE_RSS_090, 32),
            (NAMESPACE_RSS_20, 32),
            (NAMESPACE_DC_11, 1),
            (NAMESPACE_DC_10, 1),
        ] {
            let Some(tags) = self.get_channel_tags(namespace, b"title") else {
                continue;
            };
            let Some(node) = first(&tags) else {
                continue;
            };
            let empty = PhpArray::new();
            let attributes = node.get_bytes(b"attribs").and_then(array).unwrap_or(&empty);
            let kind = match namespace {
                NAMESPACE_ATOM_10 => atom_10_construct_type(attributes),
                NAMESPACE_ATOM_03 => atom_03_construct_type(attributes),
                _ => default_construct,
            };
            let data = node
                .get_bytes(b"data")
                .cloned()
                .unwrap_or(Value::Null)
                .to_string_bytes();
            return self.sanitizer.sanitize(&data, kind, b"").map(Some);
        }
        Ok(None)
    }

    /// `SimplePie::get_language()`.
    pub fn get_language(&mut self) -> Result<Option<Vec<u8>>, Thrown> {
        for namespace in [NAMESPACE_RSS_20, NAMESPACE_DC_11, NAMESPACE_DC_10] {
            if let Some(tags) = self.get_channel_tags(namespace, b"language")
                && let Some(node) = first(&tags)
                && let Some(value) = node.get_bytes(b"data")
            {
                return self.sanitize_metadata_text(value).map(Some);
            }
        }
        for &(_, namespace, tag) in &FEED_ELEMENTS[..3] {
            if let Some(node) = tags(&self.data, namespace, tag).and_then(first)
                && let Some(Value::String(language)) = node.get_bytes(b"xml_lang")
            {
                return self.sanitizer.sanitize(language, 1, b"").map(Some);
            }
        }
        array_at(&self.data, &[b"headers"])
            .and_then(|head| head.get_bytes(b"content-language"))
            .filter(|value| !matches!(value, Value::Null))
            .map(|value| self.sanitize_metadata_text(value))
            .transpose()
    }

    /// `SimplePie::get_image_title()`.
    pub fn get_image_title(&mut self) -> Result<Option<Vec<u8>>, Thrown> {
        for namespace in [
            NAMESPACE_RSS_10,
            NAMESPACE_RSS_090,
            NAMESPACE_RSS_20,
            NAMESPACE_DC_11,
            NAMESPACE_DC_10,
        ] {
            if let Some(tags) = self.get_image_tags(namespace, b"title")
                && let Some(node) = first(&tags)
                && let Some(value) = node.get_bytes(b"data")
            {
                return self.sanitize_metadata_text(value).map(Some);
            }
        }
        Ok(None)
    }

    /// `SimplePie::get_image_width()` and the RSS default.
    pub fn get_image_width(&mut self) -> Option<i64> {
        self.image_dimension(b"width", 88)
    }

    /// `SimplePie::get_image_height()` and the RSS default.
    pub fn get_image_height(&mut self) -> Option<i64> {
        self.image_dimension(b"height", 31)
    }

    fn image_dimension(&mut self, tag: &[u8], fallback: i64) -> Option<i64> {
        if let Some(tags) = self.get_image_tags(NAMESPACE_RSS_20, tag)
            && let Some(node) = first(&tags)
        {
            return Some(node.get_bytes(b"data").unwrap_or(&Value::Null).to_int());
        }
        (self.get_type() & TYPE_RSS_SYNDICATION != 0
            && self
                .get_image_tags(NAMESPACE_RSS_20, b"url")
                .is_some_and(|entries| !entries.is_empty()))
        .then_some(fallback)
    }

    fn sanitize_metadata_text(&self, value: &Value) -> Result<Vec<u8>, Thrown> {
        self.sanitizer.sanitize(&value.to_string_bytes(), 1, b"")
    }
}
