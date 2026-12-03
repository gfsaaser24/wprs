//! `RequiredOption`, `SupportedOption`, `ModelMetadata`, `ProviderMetadata`,
//! `ProviderModelsMetadata` and `TokenUsage`.
//!
//! Library-internal calls run under `declare(strict_types=1)`; closures handed to
//! `array_map()` are called by the engine in weak mode.
use super::dto::{is_array_shape, validate_from_array_data};
use super::enums::{EnumInstance, enum_def};
use super::model_config::{strict_int, weak_int};
use super::obj::*;
use super::{invalid_arg, key, req_array, strict_opt_string, strict_string, type_error};
use super::{weak_opt_string, weak_string};
use crate::requests::Thrown;
use wprs_php::{Key, PhpArray, Value};

const OPTION_ENUM: &str = "WordPress\\AiClient\\Providers\\Models\\Enums\\OptionEnum";
const CAPABILITY_ENUM: &str = "WordPress\\AiClient\\Providers\\Models\\Enums\\CapabilityEnum";
const PROVIDER_TYPE_ENUM: &str = "WordPress\\AiClient\\Providers\\Enums\\ProviderTypeEnum";
const AUTH_METHOD_ENUM: &str =
    "WordPress\\AiClient\\Providers\\Http\\Enums\\RequestAuthenticationMethod";
const ABSTRACT_ENUM: &str = "WordPress\\AiClient\\Common\\AbstractEnum";

pub(crate) fn clone_php_value(v: &Value) -> Result<Value, Thrown> {
    let Value::Object { class, .. } = v else {
        return Err(Thrown {
            class: "Error",
            message: "__clone method called on non-object".to_owned(),
        });
    };
    match class.as_str() {
        ModelMetadata::CLASS => match ModelMetadata::from_value(v) {
            Some(o) => o.clone_php().map(|c| c.to_value()),
            None => Ok(v.clone()),
        },
        ProviderModelsMetadata::CLASS => match ProviderModelsMetadata::from_value(v) {
            Some(o) => o.clone_php().map(|c| c.to_value()),
            None => Ok(v.clone()),
        },
        super::messages::Message::CLASS
        | super::messages::Message::MODEL_CLASS
        | super::messages::Message::USER_CLASS => match super::messages::Message::from_value(v) {
            Some(o) => o.clone_php().map(|c| c.to_value()),
            None => Ok(v.clone()),
        },
        super::messages::Candidate::CLASS => match super::messages::Candidate::from_value(v) {
            Some(o) => o.clone_php().map(|c| c.to_value()),
            None => Ok(v.clone()),
        },
        super::results::GenerativeAiResult::CLASS => {
            match super::results::GenerativeAiResult::from_value(v) {
                Some(o) => o.clone_php().map(|c| c.to_value()),
                None => Ok(v.clone()),
            }
        }
        super::results::GenerativeAiOperation::CLASS => {
            match super::results::GenerativeAiOperation::from_value(v) {
                Some(o) => o.clone_php().map(|c| c.to_value()),
                None => Ok(v.clone()),
            }
        }
        super::requirements::MessageBuilder::CLASS => {
            match super::requirements::MessageBuilder::from_value(v) {
                Some(o) => o.clone_php().map(|c| c.to_value()),
                None => Ok(v.clone()),
            }
        }
        super::requirements::BeforeGenerateResultEvent::CLASS => {
            match super::requirements::BeforeGenerateResultEvent::from_value(v) {
                Some(o) => o.clone_php().map(|c| c.to_value()),
                None => Ok(v.clone()),
            }
        }
        super::requirements::AfterGenerateResultEvent::CLASS => {
            match super::requirements::AfterGenerateResultEvent::from_value(v) {
                Some(o) => o.clone_php().map(|c| c.to_value()),
                None => Ok(v.clone()),
            }
        }
        _ => Ok(v.clone()),
    }
}

fn text(strict: bool, f: &str, pos: usize, name: &str, v: &Value) -> Result<Vec<u8>, Thrown> {
    if strict {
        strict_string(f, pos, name, v)
    } else {
        weak_string(f, pos, name, v)
    }
}

fn opt_text(
    strict: bool,
    f: &str,
    pos: usize,
    name: &str,
    v: &Value,
) -> Result<Option<Vec<u8>>, Thrown> {
    if strict {
        strict_opt_string(f, pos, name, v)
    } else {
        weak_opt_string(f, pos, name, v)
    }
}

