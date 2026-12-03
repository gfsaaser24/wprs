//! `WordPress\AiClient\Tools\DTO\{FunctionDeclaration, FunctionCall, FunctionResponse, WebSearch}`.
use super::dto::{convert_empty_arrays_to_objects, is_array_shape, validate_from_array_data};
use super::{
    invalid_arg, key, opt_array, req_array, strict_opt_string, strict_string, weak_opt_string,
    weak_string,
};
use crate::requests::Thrown;
use wprs_php::{Key, PhpArray, Value};

fn s(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn list_strings(items: &[&str]) -> Value {
    let mut a = PhpArray::new();
    for (i, &item) in items.iter().enumerate() {
        a.insert(Key::Int(i as i64), s(item));
    }
    Value::Array(a)
}

fn kv(pairs: &[(&str, Value)]) -> PhpArray {
    let mut a = PhpArray::new();
    for (k, v) in pairs {
        a.insert(key(k.as_bytes()), v.clone());
    }
    a
}

// ============================================================================
// FunctionDeclaration
// ============================================================================

#[derive(Clone, Debug)]
pub struct FunctionDeclaration {
    pub name: Vec<u8>,
    pub description: Vec<u8>,
    pub parameters: Option<PhpArray>,
}

impl FunctionDeclaration {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Tools\\DTO\\FunctionDeclaration";

    pub fn new(args: &[Value], strict: bool) -> Result<Self, Thrown> {
        let ctor = format!("{}::__construct", Self::CLASS);
        let a0 = args.first().unwrap_or(&Value::Null);
        let a1 = args.get(1).unwrap_or(&Value::Null);
        let a2 = args.get(2).unwrap_or(&Value::Null);
        let name = if strict {
            strict_string(&ctor, 1, "name", a0)?
        } else {
            weak_string(&ctor, 1, "name", a0)?
        };
        let description = if strict {
            strict_string(&ctor, 2, "description", a1)?
        } else {
            weak_string(&ctor, 2, "description", a1)?
        };
        let parameters = opt_array(&ctor, 3, "parameters", a2)?;
        Ok(Self {
            name,
            description,
            parameters,
        })
    }

    pub fn get_name(&self) -> Value {
        Value::String(self.name.clone())
    }
    pub fn get_description(&self) -> Value {
        Value::String(self.description.clone())
    }
    pub fn get_parameters(&self) -> Value {
        self.parameters.clone().map_or(Value::Null, Value::Array)
    }

    pub fn get_json_schema() -> PhpArray {
        kv(&[
            ("type", s("object")),
            (
                "properties",
                Value::Array(kv(&[
                    (
                        "name",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            ("description", s("The name of the function.")),
                        ])),
                    ),
                    (
                        "description",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            ("description", s("A description of what the function does.")),
                        ])),
                    ),
                    (
                        "parameters",
                        Value::Array(kv(&[
                            ("type", s("object")),
                            (
                                "description",
                                s("The JSON schema for the function parameters."),
                            ),
                            ("additionalProperties", Value::Bool(true)),
                        ])),
                    ),
                ])),
            ),
            ("required", list_strings(&["name", "description"])),
        ])
    }

    pub fn to_array(&self) -> PhpArray {
        let mut data = PhpArray::new();
        data.insert(key(b"name"), Value::String(self.name.clone()));
        data.insert(key(b"description"), Value::String(self.description.clone()));
        if let Some(params) = &self.parameters {
            data.insert(key(b"parameters"), Value::Array(params.clone()));
        }
        data
    }

    pub fn from_array(arg: &Value) -> Result<Self, Thrown> {
        let arr = req_array(&format!("{}::fromArray", Self::CLASS), 1, "array", arg)?;
        validate_from_array_data(Self::CLASS, &arr, &["name", "description"])?;
        let name = arr.get(&key(b"name")).cloned().unwrap_or(Value::Null);
        let desc = arr
            .get(&key(b"description"))
            .cloned()
            .unwrap_or(Value::Null);
        let params = arr.get(&key(b"parameters")).cloned().unwrap_or(Value::Null);
        Self::new(&[name, desc, params], true)
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        let arr = req_array(
            "WordPress\\AiClient\\Common\\AbstractDataTransferObject::isArrayShape",
            1,
            "array",
            arg,
        )?;
        is_array_shape(Self::from_array(&Value::Array(arr)))
    }

    pub fn json_serialize(&self) -> Value {
        convert_empty_arrays_to_objects(Value::Array(self.to_array()), &Self::get_json_schema())
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("description", Value::String(self.description.clone())),
                ("name", Value::String(self.name.clone())),
                (
                    "parameters",
                    self.parameters.clone().map_or(Value::Null, Value::Array),
                ),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != Self::CLASS {
            return None;
        }
        let Value::String(name) = properties.get(&key(b"name"))? else {
            return None;
        };
        let Value::String(description) = properties.get(&key(b"description"))? else {
            return None;
        };
        let parameters = match properties.get(&key(b"parameters")) {
            Some(Value::Array(a)) => Some(a.clone()),
            _ => None,
        };
        Some(Self {
            name: name.clone(),
            description: description.clone(),
            parameters,
        })
    }
}

