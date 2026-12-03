//! Port of `SimplePie\Parser` (`wp-includes/SimplePie/src/Parser.php`).

use crate::requests::{Thrown, zend_type};
use crate::simplepie::decode_entities::DecodeHtmlEntities;
use crate::simplepie::misc::absolutize_url;
use crate::simplepie::registry::{CLASS as REGISTRY_CLASS, Registry};
use crate::simplepie::registry_aware::RegistryAware;
use crate::simplepie::source::{
    NAMESPACE_ATOM_03, NAMESPACE_ATOM_10, NAMESPACE_ITUNES, NAMESPACE_MEDIARSS,
    NAMESPACE_MEDIARSS_WRONG, NAMESPACE_MEDIARSS_WRONG2, NAMESPACE_MEDIARSS_WRONG3,
    NAMESPACE_MEDIARSS_WRONG4, NAMESPACE_MEDIARSS_WRONG5, NAMESPACE_RSS_10, NAMESPACE_RSS_20,
    NAMESPACE_RSS_090, NAMESPACE_XHTML, NAMESPACE_XML,
};
use crate::simplepie::xml_declaration::Parser as DeclarationParser;
use wprs_php::{Key, PhpArray, Value};

pub const PARSER_CLASS: &str = "SimplePie\\Parser";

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

pub(super) fn html_escape_compat(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for &b in s {
        match b {
            b'&' => out.extend_from_slice(b"&amp;"),
            b'"' => out.extend_from_slice(b"&quot;"),
            b'<' => out.extend_from_slice(b"&lt;"),
            b'>' => out.extend_from_slice(b"&gt;"),
            _ => out.push(b),
        }
    }
    out
}

fn html_escape_quotes(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for &b in s {
        match b {
            b'&' => out.extend_from_slice(b"&amp;"),
            b'"' => out.extend_from_slice(b"&quot;"),
            b'\'' => out.extend_from_slice(b"&#039;"),
            b'<' => out.extend_from_slice(b"&lt;"),
            b'>' => out.extend_from_slice(b"&gt;"),
            _ => out.push(b),
        }
    }
    out
}

fn is_void_xhtml(el: &[u8]) -> bool {
    matches!(
        el,
        b"area"
            | b"base"
            | b"basefont"
            | b"br"
            | b"col"
            | b"frame"
            | b"hr"
            | b"img"
            | b"input"
            | b"isindex"
            | b"link"
            | b"meta"
            | b"param"
    )
}

fn starts_xhtml_construct(ns: &[u8], el: &[u8], attribs: &PhpArray) -> bool {
    let empty_attr = |name: &[u8]| -> Option<Vec<u8>> {
        let Value::Array(a) = attribs.get(&key(b""))? else {
            return None;
        };
        a.get(&key(name)).map(Value::to_string_bytes)
    };
    (ns == NAMESPACE_ATOM_03
        && matches!(
            el,
            b"title" | b"tagline" | b"copyright" | b"info" | b"summary" | b"content"
        )
        && empty_attr(b"mode").as_deref() == Some(b"xml"))
        || (ns == NAMESPACE_ATOM_10
            && matches!(
                el,
                b"rights" | b"subtitle" | b"summary" | b"info" | b"title" | b"content"
            )
            && empty_attr(b"type").as_deref() == Some(b"xhtml"))
        || (ns == NAMESPACE_RSS_20 && el == b"title")
        || (ns == NAMESPACE_RSS_090 && el == b"title")
        || (ns == NAMESPACE_RSS_10 && el == b"title")
}

/// Path entry pointing into the nested `$this->data['child'][ns][el][idx]` tree.
#[derive(Clone, Debug)]
struct NodePath {
    ns: Vec<u8>,
    el: Vec<u8>,
    idx: i64,
}

#[derive(Clone, Debug)]
pub struct Parser {
    pub error_code: Option<i64>,
    pub error_string: Option<Vec<u8>>,
    pub current_line: Option<i64>,
    pub current_column: Option<i64>,
    pub current_byte: Option<i64>,
    pub separator: Vec<u8>,
    pub namespace: Vec<Vec<u8>>,
    pub element: Vec<Vec<u8>>,
    pub xml_base: Vec<Vec<u8>>,
    pub xml_base_explicit: Vec<bool>,
    pub xml_lang: Vec<Vec<u8>>,
    pub data: PhpArray,
    path: Vec<NodePath>,
    pub current_xhtml_construct: i64,
    pub encoding: Option<Vec<u8>>,
    pub registry: Option<Value>,
}

impl Default for Parser {
    fn default() -> Self {
        Self::new()
    }
}

impl Parser {
    pub const CLASS: &'static str = PARSER_CLASS;

    pub fn new() -> Self {
        Self {
            error_code: None,
            error_string: None,
            current_line: None,
            current_column: None,
            current_byte: None,
            separator: b" ".to_vec(),
            namespace: vec![Vec::new()],
            element: vec![Vec::new()],
            xml_base: vec![Vec::new()],
            xml_base_explicit: vec![false],
            xml_lang: vec![Vec::new()],
            data: PhpArray::new(),
            path: Vec::new(),
            current_xhtml_construct: -1,
            encoding: None,
            registry: None,
        }
    }

    pub fn set_registry(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{PARSER_CLASS}::set_registry");
        let a0 = args.first().unwrap_or(&Value::Null);
        let Some(registry) = Registry::from_value(a0) else {
            return Err(type_err(&f, 1, "registry", REGISTRY_CLASS, a0));
        };
        RegistryAware::set_registry(self, &registry);
        Ok(())
    }

    pub fn get_error_code(&self) -> Value {
        self.error_code.map_or(Value::Null, Value::Int)
    }

    pub fn get_error_string(&self) -> Value {
        self.error_string.clone().map_or(Value::Null, Value::String)
    }

    pub fn get_current_line(&self) -> Value {
        self.current_line.map_or(Value::Null, Value::Int)
    }

    pub fn get_current_column(&self) -> Value {
        self.current_column.map_or(Value::Null, Value::Int)
    }

    pub fn get_current_byte(&self) -> Value {
        self.current_byte.map_or(Value::Null, Value::Int)
    }