/// `SomeEnum::from( $value )` called from library code (strict types).
fn enum_from_strict(class: &str, value: &Value) -> Result<EnumInstance, Thrown> {
    if !matches!(value, Value::String(_)) {
        return Err(type_error(
            &format!("{ABSTRACT_ENUM}::from"),
            1,
            "value",
            "string",
            value,
        ));
    }
    EnumInstance::from(enum_def(class).expect("enum class"), value)
}

/// `SomeEnum::from( $value )` called by `array_map()` closures (weak string coercion).
pub(crate) fn enum_from_closure(
    class: &str,
    closure_class: &str,
    arg: &str,
    value: &Value,
) -> Result<EnumInstance, Thrown> {
    let v = match value {
        Value::Null | Value::Array(_) | Value::Object { .. } => {
            return Err(closure_type_error(closure_class, arg, "string", value));
        }
        other => Value::String(other.to_string_bytes()),
    };
    EnumInstance::from(enum_def(class).expect("enum class"), &v)
}

fn array_param(f: &str, pos: usize, name: &str, v: &Value) -> Result<PhpArray, Thrown> {
    req_array(f, pos, name, v)
}

fn shape_array(arg: &Value) -> Result<PhpArray, Thrown> {
    req_array(
        "WordPress\\AiClient\\Common\\AbstractDataTransferObject::isArrayShape",
        1,
        "array",
        arg,
    )
}

// ============================================================================
// RequiredOption
// ============================================================================

#[derive(Clone, Debug)]
pub struct RequiredOption {
    pub name: EnumInstance,
    pub value: Value,
}

impl RequiredOption {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Providers\\Models\\DTO\\RequiredOption";

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let name = enum_arg(
            &f,
            1,
            "name",
            OPTION_ENUM,
            false,
            args.first().unwrap_or(&null),
        )?
        .expect("not nullable");
        Ok(Self {
            name,
            value: args.get(1).cloned().unwrap_or(Value::Null),
        })
    }

    pub fn get_name(&self) -> Value {
        self.name.to_value()
    }

    pub fn get_value(&self) -> Value {
        self.value.clone()
    }

    pub fn to_array(&self) -> PhpArray {
        kv(&[
            ("name", Value::String(self.name.value.clone())),
            ("value", self.value.clone()),
        ])
    }

    pub fn from_array_value(arg: &Value) -> Result<Self, Thrown> {
        let f = format!("{}::fromArray", Self::CLASS);
        Self::from_array(&array_param(&f, 1, "array", arg)?)
    }

    pub fn from_array(array: &PhpArray) -> Result<Self, Thrown> {
        validate_from_array_data(Self::CLASS, array, &["name", "value"])?;
        let name = enum_from_strict(OPTION_ENUM, get(array, "name").unwrap_or(&Value::Null))?;
        Self::new(&[
            name.to_value(),
            get(array, "value").cloned().unwrap_or(Value::Null),
        ])
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        is_array_shape(Self::from_array(&shape_array(arg)?))
    }

    pub fn get_json_schema() -> PhpArray {
        let mut sch = schema(
            r#"{"type":"object","properties":{"name":{"type":"string","enum":[],"description":"The option name."},"value":{"oneOf":[{"type":"string"},{"type":"number"},{"type":"boolean"},{"type":"null"},{"type":"array"},{"type":"object"}],"description":"The value that the model must support for this option."}},"required":["name","value"]}"#,
        );
        set_option_enum(&mut sch, &["properties", "name"]);
        sch
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("name", self.name.to_value()),
                ("value", self.value.clone()),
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
        Some(Self {
            name: EnumInstance::from_value(get(properties, "name")?)?,
            value: get(properties, "value")?.clone(),
        })
    }
}

/// Replaces `enum` at the given path with `OptionEnum::getValues()`.
fn set_option_enum(sch: &mut PhpArray, path: &[&str]) {
    set_enum_values(sch, path, OPTION_ENUM);
}

fn set_enum_values(sch: &mut PhpArray, path: &[&str], class: &str) {
    let def = enum_def(class).expect("enum class");
    let values = Value::Array(EnumInstance::get_values(def));
    set_at(sch, path, "enum", values);
}

