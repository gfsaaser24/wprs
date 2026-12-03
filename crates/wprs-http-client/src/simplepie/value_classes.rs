//! The small SimplePie value classes: `Author`, `Category`, `Caption`,
//! `Credit`, `Copyright`, `Rating` and `Restriction`.
use crate::requests::{Thrown, zend_type};
use wprs_php::{Key, PhpArray, Value};

/// One class: its properties in declaration order and the getters that return one of them.
pub struct Class {
    pub name: &'static str,
    pub fields: &'static [&'static str],
    /// (method, field) for the `!== null` getters.
    pub getters: &'static [(&'static str, &'static str)],
}

pub const CLASSES: &[Class] = &[
    Class {
        name: "SimplePie\\Author",
        fields: &["name", "link", "email"],
        getters: &[
            ("get_name", "name"),
            ("get_link", "link"),
            ("get_email", "email"),
        ],
    },
    Class {
        name: "SimplePie\\Category",
        fields: &["term", "scheme", "label", "type"],
        getters: &[
            ("get_term", "term"),
            ("get_scheme", "scheme"),
            ("get_type", "type"),
        ],
    },
    Class {
        name: "SimplePie\\Caption",
        fields: &["type", "lang", "startTime", "endTime", "text"],
        getters: &[
            ("get_endtime", "endTime"),
            ("get_language", "lang"),
            ("get_starttime", "startTime"),
            ("get_text", "text"),
            ("get_type", "type"),
        ],
    },
    Class {
        name: "SimplePie\\Credit",
        fields: &["role", "scheme", "name"],
        getters: &[
            ("get_role", "role"),
            ("get_scheme", "scheme"),
            ("get_name", "name"),
        ],
    },
    Class {
        name: "SimplePie\\Copyright",
        fields: &["url", "label"],
        getters: &[("get_url", "url"), ("get_attribution", "label")],
    },
    Class {
        name: "SimplePie\\Rating",
        fields: &["scheme", "value"],
        getters: &[("get_scheme", "scheme"), ("get_value", "value")],
    },
    Class {
        name: "SimplePie\\Restriction",
        fields: &["relationship", "type", "value"],
        getters: &[
            ("get_relationship", "relationship"),
            ("get_type", "type"),
            ("get_value", "value"),
        ],
    },
];

pub fn class(name: &str) -> Option<&'static Class> {
    CLASSES.iter().find(|c| c.name == name)
}

pub struct Object {
    class: &'static Class,
    values: Vec<Option<Vec<u8>>>,
}

impl Object {
    /// `new Class( ?string $a = null, ... )`.
    pub fn new(class: &'static Class, args: &[Value]) -> Result<Object, Thrown> {
        let mut values = Vec::new();
        for (i, field) in class.fields.iter().enumerate() {
            values.push(match args.get(i) {
                None | Some(Value::Null) => None,
                Some(Value::Array(_)) | Some(Value::Object { .. }) => {
                    return Err(Thrown {
                        class: "TypeError",
                        message: format!(
                            "{}::__construct(): Argument #{} (${field}) must be of type ?string, {} given",
                            class.name,
                            i + 1,
                            zend_type(&args[i])
                        ),
                    });
                }
                Some(other) => Some(other.to_string_bytes()),
            });
        }
        Ok(Object { class, values })
    }

    fn field(&self, name: &str) -> Option<&Option<Vec<u8>>> {
        self.class
            .fields
            .iter()
            .position(|f| *f == name)
            .map(|i| &self.values[i])
    }

    fn value_of(&self, name: &str) -> Value {
        self.field(name)
            .and_then(Clone::clone)
            .map_or(Value::Null, Value::String)
    }

    /// `get_object_vars( $this )`.
    pub fn properties(&self) -> PhpArray {
        let mut out = PhpArray::new();
        for (field, value) in self.class.fields.iter().zip(&self.values) {
            out.insert(
                Key::from_bytes(field.as_bytes().to_vec()),
                value.clone().map_or(Value::Null, Value::String),
            );
        }
        out
    }

    /// `__toString()`: `md5( serialize( $this ) )`.
    pub fn to_string_value(&self) -> Value {
        let object = Value::Object {
            class: self.class.name.to_owned(),
            properties: self.properties(),
        };
        let serialized = wprs_php::storage::php_serialize(&object).unwrap_or_default();
        Value::String(wprs_php::functions::md5_hex(&serialized).into_bytes())
    }

    /// A method call; the weak `bool` of `Category::get_label( $strict )` is the only argument any of them take.
    pub fn call(&self, method: &str, args: &[Value]) -> Result<Value, Thrown> {
        if method == "__toString" {
            return Ok(self.to_string_value());
        }
        if method == "get_label" && self.class.name == "SimplePie\\Category" {
            let strict = match args.first() {
                None => false,
                Some(Value::Null | Value::Array(_) | Value::Object { .. }) => {
                    return Err(Thrown {
                        class: "TypeError",
                        message: format!(
                            "SimplePie\\Category::get_label(): Argument #1 ($strict) must be of type bool, {} given",
                            zend_type(&args[0])
                        ),
                    });
                }
                Some(other) => other.to_bool(),
            };
            return Ok(match (&self.field("label"), strict) {
                (Some(None), false) => self.value_of("term"),
                _ => self.value_of("label"),
            });
        }
        match self.class.getters.iter().find(|(m, _)| *m == method) {
            Some((_, field)) => Ok(self.value_of(field)),
            None => Err(Thrown {
                class: "Error",
                message: format!("Call to undefined method {}::{method}()", self.class.name),
            }),
        }
    }
}