    pub fn get_data(&self) -> PhpArray {
        let mut cur = &self.data;
        for step in &self.path {
            let Some(Value::Array(child)) = cur.get(&key(b"child")) else {
                return cur.clone();
            };
            let Some(Value::Array(ns_map)) = child.get(&key(&step.ns)) else {
                return cur.clone();
            };
            let Some(Value::Array(el_list)) = ns_map.get(&key(&step.el)) else {
                return cur.clone();
            };
            let Some(Value::Array(node)) = el_list.get(&Key::Int(step.idx)) else {
                return cur.clone();
            };
            cur = node;
        }
        cur.clone()
    }

    pub fn split_ns(&self, args: &[Value]) -> Result<PhpArray, Thrown> {
        let f = format!("{PARSER_CLASS}::split_ns");
        let s = string_param(&f, 1, "string", args.first().unwrap_or(&Value::Null))?;
        let (ns, local) = self.split_ns_inner(&s);
        let mut out = PhpArray::new();
        out.insert(Key::Int(0), Value::String(ns));
        out.insert(Key::Int(1), Value::String(local));
        Ok(out)
    }

    pub fn split_ns_inner(&self, s: &[u8]) -> (Vec<u8>, Vec<u8>) {
        if !self.separator.is_empty()
            && let Some(pos) = find_subslice(s, &self.separator)
            && pos > 0
        {
            let mut ns = s[..pos].to_vec();
            let local = s[pos + self.separator.len()..].to_vec();
            if ns.to_ascii_lowercase() == NAMESPACE_ITUNES {
                ns = NAMESPACE_ITUNES.to_vec();
            }
            if matches!(
                ns.as_slice(),
                NAMESPACE_MEDIARSS_WRONG
                    | NAMESPACE_MEDIARSS_WRONG2
                    | NAMESPACE_MEDIARSS_WRONG3
                    | NAMESPACE_MEDIARSS_WRONG4
                    | NAMESPACE_MEDIARSS_WRONG5
            ) {
                ns = NAMESPACE_MEDIARSS.to_vec();
            }
            return (ns, local);
        }
        (Vec::new(), s.to_vec())
    }

    fn current_node_mut(&mut self) -> &mut PhpArray {
        let mut cur = &mut self.data;
        for step in &self.path {
            let child = ensure_subarray(cur, key(b"child"));
            let ns_map = ensure_subarray(child, key(&step.ns));
            let el_list = ensure_subarray(ns_map, key(&step.el));
            cur = ensure_subarray(el_list, Key::Int(step.idx));
        }
        cur
    }

    pub fn tag_open(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{PARSER_CLASS}::tag_open");
        let null = Value::Null;
        let tag = string_param(&f, 2, "tag", args.get(1).unwrap_or(&null))?;
        let a2 = args.get(2).unwrap_or(&null);
        let Value::Array(attributes) = a2 else {
            return Err(type_err(&f, 3, "attributes", "array", a2));
        };
        self.tag_open_inner(&tag, attributes);
        Ok(())
    }

    fn tag_open_inner(&mut self, tag: &[u8], attributes: &PhpArray) {
        let (ns, el) = self.split_ns_inner(tag);
        self.namespace.push(ns.clone());
        self.element.push(el.clone());

        let mut attribs = PhpArray::new();
        for (k, v) in attributes.iter() {
            let k_bytes = match k {
                Key::String(b) => b.clone(),
                Key::Int(n) => n.to_string().into_bytes(),
            };
            let (attr_ns, attr_name) = self.split_ns_inner(&k_bytes);
            let ns_arr = ensure_subarray(&mut attribs, key(&attr_ns));
            ns_arr.insert(key(&attr_name), v.clone());
        }

        let xml_base_attr = match attribs.get(&key(NAMESPACE_XML)) {
            Some(Value::Array(a)) => a.get(&key(b"base")).cloned(),
            _ => None,
        };
        if let Some(base_val) = xml_base_attr {
            let prev = self.xml_base.last().cloned().unwrap_or_default();
            if let Ok(Value::String(abs)) = absolutize_url(&base_val, &Value::String(prev)) {
                self.xml_base.push(abs);
                self.xml_base_explicit.push(true);
            }
        } else {
            let prev = self.xml_base.last().cloned().unwrap_or_default();
            let prev_exp = self.xml_base_explicit.last().copied().unwrap_or(false);
            self.xml_base.push(prev);
            self.xml_base_explicit.push(prev_exp);
        }

        let xml_lang_attr = match attribs.get(&key(NAMESPACE_XML)) {
            Some(Value::Array(a)) => a.get(&key(b"lang")).map(Value::to_string_bytes),
            _ => None,
        };
        if let Some(lang) = xml_lang_attr {
            self.xml_lang.push(lang);
        } else {
            let prev = self.xml_lang.last().cloned().unwrap_or_default();
            self.xml_lang.push(prev);
        }

        if self.current_xhtml_construct >= 0 {
            self.current_xhtml_construct += 1;
            if ns == NAMESPACE_XHTML {
                let mut frag = Vec::new();
                frag.push(b'<');
                frag.extend_from_slice(&el);
                if let Some(Value::Array(plain_attrs)) = attribs.get(&key(b"")) {
                    for (ak, av) in plain_attrs.iter() {
                        let ak_bytes = match ak {
                            Key::String(b) => b.clone(),
                            Key::Int(n) => n.to_string().into_bytes(),
                        };
                        frag.push(b' ');
                        frag.extend_from_slice(&ak_bytes);
                        frag.extend_from_slice(b"=\"");
                        frag.extend_from_slice(&html_escape_compat(&av.to_string_bytes()));
                        frag.push(b'"');
                    }
                }
                frag.push(b'>');
                let node = self.current_node_mut();
                append_data_field(node, &frag);
            }
        } else {
            let cur_base = self.xml_base.last().cloned().unwrap_or_default();
            let cur_exp = self.xml_base_explicit.last().copied().unwrap_or(false);
            let cur_lang = self.xml_lang.last().cloned().unwrap_or_default();
            let mut new_node = PhpArray::new();
            new_node.insert(key(b"data"), Value::String(Vec::new()));
            new_node.insert(key(b"attribs"), Value::Array(attribs.clone()));
            new_node.insert(key(b"xml_base"), Value::String(cur_base));
            new_node.insert(key(b"xml_base_explicit"), Value::Bool(cur_exp));
            new_node.insert(key(b"xml_lang"), Value::String(cur_lang));

            let parent = self.current_node_mut();
            let child = ensure_subarray(parent, key(b"child"));
            let ns_map = ensure_subarray(child, key(&ns));
            let el_list = ensure_subarray(ns_map, key(&el));
            let next_idx = el_list.iter().count() as i64;
            el_list.insert(Key::Int(next_idx), Value::Array(new_node));
            self.path.push(NodePath {
                ns: ns.clone(),
                el: el.clone(),
                idx: next_idx,
            });
            if starts_xhtml_construct(&ns, &el, &attribs) {
                self.current_xhtml_construct = 0;
            }
        }
    }

