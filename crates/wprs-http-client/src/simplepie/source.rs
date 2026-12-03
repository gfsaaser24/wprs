//! Port of `SimplePie\Source` (`wp-includes/SimplePie/src/Source.php`).

use crate::requests::{Thrown, zend_type};
use crate::simplepie::misc::{
    self, absolutize_url, atom_03_construct_type, atom_10_construct_type, is_isegment_nz_nc,
};
use crate::simplepie::registry::{CLASS as REGISTRY_CLASS, Registry};
use crate::simplepie::registry_aware::RegistryAware;
use crate::simplepie::value_classes;
use wprs_php::{Key, PhpArray, Value};

pub const SOURCE_CLASS: &str = "SimplePie\\Source";
pub const DUMMY_ITEM_CLASS: &str = "WprsDummySpItem";

pub const CONSTRUCT_TEXT: i64 = 1;
pub const CONSTRUCT_HTML: i64 = 2;
pub const CONSTRUCT_IRI: i64 = 16;
pub const CONSTRUCT_MAYBE_HTML: i64 = 32;

pub const NAMESPACE_XML: &[u8] = b"http://www.w3.org/XML/1998/namespace";
pub const NAMESPACE_ATOM_10: &[u8] = b"http://www.w3.org/2005/Atom";
pub const NAMESPACE_ATOM_03: &[u8] = b"http://purl.org/atom/ns#";
pub const NAMESPACE_RSS_090: &[u8] = b"http://my.netscape.com/rdf/simple/0.9/";
pub const NAMESPACE_RSS_10: &[u8] = b"http://purl.org/rss/1.0/";
pub const NAMESPACE_RSS_20: &[u8] = b"";
pub const NAMESPACE_DC_10: &[u8] = b"http://purl.org/dc/elements/1.0/";
pub const NAMESPACE_DC_11: &[u8] = b"http://purl.org/dc/elements/1.1/";
pub const NAMESPACE_W3C_BASIC_GEO: &[u8] = b"http://www.w3.org/2003/01/geo/wgs84_pos#";
pub const NAMESPACE_GEORSS: &[u8] = b"http://www.georss.org/georss";
pub const NAMESPACE_MEDIARSS: &[u8] = b"http://search.yahoo.com/mrss/";
pub const NAMESPACE_MEDIARSS_WRONG: &[u8] = b"http://search.yahoo.com/mrss";
pub const NAMESPACE_MEDIARSS_WRONG2: &[u8] = b"http://video.search.yahoo.com/mrss";
pub const NAMESPACE_MEDIARSS_WRONG3: &[u8] = b"http://video.search.yahoo.com/mrss/";
pub const NAMESPACE_MEDIARSS_WRONG4: &[u8] = b"http://www.rssboard.org/media-rss";
pub const NAMESPACE_MEDIARSS_WRONG5: &[u8] = b"http://www.rssboard.org/media-rss/";
pub const NAMESPACE_ITUNES: &[u8] = b"http://www.itunes.com/dtds/podcast-1.0.dtd";
pub const NAMESPACE_XHTML: &[u8] = b"http://www.w3.org/1999/xhtml";
pub const IANA_LINK_RELATIONS_REGISTRY: &[u8] = b"http://www.iana.org/assignments/relation/";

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

pub fn new_dummy_item(args: &[Value]) -> Value {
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
        class: DUMMY_ITEM_CLASS.to_owned(),
        properties: props,
    }
}

fn item_base(item: &Value) -> Vec<u8> {
    if let Value::Object { properties, .. } = item {
        if let Some(v) = properties.get(&key(b"base")) {
            return v.to_string_bytes();
        }
        if let Some(Value::Object {
            properties: feed_props,
            ..
        }) = properties.get(&key(b"feed"))
            && let Some(v) = feed_props.get(&key(b"base"))
        {
            return v.to_string_bytes();
        }
    }
    b"https://example.com/feed/".to_vec()
}

fn dummy_item_get_base(item: &Value, element: &PhpArray) -> Vec<u8> {
    if let Some(v) = element.get(&key(b"xml_base"))
        && !matches!(v, Value::Null)
    {
        return v.to_string_bytes();
    }
    item_base(item)
}