// ============================================================================
// FunctionCall
// ============================================================================

#[derive(Clone, Debug)]
pub struct FunctionCall {
    pub id: Option<Vec<u8>>,
    pub name: Option<Vec<u8>>,
    pub args: Value,
}

impl FunctionCall {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Tools\\DTO\\FunctionCall";

    pub fn new(args: &[Value], strict: bool) -> Result<Self, Thrown> {
        let ctor = format!("{}::__construct", Self::CLASS);
        let a0 = args.first().unwrap_or(&Value::Null);
        let a1 = args.get(1).unwrap_or(&Value::Null);
        let a2 = args.get(2).cloned().unwrap_or(Value::Null);
        let id = if strict {
            strict_opt_string(&ctor, 1, "id", a0)?
        } else {
            weak_opt_string(&ctor, 1, "id", a0)?
        };
        let name = if strict {
            strict_opt_string(&ctor, 2, "name", a1)?
        } else {
            weak_opt_string(&ctor, 2, "name", a1)?
        };
        if id.is_none() && name.is_none() {
            return Err(invalid_arg("At least one of id or name must be provided."));
        }
        Ok(Self { id, name, args: a2 })
    }

    pub fn get_id(&self) -> Value {
        self.id.clone().map_or(Value::Null, Value::String)
    }
    pub fn get_name(&self) -> Value {
        self.name.clone().map_or(Value::Null, Value::String)
    }
    pub fn get_args(&self) -> Value {
        self.args.clone()
    }

    pub fn get_json_schema() -> PhpArray {
        let mut any_of = PhpArray::new();
        any_of.insert(
            Key::Int(0),
            Value::Array(kv(&[("required", list_strings(&["id"]))])),
        );
        any_of.insert(
            Key::Int(1),
            Value::Array(kv(&[("required", list_strings(&["name"]))])),
        );
        kv(&[
            ("type", s("object")),
            (
                "properties",
                Value::Array(kv(&[
                    (
                        "id",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            (
                                "description",
                                s("Unique identifier for this function call."),
                            ),
                        ])),
                    ),
                    (
                        "name",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            ("description", s("The name of the function to call.")),
                        ])),
                    ),
                    (
                        "args",
                        Value::Array(kv(&[
                            (
                                "type",
                                list_strings(&[
                                    "string", "number", "boolean", "object", "array", "null",
                                ]),
                            ),
                            ("description", s("The arguments to pass to the function.")),
                        ])),
                    ),
                ])),
            ),
            ("anyOf", Value::Array(any_of)),
        ])
    }

    pub fn to_array(&self) -> PhpArray {
        let mut data = PhpArray::new();
        if let Some(id) = &self.id {
            data.insert(key(b"id"), Value::String(id.clone()));
        }
        if let Some(name) = &self.name {
            data.insert(key(b"name"), Value::String(name.clone()));
        }
        if !matches!(self.args, Value::Null) {
            data.insert(key(b"args"), self.args.clone());
        }
        data
    }

    pub fn from_array(arg: &Value) -> Result<Self, Thrown> {
        let arr = req_array(&format!("{}::fromArray", Self::CLASS), 1, "array", arg)?;
        let id = arr.get(&key(b"id")).cloned().unwrap_or(Value::Null);
        let name = arr.get(&key(b"name")).cloned().unwrap_or(Value::Null);
        let args = arr.get(&key(b"args")).cloned().unwrap_or(Value::Null);
        Self::new(&[id, name, args], true)
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        let arr = req_array(
            "WordPress\\AiClient\\Common\\AbstractDataTransferObject::isArrayShape",
            1,
            "array",
            arg,
        )?;
        is_array_shape(Self::from_array(&Value::Array(arr)))
    }

    pub fn json_serialize(&self) -> Value {
        convert_empty_arrays_to_objects(Value::Array(self.to_array()), &Self::get_json_schema())
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("args", self.args.clone()),
                ("id", self.id.clone().map_or(Value::Null, Value::String)),
                ("name", self.name.clone().map_or(Value::Null, Value::String)),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != Self::CLASS {
            return None;
        }
        let id = match properties.get(&key(b"id")) {
            Some(Value::String(b)) => Some(b.clone()),
            _ => None,
        };
        let name = match properties.get(&key(b"name")) {
            Some(Value::String(b)) => Some(b.clone()),
            _ => None,
        };
        let args = properties
            .get(&key(b"args"))
            .cloned()
            .unwrap_or(Value::Null);
        Some(Self { id, name, args })
    }
}

