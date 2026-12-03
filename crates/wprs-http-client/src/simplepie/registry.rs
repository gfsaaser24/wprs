//! `SimplePie\Registry` (`wp-includes/SimplePie/src/Registry.php`): the class table, `register()`,
//! `get_class()`, and `create()`/`call()` for the classes ported to Rust (the value classes,
//! `Sanitize` and `Misc` statics).
//!
//! PHP's `class_exists()` and `is_subclass_of()` need a class table: it holds the SimplePie
//! classes the registry knows and the `Wprs_Sp_Sub_*` subclasses the oracle defines for them.
use crate::requests::{Thrown, zend_type};
use crate::simplepie::item::Item;
use crate::simplepie::parser::Parser;
use crate::simplepie::registry_aware::RegistryAware;
use crate::simplepie::source::Source;
use crate::simplepie::value_classes::{CLASSES, Object};
use wprs_php::{Key, PhpArray, Value};

pub const CLASS: &str = "SimplePie\\Registry";

/// The registry's default class table (`$default`): type => class.
pub const DEFAULTS: &[&str] = &[
    "SimplePie\\Cache",
    "SimplePie\\Locator",
    "SimplePie\\Parser",
    "SimplePie\\File",
    "SimplePie\\Sanitize",
    "SimplePie\\Item",
    "SimplePie\\Author",
    "SimplePie\\Category",
    "SimplePie\\Enclosure",
    "SimplePie\\Caption",
    "SimplePie\\Copyright",
    "SimplePie\\Credit",
    "SimplePie\\Rating",
    "SimplePie\\Restriction",
    "SimplePie\\Content\\Type\\Sniffer",
    "SimplePie\\Source",
    "SimplePie\\Misc",
    "SimplePie\\XML\\Declaration\\Parser",
    "SimplePie\\Parse\\Date",
];

/// The pre-1.8 short names (`$legacyTypes`): short name => class.
pub const LEGACY: &[(&str, &str)] = &[
    ("Cache", "SimplePie\\Cache"),
    ("Locator", "SimplePie\\Locator"),
    ("Parser", "SimplePie\\Parser"),
    ("File", "SimplePie\\File"),
    ("Sanitize", "SimplePie\\Sanitize"),
    ("Item", "SimplePie\\Item"),
    ("Author", "SimplePie\\Author"),
    ("Category", "SimplePie\\Category"),
    ("Enclosure", "SimplePie\\Enclosure"),
    ("Caption", "SimplePie\\Caption"),
    ("Copyright", "SimplePie\\Copyright"),
    ("Credit", "SimplePie\\Credit"),
    ("Rating", "SimplePie\\Rating"),
    ("Restriction", "SimplePie\\Restriction"),
    ("Content_Type_Sniffer", "SimplePie\\Content\\Type\\Sniffer"),
    ("Source", "SimplePie\\Source"),
    ("Misc", "SimplePie\\Misc"),
    (
        "XML_Declaration_Parser",
        "SimplePie\\XML\\Declaration\\Parser",
    ),
    ("Parse_Date", "SimplePie\\Parse\\Date"),
];

/// The oracle's `Wprs_Sp_Sub_<Short>` subclass of a default class.
fn subclass_of(class: &str) -> Option<String> {
    let short = class.rsplit('\\').next()?;
    DEFAULTS
        .iter()
        .find(|d| d.rsplit('\\').next() == Some(short))?;
    Some(match class {
        "SimplePie\\Content\\Type\\Sniffer" => "Wprs_Sp_Sub_Sniffer".to_owned(),
        "SimplePie\\XML\\Declaration\\Parser" => "Wprs_Sp_Sub_DeclarationParser".to_owned(),
        _ => format!("Wprs_Sp_Sub_{short}"),
    })
}

/// PHP class names compare case-insensitively.
fn same_class(a: &[u8], b: &str) -> bool {
    a.eq_ignore_ascii_case(b.as_bytes())
}