    pub fn cdata(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{PARSER_CLASS}::cdata");
        let cdata = string_param(&f, 2, "cdata", args.get(1).unwrap_or(&Value::Null))?;
        self.cdata_inner(&cdata);
        Ok(())
    }

    fn cdata_inner(&mut self, cdata: &[u8]) {
        let to_append = if self.current_xhtml_construct >= 0 {
            html_escape_quotes(cdata)
        } else {
            cdata.to_vec()
        };
        let node = self.current_node_mut();
        append_data_field(node, &to_append);
    }

    pub fn tag_close(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{PARSER_CLASS}::tag_close");
        let _tag = string_param(&f, 2, "tag", args.get(1).unwrap_or(&Value::Null))?;
        self.tag_close_inner();
        Ok(())
    }

    fn tag_close_inner(&mut self) {
        if self.current_xhtml_construct >= 0 {
            self.current_xhtml_construct -= 1;
            let ns = self.namespace.last().cloned().unwrap_or_default();
            let el = self.element.last().cloned().unwrap_or_default();
            if ns == NAMESPACE_XHTML && !is_void_xhtml(&el) {
                let mut frag = Vec::with_capacity(el.len() + 3);
                frag.extend_from_slice(b"</");
                frag.extend_from_slice(&el);
                frag.push(b'>');
                let node = self.current_node_mut();
                append_data_field(node, &frag);
            }
        }
        if self.current_xhtml_construct == -1 {
            self.path.pop();
        }
        self.element.pop();
        self.namespace.pop();
        self.xml_base.pop();
        self.xml_base_explicit.pop();
        self.xml_lang.pop();
    }

    pub fn set_doctype(data: &[u8]) -> Vec<u8> {
        let stripped = strip_simple_doctype(data);
        let trimmed = trim_leading_ws(&stripped);
        if starts_with_doctype(trimmed) {
            stripped
        } else {
            let mut out = Self::declare_html_entities().into_bytes();
            out.extend_from_slice(&stripped);
            out
        }
    }

