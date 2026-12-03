//! `ModelRequirements`, `MessageBuilder`, `BeforeGenerateResultEvent`, `AfterGenerateResultEvent`.
use super::dto::{is_array_shape, validate_from_array_data};
use super::enums::{EnumInstance, enum_def};
use super::files::File;
use super::messages::{Message, MessagePart};
use super::model_config::ModelConfig;
use super::obj::*;
use super::providers::{
    ModelMetadata, RequiredOption, SupportedOption, clone_php_value, enum_from_closure,
};
use super::results::GenerativeAiResult;
use super::tools::{FunctionCall, FunctionResponse};
use super::{
    bad_method_call, invalid_arg, req_array, strict_opt_string, strict_string, type_error,
    weak_opt_string, weak_string,
};
use crate::requests::Thrown;
use std::collections::HashMap;
use wprs_php::{Key, PhpArray, Value};

const CAPABILITY_ENUM: &str = "WordPress\\AiClient\\Providers\\Models\\Enums\\CapabilityEnum";
const OPTION_ENUM: &str = "WordPress\\AiClient\\Providers\\Models\\Enums\\OptionEnum";
const MODALITY_ENUM: &str = "WordPress\\AiClient\\Messages\\Enums\\ModalityEnum";
const ROLE_ENUM: &str = "WordPress\\AiClient\\Messages\\Enums\\MessageRoleEnum";
const MODEL_INTERFACE: &str = "WordPress\\AiClient\\Providers\\Models\\Contracts\\ModelInterface";
pub const DUMMY_MODEL_CLASS: &str = "WprsDummyAiModel";