fn set_at(sch: &mut PhpArray, path: &[&str], leaf: &str, value: Value) {
    match path.split_first() {
        None => sch.insert(key(leaf.as_bytes()), value),
        Some((head, rest)) => {
            if let Some(Value::Array(inner)) = sch.get(&key(head.as_bytes())).cloned() {
                let mut inner = inner;
                set_at(&mut inner, rest, leaf, value);
                sch.insert(key(head.as_bytes()), Value::Array(inner));
            }
        }
    }
}

// ============================================================================
// SupportedOption
// ============================================================================

#[derive(Clone, Debug)]
pub struct SupportedOption {
    pub name: EnumInstance,
    pub supported_values: Option<PhpArray>,
}

impl SupportedOption {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Providers\\Models\\DTO\\SupportedOption";

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let name = enum_arg(
            &f,
            1,
            "name",
            OPTION_ENUM,
            false,
            args.first().unwrap_or(&null),
        )?
        .expect("not nullable");
        let supported_values = match args.get(1).unwrap_or(&null) {
            Value::Null => None,
            Value::Array(a) => Some(a.clone()),
            other => return Err(type_error(&f, 2, "supportedValues", "?array", other)),
        };
        if let Some(values) = &supported_values
            && !array_is_list(values)
        {
            return Err(invalid_arg("Supported values must be a list array."));
        }
        Ok(Self {
            name,
            supported_values,
        })
    }

    pub fn get_name(&self) -> Value {
        self.name.to_value()
    }

    /// `isSupportedValue( $value )`.
    pub fn is_supported_value(&self, value: &Value) -> Result<bool, Thrown> {
        let Some(supported) = &self.supported_values else {
            return Ok(true);
        };
        if let Value::Array(items) = value {
            let normalized_value = Self::normalize_array_for_comparison(items);
            for (_, sv) in supported.iter() {
                let Value::Array(sa) = sv else {
                    continue;
                };
                if php_identical(
                    &Value::Array(normalized_value.clone()),
                    &Value::Array(Self::normalize_array_for_comparison(sa)),
                ) {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        let normalized_value = Self::normalize_value(value);
        for (_, sv) in supported.iter() {
            if php_identical(&Self::normalize_value(sv), &normalized_value) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn is_supported_value_method(&self, args: &[Value]) -> Result<bool, Thrown> {
        self.is_supported_value(args.first().unwrap_or(&Value::Null))
    }

    /// The private static `normalizeValue( $value )`.
    pub fn normalize_value(value: &Value) -> Value {
        match EnumInstance::from_value(value) {
            Some(e) => Value::String(e.value),
            None => value.clone(),
        }
    }

    /// The private static `normalizeArrayForComparison( array $items ): array`.
    pub fn normalize_array_for_comparison(items: &PhpArray) -> PhpArray {
        let mut mapped = PhpArray::new();
        for (k, v) in items.iter() {
            mapped.insert(k.clone(), Self::normalize_value(v));
        }
        php_sort(&mapped)
    }

    pub fn normalize_array_method(arg: &Value) -> Result<PhpArray, Thrown> {
        let f = format!("{}::normalizeArrayForComparison", Self::CLASS);
        Ok(Self::normalize_array_for_comparison(&array_param(
            &f, 1, "items", arg,
        )?))
    }

    pub fn get_supported_values(&self) -> Value {
        self.supported_values
            .clone()
            .map_or(Value::Null, Value::Array)
    }

    pub fn to_array(&self) -> PhpArray {
        let mut data = kv(&[("name", Value::String(self.name.value.clone()))]);
        if let Some(values) = &self.supported_values {
            data.insert(key(b"supportedValues"), Value::Array(values.clone()));
        }
        data
    }

    pub fn from_array_value(arg: &Value) -> Result<Self, Thrown> {
        let f = format!("{}::fromArray", Self::CLASS);
        Self::from_array(&array_param(&f, 1, "array", arg)?)
    }

    pub fn from_array(array: &PhpArray) -> Result<Self, Thrown> {
        validate_from_array_data(Self::CLASS, array, &["name"])?;
        let name = enum_from_strict(OPTION_ENUM, get(array, "name").unwrap_or(&Value::Null))?;
        Self::new(&[
            name.to_value(),
            get_set(array, "supportedValues")
                .cloned()
                .unwrap_or(Value::Null),
        ])
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        is_array_shape(Self::from_array(&shape_array(arg)?))
    }

    pub fn get_json_schema() -> PhpArray {
        let mut sch = schema(
            r#"{"type":"object","properties":{"name":{"type":"string","enum":[],"description":"The option name."},"supportedValues":{"type":"array","items":{"oneOf":[{"type":"string"},{"type":"number"},{"type":"boolean"},{"type":"null"},{"type":"array"},{"type":"object"}]},"description":"The supported values for this option."}},"required":["name"]}"#,
        );
        set_option_enum(&mut sch, &["properties", "name"]);
        sch
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("name", self.name.to_value()),
                ("supportedValues", self.get_supported_values()),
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
        Some(Self {
            name: EnumInstance::from_value(get(properties, "name")?)?,
            supported_values: match get(properties, "supportedValues")? {
                Value::Array(a) => Some(a.clone()),
                _ => None,
            },
        })
    }
}

// ============================================================================
// ModelMetadata
// ============================================================================

#[derive(Clone, Debug)]
pub struct ModelMetadata {
    pub id: Vec<u8>,
    pub name: Vec<u8>,
    pub supported_capabilities: PhpArray,
    pub supported_options: PhpArray,
}

impl ModelMetadata {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Providers\\Models\\DTO\\ModelMetadata";

    pub fn new(args: &[Value], strict: bool) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let a = |i: usize| args.get(i).unwrap_or(&null);
        let id = text(strict, &f, 1, "id", a(0))?;
        let name = text(strict, &f, 2, "name", a(1))?;
        let caps = array_param(&f, 3, "supportedCapabilities", a(2))?;
        let opts = array_param(&f, 4, "supportedOptions", a(3))?;
        if !array_is_list(&caps) {
            return Err(invalid_arg("Supported capabilities must be a list array."));
        }
        if !array_is_list(&opts) {
            return Err(invalid_arg("Supported options must be a list array."));
        }
        Ok(Self {
            id,
            name,
            supported_capabilities: caps,
            supported_options: opts,
        })
    }

    pub fn get_id(&self) -> Vec<u8> {
        self.id.clone()
    }

    pub fn get_name(&self) -> Vec<u8> {
        self.name.clone()
    }

    pub fn get_supported_capabilities(&self) -> Value {
        Value::Array(self.supported_capabilities.clone())
    }

    pub fn get_supported_options(&self) -> Value {
        Value::Array(self.supported_options.clone())
    }

    pub fn clone_php(&self) -> Result<Self, Thrown> {
        let mut cloned = Vec::new();
        for (_, v) in self.supported_options.iter() {
            cloned.push(clone_php_value(v)?);
        }
        Ok(Self {
            id: self.id.clone(),
            name: self.name.clone(),
            supported_capabilities: self.supported_capabilities.clone(),
            supported_options: list(cloned),
        })
    }

    pub fn to_array(&self) -> Result<PhpArray, Thrown> {
        let mut caps = PhpArray::new();
        for (k, v) in self.supported_capabilities.iter() {
            let e = enum_arg(
                &format!("{}::{}\\{{closure}}", Self::CLASS, ns_of(Self::CLASS)),
                1,
                "capability",
                CAPABILITY_ENUM,
                false,
                v,
            )?
            .expect("not nullable");
            caps.insert(k.clone(), Value::String(e.value));
        }
        let mut opts = PhpArray::new();
        for (k, v) in self.supported_options.iter() {
            let f = format!("{}::{}\\{{closure}}", Self::CLASS, ns_of(Self::CLASS));
            object_arg(&f, 1, "option", SupportedOption::CLASS, false, v)?;
            let o = SupportedOption::from_value(v)
                .ok_or_else(|| type_error(&f, 1, "option", SupportedOption::CLASS, v))?;
            opts.insert(k.clone(), Value::Array(o.to_array()));
        }
        Ok(kv(&[
            ("id", Value::String(self.id.clone())),
            ("name", Value::String(self.name.clone())),
            ("supportedCapabilities", Value::Array(caps)),
            ("supportedOptions", Value::Array(opts)),
        ]))
    }

    pub fn from_array_value(arg: &Value) -> Result<Self, Thrown> {
        let f = format!("{}::fromArray", Self::CLASS);
        Self::from_array(&array_param(&f, 1, "array", arg)?)
    }

    pub fn from_array(array: &PhpArray) -> Result<Self, Thrown> {
        validate_from_array_data(
            Self::CLASS,
            array,
            &["id", "name", "supportedCapabilities", "supportedOptions"],
        )?;
        let caps_in = array_map_input(get(array, "supportedCapabilities").unwrap_or(&Value::Null))?;
        let mut caps = PhpArray::new();
        for (k, v) in caps_in.iter() {
            let e = enum_from_closure(CAPABILITY_ENUM, Self::CLASS, "capability", v)?;
            caps.insert(k.clone(), e.to_value());
        }
        let opts_in = array_map_input(get(array, "supportedOptions").unwrap_or(&Value::Null))?;
        let mut opts = PhpArray::new();
        for (k, v) in opts_in.iter() {
            let Value::Array(data) = v else {
                return Err(closure_type_error(Self::CLASS, "optionData", "array", v));
            };
            opts.insert(k.clone(), SupportedOption::from_array(data)?.to_value());
        }
        Self::new(
            &[
                get(array, "id").cloned().unwrap_or(Value::Null),
                get(array, "name").cloned().unwrap_or(Value::Null),
                Value::Array(caps),
                Value::Array(opts),
            ],
            true,
        )
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        is_array_shape(Self::from_array(&shape_array(arg)?))
    }

    pub fn get_json_schema() -> PhpArray {
        let mut sch = schema(
            r#"{"type":"object","properties":{"id":{"type":"string","description":"The model's unique identifier."},"name":{"type":"string","description":"The model's display name."},"supportedCapabilities":{"type":"array","items":{"type":"string","enum":[]},"description":"The model's supported capabilities."},"supportedOptions":{"type":"array","items":null,"description":"The model's supported configuration options."}},"required":["id","name","supportedCapabilities","supportedOptions"]}"#,
        );
        set_enum_values(
            &mut sch,
            &["properties", "supportedCapabilities", "items"],
            CAPABILITY_ENUM,
        );
        set_at(
            &mut sch,
            &["properties", "supportedOptions"],
            "items",
            Value::Array(SupportedOption::get_json_schema()),
        );
        sch
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("id", Value::String(self.id.clone())),
                ("name", Value::String(self.name.clone())),
                (
                    "supportedCapabilities",
                    Value::Array(self.supported_capabilities.clone()),
                ),
                (
                    "supportedOptions",
                    Value::Array(self.supported_options.clone()),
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
        let arr = |n: &str| match get(properties, n) {
            Some(Value::Array(a)) => Some(a.clone()),
            _ => None,
        };
        let bytes = |n: &str| match get(properties, n) {
            Some(Value::String(b)) => Some(b.clone()),
            _ => None,
        };
        Some(Self {
            id: bytes("id")?,
            name: bytes("name")?,
            supported_capabilities: arr("supportedCapabilities")?,
            supported_options: arr("supportedOptions")?,
        })
    }
}

fn ns_of(class: &str) -> &str {
    class.rsplit_once('\\').map_or("", |(n, _)| n)
}

// ============================================================================
// ProviderMetadata
// ============================================================================

#[derive(Clone, Debug)]
pub struct ProviderMetadata {
    pub id: Vec<u8>,
    pub name: Vec<u8>,
    pub description: Option<Vec<u8>>,
    pub provider_type: EnumInstance,
    pub credentials_url: Option<Vec<u8>>,
    pub authentication_method: Option<EnumInstance>,
    pub logo_path: Option<Vec<u8>>,
}

fn provider_id_valid(id: &[u8]) -> bool {
    // preg_match( '/^[a-z0-9\-_]+$/' ): `$` also matches before a final newline.
    let body = id.strip_suffix(b"\n").unwrap_or(id);
    !body.is_empty()
        && body
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-' || *b == b'_')
}

impl ProviderMetadata {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Providers\\DTO\\ProviderMetadata";

    pub fn new(args: &[Value], strict: bool) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let a = |i: usize| args.get(i).unwrap_or(&null);
        let id = text(strict, &f, 1, "id", a(0))?;
        let name = text(strict, &f, 2, "name", a(1))?;
        let provider_type =
            enum_arg(&f, 3, "type", PROVIDER_TYPE_ENUM, false, a(2))?.expect("not nullable");
        let credentials_url = opt_text(strict, &f, 4, "credentialsUrl", a(3))?;
        let authentication_method =
            enum_arg(&f, 5, "authenticationMethod", AUTH_METHOD_ENUM, true, a(4))?;
        let description = opt_text(strict, &f, 6, "description", a(5))?;
        let logo_path = opt_text(strict, &f, 7, "logoPath", a(6))?;
        if !provider_id_valid(&id) {
            return Err(invalid_arg(format!(
                "Invalid provider ID \"{}\". Only lowercase alphanumeric characters, hyphens, and underscores are allowed.",
                String::from_utf8_lossy(&id)
            )));
        }
        Ok(Self {
            id,
            name,
            description,
            provider_type,
            credentials_url,
            authentication_method,
            logo_path,
        })
    }

    pub fn get_id(&self) -> Vec<u8> {
        self.id.clone()
    }

    pub fn get_name(&self) -> Vec<u8> {
        self.name.clone()
    }

    pub fn get_description(&self) -> Value {
        self.description.clone().map_or(Value::Null, Value::String)
    }

    pub fn get_type(&self) -> Value {
        self.provider_type.to_value()
    }

    pub fn get_credentials_url(&self) -> Value {
        self.credentials_url
            .clone()
            .map_or(Value::Null, Value::String)
    }

    pub fn get_authentication_method(&self) -> Value {
        self.authentication_method
            .as_ref()
            .map_or(Value::Null, EnumInstance::to_value)
    }

    pub fn get_logo_path(&self) -> Value {
        self.logo_path.clone().map_or(Value::Null, Value::String)
    }

    pub fn to_array(&self) -> PhpArray {
        kv(&[
            ("id", Value::String(self.id.clone())),
            ("name", Value::String(self.name.clone())),
            ("description", self.get_description()),
            ("type", Value::String(self.provider_type.value.clone())),
            ("credentialsUrl", self.get_credentials_url()),
            (
                "authenticationMethod",
                self.authentication_method
                    .as_ref()
                    .map_or(Value::Null, |m| Value::String(m.value.clone())),
            ),
            ("logoPath", self.get_logo_path()),
        ])
    }

    pub fn from_array_value(arg: &Value) -> Result<Self, Thrown> {
        let f = format!("{}::fromArray", Self::CLASS);
        Self::from_array(&array_param(&f, 1, "array", arg)?)
    }

    pub fn from_array(array: &PhpArray) -> Result<Self, Thrown> {
        validate_from_array_data(Self::CLASS, array, &["id", "name", "type"])?;
        let null = Value::Null;
        let ty = enum_from_strict(PROVIDER_TYPE_ENUM, get(array, "type").unwrap_or(&null))?;
        let auth = match get_set(array, "authenticationMethod") {
            Some(v) => enum_from_strict(AUTH_METHOD_ENUM, v)?.to_value(),
            None => Value::Null,
        };
        let opt = |n: &str| get_set(array, n).cloned().unwrap_or(Value::Null);
        Self::new(
            &[
                get(array, "id").cloned().unwrap_or(Value::Null),
                get(array, "name").cloned().unwrap_or(Value::Null),
                ty.to_value(),
                opt("credentialsUrl"),
                auth,
                opt("description"),
                opt("logoPath"),
            ],
            true,
        )
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        is_array_shape(Self::from_array(&shape_array(arg)?))
    }

    pub fn get_json_schema() -> PhpArray {
        let mut sch = schema(
            r#"{"type":"object","properties":{"id":{"type":"string","description":"The provider's unique identifier."},"name":{"type":"string","description":"The provider's display name."},"description":{"type":"string","description":"The provider's description."},"type":{"type":"string","enum":[],"description":"The provider type (cloud, server, or client)."},"credentialsUrl":{"type":"string","description":"The URL where users can get credentials."},"authenticationMethod":{"type":["string","null"],"enum":[],"description":"The authentication method."},"logoPath":{"type":"string","description":"The full path to the provider's logo image file."}},"required":["id","name","type"]}"#,
        );
        set_enum_values(&mut sch, &["properties", "type"], PROVIDER_TYPE_ENUM);
        let mut values = EnumInstance::get_values(enum_def(AUTH_METHOD_ENUM).expect("enum"));
        let next = values.iter().count() as i64;
        values.insert(Key::Int(next), Value::Null);
        set_at(
            &mut sch,
            &["properties", "authenticationMethod"],
            "enum",
            Value::Array(values),
        );
        sch
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("id", Value::String(self.id.clone())),
                ("name", Value::String(self.name.clone())),
                ("description", self.get_description()),
                ("type", self.provider_type.to_value()),
                ("credentialsUrl", self.get_credentials_url()),
                ("authenticationMethod", self.get_authentication_method()),
                ("logoPath", self.get_logo_path()),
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
        let bytes = |n: &str| match get(properties, n) {
            Some(Value::String(b)) => Some(b.clone()),
            _ => None,
        };
        Some(Self {
            id: bytes("id")?,
            name: bytes("name")?,
            description: bytes("description"),
            provider_type: EnumInstance::from_value(get(properties, "type")?)?,
            credentials_url: bytes("credentialsUrl"),
            authentication_method: get(properties, "authenticationMethod")
                .and_then(EnumInstance::from_value),
            logo_path: bytes("logoPath"),
        })
    }
}

// ============================================================================
// ProviderModelsMetadata
// ============================================================================

#[derive(Clone, Debug)]
pub struct ProviderModelsMetadata {
    pub provider: ProviderMetadata,
    pub models: PhpArray,
}

impl ProviderModelsMetadata {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Providers\\DTO\\ProviderModelsMetadata";

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let pv = args.first().unwrap_or(&null);
        object_arg(&f, 1, "provider", ProviderMetadata::CLASS, false, pv)?;
        let provider = ProviderMetadata::from_value(pv)
            .ok_or_else(|| type_error(&f, 1, "provider", ProviderMetadata::CLASS, pv))?;
        let models = array_param(&f, 2, "models", args.get(1).unwrap_or(&null))?;
        if !array_is_list(&models) {
            return Err(invalid_arg("Models must be a list array."));
        }
        Ok(Self { provider, models })
    }

    pub fn get_provider(&self) -> Value {
        self.provider.to_value()
    }

    pub fn get_models(&self) -> Value {
        Value::Array(self.models.clone())
    }

    pub fn clone_php(&self) -> Result<Self, Thrown> {
        let provider = self.provider.clone();
        let mut cloned = Vec::new();
        for (_, v) in self.models.iter() {
            cloned.push(clone_php_value(v)?);
        }
        Ok(Self {
            provider,
            models: list(cloned),
        })
    }

    pub fn to_array(&self) -> Result<PhpArray, Thrown> {
        let mut models = PhpArray::new();
        for (k, v) in self.models.iter() {
            let f = format!("{}::{}\\{{closure}}", Self::CLASS, ns_of(Self::CLASS));
            object_arg(&f, 1, "model", ModelMetadata::CLASS, false, v)?;
            let m = ModelMetadata::from_value(v)
                .ok_or_else(|| type_error(&f, 1, "model", ModelMetadata::CLASS, v))?;
            models.insert(k.clone(), Value::Array(m.to_array()?));
        }
        Ok(kv(&[
            ("provider", Value::Array(self.provider.to_array())),
            ("models", Value::Array(models)),
        ]))
    }

    pub fn from_array_value(arg: &Value) -> Result<Self, Thrown> {
        let f = format!("{}::fromArray", Self::CLASS);
        Self::from_array(&array_param(&f, 1, "array", arg)?)
    }

    pub fn from_array(array: &PhpArray) -> Result<Self, Thrown> {
        validate_from_array_data(Self::CLASS, array, &["provider", "models"])?;
        let provider =
            ProviderMetadata::from_array_value(get(array, "provider").unwrap_or(&Value::Null))?;
        let models_in = array_map_input(get(array, "models").unwrap_or(&Value::Null))?;
        let mut models = PhpArray::new();
        for (k, v) in models_in.iter() {
            let Value::Array(data) = v else {
                return Err(closure_type_error(Self::CLASS, "modelData", "array", v));
            };
            models.insert(k.clone(), ModelMetadata::from_array(data)?.to_value());
        }
        Self::new(&[provider.to_value(), Value::Array(models)])
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        is_array_shape(Self::from_array(&shape_array(arg)?))
    }

    pub fn get_json_schema() -> PhpArray {
        let mut sch = schema(
            r#"{"type":"object","properties":{"provider":null,"models":{"type":"array","items":null,"description":"The available models for this provider."}},"required":["provider","models"]}"#,
        );
        set_at(
            &mut sch,
            &["properties"],
            "provider",
            Value::Array(ProviderMetadata::get_json_schema()),
        );
        set_at(
            &mut sch,
            &["properties", "models"],
            "items",
            Value::Array(ModelMetadata::get_json_schema()),
        );
        sch
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("provider", self.provider.to_value()),
                ("models", Value::Array(self.models.clone())),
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
        Some(Self {
            provider: ProviderMetadata::from_value(get(properties, "provider")?)?,
            models: match get(properties, "models")? {
                Value::Array(a) => a.clone(),
                _ => return None,
            },
        })
    }
}

// ============================================================================
// TokenUsage
// ============================================================================

#[derive(Clone, Debug)]
pub struct TokenUsage {
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub thought_tokens: Option<i64>,
}

impl TokenUsage {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Results\\DTO\\TokenUsage";

    pub fn new(args: &[Value], strict: bool) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let int = |pos: usize, name: &str| -> Result<i64, Thrown> {
            let v = args.get(pos - 1).unwrap_or(&null);
            if strict {
                strict_int(&f, pos, name, v)
            } else {
                weak_int(&f, pos, name, v)
            }
        };
        let prompt_tokens = int(1, "promptTokens")?;
        let completion_tokens = int(2, "completionTokens")?;
        let total_tokens = int(3, "totalTokens")?;
        let thought_tokens = match args.get(3).unwrap_or(&null) {
            Value::Null => None,
            v => {
                let r = if strict {
                    strict_int(&f, 4, "thoughtTokens", v)
                } else {
                    weak_int(&f, 4, "thoughtTokens", v)
                };
                Some(r.map_err(|mut e| {
                    e.message = e.message.replace("of type int,", "of type ?int,");
                    e
                })?)
            }
        };
        Ok(Self {
            prompt_tokens,
            completion_tokens,
            total_tokens,
            thought_tokens,
        })
    }

    pub fn get_prompt_tokens(&self) -> i64 {
        self.prompt_tokens
    }

    pub fn get_completion_tokens(&self) -> i64 {
        self.completion_tokens
    }

    pub fn get_total_tokens(&self) -> i64 {
        self.total_tokens
    }

    pub fn get_thought_tokens(&self) -> Value {
        self.thought_tokens.map_or(Value::Null, Value::Int)
    }

    pub fn to_array(&self) -> PhpArray {
        let mut data = kv(&[
            ("promptTokens", Value::Int(self.prompt_tokens)),
            ("completionTokens", Value::Int(self.completion_tokens)),
            ("totalTokens", Value::Int(self.total_tokens)),
        ]);
        if let Some(t) = self.thought_tokens {
            data.insert(key(b"thoughtTokens"), Value::Int(t));
        }
        data
    }

    pub fn from_array_value(arg: &Value) -> Result<Self, Thrown> {
        let f = format!("{}::fromArray", Self::CLASS);
        Self::from_array(&array_param(&f, 1, "array", arg)?)
    }

    pub fn from_array(array: &PhpArray) -> Result<Self, Thrown> {
        validate_from_array_data(
            Self::CLASS,
            array,
            &["promptTokens", "completionTokens", "totalTokens"],
        )?;
        let g = |n: &str| get(array, n).cloned().unwrap_or(Value::Null);
        Self::new(
            &[
                g("promptTokens"),
                g("completionTokens"),
                g("totalTokens"),
                get_set(array, "thoughtTokens")
                    .cloned()
                    .unwrap_or(Value::Null),
            ],
            true,
        )
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        is_array_shape(Self::from_array(&shape_array(arg)?))
    }

    pub fn get_json_schema() -> PhpArray {
        schema(
            r#"{"type":"object","properties":{"promptTokens":{"type":"integer","description":"Number of tokens in the prompt."},"completionTokens":{"type":"integer","description":"Number of tokens in the completion, including any thought tokens."},"totalTokens":{"type":"integer","description":"Total number of tokens used."},"thoughtTokens":{"type":"integer","description":"Number of tokens used for thinking, as a subset of completion tokens."}},"required":["promptTokens","completionTokens","totalTokens"]}"#,
        )
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("promptTokens", Value::Int(self.prompt_tokens)),
                ("completionTokens", Value::Int(self.completion_tokens)),
                ("totalTokens", Value::Int(self.total_tokens)),
                ("thoughtTokens", self.get_thought_tokens()),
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
        let int = |n: &str| match get(properties, n) {
            Some(Value::Int(i)) => Some(*i),
            _ => None,
        };
        Some(Self {
            prompt_tokens: int("promptTokens")?,
            completion_tokens: int("completionTokens")?,
            total_tokens: int("totalTokens")?,
            thought_tokens: int("thoughtTokens"),
        })
    }
}
