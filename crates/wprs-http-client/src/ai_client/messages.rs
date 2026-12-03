//! `MessagePart`, `Message`, `ModelMessage`, `UserMessage` and `Candidate`.
//!
//! Library-internal calls run under `declare(strict_types=1)`; closures handed to
//! `array_map()` are called by the engine in weak mode.
use super::dto::{is_array_shape, validate_from_array_data};
use super::enums::{EnumInstance, enum_def};
use super::files::File;
use super::obj::*;
use super::providers::clone_php_value;
use super::tools::{FunctionCall, FunctionResponse};
use super::{
    bad_method_call, invalid_arg, key, req_array, strict_opt_string, strict_string, type_error,
    weak_opt_string,
};
use crate::requests::Thrown;
use wprs_php::{Key, PhpArray, Value};

fn shape_array(v: &Value) -> Result<PhpArray, Thrown> {
    req_array(
        "WordPress\\AiClient\\Common\\AbstractDataTransferObject::isArrayShape",
        1,
        "array",
        v,
    )
}

fn push_php(arr: &mut PhpArray, val: Value) {
    let next = arr
        .iter()
        .filter_map(|(k, _)| match k {
            Key::Int(i) if *i >= 0 => Some(*i + 1),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    arr.insert(Key::Int(next), val);
}

const CHANNEL_ENUM: &str = "WordPress\\AiClient\\Messages\\Enums\\MessagePartChannelEnum";
const TYPE_ENUM: &str = "WordPress\\AiClient\\Messages\\Enums\\MessagePartTypeEnum";
const ROLE_ENUM: &str = "WordPress\\AiClient\\Messages\\Enums\\MessageRoleEnum";
const FINISH_REASON_ENUM: &str = "WordPress\\AiClient\\Results\\Enums\\FinishReasonEnum";
const AI_RUNTIME_ERR: &str = "WordPress\\AiClient\\Common\\Exception\\RuntimeException";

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

fn s(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn enum_from_strict(class: &str, v: &Value) -> Result<EnumInstance, Thrown> {
    let s = strict_string(
        "WordPress\\AiClient\\Common\\AbstractEnum::from",
        1,
        "value",
        v,
    )?;
    EnumInstance::from(enum_def(class).unwrap(), &Value::String(s))
}

fn enum_val(class: &str, val: &str) -> EnumInstance {
    let def = enum_def(class).expect("known php-ai-client enum");
    EnumInstance::from(def, &Value::String(val.as_bytes().to_vec())).expect("valid enum value")
}

fn enum_values_list(class: &str) -> Value {
    let def = enum_def(class).expect("known php-ai-client enum");
    Value::Array(list(def.constants.iter().map(|(_, v)| s(v)).collect()))
}

fn php_gettype(v: &Value) -> &'static str {
    match v {
        Value::Null => "NULL",
        Value::Bool(_) => "boolean",
        Value::Int(_) => "integer",
        Value::Float(_) => "double",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object { .. } => "object",
    }
}

fn php_member_call_type(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Int(_) => "int",
        Value::Float(_) => "float",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object { .. } => "object",
    }
}

fn ns_of(class: &str) -> &str {
    class.rsplit_once('\\').map_or("", |(n, _)| n)
}

// ============================================================================
// MessagePart
// ============================================================================

#[derive(Clone, Debug)]
pub struct MessagePart {
    pub channel: EnumInstance,
    pub r#type: EnumInstance,
    pub thought_signature: Option<Vec<u8>>,
    pub text: Option<Vec<u8>>,
    pub file: Option<File>,
    pub function_call: Option<FunctionCall>,
    pub function_response: Option<FunctionResponse>,
}

impl MessagePart {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Messages\\DTO\\MessagePart";

    pub fn new(args: &[Value], strict: bool) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let a = |i: usize| args.get(i).unwrap_or(&null);
        let channel = enum_arg(&f, 2, "channel", CHANNEL_ENUM, true, a(1))?
            .unwrap_or_else(|| enum_val(CHANNEL_ENUM, "content"));
        let thought_signature = opt_text(strict, &f, 3, "thoughtSignature", a(2))?;
        let content = a(0);
        if let Value::String(bytes) = content {
            return Ok(Self {
                channel,
                r#type: enum_val(TYPE_ENUM, "text"),
                thought_signature,
                text: Some(bytes.clone()),
                file: None,
                function_call: None,
                function_response: None,
            });
        }
        if let Some(file) = File::from_value(content) {
            return Ok(Self {
                channel,
                r#type: enum_val(TYPE_ENUM, "file"),
                thought_signature,
                text: None,
                file: Some(file),
                function_call: None,
                function_response: None,
            });
        }
        if let Some(fc) = FunctionCall::from_value(content) {
            return Ok(Self {
                channel,
                r#type: enum_val(TYPE_ENUM, "function_call"),
                thought_signature,
                text: None,
                file: None,
                function_call: Some(fc),
                function_response: None,
            });
        }
        if let Some(fr) = FunctionResponse::from_value(content) {
            return Ok(Self {
                channel,
                r#type: enum_val(TYPE_ENUM, "function_response"),
                thought_signature,
                text: None,
                file: None,
                function_call: None,
                function_response: Some(fr),
            });
        }
        let ty = match content {
            Value::Object { class, .. } => class.as_str(),
            _ => php_gettype(content),
        };
        Err(invalid_arg(format!(
            "Unsupported content type {ty}. Expected string, File, FunctionCall, or FunctionResponse."
        )))
    }

    pub fn get_channel(&self) -> Value {
        self.channel.to_value()
    }

    pub fn get_type(&self) -> Value {
        self.r#type.to_value()
    }

    pub fn get_thought_signature(&self) -> Value {
        self.thought_signature
            .clone()
            .map_or(Value::Null, Value::String)
    }

    pub fn get_text(&self) -> Value {
        self.text.clone().map_or(Value::Null, Value::String)
    }

    pub fn get_file(&self) -> Value {
        self.file.as_ref().map_or(Value::Null, File::to_value)
    }

    pub fn get_function_call(&self) -> Value {
        self.function_call
            .as_ref()
            .map_or(Value::Null, FunctionCall::to_value)
    }

    pub fn get_function_response(&self) -> Value {
        self.function_response
            .as_ref()
            .map_or(Value::Null, FunctionResponse::to_value)
    }

    pub fn get_json_schema() -> PhpArray {
        let channel_schema = Value::Array(kv(&[
            ("type", s("string")),
            ("enum", enum_values_list(CHANNEL_ENUM)),
            (
                "description",
                s("The channel this message part belongs to."),
            ),
        ]));
        let thought_sig_schema = Value::Array(kv(&[
            ("type", s("string")),
            ("description", s("Thought signature for extended thinking.")),
        ]));
        let text_branch = Value::Array(kv(&[
            ("type", s("object")),
            (
                "properties",
                Value::Array(kv(&[
                    ("channel", channel_schema.clone()),
                    (
                        "type",
                        Value::Array(kv(&[("type", s("string")), ("const", s("text"))])),
                    ),
                    (
                        "text",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            ("description", s("Text content.")),
                        ])),
                    ),
                    ("thoughtSignature", thought_sig_schema.clone()),
                ])),
            ),
            ("required", Value::Array(list(vec![s("type"), s("text")]))),
            ("additionalProperties", Value::Bool(false)),
        ]));
        let file_branch = Value::Array(kv(&[
            ("type", s("object")),
            (
                "properties",
                Value::Array(kv(&[
                    ("channel", channel_schema.clone()),
                    (
                        "type",
                        Value::Array(kv(&[("type", s("string")), ("const", s("file"))])),
                    ),
                    ("file", Value::Array(File::get_json_schema())),
                    ("thoughtSignature", thought_sig_schema.clone()),
                ])),
            ),
            ("required", Value::Array(list(vec![s("type"), s("file")]))),
            ("additionalProperties", Value::Bool(false)),
        ]));
        let fc_branch = Value::Array(kv(&[
            ("type", s("object")),
            (
                "properties",
                Value::Array(kv(&[
                    ("channel", channel_schema.clone()),
                    (
                        "type",
                        Value::Array(kv(&[("type", s("string")), ("const", s("function_call"))])),
                    ),
                    (
                        "functionCall",
                        Value::Array(FunctionCall::get_json_schema()),
                    ),
                    ("thoughtSignature", thought_sig_schema.clone()),
                ])),
            ),
            (
                "required",
                Value::Array(list(vec![s("type"), s("functionCall")])),
            ),
            ("additionalProperties", Value::Bool(false)),
        ]));
        let fr_branch = Value::Array(kv(&[
            ("type", s("object")),
            (
                "properties",
                Value::Array(kv(&[
                    ("channel", channel_schema),
                    (
                        "type",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            ("const", s("function_response")),
                        ])),
                    ),
                    (
                        "functionResponse",
                        Value::Array(FunctionResponse::get_json_schema()),
                    ),
                    ("thoughtSignature", thought_sig_schema),
                ])),
            ),
            (
                "required",
                Value::Array(list(vec![s("type"), s("functionResponse")])),
            ),
            ("additionalProperties", Value::Bool(false)),
        ]));
        kv(&[(
            "oneOf",
            Value::Array(list(vec![text_branch, file_branch, fc_branch, fr_branch])),
        )])
    }

    pub fn to_array(&self) -> Result<PhpArray, Thrown> {
        let mut data = kv(&[
            ("channel", Value::String(self.channel.value.clone())),
            ("type", Value::String(self.r#type.value.clone())),
        ]);
        if let Some(t) = &self.text {
            data.insert(key(b"text"), Value::String(t.clone()));
        } else if let Some(f) = &self.file {
            data.insert(key(b"file"), Value::Array(f.to_array()?));
        } else if let Some(fc) = &self.function_call {
            data.insert(key(b"functionCall"), Value::Array(fc.to_array()));
        } else if let Some(fr) = &self.function_response {
            data.insert(key(b"functionResponse"), Value::Array(fr.to_array()));
        } else {
            return Err(Thrown {
                class: AI_RUNTIME_ERR,
                message: "MessagePart requires one of: text, file, functionCall, or functionResponse. This should not be a possible condition.".to_owned(),
            });
        }
        if let Some(sig) = &self.thought_signature {
            data.insert(key(b"thoughtSignature"), Value::String(sig.clone()));
        }
        Ok(data)
    }

    pub fn from_array_value(arg: &Value) -> Result<Self, Thrown> {
        let f = format!("{}::fromArray", Self::CLASS);
        Self::from_array(&req_array(&f, 1, "array", arg)?)
    }

    pub fn from_array(array: &PhpArray) -> Result<Self, Thrown> {
        let ch_val = match get_set(array, "channel") {
            Some(v) => enum_from_strict(CHANNEL_ENUM, v)?.to_value(),
            None => Value::Null,
        };
        let sig = get(array, "thoughtSignature")
            .cloned()
            .unwrap_or(Value::Null);
        if let Some(v) = get_set(array, "text") {
            return Self::new(&[v.clone(), ch_val, sig], true);
        }
        if let Some(v) = get_set(array, "file") {
            let file = File::from_array(v)?;
            return Self::new(&[file.to_value(), ch_val, sig], true);
        }
        if let Some(v) = get_set(array, "functionCall") {
            let fc = FunctionCall::from_array(v)?;
            return Self::new(&[fc.to_value(), ch_val, sig], true);
        }
        if let Some(v) = get_set(array, "functionResponse") {
            let fr = FunctionResponse::from_array(v)?;
            return Self::new(&[fr.to_value(), ch_val, sig], true);
        }
        Err(invalid_arg(
            "MessagePart requires one of: text, file, functionCall, or functionResponse.",
        ))
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        is_array_shape(Self::from_array(&shape_array(arg)?))
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("channel", self.channel.to_value()),
                ("file", self.get_file()),
                ("functionCall", self.get_function_call()),
                ("functionResponse", self.get_function_response()),
                ("text", self.get_text()),
                ("thoughtSignature", self.get_thought_signature()),
                ("type", self.r#type.to_value()),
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
        let channel = EnumInstance::from_value(get(properties, "channel")?)?;
        let r#type = EnumInstance::from_value(get(properties, "type")?)?;
        let thought_signature = match get(properties, "thoughtSignature") {
            Some(Value::String(b)) => Some(b.clone()),
            _ => None,
        };
        let text = match get(properties, "text") {
            Some(Value::String(b)) => Some(b.clone()),
            _ => None,
        };
        let file = get(properties, "file").and_then(File::from_value);
        let function_call = get(properties, "functionCall").and_then(FunctionCall::from_value);
        let function_response =
            get(properties, "functionResponse").and_then(FunctionResponse::from_value);
        Some(Self {
            channel,
            r#type,
            thought_signature,
            text,
            file,
            function_call,
            function_response,
        })
    }
}

// ============================================================================
// Message, ModelMessage, UserMessage
// ============================================================================

#[derive(Clone, Debug)]
pub struct Message {
    pub class: &'static str,
    pub role: EnumInstance,
    pub parts: PhpArray,
}

impl Message {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Messages\\DTO\\Message";
    pub const MODEL_CLASS: &'static str = "WordPress\\AiClient\\Messages\\DTO\\ModelMessage";
    pub const USER_CLASS: &'static str = "WordPress\\AiClient\\Messages\\DTO\\UserMessage";

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let a = |i: usize| args.get(i).unwrap_or(&null);
        let role = enum_arg(&f, 1, "role", ROLE_ENUM, false, a(0))?.unwrap();
        let parts = req_array(&f, 2, "parts", a(1))?;
        let m = Self {
            class: Self::CLASS,
            role,
            parts,
        };
        m.validate_parts()?;
        Ok(m)
    }

    pub fn new_model(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::MODEL_CLASS);
        let null = Value::Null;
        let parts = req_array(&f, 1, "parts", args.first().unwrap_or(&null))?;
        let m = Self {
            class: Self::MODEL_CLASS,
            role: enum_val(ROLE_ENUM, "model"),
            parts,
        };
        m.validate_parts()?;
        Ok(m)
    }

    pub fn new_user(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::USER_CLASS);
        let null = Value::Null;
        let parts = req_array(&f, 1, "parts", args.first().unwrap_or(&null))?;
        let m = Self {
            class: Self::USER_CLASS,
            role: enum_val(ROLE_ENUM, "user"),
            parts,
        };
        m.validate_parts()?;
        Ok(m)
    }

    pub fn validate_parts(&self) -> Result<(), Thrown> {
        for (_, part) in self.parts.iter() {
            if let Some(mp) = MessagePart::from_value(part) {
                if self.role.value == b"user" && mp.r#type.value == b"function_call" {
                    return Err(invalid_arg("User messages cannot contain function calls."));
                }
                if self.role.value == b"model" && mp.r#type.value == b"function_response" {
                    return Err(invalid_arg(
                        "Model messages cannot contain function responses.",
                    ));
                }
            } else if let Value::Object { class, .. } = part {
                if enum_def(class).is_some() {
                    return Err(bad_method_call(format!(
                        "Method {class}::getType does not exist"
                    )));
                }
                return Err(Thrown {
                    class: "Error",
                    message: format!("Call to undefined method {class}::getType()"),
                });
            } else {
                return Err(Thrown {
                    class: "Error",
                    message: format!(
                        "Call to a member function getType() on {}",
                        php_member_call_type(part)
                    ),
                });
            }
        }
        Ok(())
    }

    pub fn get_role(&self) -> Value {
        self.role.to_value()
    }

    pub fn get_parts(&self) -> Value {
        Value::Array(self.parts.clone())
    }

    pub fn with_part(&self, args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::withPart", Self::CLASS);
        let null = Value::Null;
        let part = args.first().unwrap_or(&null);
        object_arg(&f, 1, "part", MessagePart::CLASS, false, part)?;
        let mut new_parts = self.parts.clone();
        push_php(&mut new_parts, part.clone());
        let m = Self {
            class: Self::CLASS,
            role: self.role.clone(),
            parts: new_parts,
        };
        m.validate_parts()?;
        Ok(m)
    }

    pub fn get_json_schema() -> PhpArray {
        kv(&[
            ("type", s("object")),
            (
                "properties",
                Value::Array(kv(&[
                    (
                        "role",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            ("enum", enum_values_list(ROLE_ENUM)),
                            ("description", s("The role of the message sender.")),
                        ])),
                    ),
                    (
                        "parts",
                        Value::Array(kv(&[
                            ("type", s("array")),
                            ("items", Value::Array(MessagePart::get_json_schema())),
                            ("minItems", Value::Int(1)),
                            ("description", s("The parts that make up this message.")),
                        ])),
                    ),
                ])),
            ),
            ("required", Value::Array(list(vec![s("role"), s("parts")]))),
        ])
    }

    pub fn to_array(&self) -> Result<PhpArray, Thrown> {
        let mut parts = PhpArray::new();
        let f = format!("{}::{}\\{{closure}}", Self::CLASS, ns_of(Self::CLASS));
        for (k, v) in self.parts.iter() {
            object_arg(&f, 1, "part", MessagePart::CLASS, false, v)?;
            let mp = MessagePart::from_value(v)
                .ok_or_else(|| type_error(&f, 1, "part", MessagePart::CLASS, v))?;
            parts.insert(k.clone(), Value::Array(mp.to_array()?));
        }
        Ok(kv(&[
            ("role", Value::String(self.role.value.clone())),
            ("parts", Value::Array(parts)),
        ]))
    }

    pub fn from_array_value(called_class: &str, arg: &Value) -> Result<Self, Thrown> {
        let f = format!("{}::fromArray", Self::CLASS);
        Self::from_array_for(called_class, &req_array(&f, 1, "array", arg)?)
    }

    pub fn from_array_for(called_class: &str, array: &PhpArray) -> Result<Self, Thrown> {
        validate_from_array_data(called_class, array, &["role", "parts"])?;
        let role = enum_from_strict(ROLE_ENUM, get(array, "role").unwrap_or(&Value::Null))?;
        let parts_in = array_map_input(get(array, "parts").unwrap_or(&Value::Null))?;
        let mut parts = PhpArray::new();
        for (k, v) in parts_in.iter() {
            let Value::Array(data) = v else {
                return Err(closure_type_error(Self::CLASS, "partData", "array", v));
            };
            parts.insert(k.clone(), MessagePart::from_array(data)?.to_value());
        }
        if role.value == b"user" {
            Self::new_user(&[Value::Array(parts)])
        } else if role.value == b"model" {
            Self::new_model(&[Value::Array(parts)])
        } else {
            Err(invalid_arg(format!(
                "Invalid message role: {}",
                String::from_utf8_lossy(&role.value)
            )))
        }
    }

    pub fn is_array_shape(called_class: &str, arg: &Value) -> Result<bool, Thrown> {
        is_array_shape(Self::from_array_for(called_class, &shape_array(arg)?))
    }

    pub fn clone_php(&self) -> Result<Self, Thrown> {
        let mut cloned = Vec::new();
        for (_, v) in self.parts.iter() {
            cloned.push(clone_php_value(v)?);
        }
        Ok(Self {
            class: self.class,
            role: self.role.clone(),
            parts: list(cloned),
        })
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: self.class.to_owned(),
            properties: kv(&[
                ("parts", Value::Array(self.parts.clone())),
                ("role", self.role.to_value()),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        let cls = match class.as_str() {
            Self::CLASS => Self::CLASS,
            Self::MODEL_CLASS => Self::MODEL_CLASS,
            Self::USER_CLASS => Self::USER_CLASS,
            _ => return None,
        };
        let role = EnumInstance::from_value(get(properties, "role")?)?;
        let Value::Array(parts) = get(properties, "parts")? else {
            return None;
        };
        Some(Self {
            class: cls,
            role,
            parts: parts.clone(),
        })
    }
}

// ============================================================================
// Candidate
// ============================================================================

#[derive(Clone, Debug)]
pub struct Candidate {
    pub message: Message,
    pub finish_reason: EnumInstance,
}

impl Candidate {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Results\\DTO\\Candidate";

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let a = |i: usize| args.get(i).unwrap_or(&null);
        let message = Message::from_value(a(0))
            .ok_or_else(|| type_error(&f, 1, "message", Message::CLASS, a(0)))?;
        let finish_reason =
            enum_arg(&f, 2, "finishReason", FINISH_REASON_ENUM, false, a(1))?.unwrap();
        if message.role.value != b"model" {
            return Err(invalid_arg("Message must be a model message."));
        }
        Ok(Self {
            message,
            finish_reason,
        })
    }

    pub fn get_message(&self) -> Value {
        self.message.to_value()
    }

    pub fn get_finish_reason(&self) -> Value {
        self.finish_reason.to_value()
    }

    pub fn get_json_schema() -> PhpArray {
        kv(&[
            ("type", s("object")),
            (
                "properties",
                Value::Array(kv(&[
                    ("message", Value::Array(Message::get_json_schema())),
                    (
                        "finishReason",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            ("enum", enum_values_list(FINISH_REASON_ENUM)),
                            ("description", s("The reason generation stopped.")),
                        ])),
                    ),
                ])),
            ),
            (
                "required",
                Value::Array(list(vec![s("message"), s("finishReason")])),
            ),
        ])
    }

    pub fn to_array(&self) -> Result<PhpArray, Thrown> {
        Ok(kv(&[
            ("message", Value::Array(self.message.to_array()?)),
            (
                "finishReason",
                Value::String(self.finish_reason.value.clone()),
            ),
        ]))
    }

    pub fn from_array_value(arg: &Value) -> Result<Self, Thrown> {
        let f = format!("{}::fromArray", Self::CLASS);
        Self::from_array(&req_array(&f, 1, "array", arg)?)
    }

    pub fn from_array(array: &PhpArray) -> Result<Self, Thrown> {
        validate_from_array_data(Self::CLASS, array, &["message", "finishReason"])?;
        let msg_val = get(array, "message").unwrap_or(&Value::Null);
        let message = Message::from_array_value(Message::CLASS, msg_val)?;
        let finish_reason = enum_from_strict(
            FINISH_REASON_ENUM,
            get(array, "finishReason").unwrap_or(&Value::Null),
        )?;
        Self::new(&[message.to_value(), finish_reason.to_value()])
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        is_array_shape(Self::from_array(&shape_array(arg)?))
    }

    pub fn clone_php(&self) -> Result<Self, Thrown> {
        Ok(Self {
            message: self.message.clone_php()?,
            finish_reason: self.finish_reason.clone(),
        })
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("finishReason", self.finish_reason.to_value()),
                ("message", self.message.to_value()),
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
        let message = Message::from_value(get(properties, "message")?)?;
        let finish_reason = EnumInstance::from_value(get(properties, "finishReason")?)?;
        Some(Self {
            message,
            finish_reason,
        })
    }
}