    pub fn declare_html_entities() -> String {
        "<!DOCTYPE rss [ <!ENTITY nbsp \"&#x00A0;\"> <!ENTITY iexcl \"&#x00A1;\"> <!ENTITY cent \"&#x00A2;\"> <!ENTITY pound \"&#x00A3;\"> <!ENTITY curren \"&#x00A4;\"> <!ENTITY yen \"&#x00A5;\"> <!ENTITY brvbar \"&#x00A6;\"> <!ENTITY sect \"&#x00A7;\"> <!ENTITY uml \"&#x00A8;\"> <!ENTITY copy \"&#x00A9;\"> <!ENTITY ordf \"&#x00AA;\"> <!ENTITY laquo \"&#x00AB;\"> <!ENTITY not \"&#x00AC;\"> <!ENTITY shy \"&#x00AD;\"> <!ENTITY reg \"&#x00AE;\"> <!ENTITY macr \"&#x00AF;\"> <!ENTITY deg \"&#x00B0;\"> <!ENTITY plusmn \"&#x00B1;\"> <!ENTITY sup2 \"&#x00B2;\"> <!ENTITY sup3 \"&#x00B3;\"> <!ENTITY acute \"&#x00B4;\"> <!ENTITY micro \"&#x00B5;\"> <!ENTITY para \"&#x00B6;\"> <!ENTITY middot \"&#x00B7;\"> <!ENTITY cedil \"&#x00B8;\"> <!ENTITY sup1 \"&#x00B9;\"> <!ENTITY ordm \"&#x00BA;\"> <!ENTITY raquo \"&#x00BB;\"> <!ENTITY frac14 \"&#x00BC;\"> <!ENTITY frac12 \"&#x00BD;\"> <!ENTITY frac34 \"&#x00BE;\"> <!ENTITY iquest \"&#x00BF;\"> <!ENTITY Agrave \"&#x00C0;\"> <!ENTITY Aacute \"&#x00C1;\"> <!ENTITY Acirc \"&#x00C2;\"> <!ENTITY Atilde \"&#x00C3;\"> <!ENTITY Auml \"&#x00C4;\"> <!ENTITY Aring \"&#x00C5;\"> <!ENTITY AElig \"&#x00C6;\"> <!ENTITY Ccedil \"&#x00C7;\"> <!ENTITY Egrave \"&#x00C8;\"> <!ENTITY Eacute \"&#x00C9;\"> <!ENTITY Ecirc \"&#x00CA;\"> <!ENTITY Euml \"&#x00CB;\"> <!ENTITY Igrave \"&#x00CC;\"> <!ENTITY Iacute \"&#x00CD;\"> <!ENTITY Icirc \"&#x00CE;\"> <!ENTITY Iuml \"&#x00CF;\"> <!ENTITY ETH \"&#x00D0;\"> <!ENTITY Ntilde \"&#x00D1;\"> <!ENTITY Ograve \"&#x00D2;\"> <!ENTITY Oacute \"&#x00D3;\"> <!ENTITY Ocirc \"&#x00D4;\"> <!ENTITY Otilde \"&#x00D5;\"> <!ENTITY Ouml \"&#x00D6;\"> <!ENTITY times \"&#x00D7;\"> <!ENTITY Oslash \"&#x00D8;\"> <!ENTITY Ugrave \"&#x00D9;\"> <!ENTITY Uacute \"&#x00DA;\"> <!ENTITY Ucirc \"&#x00DB;\"> <!ENTITY Uuml \"&#x00DC;\"> <!ENTITY Yacute \"&#x00DD;\"> <!ENTITY THORN \"&#x00DE;\"> <!ENTITY szlig \"&#x00DF;\"> <!ENTITY agrave \"&#x00E0;\"> <!ENTITY aacute \"&#x00E1;\"> <!ENTITY acirc \"&#x00E2;\"> <!ENTITY atilde \"&#x00E3;\"> <!ENTITY auml \"&#x00E4;\"> <!ENTITY aring \"&#x00E5;\"> <!ENTITY aelig \"&#x00E6;\"> <!ENTITY ccedil \"&#x00E7;\"> <!ENTITY egrave \"&#x00E8;\"> <!ENTITY eacute \"&#x00E9;\"> <!ENTITY ecirc \"&#x00EA;\"> <!ENTITY euml \"&#x00EB;\"> <!ENTITY igrave \"&#x00EC;\"> <!ENTITY iacute \"&#x00ED;\"> <!ENTITY icirc \"&#x00EE;\"> <!ENTITY iuml \"&#x00EF;\"> <!ENTITY eth \"&#x00F0;\"> <!ENTITY ntilde \"&#x00F1;\"> <!ENTITY ograve \"&#x00F2;\"> <!ENTITY oacute \"&#x00F3;\"> <!ENTITY ocirc \"&#x00F4;\"> <!ENTITY otilde \"&#x00F5;\"> <!ENTITY ouml \"&#x00F6;\"> <!ENTITY divide \"&#x00F7;\"> <!ENTITY oslash \"&#x00F8;\"> <!ENTITY ugrave \"&#x00F9;\"> <!ENTITY uacute \"&#x00FA;\"> <!ENTITY ucirc \"&#x00FB;\"> <!ENTITY uuml \"&#x00FC;\"> <!ENTITY yacute \"&#x00FD;\"> <!ENTITY thorn \"&#x00FE;\"> <!ENTITY yuml \"&#x00FF;\"> <!ENTITY OElig \"&#x0152;\"> <!ENTITY oelig \"&#x0153;\"> <!ENTITY Scaron \"&#x0160;\"> <!ENTITY scaron \"&#x0161;\"> <!ENTITY Yuml \"&#x0178;\"> <!ENTITY fnof \"&#x0192;\"> <!ENTITY circ \"&#x02C6;\"> <!ENTITY tilde \"&#x02DC;\"> <!ENTITY Alpha \"&#x0391;\"> <!ENTITY Beta \"&#x0392;\"> <!ENTITY Gamma \"&#x0393;\"> <!ENTITY Epsilon \"&#x0395;\"> <!ENTITY Zeta \"&#x0396;\"> <!ENTITY Eta \"&#x0397;\"> <!ENTITY Theta \"&#x0398;\"> <!ENTITY Iota \"&#x0399;\"> <!ENTITY Kappa \"&#x039A;\"> <!ENTITY Lambda \"&#x039B;\"> <!ENTITY Mu \"&#x039C;\"> <!ENTITY Nu \"&#x039D;\"> <!ENTITY Xi \"&#x039E;\"> <!ENTITY Omicron \"&#x039F;\"> <!ENTITY Pi \"&#x03A0;\"> <!ENTITY Rho \"&#x03A1;\"> <!ENTITY Sigma \"&#x03A3;\"> <!ENTITY Tau \"&#x03A4;\"> <!ENTITY Upsilon \"&#x03A5;\"> <!ENTITY Phi \"&#x03A6;\"> <!ENTITY Chi \"&#x03A7;\"> <!ENTITY Psi \"&#x03A8;\"> <!ENTITY Omega \"&#x03A9;\"> <!ENTITY alpha \"&#x03B1;\"> <!ENTITY beta \"&#x03B2;\"> <!ENTITY gamma \"&#x03B3;\"> <!ENTITY delta \"&#x03B4;\"> <!ENTITY epsilon \"&#x03B5;\"> <!ENTITY zeta \"&#x03B6;\"> <!ENTITY eta \"&#x03B7;\"> <!ENTITY theta \"&#x03B8;\"> <!ENTITY iota \"&#x03B9;\"> <!ENTITY kappa \"&#x03BA;\"> <!ENTITY lambda \"&#x03BB;\"> <!ENTITY mu \"&#x03BC;\"> <!ENTITY nu \"&#x03BD;\"> <!ENTITY xi \"&#x03BE;\"> <!ENTITY omicron \"&#x03BF;\"> <!ENTITY pi \"&#x03C0;\"> <!ENTITY rho \"&#x03C1;\"> <!ENTITY sigmaf \"&#x03C2;\"> <!ENTITY sigma \"&#x03C3;\"> <!ENTITY tau \"&#x03C4;\"> <!ENTITY upsilon \"&#x03C5;\"> <!ENTITY phi \"&#x03C6;\"> <!ENTITY chi \"&#x03C7;\"> <!ENTITY psi \"&#x03C8;\"> <!ENTITY omega \"&#x03C9;\"> <!ENTITY thetasym \"&#x03D1;\"> <!ENTITY upsih \"&#x03D2;\"> <!ENTITY piv \"&#x03D6;\"> <!ENTITY ensp \"&#x2002;\"> <!ENTITY emsp \"&#x2003;\"> <!ENTITY thinsp \"&#x2009;\"> <!ENTITY zwnj \"&#x200C;\"> <!ENTITY zwj \"&#x200D;\"> <!ENTITY lrm \"&#x200E;\"> <!ENTITY rlm \"&#x200F;\"> <!ENTITY ndash \"&#x2013;\"> <!ENTITY mdash \"&#x2014;\"> <!ENTITY lsquo \"&#x2018;\"> <!ENTITY rsquo \"&#x2019;\"> <!ENTITY sbquo \"&#x201A;\"> <!ENTITY ldquo \"&#x201C;\"> <!ENTITY rdquo \"&#x201D;\"> <!ENTITY bdquo \"&#x201E;\"> <!ENTITY dagger \"&#x2020;\"> <!ENTITY Dagger \"&#x2021;\"> <!ENTITY bull \"&#x2022;\"> <!ENTITY hellip \"&#x2026;\"> <!ENTITY permil \"&#x2030;\"> <!ENTITY prime \"&#x2032;\"> <!ENTITY Prime \"&#x2033;\"> <!ENTITY lsaquo \"&#x2039;\"> <!ENTITY rsaquo \"&#x203A;\"> <!ENTITY oline \"&#x203E;\"> <!ENTITY frasl \"&#x2044;\"> <!ENTITY euro \"&#x20AC;\"> <!ENTITY image \"&#x2111;\"> <!ENTITY weierp \"&#x2118;\"> <!ENTITY real \"&#x211C;\"> <!ENTITY trade \"&#x2122;\"> <!ENTITY alefsym \"&#x2135;\"> <!ENTITY larr \"&#x2190;\"> <!ENTITY uarr \"&#x2191;\"> <!ENTITY rarr \"&#x2192;\"> <!ENTITY darr \"&#x2193;\"> <!ENTITY harr \"&#x2194;\"> <!ENTITY crarr \"&#x21B5;\"> <!ENTITY lArr \"&#x21D0;\"> <!ENTITY uArr \"&#x21D1;\"> <!ENTITY rArr \"&#x21D2;\"> <!ENTITY dArr \"&#x21D3;\"> <!ENTITY hArr \"&#x21D4;\"> <!ENTITY forall \"&#x2200;\"> <!ENTITY part \"&#x2202;\"> <!ENTITY exist \"&#x2203;\"> <!ENTITY empty \"&#x2205;\"> <!ENTITY nabla \"&#x2207;\"> <!ENTITY isin \"&#x2208;\"> <!ENTITY notin \"&#x2209;\"> <!ENTITY ni \"&#x220B;\"> <!ENTITY prod \"&#x220F;\"> <!ENTITY sum \"&#x2211;\"> <!ENTITY minus \"&#x2212;\"> <!ENTITY lowast \"&#x2217;\"> <!ENTITY radic \"&#x221A;\"> <!ENTITY prop \"&#x221D;\"> <!ENTITY infin \"&#x221E;\"> <!ENTITY ang \"&#x2220;\"> <!ENTITY and \"&#x2227;\"> <!ENTITY or \"&#x2228;\"> <!ENTITY cap \"&#x2229;\"> <!ENTITY cup \"&#x222A;\"> <!ENTITY int \"&#x222B;\"> <!ENTITY there4 \"&#x2234;\"> <!ENTITY sim \"&#x223C;\"> <!ENTITY cong \"&#x2245;\"> <!ENTITY asymp \"&#x2248;\"> <!ENTITY ne \"&#x2260;\"> <!ENTITY equiv \"&#x2261;\"> <!ENTITY le \"&#x2264;\"> <!ENTITY ge \"&#x2265;\"> <!ENTITY sub \"&#x2282;\"> <!ENTITY sup \"&#x2283;\"> <!ENTITY nsub \"&#x2284;\"> <!ENTITY sube \"&#x2286;\"> <!ENTITY supe \"&#x2287;\"> <!ENTITY oplus \"&#x2295;\"> <!ENTITY otimes \"&#x2297;\"> <!ENTITY perp \"&#x22A5;\"> <!ENTITY sdot \"&#x22C5;\"> <!ENTITY lceil \"&#x2308;\"> <!ENTITY rceil \"&#x2309;\"> <!ENTITY lfloor \"&#x203A;\"> <!ENTITY rfloor \"&#x230B;\"> <!ENTITY lang \"&#x2329;\"> <!ENTITY rang \"&#x232A;\"> <!ENTITY loz \"&#x25CA;\"> <!ENTITY spades \"&#x2660;\"> <!ENTITY clubs \"&#x2663;\"> <!ENTITY hearts \"&#x2665;\"> <!ENTITY diams \"&#x2666;\"> ]>".to_owned()
    }