fn dummy_item_sanitize(item: &Value, data: &[u8], kind: i64, base: &[u8]) -> Vec<u8> {
    if (kind & CONSTRUCT_IRI) != 0 {
        let b = if base.is_empty() {
            item_base(item)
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

fn parse_georss_point(raw: &[u8]) -> Option<(f64, f64)> {
    let s = std::str::from_utf8(raw).ok()?.trim();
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

#[derive(Clone, Debug)]
pub struct Source {
    pub item: Value,
    pub data: PhpArray,
    pub registry: Option<Value>,
}

impl Source {
    pub const CLASS: &'static str = SOURCE_CLASS;

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{SOURCE_CLASS}::__construct");
        let null = Value::Null;
        let a0 = args.first().unwrap_or(&null);
        let is_item = matches!(
            a0,
            Value::Object { class, .. } if class == DUMMY_ITEM_CLASS || class == "SimplePie\\Item"
        );
        if !is_item {
            return Err(type_err(&f, 1, "item", "SimplePie\\Item", a0));
        }
        let a1 = args.get(1).unwrap_or(&null);
        let Value::Array(data) = a1 else {
            return Err(type_err(&f, 2, "data", "array", a1));
        };
        Ok(Self {
            item: a0.clone(),
            data: data.clone(),
            registry: None,
        })
    }

    pub fn set_registry(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{SOURCE_CLASS}::set_registry");
        let a0 = args.first().unwrap_or(&Value::Null);
        let Some(registry) = Registry::from_value(a0) else {
            return Err(type_err(&f, 1, "registry", REGISTRY_CLASS, a0));
        };
        RegistryAware::set_registry(self, &registry);
        Ok(())
    }

    pub fn to_string_value(&self) -> Vec<u8> {
        let serialized =
            wprs_php::storage::php_serialize(&Value::Array(self.data.clone())).unwrap_or_default();
        wprs_php::functions::md5_hex(&serialized).into_bytes()
    }

    pub fn get_source_tags(&self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{SOURCE_CLASS}::get_source_tags");
        let null = Value::Null;
        let ns = string_param(&f, 1, "namespace", args.first().unwrap_or(&null))?;
        let tag = string_param(&f, 2, "tag", args.get(1).unwrap_or(&null))?;
        Ok(self
            .get_source_tags_inner(&ns, &tag)
            .cloned()
            .map_or(Value::Null, Value::Array))
    }

    fn get_source_tags_inner(&self, ns: &[u8], tag: &[u8]) -> Option<&PhpArray> {
        let child = get_arr(&self.data, b"child")?;
        let ns_arr = get_arr(child, ns)?;
        get_arr(ns_arr, tag)
    }

    pub fn get_base(&self, args: &[Value]) -> Result<Vec<u8>, Thrown> {
        let f = format!("{SOURCE_CLASS}::get_base");
        let elem = match args.first() {
            None => PhpArray::new(),
            Some(Value::Array(a)) => a.clone(),
            Some(other) => return Err(type_err(&f, 1, "element", "array", other)),
        };
        Ok(dummy_item_get_base(&self.item, &elem))
    }

    fn get_base_inner(&self, elem: &PhpArray) -> Vec<u8> {
        dummy_item_get_base(&self.item, elem)
    }

    pub fn sanitize(&self, args: &[Value]) -> Result<Vec<u8>, Thrown> {
        let f = format!("{SOURCE_CLASS}::sanitize");
        let null = Value::Null;
        let data = string_param(&f, 1, "data", args.first().unwrap_or(&null))?;
        let kind = args.get(1).map_or(0, Value::to_int);
        let base = match args.get(2) {
            None => Vec::new(),
            Some(v) => string_param(&f, 3, "base", v)?,
        };
        Ok(dummy_item_sanitize(&self.item, &data, kind, &base))
    }

    fn sanitize_inner(&self, data: &[u8], kind: i64, base: &[u8]) -> Vec<u8> {
        dummy_item_sanitize(&self.item, data, kind, base)
    }

    pub fn get_item(&self) -> Value {
        self.item.clone()
    }

    pub fn get_title(&self) -> Value {
        if let Some(el) = self
            .get_source_tags_inner(NAMESPACE_ATOM_10, b"title")
            .and_then(first_elem)
        {
            let data = get_bytes(el, b"data").unwrap_or_default();
            let attribs = get_arr(el, b"attribs").cloned().unwrap_or_default();
            let kind = atom_10_construct_type(&attribs);
            let base = self.get_base_inner(el);
            return Value::String(self.sanitize_inner(&data, kind, &base));
        }
        if let Some(el) = self
            .get_source_tags_inner(NAMESPACE_ATOM_03, b"title")
            .and_then(first_elem)
        {
            let data = get_bytes(el, b"data").unwrap_or_default();
            let attribs = get_arr(el, b"attribs").cloned().unwrap_or_default();
            let kind = atom_03_construct_type(&attribs);
            let base = self.get_base_inner(el);
            return Value::String(self.sanitize_inner(&data, kind, &base));
        }
        for ns in [NAMESPACE_RSS_10, NAMESPACE_RSS_090, NAMESPACE_RSS_20] {
            if let Some(el) = self
                .get_source_tags_inner(ns, b"title")
                .and_then(first_elem)
            {
                let data = get_bytes(el, b"data").unwrap_or_default();
                let base = self.get_base_inner(el);
                return Value::String(self.sanitize_inner(&data, CONSTRUCT_MAYBE_HTML, &base));
            }
        }
        for ns in [NAMESPACE_DC_11, NAMESPACE_DC_10] {
            if let Some(el) = self
                .get_source_tags_inner(ns, b"title")
                .and_then(first_elem)
            {
                let data = get_bytes(el, b"data").unwrap_or_default();
                return Value::String(self.sanitize_inner(&data, CONSTRUCT_TEXT, b""));
            }
        }
        Value::Null
    }

    pub fn get_category(&self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{SOURCE_CLASS}::get_category");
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
        if let Some(tags) = self.get_source_tags_inner(NAMESPACE_ATOM_10, b"category") {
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
                categories.push(value_obj("SimplePie\\Category", &[term, scheme, label]));
            }
        }
        if let Some(tags) = self.get_source_tags_inner(NAMESPACE_RSS_20, b"category") {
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
                    &[term, scheme, Value::Null],
                ));
            }
        }
        for ns in [NAMESPACE_DC_11, NAMESPACE_DC_10] {
            if let Some(tags) = self.get_source_tags_inner(ns, b"subject") {
                for (_, v) in tags.iter() {
                    let Value::Array(cat) = v else { continue };
                    let data = get_bytes(cat, b"data").unwrap_or_default();
                    let term = Value::String(self.sanitize_inner(&data, CONSTRUCT_TEXT, b""));
                    categories.push(value_obj(
                        "SimplePie\\Category",
                        &[term, Value::Null, Value::Null],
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

    pub fn get_author(&self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{SOURCE_CLASS}::get_author");
        let idx = match args.first() {
            None => 0,
            Some(v) => int_param(&f, 1, "key", v)?,
        };
        let Value::Array(authors) = self.get_authors() else {
            return Ok(Value::Null);
        };
        Ok(authors.get(&Key::Int(idx)).cloned().unwrap_or(Value::Null))
    }

    fn extract_person(&self, person: &PhpArray, ns: &[u8], uri_tag: &[u8]) -> Option<Value> {
        let child = get_arr(person, b"child").and_then(|c| get_arr(c, ns));
        let name = child
            .and_then(|c| get_arr(c, b"name"))
            .and_then(first_elem)
            .and_then(|e| get_bytes(e, b"data"))
            .map(|b| self.sanitize_inner(&b, CONSTRUCT_TEXT, b""));
        let uri = child
            .and_then(|c| get_arr(c, uri_tag))
            .and_then(first_elem)
            .and_then(|e| {
                let d = get_bytes(e, b"data")?;
                let base = self.get_base_inner(e);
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

    pub fn get_authors(&self) -> Value {
        let mut authors: Vec<Value> = Vec::new();
        if let Some(tags) = self.get_source_tags_inner(NAMESPACE_ATOM_10, b"author") {
            for (_, v) in tags.iter() {
                if let Value::Array(a) = v
                    && let Some(obj) = self.extract_person(a, NAMESPACE_ATOM_10, b"uri")
                {
                    authors.push(obj);
                }
            }
        }
        if let Some(a0) = self
            .get_source_tags_inner(NAMESPACE_ATOM_03, b"author")
            .and_then(first_elem)
            && let Some(obj) = self.extract_person(a0, NAMESPACE_ATOM_03, b"url")
        {
            authors.push(obj);
        }
        for (ns, tag) in [
            (NAMESPACE_DC_11, b"creator".as_slice()),
            (NAMESPACE_DC_10, b"creator".as_slice()),
            (NAMESPACE_ITUNES, b"author".as_slice()),
        ] {
            if let Some(tags) = self.get_source_tags_inner(ns, tag) {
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
        if authors.is_empty() {
            Value::Null
        } else {
            Value::Array(array_unique_objects(authors))
        }
    }

    pub fn get_contributor(&self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{SOURCE_CLASS}::get_contributor");
        let idx = match args.first() {
            None => 0,
            Some(v) => int_param(&f, 1, "key", v)?,
        };
        let Value::Array(contribs) = self.get_contributors() else {
            return Ok(Value::Null);
        };
        Ok(contribs.get(&Key::Int(idx)).cloned().unwrap_or(Value::Null))
    }

    pub fn get_contributors(&self) -> Value {
        let mut contribs: Vec<Value> = Vec::new();
        for (ns, uri_tag) in [
            (NAMESPACE_ATOM_10, b"uri".as_slice()),
            (NAMESPACE_ATOM_03, b"url".as_slice()),
        ] {
            if let Some(tags) = self.get_source_tags_inner(ns, b"contributor") {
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

    pub fn get_link(&mut self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{SOURCE_CLASS}::get_link");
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

    pub fn get_permalink(&mut self) -> Value {
        self.get_link(&[Value::Int(0)]).unwrap_or(Value::Null)
    }

    pub fn get_links(&mut self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{SOURCE_CLASS}::get_links");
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
                if let Some(tags) = self.get_source_tags_inner(ns, b"link").cloned() {
                    for (_, v) in tags.iter() {
                        let Value::Array(link) = v else { continue };
                        let empty_attribs = get_arr(link, b"attribs").and_then(|a| get_arr(a, b""));
                        if let Some(href) = empty_attribs.and_then(|a| get_bytes(a, b"href")) {
                            let link_rel = empty_attribs
                                .and_then(|a| get_bytes(a, b"rel"))
                                .unwrap_or_else(|| b"alternate".to_vec());
                            let base = self.get_base_inner(link);
                            let sanitized = self.sanitize_inner(&href, CONSTRUCT_IRI, &base);
                            push_link(&mut links, &link_rel, sanitized);
                        }
                    }
                }
            }
            for ns in [NAMESPACE_RSS_10, NAMESPACE_RSS_090, NAMESPACE_RSS_20] {
                if let Some(el) = self
                    .get_source_tags_inner(ns, b"link")
                    .and_then(first_elem)
                    .cloned()
                {
                    let data = get_bytes(&el, b"data").unwrap_or_default();
                    let base = self.get_base_inner(&el);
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

    pub fn get_description(&self) -> Value {
        if let Some(el) = self
            .get_source_tags_inner(NAMESPACE_ATOM_10, b"subtitle")
            .and_then(first_elem)
        {
            let data = get_bytes(el, b"data").unwrap_or_default();
            let attribs = get_arr(el, b"attribs").cloned().unwrap_or_default();
            let kind = atom_10_construct_type(&attribs);
            let base = self.get_base_inner(el);
            return Value::String(self.sanitize_inner(&data, kind, &base));
        }
        if let Some(el) = self
            .get_source_tags_inner(NAMESPACE_ATOM_03, b"tagline")
            .and_then(first_elem)
        {
            let data = get_bytes(el, b"data").unwrap_or_default();
            let attribs = get_arr(el, b"attribs").cloned().unwrap_or_default();
            let kind = atom_03_construct_type(&attribs);
            let base = self.get_base_inner(el);
            return Value::String(self.sanitize_inner(&data, kind, &base));
        }
        for ns in [NAMESPACE_RSS_10, NAMESPACE_RSS_090, NAMESPACE_RSS_20] {
            if let Some(el) = self
                .get_source_tags_inner(ns, b"description")
                .and_then(first_elem)
            {
                let data = get_bytes(el, b"data").unwrap_or_default();
                let base = self.get_base_inner(el);
                return Value::String(self.sanitize_inner(&data, CONSTRUCT_MAYBE_HTML, &base));
            }
        }
        for ns in [NAMESPACE_DC_11, NAMESPACE_DC_10] {
            if let Some(el) = self
                .get_source_tags_inner(ns, b"description")
                .and_then(first_elem)
            {
                let data = get_bytes(el, b"data").unwrap_or_default();
                return Value::String(self.sanitize_inner(&data, CONSTRUCT_TEXT, b""));
            }
        }
        for tag in [b"summary".as_slice(), b"subtitle".as_slice()] {
            if let Some(el) = self
                .get_source_tags_inner(NAMESPACE_ITUNES, tag)
                .and_then(first_elem)
            {
                let data = get_bytes(el, b"data").unwrap_or_default();
                let base = self.get_base_inner(el);
                return Value::String(self.sanitize_inner(&data, CONSTRUCT_HTML, &base));
            }
        }
        Value::Null
    }

    pub fn get_copyright(&self) -> Value {
        if let Some(el) = self
            .get_source_tags_inner(NAMESPACE_ATOM_10, b"rights")
            .and_then(first_elem)
        {
            let data = get_bytes(el, b"data").unwrap_or_default();
            let attribs = get_arr(el, b"attribs").cloned().unwrap_or_default();
            let kind = atom_10_construct_type(&attribs);
            let base = self.get_base_inner(el);
            return Value::String(self.sanitize_inner(&data, kind, &base));
        }
        if let Some(el) = self
            .get_source_tags_inner(NAMESPACE_ATOM_03, b"copyright")
            .and_then(first_elem)
        {
            let data = get_bytes(el, b"data").unwrap_or_default();
            let attribs = get_arr(el, b"attribs").cloned().unwrap_or_default();
            let kind = atom_03_construct_type(&attribs);
            let base = self.get_base_inner(el);
            return Value::String(self.sanitize_inner(&data, kind, &base));
        }
        for (ns, tag) in [
            (NAMESPACE_RSS_20, b"copyright".as_slice()),
            (NAMESPACE_DC_11, b"rights".as_slice()),
            (NAMESPACE_DC_10, b"rights".as_slice()),
        ] {
            if let Some(el) = self.get_source_tags_inner(ns, tag).and_then(first_elem) {
                let data = get_bytes(el, b"data").unwrap_or_default();
                return Value::String(self.sanitize_inner(&data, CONSTRUCT_TEXT, b""));
            }
        }
        Value::Null
    }

    pub fn get_language(&self) -> Value {
        for ns in [NAMESPACE_RSS_20, NAMESPACE_DC_11, NAMESPACE_DC_10] {
            if let Some(el) = self
                .get_source_tags_inner(ns, b"language")
                .and_then(first_elem)
            {
                let data = get_bytes(el, b"data").unwrap_or_default();
                return Value::String(self.sanitize_inner(&data, CONSTRUCT_TEXT, b""));
            }
        }
        if let Some(lang) = get_bytes(&self.data, b"xml_lang") {
            return Value::String(self.sanitize_inner(&lang, CONSTRUCT_TEXT, b""));
        }
        Value::Null
    }

    pub fn get_latitude(&self) -> Value {
        if let Some(el) = self
            .get_source_tags_inner(NAMESPACE_W3C_BASIC_GEO, b"lat")
            .and_then(first_elem)
        {
            let data = get_bytes(el, b"data").unwrap_or_default();
            return Value::Float(Value::String(data).to_float());
        }
        if let Some(el) = self
            .get_source_tags_inner(NAMESPACE_GEORSS, b"point")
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
                .get_source_tags_inner(NAMESPACE_W3C_BASIC_GEO, tag)
                .and_then(first_elem)
            {
                let data = get_bytes(el, b"data").unwrap_or_default();
                return Value::Float(Value::String(data).to_float());
            }
        }
        if let Some(el) = self
            .get_source_tags_inner(NAMESPACE_GEORSS, b"point")
            .and_then(first_elem)
        {
            let data = get_bytes(el, b"data").unwrap_or_default();
            if let Some((_, lon)) = parse_georss_point(&data) {
                return Value::Float(lon);
            }
        }
        Value::Null
    }

    pub fn get_image_url(&self) -> Value {
        if let Some(el) = self
            .get_source_tags_inner(NAMESPACE_ITUNES, b"image")
            .and_then(first_elem)
        {
            let href = get_arr(el, b"attribs")
                .and_then(|a| get_arr(a, b""))
                .and_then(|a| get_bytes(a, b"href"))
                .unwrap_or_default();
            return Value::String(self.sanitize_inner(&href, CONSTRUCT_IRI, b""));
        }
        for tag in [b"logo".as_slice(), b"icon".as_slice()] {
            if let Some(el) = self
                .get_source_tags_inner(NAMESPACE_ATOM_10, tag)
                .and_then(first_elem)
            {
                let data = get_bytes(el, b"data").unwrap_or_default();
                let base = self.get_base_inner(el);
                return Value::String(self.sanitize_inner(&data, CONSTRUCT_IRI, &base));
            }
        }
        Value::Null
    }

    pub fn to_value(&self) -> Value {
        let mut props = PhpArray::new();
        props.insert(key(b"item"), self.item.clone());
        props.insert(key(b"data"), Value::Array(self.data.clone()));
        props.insert(
            key(b"registry"),
            self.registry.clone().unwrap_or(Value::Null),
        );
        Value::Object {
            class: SOURCE_CLASS.to_owned(),
            properties: props,
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != SOURCE_CLASS {
            return None;
        }
        let item = properties
            .get(&key(b"item"))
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
        Some(Self {
            item,
            data,
            registry,
        })
    }
}

// Re-export unused warning suppressor if needed
#[allow(dead_code)]
fn _use_misc() {
    let _ = misc::is_remote_uri;
}

impl RegistryAware for Source {
    fn set_registry(&mut self, registry: &Registry) {
        self.registry = Some(registry.to_value());
    }
}
