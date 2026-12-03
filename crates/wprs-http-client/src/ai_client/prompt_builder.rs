//! `WordPress\AiClient\Builders\PromptBuilder`: the configuration, message-building
//! and preference helpers. The provider-backed generation methods need a live
//! `ProviderRegistry` and model, which this port does not model.
//!
//! The builder methods run in the caller's typing mode (weak for the oracle's
//! `eval`, strict for the library), exactly as in `MessageBuilder`.
use super::enums::{EnumInstance, enum_def};
use super::files::File;
use super::http::RequestOptions;
use super::messages::{Message, MessagePart};
use super::model_config::{ModelConfig, weak_float, weak_int};
use super::obj::*;
use super::providers::clone_php_value;
use super::requirements::DUMMY_MODEL_CLASS;
use super::tools::{FunctionDeclaration, FunctionResponse, WebSearch};
use super::{invalid_arg, req_array, type_error, weak_opt_int, weak_opt_string, weak_string};
use crate::requests::Thrown;
use wprs_php::{Key, PhpArray, Value};

pub const REGISTRY_CLASS: &str = "WordPress\\AiClient\\Providers\\ProviderRegistry";
pub const DISPATCHER_CLASS: &str = "WprsDummyEventDispatcher";
const ROLE_ENUM: &str = "WordPress\\AiClient\\Messages\\Enums\\MessageRoleEnum";
const MODALITY_ENUM: &str = "WordPress\\AiClient\\Messages\\Enums\\ModalityEnum";
const CAPABILITY_ENUM: &str = "WordPress\\AiClient\\Providers\\Models\\Enums\\CapabilityEnum";
const FILE_TYPE_ENUM: &str = "WordPress\\AiClient\\Files\\Enums\\FileTypeEnum";
const ORIENTATION_ENUM: &str = "WordPress\\AiClient\\Files\\Enums\\MediaOrientationEnum";
/// The id the oracle's dummy model reports for its provider.
pub const DUMMY_PROVIDER_ID: &str = "dummy-provider";

fn enum_val(class: &str, val: &str) -> EnumInstance {
    EnumInstance::from(
        enum_def(class).expect("enum"),
        &Value::String(val.as_bytes().to_vec()),
    )
    .expect("valid enum value")
}

fn php_trim(bytes: &[u8]) -> Vec<u8> {
    let is_ws = |b: &u8| matches!(*b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
    let start = bytes.iter().position(|b| !is_ws(b)).unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !is_ws(b))
        .map_or(start, |i| i + 1);
    bytes[start..end].to_vec()
}