// ============================================================================
// FunctionResponse
// ============================================================================

#[derive(Clone, Debug)]
pub struct FunctionResponse {
    pub id: Option<Vec<u8>>,
    pub name: Option<Vec<u8>>,
    pub response: Value,
}

impl FunctionResponse {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Tools\\DTO\\FunctionResponse";

    pub fn new(args: &[Value], strict: bool) -> Result<Self, Thrown> {
        let ctor = format!("{}::__construct", Self::CLASS);
        let a0 = args.first().unwrap_or(&Value::Null);
        let a1 = args.get(1).unwrap_or(&Value::Null);
        let a2 = args.get(2).cloned().unwrap_or(Value::Null);
        let id = if strict {
            strict_opt_string(&ctor, 1, "id", a0)?
        } else {
            weak_opt_string(&ctor, 1, "id", a0)?
        };
        let name = if strict {
            strict_opt_string(&ctor, 2, "name", a1)?
        } else {
            weak_opt_string(&ctor, 2, "name", a1)?
        };
        if id.is_none() && name.is_none() {
            return Err(invalid_arg("At least one of id or name must be provided."));
        }
        Ok(Self {
            id,
            name,
            response: a2,
        })
    }

    pub fn get_id(&self) -> Value {
        self.id.clone().map_or(Value::Null, Value::String)
    }
    pub fn get_name(&self) -> Value {
        self.name.clone().map_or(Value::Null, Value::String)
    }
    pub fn get_response(&self) -> Value {
        self.response.clone()
    }

    pub fn get_json_schema() -> PhpArray {
        let mut any_of = PhpArray::new();
        any_of.insert(
            Key::Int(0),
            Value::Array(kv(&[("required", list_strings(&["response", "id"]))])),
        );
        any_of.insert(
            Key::Int(1),
            Value::Array(kv(&[("required", list_strings(&["response", "name"]))])),
        );
        kv(&[
            ("type", s("object")),
            (
                "properties",
                Value::Array(kv(&[
                    (
                        "id",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            (
                                "description",
                                s("The ID of the function call this is responding to."),
                            ),
                        ])),
                    ),
                    (
                        "name",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            (
                                "description",
                                s("The name of the function that was called."),
                            ),
                        ])),
                    ),
                    (
                        "response",
                        Value::Array(kv(&[
                            (
                                "type",
                                list_strings(&[
                                    "string", "number", "boolean", "object", "array", "null",
                                ]),
                            ),
                            ("description", s("The response data from the function.")),
                        ])),
                    ),
                ])),
            ),
            ("anyOf", Value::Array(any_of)),
        ])
    }

    pub fn to_array(&self) -> PhpArray {
        let mut data = PhpArray::new();
        if let Some(id) = &self.id {
            data.insert(key(b"id"), Value::String(id.clone()));
        }
        if let Some(name) = &self.name {
            data.insert(key(b"name"), Value::String(name.clone()));
        }
        data.insert(key(b"response"), self.response.clone());
        data
    }

    pub fn from_array(arg: &Value) -> Result<Self, Thrown> {
        let arr = req_array(&format!("{}::fromArray", Self::CLASS), 1, "array", arg)?;
        validate_from_array_data(Self::CLASS, &arr, &["response"])?;
        let id = arr.get(&key(b"id")).cloned().unwrap_or(Value::Null);
        let name = arr.get(&key(b"name")).cloned().unwrap_or(Value::Null);
        let resp = arr.get(&key(b"response")).cloned().unwrap_or(Value::Null);
        Self::new(&[id, name, resp], true)
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        let arr = req_array(
            "WordPress\\AiClient\\Common\\AbstractDataTransferObject::isArrayShape",
            1,
            "array",
            arg,
        )?;
        is_array_shape(Self::from_array(&Value::Array(arr)))
    }

    pub fn json_serialize(&self) -> Value {
        convert_empty_arrays_to_objects(Value::Array(self.to_array()), &Self::get_json_schema())
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("id", self.id.clone().map_or(Value::Null, Value::String)),
                ("name", self.name.clone().map_or(Value::Null, Value::String)),
                ("response", self.response.clone()),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != Self::CLASS {
            return None;
        }
        let id = match properties.get(&key(b"id")) {
            Some(Value::String(b)) => Some(b.clone()),
            _ => None,
        };
        let name = match properties.get(&key(b"name")) {
            Some(Value::String(b)) => Some(b.clone()),
            _ => None,
        };
        let response = properties
            .get(&key(b"response"))
            .cloned()
            .unwrap_or(Value::Null);
        Some(Self { id, name, response })
    }
}