/// `class_exists( $class )` over the known classes.
fn class_exists(class: &[u8]) -> bool {
    let class = class.strip_prefix(b"\\").unwrap_or(class);
    if same_class(class, "stdClass") || same_class(class, "ArrayObject") {
        return true;
    }
    DEFAULTS.iter().any(|d| same_class(class, d))
        || DEFAULTS
            .iter()
            .filter_map(|d| subclass_of(d))
            .any(|s| same_class(class, &s))
}

/// `is_subclass_of( $class, $base )`: a strict subclass only.
fn is_subclass_of(class: &[u8], base: &str) -> bool {
    let class = class.strip_prefix(b"\\").unwrap_or(class);
    subclass_of(base).is_some_and(|s| same_class(class, &s))
}

fn key(bytes: &[u8]) -> Key {
    Key::from_bytes(bytes.to_vec())
}

fn string(v: &str) -> Value {
    Value::String(v.as_bytes().to_vec())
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

#[derive(Clone, Debug, Default)]
pub struct Registry {
    pub classes: PhpArray,
    pub legacy: Vec<Vec<u8>>,
}

impl Registry {
    /// `array_key_exists( $type, $array )` for a key given as a PHP value.
    fn array_key(v: &Value) -> Result<Key, Thrown> {
        match v {
            Value::Null => Ok(Key::from_bytes(Vec::new())),
            Value::String(s) => Ok(key(s)),
            Value::Int(i) => Ok(Key::Int(*i)),
            Value::Bool(b) => Ok(Key::Int(i64::from(*b))),
            Value::Float(f) => Ok(Key::Int(*f as i64)),
            other => Err(Thrown {
                class: "TypeError",
                message: format!(
                    "Illegal offset type {}",
                    if matches!(other, Value::Array(_)) {
                        "array"
                    } else {
                        "object"
                    }
                ),
            }),
        }
    }

    fn legacy_class(type_key: &Key) -> Option<&'static str> {
        let Key::String(s) = type_key else {
            return None;
        };
        LEGACY
            .iter()
            .find(|(short, _)| short.as_bytes() == s.as_slice())
            .map(|(_, c)| *c)
    }

    fn default_class(type_key: &Key) -> Option<&'static str> {
        let Key::String(s) = type_key else {
            return None;
        };
        DEFAULTS
            .iter()
            .find(|d| d.as_bytes() == s.as_slice())
            .copied()
    }

    /// `register( string $type, $class, bool $legacy = false )`.
    pub fn register(&mut self, args: &[Value]) -> Result<bool, Thrown> {
        let null = Value::Null;
        let type_arg = args.first().unwrap_or(&null);
        let type_bytes = match type_arg {
            Value::Null | Value::Array(_) | Value::Object { .. } => {
                return Err(type_error("register", 1, "type", "string", type_arg));
            }
            other => other.to_string_bytes(),
        };
        let legacy = match args.get(2) {
            None => false,
            Some(Value::Null | Value::Array(_) | Value::Object { .. }) => {
                return Err(type_error("register", 3, "legacy", "bool", &args[2]));
            }
            Some(other) => other.to_bool(),
        };
        let mut type_key = key(&type_bytes);
        if let Some(full) = Self::legacy_class(&type_key) {
            type_key = key(full.as_bytes());
        }
        let Some(base) = Self::default_class(&type_key) else {
            return Ok(false);
        };
        let class = args.get(1).unwrap_or(&null);
        let Value::String(class_bytes) = class else {
            return Err(Thrown {
                class: "TypeError",
                message: format!(
                    "class_exists(): Argument #1 ($class) must be of type string, {} given",
                    zend_type(class)
                ),
            });
        };
        if !class_exists(class_bytes) {
            return Ok(false);
        }
        if !is_subclass_of(class_bytes, base) {
            return Ok(false);
        }
        self.classes.insert(type_key, class.clone());
        if legacy {
            self.legacy.push(class_bytes.clone());
        }
        Ok(true)
    }

    /// `get_class( $type )`.
    pub fn get_class(&self, type_arg: &Value) -> Result<Value, Thrown> {
        let mut type_key = Self::array_key(type_arg)?;
        if let Some(full) = Self::legacy_class(&type_key) {
            type_key = key(full.as_bytes());
        }
        let Some(default) = Self::default_class(&type_key) else {
            return Ok(Value::Null);
        };
        Ok(self
            .classes
            .get(&type_key)
            .cloned()
            .unwrap_or_else(|| string(default)))
    }

    fn resolve(&self, method: &str, type_arg: &Value) -> Result<Vec<u8>, Thrown> {
        match self.get_class(type_arg)? {
            Value::String(c) => Ok(c),
            _ => Err(Thrown {
                class: "InvalidArgumentException",
                message: format!(
                    "{CLASS}::{method}(): Argument #1 ($type) \"{}\" not found in class list.",
                    String::from_utf8_lossy(&type_arg.to_string_bytes())
                ),
            }),
        }
    }

    /// `create( $type, array $parameters = [] )` for the classes ported to Rust.
    pub fn create(&self, args: &[Value]) -> Result<Value, Thrown> {
        let null = Value::Null;
        let params = match args.get(1) {
            None => PhpArray::new(),
            Some(Value::Array(a)) => a.clone(),
            Some(other) => return Err(type_error("create", 2, "parameters", "array", other)),
        };
        let class = self.resolve("create", args.first().unwrap_or(&null))?;
        let values: Vec<Value> = params.iter().map(|(_, v)| v.clone()).collect();
        let name = String::from_utf8_lossy(&class).into_owned();
        if let Some(c) = CLASSES.iter().find(|c| c.name == name) {
            let object = Object::new(c, &values)?;
            return Ok(Value::Object {
                class: name,
                properties: object.properties(),
            });
        }
        if name == "SimplePie\\Sanitize" {
            let mut sanitize = crate::simplepie::sanitize::Sanitize::new();
            RegistryAware::set_registry(&mut sanitize, self);
            return Ok(sanitize.to_value());
        }
        if name == Parser::CLASS {
            let mut parser = Parser::new();
            RegistryAware::set_registry(&mut parser, self);
            return Ok(parser.to_value());
        }
        if name == Item::CLASS {
            let mut item = Item::new(&values)?;
            RegistryAware::set_registry(&mut item, self);
            return Ok(item.to_value());
        }
        if name == Source::CLASS {
            let mut source = Source::new(&values)?;
            RegistryAware::set_registry(&mut source, self);
            return Ok(source.to_value());
        }
        if name == "SimplePie\\File" {
            return crate::simplepie::file::File::new(&values).map(|f| f.to_value());
        }
        Err(Thrown {
            class: "RuntimeException",
            message: format!("Registry::create() for {name} is not ported"),
        })
    }

    pub fn to_value(&self) -> Value {
        let mut default = PhpArray::new();
        for d in DEFAULTS {
            default.insert(key(d.as_bytes()), string(d));
        }
        let mut legacy_types = PhpArray::new();
        for (short, full) in LEGACY {
            legacy_types.insert(key(short.as_bytes()), string(full));
        }
        let mut legacy = PhpArray::new();
        for (i, l) in self.legacy.iter().enumerate() {
            legacy.insert(Key::Int(i as i64), Value::String(l.clone()));
        }
        let mut props = PhpArray::new();
        props.insert(key(b"default"), Value::Array(default));
        props.insert(key(b"classes"), Value::Array(self.classes.clone()));
        props.insert(key(b"legacy"), Value::Array(legacy));
        props.insert(key(b"legacyTypes"), Value::Array(legacy_types));
        Value::Object {
            class: CLASS.to_owned(),
            properties: props,
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != CLASS {
            return None;
        }
        let classes = match properties.get(&key(b"classes"))? {
            Value::Array(a) => a.clone(),
            _ => return None,
        };
        let legacy = match properties.get(&key(b"legacy"))? {
            Value::Array(a) => a
                .iter()
                .map(|(_, v)| v.to_string_bytes())
                .collect::<Vec<_>>(),
            _ => return None,
        };
        Some(Self { classes, legacy })
    }
}