    pub fn parse(&mut self, args: &[Value]) -> Result<bool, Thrown> {
        let f = format!("{PARSER_CLASS}::parse");
        let null = Value::Null;
        let mut data = string_param(&f, 1, "data", args.first().unwrap_or(&null))?;
        let encoding = string_param(&f, 2, "encoding", args.get(1).unwrap_or(&null))?;
        let _url = match args.get(2) {
            None => Vec::new(),
            Some(v) => string_param(&f, 3, "url", v)?,
        };

        if encoding.eq_ignore_ascii_case(b"US-ASCII") {
            self.encoding = Some(b"UTF-8".to_vec());
        } else {
            self.encoding = Some(encoding.clone());
        }

        // Strip BOM
        if data.starts_with(&[0x00, 0x00, 0xFE, 0xFF])
            || data.starts_with(&[0xFF, 0xFE, 0x00, 0x00])
        {
            data = data[4..].to_vec();
        } else if data.starts_with(&[0xFE, 0xFF]) || data.starts_with(&[0xFF, 0xFE]) {
            data = data[2..].to_vec();
        } else if data.starts_with(&[0xEF, 0xBB, 0xBF]) {
            data = data[3..].to_vec();
        }

        if data.starts_with(b"<?xml")
            && data
                .get(5)
                .is_some_and(|b| matches!(b, b'\t' | b'\n' | b'\r' | b' '))
            && let Some(pos) = find_subslice(&data, b"?>")
        {
            let mut decl = DeclarationParser::new(&data[5..pos]);
            if decl.parse() {
                let rest = &data[pos + 2..];
                let mut rebuilt = Vec::new();
                rebuilt.extend_from_slice(b"<?xml version=\"");
                rebuilt.extend_from_slice(&decl.version);
                rebuilt.extend_from_slice(b"\" encoding=\"");
                rebuilt.extend_from_slice(&encoding);
                rebuilt.extend_from_slice(b"\" standalone=\"");
                rebuilt.extend_from_slice(if decl.standalone { b"yes" } else { b"no" });
                rebuilt.extend_from_slice(b"\"?>\n");
                rebuilt.extend_from_slice(&Self::set_doctype(rest));
                data = rebuilt;
            } else {
                self.error_string = Some(b"SimplePie bug! Please report this!".to_vec());
                return Ok(false);
            }
        } else {
            data = Self::set_doctype(&data);
        }

        let res = self.parse_xml_ns(&data);
        Ok(res)
    }