fn push(arr: &mut PhpArray, v: Value) {
    let next = arr
        .iter()
        .filter_map(|(k, _)| match k {
            Key::Int(i) if *i >= 0 => Some(*i + 1),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    arr.insert(Key::Int(next), v);
}

/// A variadic parameter: its TypeError names no parameter.
fn variadic_err(mut e: Thrown, name: &str) -> Thrown {
    e.message = e.message.replace(&format!(" (${name})"), "");
    e
}

fn is_message(v: &Value) -> bool {
    Message::from_value(v).is_some()
}

fn message_arg(f: &str, pos: usize, v: &Value) -> Result<Message, Thrown> {
    Message::from_value(v).ok_or_else(|| {
        variadic_err(
            type_error(f, pos, "messages", Message::CLASS, v),
            "messages",
        )
    })
}

fn part_arg(f: &str, pos: usize, v: &Value) -> Result<MessagePart, Thrown> {
    MessagePart::from_value(v)
        .ok_or_else(|| variadic_err(type_error(f, pos, "parts", MessagePart::CLASS, v), "parts"))
}

#[derive(Clone, Debug)]
pub struct PromptBuilder {
    pub registry: Value,
    pub messages: PhpArray,
    pub model: Value,
    pub model_preference_keys: PhpArray,
    pub provider_id_or_class_name: Option<Vec<u8>>,
    pub model_config: ModelConfig,
    pub request_options: Option<RequestOptions>,
    pub event_dispatcher: Value,
}

impl PromptBuilder {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Builders\\PromptBuilder";

    /// `__construct( ProviderRegistry $registry, $prompt = null, ?EventDispatcherInterface $eventDispatcher = null )`.
    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let a = |i: usize| args.get(i).unwrap_or(&null);
        object_arg(&f, 1, "registry", REGISTRY_CLASS, false, a(0))?;
        let dispatcher = match a(2) {
            Value::Null => Value::Null,
            v @ Value::Object { class, .. } if class == DISPATCHER_CLASS => v.clone(),
            other => {
                return Err(type_error(
                    &f,
                    3,
                    "eventDispatcher",
                    "?WordPress\\AiClientDependencies\\Psr\\EventDispatcher\\EventDispatcherInterface",
                    other,
                ));
            }
        };
        let mut b = Self {
            registry: a(0).clone(),
            messages: PhpArray::new(),
            model: Value::Null,
            model_preference_keys: PhpArray::new(),
            provider_id_or_class_name: None,
            model_config: ModelConfig::default(),
            request_options: None,
            event_dispatcher: dispatcher,
        };
        let prompt = a(1);
        if matches!(prompt, Value::Null) {
            return Ok(b);
        }
        if Self::is_messages_list(prompt) {
            if let Value::Array(items) = prompt {
                b.messages = items.clone();
            }
            return Ok(b);
        }
        let msg = Self::parse_message(prompt, &enum_val(ROLE_ENUM, "user"))?;
        push(&mut b.messages, msg.to_value());
        Ok(b)
    }

    /// `__clone()`.
    pub fn clone_php(&self) -> Result<Self, Thrown> {
        let mut cloned = Vec::new();
        for (_, m) in self.messages.iter() {
            cloned.push(clone_php_value(m)?);
        }
        let mut out = self.clone();
        out.messages = list(cloned);
        Ok(out)
    }

    // ----- message building -------------------------------------------------

    /// The protected `appendPartToMessages( MessagePart $part )`.
    pub fn append_part_to_messages(&mut self, part: &Value) -> Result<(), Thrown> {
        let f = format!("{}::appendPartToMessages", Self::CLASS);
        part_arg_named(&f, part)?;
        let last = self.messages.iter().last().map(|(_, v)| v.clone());
        if let Some(last) = last
            && let Some(m) = Message::from_value(&last)
            && m.role.value == b"user"
        {
            // array_pop() then append: the new message goes in the same slot.
            let mut keys: Vec<Key> = self.messages.iter().map(|(k, _)| k.clone()).collect();
            let last_key = keys.pop().expect("non-empty");
            self.messages.remove(&last_key);
            let renewed = m.with_part(std::slice::from_ref(part))?;
            push(&mut self.messages, renewed.to_value());
            return Ok(());
        }
        let user = Message::new_user(&[Value::Array(list(vec![part.clone()]))])?;
        push(&mut self.messages, user.to_value());
        Ok(())
    }

    pub fn with_text(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::withText", Self::CLASS);
        let text = weak_string(&f, 1, "text", args.first().unwrap_or(&Value::Null))?;
        let part = MessagePart::new(&[Value::String(text)], true)?;
        self.append_part_to_messages(&part.to_value())
    }

    pub fn with_file(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::withFile", Self::CLASS);
        let null = Value::Null;
        let a0 = args.first().unwrap_or(&null);
        let mime = weak_opt_string(&f, 2, "mimeType", args.get(1).unwrap_or(&null))?;
        let file = match File::from_value(a0) {
            Some(existing) => existing,
            None => File::new(&[a0.clone(), mime.map_or(Value::Null, Value::String)], true)?,
        };
        let part = MessagePart::new(&[file.to_value()], true)?;
        self.append_part_to_messages(&part.to_value())
    }

    pub fn with_function_response(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::withFunctionResponse", Self::CLASS);
        let a0 = args.first().unwrap_or(&Value::Null);
        object_arg(
            &f,
            1,
            "functionResponse",
            FunctionResponse::CLASS,
            false,
            a0,
        )?;
        let part = MessagePart::new(std::slice::from_ref(a0), true)?;
        self.append_part_to_messages(&part.to_value())
    }

    pub fn with_message_parts(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::withMessageParts", Self::CLASS);
        for (i, a) in args.iter().enumerate() {
            part_arg(&f, i + 1, a)?;
        }
        for a in args {
            self.append_part_to_messages(a)?;
        }
        Ok(())
    }

    pub fn with_history(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::withHistory", Self::CLASS);
        for (i, a) in args.iter().enumerate() {
            message_arg(&f, i + 1, a)?;
        }
        let mut merged: Vec<Value> = args.to_vec();
        merged.extend(self.messages.iter().map(|(_, v)| v.clone()));
        self.messages = list(merged);
        Ok(())
    }

    // ----- model selection ---------------------------------------------------

    pub fn using_model(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::usingModel", Self::CLASS);
        let a0 = args.first().unwrap_or(&Value::Null);
        if object_arg(&f, 1, "model", DUMMY_MODEL_CLASS, false, a0).is_err() {
            return Err(type_error(
                &f,
                1,
                "model",
                "WordPress\\AiClient\\Providers\\Models\\Contracts\\ModelInterface",
                a0,
            ));
        }
        self.model = a0.clone();
        // The dummy model's getConfig() is an empty ModelConfig.
        let model_cfg = ModelConfig::default().to_array();
        let merged = array_merge(&model_cfg, &self.model_config.to_array());
        self.model_config = ModelConfig::from_array(&Value::Array(merged))?;
        Ok(())
    }

    pub fn using_model_preference(&mut self, args: &[Value]) -> Result<(), Thrown> {
        if args.is_empty() {
            return Err(invalid_arg(
                "At least one model preference must be provided.",
            ));
        }
        let mut keys = Vec::new();
        for pref in args {
            let key = match pref {
                Value::Array(items) => {
                    if !array_is_list(items) || items.iter().count() != 2 {
                        return Err(invalid_arg(
                            "Model preference tuple must contain model identifier and provider ID.",
                        ));
                    }
                    let provider_id = items.get(&Key::Int(0)).cloned().unwrap_or(Value::Null);
                    let model_id = items.get(&Key::Int(1)).cloned().unwrap_or(Value::Null);
                    let model_id = Self::normalize(&model_id, None)?;
                    let provider_id = Self::normalize(
                        &provider_id,
                        Some("Model preference provider identifiers cannot be empty."),
                    )?;
                    provider_model_key(&provider_id, &model_id)
                }
                Value::Object { class, properties } if class == DUMMY_MODEL_CLASS => {
                    let model_id = get(properties, "id")
                        .map(Value::to_string_bytes)
                        .unwrap_or_default();
                    provider_model_key(DUMMY_PROVIDER_ID.as_bytes(), &model_id)
                }
                Value::String(_) => {
                    let id = Self::normalize(pref, None)?;
                    let mut k = b"model::".to_vec();
                    k.extend(id);
                    k
                }
                _ => {
                    return Err(invalid_arg(
                        "Model preferences must be model identifiers, instances of ModelInterface, or provider/model tuples.",
                    ));
                }
            };
            keys.push(Value::String(key));
        }
        self.model_preference_keys = list(keys);
        Ok(())
    }

    pub fn using_model_config(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::usingModelConfig", Self::CLASS);
        let a0 = args.first().unwrap_or(&Value::Null);
        object_arg(&f, 1, "config", ModelConfig::CLASS, false, a0)?;
        let provided = ModelConfig::from_value(a0)
            .ok_or_else(|| type_error(&f, 1, "config", ModelConfig::CLASS, a0))?
            .to_array();
        let merged = array_merge(&provided, &self.model_config.to_array());
        self.model_config = ModelConfig::from_array(&Value::Array(merged))?;
        Ok(())
    }

    pub fn using_provider(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::usingProvider", Self::CLASS);
        self.provider_id_or_class_name = Some(weak_string(
            &f,
            1,
            "providerIdOrClassName",
            args.first().unwrap_or(&Value::Null),
        )?);
        Ok(())
    }

    // ----- ModelConfig passthrough ------------------------------------------

    pub fn using_system_instruction(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::usingSystemInstruction", Self::CLASS);
        let v = weak_string(
            &f,
            1,
            "systemInstruction",
            args.first().unwrap_or(&Value::Null),
        )?;
        self.model_config
            .set_system_instruction(&Value::String(v), true)
    }

    pub fn using_max_tokens(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::usingMaxTokens", Self::CLASS);
        let v = weak_int(&f, 1, "maxTokens", args.first().unwrap_or(&Value::Null))?;
        self.model_config.set_max_tokens(&Value::Int(v), true)
    }

    pub fn using_temperature(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::usingTemperature", Self::CLASS);
        let v = weak_float(&f, 1, "temperature", args.first().unwrap_or(&Value::Null))?;
        self.model_config.set_temperature(&Value::Float(v), true)
    }

    pub fn using_top_p(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::usingTopP", Self::CLASS);
        let v = weak_float(&f, 1, "topP", args.first().unwrap_or(&Value::Null))?;
        self.model_config.set_top_p(&Value::Float(v), true)
    }

    pub fn using_top_k(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::usingTopK", Self::CLASS);
        let v = weak_int(&f, 1, "topK", args.first().unwrap_or(&Value::Null))?;
        self.model_config.set_top_k(&Value::Int(v), true)
    }

    pub fn using_stop_sequences(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::usingStopSequences", Self::CLASS);
        let mut seqs = Vec::new();
        for (i, a) in args.iter().enumerate() {
            let s = weak_string(&f, i + 1, "stopSequences", a)
                .map_err(|e| variadic_err(e, "stopSequences"))?;
            seqs.push(Value::String(s));
        }
        self.model_config
            .set_stop_sequences(&Value::Array(list(seqs)))
    }

    pub fn using_candidate_count(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::usingCandidateCount", Self::CLASS);
        let v = weak_int(
            &f,
            1,
            "candidateCount",
            args.first().unwrap_or(&Value::Null),
        )?;
        self.model_config.set_candidate_count(&Value::Int(v), true)
    }

    pub fn using_function_declarations(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::usingFunctionDeclarations", Self::CLASS);
        let mut decls = Vec::new();
        for (i, a) in args.iter().enumerate() {
            decls.push(FunctionDeclaration::from_value(a).ok_or_else(|| {
                variadic_err(
                    type_error(
                        &f,
                        i + 1,
                        "functionDeclarations",
                        FunctionDeclaration::CLASS,
                        a,
                    ),
                    "functionDeclarations",
                )
            })?);
        }
        self.model_config.set_function_declarations_raw(true, decls)
    }

    pub fn using_presence_penalty(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::usingPresencePenalty", Self::CLASS);
        let v = weak_float(
            &f,
            1,
            "presencePenalty",
            args.first().unwrap_or(&Value::Null),
        )?;
        self.model_config
            .set_presence_penalty(&Value::Float(v), true)
    }

    pub fn using_frequency_penalty(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::usingFrequencyPenalty", Self::CLASS);
        let v = weak_float(
            &f,
            1,
            "frequencyPenalty",
            args.first().unwrap_or(&Value::Null),
        )?;
        self.model_config
            .set_frequency_penalty(&Value::Float(v), true)
    }

    pub fn using_web_search(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::usingWebSearch", Self::CLASS);
        let a0 = args.first().unwrap_or(&Value::Null);
        object_arg(&f, 1, "webSearch", WebSearch::CLASS, false, a0)?;
        let ws = WebSearch::from_value(a0)
            .ok_or_else(|| type_error(&f, 1, "webSearch", WebSearch::CLASS, a0))?;
        self.model_config.set_web_search(ws);
        Ok(())
    }

    pub fn using_request_options(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::usingRequestOptions", Self::CLASS);
        let a0 = args.first().unwrap_or(&Value::Null);
        object_arg(&f, 1, "requestOptions", RequestOptions::CLASS, false, a0)?;
        self.request_options = RequestOptions::from_value(a0);
        Ok(())
    }

    pub fn using_top_logprobs(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::usingTopLogprobs", Self::CLASS);
        let top = weak_opt_int(&f, 1, "topLogprobs", args.first().unwrap_or(&Value::Null))?;
        self.model_config.set_logprobs(&Value::Bool(true), true)?;
        if let Some(t) = top {
            self.model_config.set_top_logprobs(&Value::Int(t), true)?;
        }
        Ok(())
    }

    pub fn as_output_mime_type(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::asOutputMimeType", Self::CLASS);
        let v = weak_string(&f, 1, "mimeType", args.first().unwrap_or(&Value::Null))?;
        self.model_config
            .set_output_mime_type(&Value::String(v), true)
    }

    pub fn as_output_schema(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::asOutputSchema", Self::CLASS);
        let v = req_array(&f, 1, "schema", args.first().unwrap_or(&Value::Null))?;
        self.model_config.set_output_schema(&Value::Array(v))
    }

    pub fn as_output_modalities(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::asOutputModalities", Self::CLASS);
        let mods = variadic_enums(&f, "modalities", MODALITY_ENUM, args)?;
        self.model_config
            .set_output_modalities(&Value::Array(list(mods)))
    }

    pub fn as_output_file_type(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::asOutputFileType", Self::CLASS);
        let a0 = args.first().unwrap_or(&Value::Null);
        enum_arg(&f, 1, "fileType", FILE_TYPE_ENUM, false, a0)?;
        self.model_config.set_output_file_type(a0)
    }

    pub fn as_output_media_orientation(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::asOutputMediaOrientation", Self::CLASS);
        let a0 = args.first().unwrap_or(&Value::Null);
        enum_arg(&f, 1, "orientation", ORIENTATION_ENUM, false, a0)?;
        self.model_config.set_output_media_orientation(a0)
    }

    pub fn as_output_media_aspect_ratio(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::asOutputMediaAspectRatio", Self::CLASS);
        let v = weak_string(&f, 1, "aspectRatio", args.first().unwrap_or(&Value::Null))?;
        self.model_config
            .set_output_media_aspect_ratio(&Value::String(v), true)
    }

    pub fn as_output_speech_voice(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::asOutputSpeechVoice", Self::CLASS);
        let v = weak_string(&f, 1, "voice", args.first().unwrap_or(&Value::Null))?;
        self.model_config
            .set_output_speech_voice(&Value::String(v), true)
    }

    pub fn as_json_response(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::asJsonResponse", Self::CLASS);
        let schema = match args.first().unwrap_or(&Value::Null) {
            Value::Null => None,
            Value::Array(a) => Some(a.clone()),
            other => return Err(type_error(&f, 1, "schema", "?array", other)),
        };
        self.model_config
            .set_output_mime_type(&Value::String(b"application/json".to_vec()), true)?;
        if let Some(s) = schema {
            self.model_config.set_output_schema(&Value::Array(s))?;
        }
        Ok(())
    }

    // ----- private helpers ----------------------------------------------------

    /// `inferCapabilityFromOutputModalities()`.
    pub fn infer_capability_from_output_modalities(&self) -> Result<Value, Thrown> {
        let cap = |v: &str| enum_val(CAPABILITY_ENUM, v).to_value();
        let mods = match self.model_config.get_output_modalities() {
            None => return Ok(cap("text_generation")),
            Some(m) if m.is_empty() || m.len() > 1 => return Ok(cap("text_generation")),
            Some(m) => m[0].clone(),
        };
        match mods.value.as_slice() {
            b"text" => Ok(cap("text_generation")),
            b"image" => Ok(cap("image_generation")),
            b"audio" => Ok(cap("speech_generation")),
            b"video" => Ok(cap("video_generation")),
            _ => Err(Thrown {
                class: "WordPress\\AiClient\\Common\\Exception\\RuntimeException",
                message: format!(
                    "Output modality \"{}\" is not yet supported.",
                    String::from_utf8_lossy(&mods.value)
                ),
            }),
        }
    }

    /// `normalizePreferenceIdentifier( $value, string $emptyMessage )`.
    pub fn normalize(value: &Value, empty_message: Option<&str>) -> Result<Vec<u8>, Thrown> {
        let msg = empty_message.unwrap_or("Model preference identifiers cannot be empty.");
        match value {
            Value::String(s) => {
                let t = php_trim(s);
                if t.is_empty() {
                    Err(invalid_arg(msg))
                } else {
                    Ok(t)
                }
            }
            _ => Err(invalid_arg(msg)),
        }
    }

    pub fn normalize_method(args: &[Value]) -> Result<Vec<u8>, Thrown> {
        let f = format!("{}::normalizePreferenceIdentifier", Self::CLASS);
        let empty = match args.get(1) {
            None => None,
            Some(v) => {
                Some(String::from_utf8_lossy(&weak_string(&f, 2, "emptyMessage", v)?).into_owned())
            }
        };
        Self::normalize(args.first().unwrap_or(&Value::Null), empty.as_deref())
    }

    pub fn create_provider_model_preference_key(args: &[Value]) -> Result<Vec<u8>, Thrown> {
        let f = format!("{}::createProviderModelPreferenceKey", Self::CLASS);
        let null = Value::Null;
        let p = weak_string(&f, 1, "providerId", args.first().unwrap_or(&null))?;
        let m = weak_string(&f, 2, "modelId", args.get(1).unwrap_or(&null))?;
        Ok(provider_model_key(&p, &m))
    }

    pub fn create_model_preference_key(args: &[Value]) -> Result<Vec<u8>, Thrown> {
        let f = format!("{}::createModelPreferenceKey", Self::CLASS);
        let m = weak_string(&f, 1, "modelId", args.first().unwrap_or(&Value::Null))?;
        let mut k = b"model::".to_vec();
        k.extend(m);
        Ok(k)
    }

    /// `isMessagesList( $value )`.
    pub fn is_messages_list(value: &Value) -> bool {
        let Value::Array(items) = value else {
            return false;
        };
        !items.is_empty() && array_is_list(items) && items.iter().all(|(_, v)| is_message(v))
    }

    /// `parseMessage( $input, MessageRoleEnum $defaultRole )`.
    pub fn parse_message(input: &Value, default_role: &EnumInstance) -> Result<Message, Thrown> {
        let role = default_role.to_value();
        if let Some(m) = Message::from_value(input) {
            return Ok(m);
        }
        if MessagePart::from_value(input).is_some() {
            return Message::new(&[role, Value::Array(list(vec![input.clone()]))]);
        }
        if let Value::String(text) = input {
            if php_trim(text).is_empty() {
                return Err(invalid_arg("Cannot create a message from an empty string."));
            }
            let part = MessagePart::new(std::slice::from_ref(input), true)?;
            return Message::new(&[role, Value::Array(list(vec![part.to_value()]))]);
        }
        let Value::Array(items) = input else {
            return Err(invalid_arg(
                "Input must be a string, MessagePart, MessagePartArrayShape, a list of string|MessagePart|MessagePartArrayShape, or a Message instance.",
            ));
        };
        if Message::is_array_shape(Message::CLASS, input)? {
            return Message::from_array_for(Message::CLASS, items);
        }
        if MessagePart::is_array_shape(input)? {
            let part = MessagePart::from_array(items)?;
            return Message::new(&[role, Value::Array(list(vec![part.to_value()]))]);
        }
        if !array_is_list(items) {
            return Err(invalid_arg("Array input must be a list array."));
        }
        if items.is_empty() {
            return Err(invalid_arg("Cannot create a message from an empty array."));
        }
        let mut parts = Vec::new();
        for (_, item) in items.iter() {
            if let Value::String(_) = item {
                parts.push(MessagePart::new(std::slice::from_ref(item), true)?.to_value());
            } else if MessagePart::from_value(item).is_some() {
                parts.push(item.clone());
            } else if matches!(item, Value::Array(_)) && MessagePart::is_array_shape(item)? {
                let Value::Array(data) = item else {
                    unreachable!()
                };
                parts.push(MessagePart::from_array(data)?.to_value());
            } else {
                return Err(invalid_arg(
                    "Array items must be strings, MessagePart instances, or MessagePartArrayShape.",
                ));
            }
        }
        Message::new(&[role, Value::Array(list(parts))])
    }

    pub fn parse_message_method(args: &[Value]) -> Result<Message, Thrown> {
        let f = format!("{}::parseMessage", Self::CLASS);
        let null = Value::Null;
        let role = enum_arg(
            &f,
            2,
            "defaultRole",
            ROLE_ENUM,
            false,
            args.get(1).unwrap_or(&null),
        )?
        .expect("not nullable");
        Self::parse_message(args.first().unwrap_or(&null), &role)
    }

    /// `validateMessages()`.
    pub fn validate_messages(&self) -> Result<(), Thrown> {
        if self.messages.is_empty() {
            return Err(invalid_arg(
                "Cannot generate from an empty prompt. Add content using withText() or similar methods.",
            ));
        }
        let first = self.messages.iter().next().map(|(_, v)| v.clone());
        let first = first.as_ref().and_then(Message::from_value);
        let last = self.messages.iter().last().map(|(_, v)| v.clone());
        let last = last.as_ref().and_then(Message::from_value);
        let (Some(first), Some(last)) = (first, last) else {
            return Err(Thrown {
                class: "Error",
                message: "Call to a member function getRole() on non-object".to_owned(),
            });
        };
        if first.role.value != b"user" {
            return Err(invalid_arg(format!(
                "The first message must be from a user role, not from {}",
                String::from_utf8_lossy(&first.role.value)
            )));
        }
        if last.role.value != b"user" {
            return Err(invalid_arg(format!(
                "The last message must be from a user role, not from {}",
                String::from_utf8_lossy(&last.role.value)
            )));
        }
        if last.parts.is_empty() {
            return Err(invalid_arg(
                "The last message must have content parts. Add content using withText() or similar methods.",
            ));
        }
        Ok(())
    }

    /// `includeOutputModalities( ModalityEnum ...$modalities )`.
    pub fn include_output_modalities(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{}::includeOutputModalities", Self::CLASS);
        let mods = variadic_enums(&f, "modalities", MODALITY_ENUM, args)?;
        let existing: Option<Vec<EnumInstance>> = self
            .model_config
            .get_output_modalities()
            .map(|m| m.to_vec());
        let Some(existing) = existing else {
            return self
                .model_config
                .set_output_modalities(&Value::Array(list(mods)));
        };
        // `$toAdd` collects every modality not in the *original* list, duplicates included.
        let original: Vec<Vec<u8>> = existing.iter().map(|e| e.value.clone()).collect();
        let mut to_add_all = Vec::new();
        for m in &mods {
            let v = EnumInstance::from_value(m).expect("enum").value;
            if !original.contains(&v) {
                to_add_all.push(m.clone());
            }
        }
        if !to_add_all.is_empty() {
            let mut merged: Vec<Value> = existing.iter().map(EnumInstance::to_value).collect();
            merged.extend(to_add_all);
            self.model_config
                .set_output_modalities(&Value::Array(list(merged)))?;
        }
        Ok(())
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("registry", self.registry.clone()),
                ("messages", Value::Array(self.messages.clone())),
                ("model", self.model.clone()),
                (
                    "modelPreferenceKeys",
                    Value::Array(self.model_preference_keys.clone()),
                ),
                (
                    "providerIdOrClassName",
                    self.provider_id_or_class_name
                        .clone()
                        .map_or(Value::Null, Value::String),
                ),
                ("modelConfig", self.model_config.to_value()),
                (
                    "requestOptions",
                    self.request_options
                        .as_ref()
                        .map_or(Value::Null, RequestOptions::to_value),
                ),
                ("eventDispatcher", self.event_dispatcher.clone()),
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
            registry: get(properties, "registry")?.clone(),
            messages: match get(properties, "messages")? {
                Value::Array(a) => a.clone(),
                _ => return None,
            },
            model: get(properties, "model")?.clone(),
            model_preference_keys: match get(properties, "modelPreferenceKeys")? {
                Value::Array(a) => a.clone(),
                _ => return None,
            },
            provider_id_or_class_name: match get(properties, "providerIdOrClassName")? {
                Value::String(s) => Some(s.clone()),
                _ => None,
            },
            model_config: ModelConfig::from_value(get(properties, "modelConfig")?)?,
            request_options: RequestOptions::from_value(get(properties, "requestOptions")?),
            event_dispatcher: get(properties, "eventDispatcher")?.clone(),
        })
    }
}

fn part_arg_named(f: &str, v: &Value) -> Result<(), Thrown> {
    object_arg(f, 1, "part", MessagePart::CLASS, false, v).map(|_| ())
}

fn provider_model_key(provider: &[u8], model: &[u8]) -> Vec<u8> {
    let mut k = b"providerModel::".to_vec();
    k.extend_from_slice(provider);
    k.extend_from_slice(b"::");
    k.extend_from_slice(model);
    k
}

fn variadic_enums(f: &str, name: &str, class: &str, args: &[Value]) -> Result<Vec<Value>, Thrown> {
    let mut out = Vec::new();
    for (i, a) in args.iter().enumerate() {
        enum_arg(f, i + 1, name, class, false, a).map_err(|e| variadic_err(e, name))?;
        out.push(a.clone());
    }
    Ok(out)
}

/// `array_merge( $a, $b )` for arrays with string keys (later values win).
fn array_merge(a: &PhpArray, b: &PhpArray) -> PhpArray {
    let mut out = a.clone();
    for (k, v) in b.iter() {
        match k {
            Key::Int(_) => push(&mut out, v.clone()),
            Key::String(_) => out.insert(k.clone(), v.clone()),
        }
    }
    out
}