fn s(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn php_invalid_arg(msg: impl Into<String>) -> Thrown {
    Thrown {
        class: "InvalidArgumentException",
        message: msg.into(),
    }
}

fn enum_val(class: &str, val: &str) -> EnumInstance {
    let def = enum_def(class).expect("known php-ai-client enum");
    EnumInstance::from(def, &Value::String(val.as_bytes().to_vec())).expect("valid enum value")
}

fn enum_values_list(class: &str) -> Value {
    let def = enum_def(class).expect("known php-ai-client enum");
    Value::Array(list(def.constants.iter().map(|(_, v)| s(v)).collect()))
}

fn shape_array(v: &Value) -> Result<PhpArray, Thrown> {
    req_array(
        "WordPress\\AiClient\\Common\\AbstractDataTransferObject::isArrayShape",
        1,
        "array",
        v,
    )
}

fn ns_of(class: &str) -> &str {
    class.rsplit_once('\\').map_or("", |(n, _)| n)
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

fn php_trim_is_empty(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0B))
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

// ============================================================================
// ModelRequirements
// ============================================================================

#[derive(Clone, Debug)]
pub struct ModelRequirements {
    pub required_capabilities: PhpArray,
    pub required_options: PhpArray,
}

impl ModelRequirements {
    pub const CLASS: &'static str =
        "WordPress\\AiClient\\Providers\\Models\\DTO\\ModelRequirements";

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let a = |i: usize| args.get(i).unwrap_or(&null);
        let caps = req_array(&f, 1, "requiredCapabilities", a(0))?;
        let opts = req_array(&f, 2, "requiredOptions", a(1))?;
        if !array_is_list(&caps) {
            return Err(invalid_arg("Required capabilities must be a list array."));
        }
        if !array_is_list(&opts) {
            return Err(invalid_arg("Required options must be a list array."));
        }
        Ok(Self {
            required_capabilities: caps,
            required_options: opts,
        })
    }

    pub fn get_required_capabilities(&self) -> Value {
        Value::Array(self.required_capabilities.clone())
    }

    pub fn get_required_options(&self) -> Value {
        Value::Array(self.required_options.clone())
    }

    pub fn are_met_by(&self, args: &[Value]) -> Result<bool, Thrown> {
        let f = format!("{}::areMetBy", Self::CLASS);
        let null = Value::Null;
        let mv = args.first().unwrap_or(&null);
        let metadata = ModelMetadata::from_value(mv)
            .ok_or_else(|| type_error(&f, 1, "metadata", ModelMetadata::CLASS, mv))?;
        let mut caps_map: HashMap<Vec<u8>, ()> = HashMap::new();
        for (_, cap) in metadata.supported_capabilities.iter() {
            if let Some(e) = EnumInstance::from_value(cap) {
                caps_map.insert(e.value, ());
            }
        }
        let mut opts_map: HashMap<Vec<u8>, SupportedOption> = HashMap::new();
        for (_, opt) in metadata.supported_options.iter() {
            if let Some(so) = SupportedOption::from_value(opt) {
                opts_map.insert(so.name.value.clone(), so);
            }
        }
        for (_, req_cap) in self.required_capabilities.iter() {
            if let Some(e) = EnumInstance::from_value(req_cap) {
                if !caps_map.contains_key(&e.value) {
                    return Ok(false);
                }
            } else {
                return Ok(false);
            }
        }
        for (_, req_opt) in self.required_options.iter() {
            let Some(ro) = RequiredOption::from_value(req_opt) else {
                return Ok(false);
            };
            let Some(so) = opts_map.get(&ro.name.value) else {
                return Ok(false);
            };
            if !so.is_supported_value(&ro.value)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub fn to_required_options_method(args: &[Value]) -> Result<PhpArray, Thrown> {
        let f = format!("{}::toRequiredOptions", Self::CLASS);
        let null = Value::Null;
        let mc_val = args.first().unwrap_or(&null);
        let mc = ModelConfig::from_value(mc_val)
            .ok_or_else(|| type_error(&f, 1, "modelConfig", ModelConfig::CLASS, mc_val))?;
        Ok(Self::to_required_options(&mc))
    }

    pub fn to_required_options(mc: &ModelConfig) -> PhpArray {
        let mut out = Vec::new();
        let mut push_opt = |opt_name: &str, val: Value| {
            out.push(
                RequiredOption {
                    name: enum_val(OPTION_ENUM, opt_name),
                    value: val,
                }
                .to_value(),
            );
        };
        if let Some(mods) = &mc.output_modalities {
            push_opt(
                "outputModalities",
                Value::Array(list(mods.iter().map(EnumInstance::to_value).collect())),
            );
        }
        if let Some(v) = &mc.system_instruction {
            push_opt("systemInstruction", Value::String(v.clone()));
        }
        if let Some(v) = mc.candidate_count {
            push_opt("candidateCount", Value::Int(v));
        }
        if let Some(v) = mc.max_tokens {
            push_opt("maxTokens", Value::Int(v));
        }
        if let Some(v) = mc.temperature {
            push_opt("temperature", Value::Float(v));
        }
        if let Some(v) = mc.top_p {
            push_opt("topP", Value::Float(v));
        }
        if let Some(v) = mc.top_k {
            push_opt("topK", Value::Int(v));
        }
        if let Some(v) = &mc.output_mime_type {
            push_opt("outputMimeType", Value::String(v.clone()));
        }
        if let Some(v) = &mc.output_schema {
            push_opt("outputSchema", Value::Array(v.clone()));
        }
        if let Some(v) = &mc.stop_sequences {
            push_opt("stopSequences", Value::Array(v.clone()));
        }
        if let Some(v) = mc.presence_penalty {
            push_opt("presencePenalty", Value::Float(v));
        }
        if let Some(v) = mc.frequency_penalty {
            push_opt("frequencyPenalty", Value::Float(v));
        }
        if let Some(v) = mc.logprobs {
            push_opt("logprobs", Value::Bool(v));
        }
        if let Some(v) = mc.top_logprobs {
            push_opt("topLogprobs", Value::Int(v));
        }
        if mc.function_declarations.is_some() {
            push_opt("functionDeclarations", Value::Bool(true));
        }
        if mc.web_search.is_some() {
            push_opt("webSearch", Value::Bool(true));
        }
        if let Some(v) = &mc.output_file_type {
            push_opt("outputFileType", v.to_value());
        }
        if let Some(v) = &mc.output_media_orientation {
            push_opt("outputMediaOrientation", v.to_value());
        }
        if let Some(v) = &mc.output_media_aspect_ratio {
            push_opt("outputMediaAspectRatio", Value::String(v.clone()));
        }
        for (k, v) in mc.custom_options.iter() {
            let mut single = PhpArray::new();
            single.insert(k.clone(), v.clone());
            push_opt("customOptions", Value::Array(single));
        }
        list(out)
    }

    pub fn include_in_required_options_method(args: &[Value]) -> Result<PhpArray, Thrown> {
        let f = format!("{}::includeInRequiredOptions", Self::CLASS);
        let null = Value::Null;
        let opts = req_array(&f, 1, "requiredOptions", args.first().unwrap_or(&null))?;
        let new_val = args.get(1).unwrap_or(&null);
        let new_opt = RequiredOption::from_value(new_val)
            .ok_or_else(|| type_error(&f, 2, "newOption", RequiredOption::CLASS, new_val))?;
        Ok(Self::include_in_required_options(opts, new_opt))
    }

    pub fn include_in_required_options(
        mut required_options: PhpArray,
        new_option: RequiredOption,
    ) -> PhpArray {
        let mut found_key = None;
        for (k, v) in required_options.iter() {
            if let Some(existing) = RequiredOption::from_value(v)
                && existing.name.value == new_option.name.value
            {
                found_key = Some(k.clone());
                break;
            }
        }
        if let Some(k) = found_key {
            required_options.insert(k, new_option.to_value());
        } else {
            push_php(&mut required_options, new_option.to_value());
        }
        required_options
    }

    pub fn from_prompt_data(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::fromPromptData", Self::CLASS);
        let null = Value::Null;
        let a = |i: usize| args.get(i).unwrap_or(&null);
        let capability = enum_arg(&f, 1, "capability", CAPABILITY_ENUM, false, a(0))?.unwrap();
        let messages = req_array(&f, 2, "messages", a(1))?;
        let mc = ModelConfig::from_value(a(2))
            .ok_or_else(|| type_error(&f, 3, "modelConfig", ModelConfig::CLASS, a(2)))?;
        let mut capabilities = vec![capability.to_value()];
        if messages.iter().count() > 1 {
            capabilities.push(enum_val(CAPABILITY_ENUM, "chat_history").to_value());
        }
        let mut input_modalities: Vec<EnumInstance> = Vec::new();
        let mut has_fn_parts = false;
        for (_, msg_val) in messages.iter() {
            let msg = match Message::from_value(msg_val) {
                Some(m) => m,
                None => {
                    if let Value::Object { class, .. } = msg_val {
                        if enum_def(class).is_some() {
                            return Err(bad_method_call(format!(
                                "Method {class}::getParts does not exist"
                            )));
                        }
                        return Err(Thrown {
                            class: "Error",
                            message: format!("Call to undefined method {class}::getParts()"),
                        });
                    }
                    return Err(Thrown {
                        class: "Error",
                        message: format!(
                            "Call to a member function getParts() on {}",
                            php_member_call_type(msg_val)
                        ),
                    });
                }
            };
            for (_, part_val) in msg.parts.iter() {
                if let Some(mp) = MessagePart::from_value(part_val) {
                    if mp.r#type.value == b"text" {
                        input_modalities.push(enum_val(MODALITY_ENUM, "text"));
                    }
                    if mp.r#type.value == b"file"
                        && let Some(file) = &mp.file
                    {
                        if file.is_image() {
                            input_modalities.push(enum_val(MODALITY_ENUM, "image"));
                        } else if file.is_audio() {
                            input_modalities.push(enum_val(MODALITY_ENUM, "audio"));
                        } else if file.is_video() {
                            input_modalities.push(enum_val(MODALITY_ENUM, "video"));
                        } else if file.is_document() || file.is_text() {
                            input_modalities.push(enum_val(MODALITY_ENUM, "document"));
                        }
                    }
                    if mp.r#type.value == b"function_call"
                        || mp.r#type.value == b"function_response"
                    {
                        has_fn_parts = true;
                    }
                }
            }
        }
        let mut required_options = Self::to_required_options(&mc);
        if has_fn_parts {
            required_options = Self::include_in_required_options(
                required_options,
                RequiredOption {
                    name: enum_val(OPTION_ENUM, "functionDeclarations"),
                    value: Value::Bool(true),
                },
            );
        }
        if !input_modalities.is_empty() {
            let mut dedup: Vec<Value> = Vec::new();
            let mut seen: Vec<Vec<u8>> = Vec::new();
            for m in input_modalities {
                if !seen.contains(&m.value) {
                    seen.push(m.value.clone());
                    dedup.push(m.to_value());
                }
            }
            required_options = Self::include_in_required_options(
                required_options,
                RequiredOption {
                    name: enum_val(OPTION_ENUM, "inputModalities"),
                    value: Value::Array(list(dedup)),
                },
            );
        }
        Ok(Self {
            required_capabilities: list(capabilities),
            required_options,
        })
    }

    pub fn get_json_schema() -> PhpArray {
        kv(&[
            ("type", s("object")),
            (
                "properties",
                Value::Array(kv(&[
                    (
                        "requiredCapabilities",
                        Value::Array(kv(&[
                            ("type", s("array")),
                            (
                                "items",
                                Value::Array(kv(&[
                                    ("type", s("string")),
                                    ("enum", enum_values_list(CAPABILITY_ENUM)),
                                ])),
                            ),
                            (
                                "description",
                                s("The capabilities that the model must support."),
                            ),
                        ])),
                    ),
                    (
                        "requiredOptions",
                        Value::Array(kv(&[
                            ("type", s("array")),
                            ("items", Value::Array(RequiredOption::get_json_schema())),
                            (
                                "description",
                                s("The options that the model must support with specific values."),
                            ),
                        ])),
                    ),
                ])),
            ),
            (
                "required",
                Value::Array(list(vec![s("requiredCapabilities"), s("requiredOptions")])),
            ),
        ])
    }

    pub fn to_array(&self) -> Result<PhpArray, Thrown> {
        let f = format!("{}::{}\\{{closure}}", Self::CLASS, ns_of(Self::CLASS));
        let mut caps = PhpArray::new();
        for (k, v) in self.required_capabilities.iter() {
            let e = enum_arg(&f, 1, "capability", CAPABILITY_ENUM, false, v)?.unwrap();
            caps.insert(k.clone(), Value::String(e.value));
        }
        let mut opts = PhpArray::new();
        for (k, v) in self.required_options.iter() {
            object_arg(&f, 1, "option", RequiredOption::CLASS, false, v)?;
            let o = RequiredOption::from_value(v)
                .ok_or_else(|| type_error(&f, 1, "option", RequiredOption::CLASS, v))?;
            opts.insert(k.clone(), Value::Array(o.to_array()));
        }
        Ok(kv(&[
            ("requiredCapabilities", Value::Array(caps)),
            ("requiredOptions", Value::Array(opts)),
        ]))
    }

    pub fn from_array_value(arg: &Value) -> Result<Self, Thrown> {
        let f = format!("{}::fromArray", Self::CLASS);
        Self::from_array(&req_array(&f, 1, "array", arg)?)
    }

    pub fn from_array(array: &PhpArray) -> Result<Self, Thrown> {
        validate_from_array_data(
            Self::CLASS,
            array,
            &["requiredCapabilities", "requiredOptions"],
        )?;
        let caps_in = array_map_input(get(array, "requiredCapabilities").unwrap_or(&Value::Null))?;
        let mut caps = PhpArray::new();
        for (k, v) in caps_in.iter() {
            let e = enum_from_closure(CAPABILITY_ENUM, Self::CLASS, "capability", v)?;
            caps.insert(k.clone(), e.to_value());
        }
        let opts_in = array_map_input(get(array, "requiredOptions").unwrap_or(&Value::Null))?;
        let mut opts = PhpArray::new();
        for (k, v) in opts_in.iter() {
            let Value::Array(data) = v else {
                return Err(closure_type_error(Self::CLASS, "optionData", "array", v));
            };
            opts.insert(k.clone(), RequiredOption::from_array(data)?.to_value());
        }
        Self::new(&[Value::Array(caps), Value::Array(opts)])
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        is_array_shape(Self::from_array(&shape_array(arg)?))
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                (
                    "requiredCapabilities",
                    Value::Array(self.required_capabilities.clone()),
                ),
                (
                    "requiredOptions",
                    Value::Array(self.required_options.clone()),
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
        let Value::Array(caps) = get(properties, "requiredCapabilities")? else {
            return None;
        };
        let Value::Array(opts) = get(properties, "requiredOptions")? else {
            return None;
        };
        Some(Self {
            required_capabilities: caps.clone(),
            required_options: opts.clone(),
        })
    }
}

// ============================================================================
// MessageBuilder
// ============================================================================

#[derive(Clone, Debug)]
pub struct MessageBuilder {
    pub role: Option<EnumInstance>,
    pub parts: PhpArray,
}

impl MessageBuilder {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Builders\\MessageBuilder";

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let input = args.first().unwrap_or(&null);
        let role = enum_arg(&f, 2, "role", ROLE_ENUM, true, args.get(1).unwrap_or(&null))?;
        let mut b = Self {
            role,
            parts: PhpArray::new(),
        };
        if matches!(input, Value::Null) {
            return Ok(b);
        }
        if MessagePart::from_value(input).is_some() {
            push_php(&mut b.parts, input.clone());
        } else if let Value::String(_) = input {
            b.with_text(std::slice::from_ref(input), true)?;
        } else if File::from_value(input).is_some() {
            b.with_file(std::slice::from_ref(input), true)?;
        } else if FunctionCall::from_value(input).is_some() {
            b.with_function_call(std::slice::from_ref(input))?;
        } else if FunctionResponse::from_value(input).is_some() {
            b.with_function_response(std::slice::from_ref(input))?;
        } else if let Value::Array(arr) = input
            && MessagePart::is_array_shape(&Value::Array(arr.clone())).unwrap_or(false)
        {
            push_php(&mut b.parts, MessagePart::from_array(arr)?.to_value());
        } else {
            return Err(php_invalid_arg(
                "Input must be a string, MessagePart, MessagePartArrayShape, File, FunctionCall, or FunctionResponse.",
            ));
        }
        Ok(b)
    }

    pub fn clone_php(&self) -> Result<Self, Thrown> {
        let mut cloned = Vec::new();
        for (_, v) in self.parts.iter() {
            cloned.push(clone_php_value(v)?);
        }
        Ok(Self {
            role: self.role.clone(),
            parts: list(cloned),
        })
    }

    pub fn using_role(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::usingRole", Self::CLASS);
        let null = Value::Null;
        let role = enum_arg(
            &f,
            1,
            "role",
            ROLE_ENUM,
            false,
            args.first().unwrap_or(&null),
        )?
        .unwrap();
        self.role = Some(role);
        Ok(())
    }

    pub fn using_user_role(&mut self) {
        self.role = Some(enum_val(ROLE_ENUM, "user"));
    }

    pub fn using_model_role(&mut self) {
        self.role = Some(enum_val(ROLE_ENUM, "model"));
    }

    pub fn with_text(&mut self, args: &[Value], strict: bool) -> Result<(), Thrown> {
        let f = format!("{}::withText", Self::CLASS);
        let null = Value::Null;
        let a0 = args.first().unwrap_or(&null);
        let text = if strict {
            strict_string(&f, 1, "text", a0)?
        } else {
            weak_string(&f, 1, "text", a0)?
        };
        if php_trim_is_empty(&text) {
            return Err(php_invalid_arg("Text content cannot be empty."));
        }
        let mp = MessagePart::new(&[Value::String(text)], true)?;
        push_php(&mut self.parts, mp.to_value());
        Ok(())
    }

    pub fn with_file(&mut self, args: &[Value], strict: bool) -> Result<(), Thrown> {
        let f = format!("{}::withFile", Self::CLASS);
        let null = Value::Null;
        let a0 = args.first().unwrap_or(&null);
        let a1 = args.get(1).unwrap_or(&null);
        let mime = if strict {
            strict_opt_string(&f, 2, "mimeType", a1)?
        } else {
            weak_opt_string(&f, 2, "mimeType", a1)?
        };
        let file = if let Some(existing) = File::from_value(a0) {
            existing
        } else {
            let mime_val = mime.map_or(Value::Null, Value::String);
            File::new(&[a0.clone(), mime_val], true)?
        };
        let mp = MessagePart::new(&[file.to_value()], true)?;
        push_php(&mut self.parts, mp.to_value());
        Ok(())
    }

    pub fn with_function_call(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::withFunctionCall", Self::CLASS);
        let null = Value::Null;
        let a0 = args.first().unwrap_or(&null);
        object_arg(&f, 1, "functionCall", FunctionCall::CLASS, false, a0)?;
        let mp = MessagePart::new(std::slice::from_ref(a0), true)?;
        push_php(&mut self.parts, mp.to_value());
        Ok(())
    }

    pub fn with_function_response(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::withFunctionResponse", Self::CLASS);
        let null = Value::Null;
        let a0 = args.first().unwrap_or(&null);
        object_arg(
            &f,
            1,
            "functionResponse",
            FunctionResponse::CLASS,
            false,
            a0,
        )?;
        let mp = MessagePart::new(std::slice::from_ref(a0), true)?;
        push_php(&mut self.parts, mp.to_value());
        Ok(())
    }

    pub fn with_message_parts(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::withMessageParts", Self::CLASS);
        for (i, a) in args.iter().enumerate() {
            // Variadic parameters appear without their name in the message.
            object_arg(&f, i + 1, "parts", MessagePart::CLASS, false, a).map_err(|mut e| {
                e.message = e.message.replace(" ($parts)", "");
                e
            })?;
        }
        for a in args {
            push_php(&mut self.parts, a.clone());
        }
        Ok(())
    }

    pub fn get(&self) -> Result<Message, Thrown> {
        if self.parts.is_empty() {
            return Err(php_invalid_arg(
                "Cannot build an empty message. Add content using withText() or similar methods.",
            ));
        }
        let Some(role) = &self.role else {
            return Err(php_invalid_arg(
                "Cannot build a message with no role. Set a role using usingRole() or similar methods.",
            ));
        };
        Message::new(&[role.to_value(), Value::Array(self.parts.clone())])
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("parts", Value::Array(self.parts.clone())),
                (
                    "role",
                    self.role
                        .as_ref()
                        .map_or(Value::Null, EnumInstance::to_value),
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
        let role = get(properties, "role").and_then(EnumInstance::from_value);
        let Value::Array(parts) = get(properties, "parts")? else {
            return None;
        };
        Some(Self {
            role,
            parts: parts.clone(),
        })
    }
}

// ============================================================================
// BeforeGenerateResultEvent & AfterGenerateResultEvent
// ============================================================================

pub fn new_dummy_model(args: &[Value]) -> Result<Value, Thrown> {
    let f = format!("{DUMMY_MODEL_CLASS}::__construct");
    let id = weak_string(&f, 1, "id", args.first().unwrap_or(&Value::Null))?;
    Ok(Value::Object {
        class: DUMMY_MODEL_CLASS.to_owned(),
        properties: kv(&[("id", Value::String(id))]),
    })
}

fn is_model_interface(v: &Value) -> bool {
    matches!(v, Value::Object { class, .. } if class == DUMMY_MODEL_CLASS)
}

#[derive(Clone, Debug)]
pub struct BeforeGenerateResultEvent {
    pub messages: PhpArray,
    pub model: Value,
    pub capability: Option<EnumInstance>,
}

impl BeforeGenerateResultEvent {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Events\\BeforeGenerateResultEvent";

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let a = |i: usize| args.get(i).unwrap_or(&null);
        let messages = req_array(&f, 1, "messages", a(0))?;
        let model = a(1);
        if !is_model_interface(model) {
            return Err(type_error(&f, 2, "model", MODEL_INTERFACE, model));
        }
        let capability = enum_arg(&f, 3, "capability", CAPABILITY_ENUM, true, a(2))?;
        Ok(Self {
            messages,
            model: model.clone(),
            capability,
        })
    }

    pub fn get_messages(&self) -> Value {
        Value::Array(self.messages.clone())
    }

    pub fn get_model(&self) -> Value {
        self.model.clone()
    }

    pub fn get_capability(&self) -> Value {
        self.capability
            .as_ref()
            .map_or(Value::Null, EnumInstance::to_value)
    }

    pub fn clone_php(&self) -> Result<Self, Thrown> {
        let mut cloned = Vec::new();
        for (_, v) in self.messages.iter() {
            cloned.push(clone_php_value(v)?);
        }
        Ok(Self {
            messages: list(cloned),
            model: self.model.clone(),
            capability: self.capability.clone(),
        })
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("capability", self.get_capability()),
                ("messages", Value::Array(self.messages.clone())),
                ("model", self.model.clone()),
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
        let Value::Array(messages) = get(properties, "messages")? else {
            return None;
        };
        let model = get(properties, "model")?.clone();
        let capability = get(properties, "capability").and_then(EnumInstance::from_value);
        Some(Self {
            messages: messages.clone(),
            model,
            capability,
        })
    }
}

#[derive(Clone, Debug)]
pub struct AfterGenerateResultEvent {
    pub messages: PhpArray,
    pub model: Value,
    pub capability: Option<EnumInstance>,
    pub result: GenerativeAiResult,
}

impl AfterGenerateResultEvent {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Events\\AfterGenerateResultEvent";

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let a = |i: usize| args.get(i).unwrap_or(&null);
        let messages = req_array(&f, 1, "messages", a(0))?;
        let model = a(1);
        if !is_model_interface(model) {
            return Err(type_error(&f, 2, "model", MODEL_INTERFACE, model));
        }
        let capability = enum_arg(&f, 3, "capability", CAPABILITY_ENUM, true, a(2))?;
        let result = GenerativeAiResult::from_value(a(3))
            .ok_or_else(|| type_error(&f, 4, "result", GenerativeAiResult::CLASS, a(3)))?;
        Ok(Self {
            messages,
            model: model.clone(),
            capability,
            result,
        })
    }

    pub fn get_messages(&self) -> Value {
        Value::Array(self.messages.clone())
    }

    pub fn get_model(&self) -> Value {
        self.model.clone()
    }

    pub fn get_capability(&self) -> Value {
        self.capability
            .as_ref()
            .map_or(Value::Null, EnumInstance::to_value)
    }

    pub fn get_result(&self) -> Value {
        self.result.to_value()
    }

    pub fn clone_php(&self) -> Result<Self, Thrown> {
        let mut cloned = Vec::new();
        for (_, v) in self.messages.iter() {
            cloned.push(clone_php_value(v)?);
        }
        Ok(Self {
            messages: list(cloned),
            model: self.model.clone(),
            capability: self.capability.clone(),
            result: self.result.clone_php()?,
        })
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("capability", self.get_capability()),
                ("messages", Value::Array(self.messages.clone())),
                ("model", self.model.clone()),
                ("result", self.result.to_value()),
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
        let Value::Array(messages) = get(properties, "messages")? else {
            return None;
        };
        let model = get(properties, "model")?.clone();
        let capability = get(properties, "capability").and_then(EnumInstance::from_value);
        let result = GenerativeAiResult::from_value(get(properties, "result")?)?;
        Some(Self {
            messages: messages.clone(),
            model,
            capability,
            result,
        })
    }
}