    fn parse_xml_ns(&mut self, xml: &[u8]) -> bool {
        let mut pos = 0usize;
        let len = xml.len();
        type NsScope = (Vec<u8>, Vec<(Vec<u8>, Vec<u8>)>);
        let mut ns_scopes: Vec<NsScope> =
            vec![(Vec::new(), vec![(b"xml".to_vec(), NAMESPACE_XML.to_vec())])];
        let mut open_stack: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        let mut saw_root = false;
        let mut root_closed = false;

        while pos < len {
            if xml[pos] == b'<' {
                if xml[pos..].starts_with(b"<!--") {
                    if let Some(end) = find_subslice(&xml[pos + 4..], b"-->") {
                        pos += 4 + end + 3;
                        continue;
                    } else {
                        self.set_xml_error(xml, pos, 5, b"Unclosed token");
                        return false;
                    }
                }
                if xml[pos..].starts_with(b"<![CDATA[") {
                    if let Some(end) = find_subslice(&xml[pos + 9..], b"]]>") {
                        let text = &xml[pos + 9..pos + 9 + end];
                        if !open_stack.is_empty() && !text.is_empty() {
                            self.cdata_inner(text);
                        }
                        pos += 9 + end + 3;
                        continue;
                    } else {
                        self.set_xml_error(xml, pos, 5, b"Unclosed token");
                        return false;
                    }
                }
                if xml[pos..].starts_with(b"<?") {
                    if let Some(end) = find_subslice(&xml[pos + 2..], b"?>") {
                        let pi_body = &xml[pos + 2..pos + 2 + end];
                        let next = pos + 2 + end + 2;
                        if pi_body.starts_with(b"xml")
                            && pi_body
                                .get(3)
                                .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
                            && !valid_xml_decl_version(pi_body)
                        {
                            self.set_xml_error(xml, next, 57, b"XML declaration not finished");
                            return false;
                        }
                        pos = next;
                        continue;
                    } else {
                        self.set_xml_error(xml, pos, 5, b"Unclosed token");
                        return false;
                    }
                }
                if xml[pos..].starts_with(b"<!DOCTYPE") {
                    match skip_doctype(xml, pos) {
                        Some(next) => {
                            pos = next;
                            continue;
                        }
                        None => {
                            self.set_xml_error(xml, pos, 2, b"Syntax error");
                            return false;
                        }
                    }
                }
                if xml[pos..].starts_with(b"</") {
                    let start = pos + 2;
                    let Some(gt) = xml[start..].iter().position(|&b| b == b'>') else {
                        self.set_xml_error(xml, pos, 5, b"Unclosed token");
                        return false;
                    };
                    let raw_name = trim_ws(&xml[start..start + gt]);
                    let end_pos = start + gt + 1;
                    let Some((expected_raw, expected_expanded)) = open_stack.pop() else {
                        self.set_xml_error(xml, end_pos, 76, b"Mismatched tag");
                        return false;
                    };
                    if expected_raw != raw_name {
                        self.set_xml_error(xml, end_pos, 76, b"Mismatched tag");
                        return false;
                    }
                    self.tag_close_inner();
                    let _ = expected_expanded;
                    ns_scopes.pop();
                    if open_stack.is_empty() {
                        root_closed = true;
                    }
                    pos = end_pos;
                    continue;
                }

                // Start tag
                if root_closed {
                    self.set_xml_error(xml, pos, 9, b"Junk after document element");
                    return false;
                }
                let Some((raw_name, raw_attrs, self_closing, next_pos)) = parse_start_tag(xml, pos)
                else {
                    self.set_xml_error(xml, pos, 2, b"Syntax error");
                    return false;
                };
                if raw_name.is_empty() {
                    self.set_xml_error(xml, pos, 2, b"Syntax error");
                    return false;
                }
                saw_root = true;

                // Build new namespace scope
                let is_latin1 = self
                    .encoding
                    .as_deref()
                    .is_some_and(|e| e.eq_ignore_ascii_case(b"ISO-8859-1"));
                let (mut default_ns, mut prefixes) = ns_scopes.last().unwrap().clone();
                let mut normal_attrs: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
                for (k, v) in raw_attrs {
                    let decoded_v = encode_output_bytes(&decode_xml_text(&v), is_latin1);
                    if k == b"xmlns" {
                        default_ns = decoded_v;
                    } else if let Some(pref) = k.strip_prefix(b"xmlns:") {
                        prefixes.push((pref.to_vec(), decoded_v));
                    } else {
                        normal_attrs.push((k, decoded_v));
                    }
                }
                let expanded_tag =
                    expand_qname(&raw_name, &default_ns, &prefixes, &self.separator, true);
                let mut attr_arr = PhpArray::new();
                for (ak, av) in normal_attrs {
                    let exp_ak = expand_qname(&ak, &default_ns, &prefixes, &self.separator, false);
                    attr_arr.insert(key(&exp_ak), Value::String(av));
                }
                self.tag_open_inner(&expanded_tag, &attr_arr);
                if self_closing {
                    self.tag_close_inner();
                    if open_stack.is_empty() {
                        root_closed = true;
                    }
                } else {
                    ns_scopes.push((default_ns, prefixes));
                    open_stack.push((raw_name, expanded_tag));
                }
                pos = next_pos;
            } else {
                let next_lt = xml[pos..]
                    .iter()
                    .position(|&b| b == b'<')
                    .map_or(len, |d| pos + d);
                let chunk = &xml[pos..next_lt];
                if !open_stack.is_empty() {
                    let is_latin1 = self
                        .encoding
                        .as_deref()
                        .is_some_and(|e| e.eq_ignore_ascii_case(b"ISO-8859-1"));
                    let decoded = encode_output_bytes(&decode_xml_text(chunk), is_latin1);
                    if !decoded.is_empty() {
                        self.cdata_inner(&decoded);
                    }
                } else if !trim_ws(chunk).is_empty() {
                    if root_closed {
                        self.set_xml_error(xml, pos, 9, b"Junk after document element");
                    } else {
                        let (line, col) = line_col(xml, pos.min(xml.len()));
                        self.error_code = Some(4);
                        self.error_string = Some(b"Not well-formed (invalid token)".to_vec());
                        self.current_line = Some(line);
                        self.current_column = Some(col);
                        self.current_byte = Some(0);
                    }
                    return false;
                }
                pos = next_lt;
            }
        }

        if !saw_root {
            self.set_xml_error(xml, len, 4, b"Not well-formed (invalid token)");
            return false;
        }
        if !open_stack.is_empty() {
            self.set_xml_error(xml, len, 77, b"Tag not finished");
            return false;
        }
        let (line, col) = line_col(xml, len);
        self.current_line = Some(line);
        self.current_column = Some(col);
        self.current_byte = Some(len as i64);
        true
    }