// ============================================================================
// WebSearch
// ============================================================================

#[derive(Clone, Debug)]
pub struct WebSearch {
    pub allowed_domains: PhpArray,
    pub disallowed_domains: PhpArray,
}

impl WebSearch {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Tools\\DTO\\WebSearch";

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let ctor = format!("{}::__construct", Self::CLASS);
        let allowed = match args.first() {
            None => PhpArray::new(),
            Some(v) => req_array(&ctor, 1, "allowedDomains", v)?,
        };
        let disallowed = match args.get(1) {
            None => PhpArray::new(),
            Some(v) => req_array(&ctor, 2, "disallowedDomains", v)?,
        };
        Ok(Self {
            allowed_domains: allowed,
            disallowed_domains: disallowed,
        })
    }

    pub fn get_allowed_domains(&self) -> Value {
        Value::Array(self.allowed_domains.clone())
    }
    pub fn get_disallowed_domains(&self) -> Value {
        Value::Array(self.disallowed_domains.clone())
    }

    pub fn get_json_schema() -> PhpArray {
        kv(&[
            ("type", s("object")),
            (
                "properties",
                Value::Array(kv(&[
                    (
                        "allowedDomains",
                        Value::Array(kv(&[
                            ("type", s("array")),
                            ("items", Value::Array(kv(&[("type", s("string"))]))),
                            (
                                "description",
                                s("List of domains that are allowed for web search."),
                            ),
                        ])),
                    ),
                    (
                        "disallowedDomains",
                        Value::Array(kv(&[
                            ("type", s("array")),
                            ("items", Value::Array(kv(&[("type", s("string"))]))),
                            (
                                "description",
                                s("List of domains that are disallowed for web search."),
                            ),
                        ])),
                    ),
                ])),
            ),
            ("required", Value::Array(PhpArray::new())),
        ])
    }

    pub fn to_array(&self) -> PhpArray {
        let mut data = PhpArray::new();
        data.insert(
            key(b"allowedDomains"),
            Value::Array(self.allowed_domains.clone()),
        );
        data.insert(
            key(b"disallowedDomains"),
            Value::Array(self.disallowed_domains.clone()),
        );
        data
    }

    pub fn from_array(arg: &Value) -> Result<Self, Thrown> {
        let arr = req_array(&format!("{}::fromArray", Self::CLASS), 1, "array", arg)?;
        let allowed = arr
            .get(&key(b"allowedDomains"))
            .cloned()
            .unwrap_or_else(|| Value::Array(PhpArray::new()));
        let disallowed = arr
            .get(&key(b"disallowedDomains"))
            .cloned()
            .unwrap_or_else(|| Value::Array(PhpArray::new()));
        Self::new(&[allowed, disallowed])
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        let arr = req_array(
            "WordPress\\AiClient\\Common\\AbstractDataTransferObject::isArrayShape",
            1,
            "array",
            arg,
        )?;
        is_array_shape(Self::from_array(&Value::Array(arr)))
    }

    pub fn json_serialize(&self) -> Value {
        convert_empty_arrays_to_objects(Value::Array(self.to_array()), &Self::get_json_schema())
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("allowedDomains", Value::Array(self.allowed_domains.clone())),
                (
                    "disallowedDomains",
                    Value::Array(self.disallowed_domains.clone()),
                ),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != Self::CLASS {
            return None;
        }
        let Value::Array(allowed_domains) = properties.get(&key(b"allowedDomains"))? else {
            return None;
        };
        let Value::Array(disallowed_domains) = properties.get(&key(b"disallowedDomains"))? else {
            return None;
        };
        Some(Self {
            allowed_domains: allowed_domains.clone(),
            disallowed_domains: disallowed_domains.clone(),
        })
    }
}