    fn set_xml_error(&mut self, xml: &[u8], pos: usize, code: i64, msg: &[u8]) {
        let (line, col) = line_col(xml, pos.min(xml.len()));
        self.error_code = Some(code);
        self.error_string = Some(msg.to_vec());
        self.current_line = Some(line);
        self.current_column = Some(col);
        self.current_byte = Some(pos as i64);
    }

    pub fn to_value(&self) -> Value {
        let mut props = PhpArray::new();
        props.insert(key(b"error_code"), self.get_error_code());
        props.insert(key(b"error_string"), self.get_error_string());
        props.insert(key(b"current_line"), self.get_current_line());
        props.insert(key(b"current_column"), self.get_current_column());
        props.insert(key(b"current_byte"), self.get_current_byte());
        props.insert(key(b"separator"), Value::String(self.separator.clone()));
        props.insert(key(b"namespace"), vec_bytes_to_arr(&self.namespace));
        props.insert(key(b"element"), vec_bytes_to_arr(&self.element));
        props.insert(key(b"xml_base"), vec_bytes_to_arr(&self.xml_base));
        let mut exp_arr = PhpArray::new();
        for (i, &b) in self.xml_base_explicit.iter().enumerate() {
            exp_arr.insert(Key::Int(i as i64), Value::Bool(b));
        }
        props.insert(key(b"xml_base_explicit"), Value::Array(exp_arr));
        props.insert(key(b"xml_lang"), vec_bytes_to_arr(&self.xml_lang));
        props.insert(key(b"data"), Value::Array(self.data.clone()));
        props.insert(
            key(b"current_xhtml_construct"),
            Value::Int(self.current_xhtml_construct),
        );
        props.insert(
            key(b"encoding"),
            self.encoding.clone().map_or(Value::Null, Value::String),
        );
        props.insert(
            key(b"registry"),
            self.registry.clone().unwrap_or(Value::Null),
        );
        let mut path_arr = PhpArray::new();
        for (i, step) in self.path.iter().enumerate() {
            let mut s = PhpArray::new();
            s.insert(key(b"ns"), Value::String(step.ns.clone()));
            s.insert(key(b"el"), Value::String(step.el.clone()));
            s.insert(key(b"idx"), Value::Int(step.idx));
            path_arr.insert(Key::Int(i as i64), Value::Array(s));
        }
        props.insert(key(b"__path"), Value::Array(path_arr));
        Value::Object {
            class: PARSER_CLASS.to_owned(),
            properties: props,
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != PARSER_CLASS {
            return None;
        }
        let mut p = Self::new();
        if let Some(Value::Int(n)) = properties.get(&key(b"error_code")) {
            p.error_code = Some(*n);
        }
        if let Some(Value::String(s)) = properties.get(&key(b"error_string")) {
            p.error_string = Some(s.clone());
        }
        if let Some(Value::Int(n)) = properties.get(&key(b"current_line")) {
            p.current_line = Some(*n);
        }
        if let Some(Value::Int(n)) = properties.get(&key(b"current_column")) {
            p.current_column = Some(*n);
        }
        if let Some(Value::Int(n)) = properties.get(&key(b"current_byte")) {
            p.current_byte = Some(*n);
        }
        if let Some(Value::String(s)) = properties.get(&key(b"separator")) {
            p.separator = s.clone();
        }
        if let Some(Value::Array(a)) = properties.get(&key(b"namespace")) {
            p.namespace = arr_to_vec_bytes(a);
        }
        if let Some(Value::Array(a)) = properties.get(&key(b"element")) {
            p.element = arr_to_vec_bytes(a);
        }
        if let Some(Value::Array(a)) = properties.get(&key(b"xml_base")) {
            p.xml_base = arr_to_vec_bytes(a);
        }
        if let Some(Value::Array(a)) = properties.get(&key(b"xml_base_explicit")) {
            p.xml_base_explicit = a.iter().map(|(_, v)| v.to_bool()).collect();
        }
        if let Some(Value::Array(a)) = properties.get(&key(b"xml_lang")) {
            p.xml_lang = arr_to_vec_bytes(a);
        }
        if let Some(Value::Array(a)) = properties.get(&key(b"data")) {
            p.data = a.clone();
        }
        if let Some(Value::Int(n)) = properties.get(&key(b"current_xhtml_construct")) {
            p.current_xhtml_construct = *n;
        }
        if let Some(Value::String(s)) = properties.get(&key(b"encoding")) {
            p.encoding = Some(s.clone());
        }
        if let Some(r) = properties.get(&key(b"registry"))
            && !matches!(r, Value::Null)
        {
            p.registry = Some(r.clone());
        }
        if let Some(Value::Array(pa)) = properties.get(&key(b"__path")) {
            let mut path = Vec::new();
            for (_, item) in pa.iter() {
                if let Value::Array(s) = item {
                    let ns = s
                        .get(&key(b"ns"))
                        .map(Value::to_string_bytes)
                        .unwrap_or_default();
                    let el = s
                        .get(&key(b"el"))
                        .map(Value::to_string_bytes)
                        .unwrap_or_default();
                    let idx = s.get(&key(b"idx")).map_or(0, Value::to_int);
                    path.push(NodePath { ns, el, idx });
                }
            }
            p.path = path;
        }
        Some(p)
    }
}

fn ensure_subarray(a: &mut PhpArray, k: Key) -> &mut PhpArray {
    if !matches!(a.get(&k), Some(Value::Array(_))) {
        a.insert(k.clone(), Value::Array(PhpArray::new()));
    }
    match a.get_mut(&k) {
        Some(Value::Array(inner)) => inner,
        _ => unreachable!(),
    }
}

fn append_data_field(node: &mut PhpArray, bytes: &[u8]) {
    let k = key(b"data");
    let mut cur = match node.get(&k) {
        Some(Value::String(s)) => s.clone(),
        _ => Vec::new(),
    };
    cur.extend_from_slice(bytes);
    node.insert(k, Value::String(cur));
}

fn vec_bytes_to_arr(v: &[Vec<u8>]) -> Value {
    let mut a = PhpArray::new();
    for (i, b) in v.iter().enumerate() {
        a.insert(Key::Int(i as i64), Value::String(b.clone()));
    }
    Value::Array(a)
}

fn arr_to_vec_bytes(a: &PhpArray) -> Vec<Vec<u8>> {
    a.iter().map(|(_, v)| v.to_string_bytes()).collect()
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn trim_leading_ws(mut s: &[u8]) -> &[u8] {
    while let Some(&b) = s.first() {
        if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
            s = &s[1..];
        } else {
            break;
        }
    }
    s
}

fn trim_ws(s: &[u8]) -> &[u8] {
    let s = trim_leading_ws(s);
    let mut end = s.len();
    while end > 0 && matches!(s[end - 1], b' ' | b'\t' | b'\r' | b'\n') {
        end -= 1;
    }
    &s[..end]
}

fn starts_with_doctype(s: &[u8]) -> bool {
    s.starts_with(b"<!DOCTYPE")
        && s.get(9)
            .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
}

fn strip_simple_doctype(data: &[u8]) -> Vec<u8> {
    let trimmed = trim_leading_ws(data);
    if !starts_with_doctype(trimmed) {
        return data.to_vec();
    }
    let after_kw = &trimmed[10..];
    for (i, &b) in after_kw.iter().enumerate() {
        if b == b'[' || b == b']' {
            return data.to_vec();
        }
        if b == b'>' {
            let rest = trim_leading_ws(&after_kw[i + 1..]);
            return rest.to_vec();
        }
    }
    data.to_vec()
}

fn skip_doctype(xml: &[u8], start: usize) -> Option<usize> {
    let mut pos = start + 9;
    let mut in_bracket = false;
    let mut quote: Option<u8> = None;
    while pos < xml.len() {
        let b = xml[pos];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'[' {
            in_bracket = true;
        } else if b == b']' {
            in_bracket = false;
        } else if b == b'>' && !in_bracket {
            return Some(pos + 1);
        }
        pos += 1;
    }
    None
}

#[allow(clippy::type_complexity)]
fn parse_start_tag(
    xml: &[u8],
    start: usize,
) -> Option<(Vec<u8>, Vec<(Vec<u8>, Vec<u8>)>, bool, usize)> {
    let mut pos = start + 1;
    let name_start = pos;
    while pos < xml.len() && !matches!(xml[pos], b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'>') {
        if xml[pos] == b'<' {
            return None;
        }
        pos += 1;
    }
    let name = xml[name_start..pos].to_vec();
    let mut attrs = Vec::new();
    loop {
        while pos < xml.len() && matches!(xml[pos], b' ' | b'\t' | b'\r' | b'\n') {
            pos += 1;
        }
        if pos >= xml.len() {
            return None;
        }
        if xml[pos] == b'>' {
            return Some((name, attrs, false, pos + 1));
        }
        if xml[pos] == b'/' {
            if xml.get(pos + 1) == Some(&b'>') {
                return Some((name, attrs, true, pos + 2));
            }
            return None;
        }
        let ak_start = pos;
        while pos < xml.len()
            && !matches!(xml[pos], b'=' | b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/')
        {
            pos += 1;
        }
        let ak = xml[ak_start..pos].to_vec();
        if ak.is_empty() {
            return None;
        }
        while pos < xml.len() && matches!(xml[pos], b' ' | b'\t' | b'\r' | b'\n') {
            pos += 1;
        }
        if xml.get(pos) != Some(&b'=') {
            return None;
        }
        pos += 1;
        while pos < xml.len() && matches!(xml[pos], b' ' | b'\t' | b'\r' | b'\n') {
            pos += 1;
        }
        let q = *xml.get(pos)?;
        if q != b'"' && q != b'\'' {
            return None;
        }
        pos += 1;
        let av_start = pos;
        while pos < xml.len() && xml[pos] != q {
            pos += 1;
        }
        if pos >= xml.len() {
            return None;
        }
        let av = xml[av_start..pos].to_vec();
        pos += 1;
        attrs.push((ak, av));
    }
}

fn expand_qname(
    raw: &[u8],
    default_ns: &[u8],
    prefixes: &[(Vec<u8>, Vec<u8>)],
    sep: &[u8],
    is_element: bool,
) -> Vec<u8> {
    if let Some(colon) = raw.iter().position(|&b| b == b':') {
        let pref = &raw[..colon];
        let local = &raw[colon + 1..];
        if let Some((_, uri)) = prefixes.iter().rev().find(|(p, _)| p == pref)
            && !uri.is_empty()
        {
            let mut out = uri.clone();
            out.extend_from_slice(sep);
            out.extend_from_slice(local);
            return out;
        }
        return raw.to_vec();
    }
    if is_element && !default_ns.is_empty() {
        let mut out = default_ns.to_vec();
        out.extend_from_slice(sep);
        out.extend_from_slice(raw);
        return out;
    }
    raw.to_vec()
}

fn decode_xml_text(raw: &[u8]) -> Vec<u8> {
    if !raw.contains(&b'&') {
        return raw.to_vec();
    }
    let mut dec = DecodeHtmlEntities::new(&[Value::String(raw.to_vec())]).expect("decoder");
    dec.parse();
    dec.data
}

fn encode_output_bytes(utf8: &[u8], is_latin1: bool) -> Vec<u8> {
    if !is_latin1 {
        return utf8.to_vec();
    }
    let Ok(s) = std::str::from_utf8(utf8) else {
        return utf8.to_vec();
    };
    s.chars()
        .map(|c| if (c as u32) <= 0xFF { c as u8 } else { b'?' })
        .collect()
}

fn valid_xml_decl_version(pi_body: &[u8]) -> bool {
    let Some(vpos) = find_subslice(pi_body, b"version=\"") else {
        return true;
    };
    let rest = &pi_body[vpos + 9..];
    let Some(end) = rest.iter().position(|&b| b == b'"') else {
        return false;
    };
    let ver = &rest[..end];
    ver.starts_with(b"1.") && ver.len() > 2 && ver[2..].iter().all(|b| b.is_ascii_digit())
}

fn line_col(xml: &[u8], pos: usize) -> (i64, i64) {
    let mut line = 1i64;
    let mut col = 1i64;
    for &b in &xml[..pos.min(xml.len())] {
        if b == b'\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

impl RegistryAware for Parser {
    fn set_registry(&mut self, registry: &Registry) {
        self.registry = Some(registry.to_value());
    }
}
