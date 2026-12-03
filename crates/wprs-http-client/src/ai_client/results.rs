//! `GenerativeAiResult` and `GenerativeAiOperation`.
use super::dto::{is_array_shape, validate_from_array_data};
use super::enums::{EnumInstance, enum_def};
use super::files::File;
use super::messages::{Candidate, Message, MessagePart};
use super::obj::*;
use super::providers::{ModelMetadata, ProviderMetadata, TokenUsage, clone_php_value};
use super::{bad_method_call, invalid_arg, key, req_array, strict_string, type_error, weak_string};
use crate::requests::Thrown;
use wprs_php::{Key, PhpArray, Value};

const STATE_ENUM: &str = "WordPress\\AiClient\\Operations\\Enums\\OperationStateEnum";
const AI_RUNTIME_ERR: &str = "WordPress\\AiClient\\Common\\Exception\\RuntimeException";

fn ai_runtime(msg: impl Into<String>) -> Thrown {
    Thrown {
        class: AI_RUNTIME_ERR,
        message: msg.into(),
    }
}

fn s(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn text(strict: bool, f: &str, pos: usize, name: &str, v: &Value) -> Result<Vec<u8>, Thrown> {
    if strict {
        strict_string(f, pos, name, v)
    } else {
        weak_string(f, pos, name, v)
    }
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

fn shape_array(v: &Value) -> Result<PhpArray, Thrown> {
    req_array(
        "WordPress\\AiClient\\Common\\AbstractDataTransferObject::isArrayShape",
        1,
        "array",
        v,
    )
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

fn call_get_message(v: &Value) -> Result<Message, Thrown> {
    if let Some(c) = Candidate::from_value(v) {
        return Ok(c.message);
    }
    if let Value::Object { class, .. } = v {
        if enum_def(class).is_some() {
            return Err(bad_method_call(format!(
                "Method {class}::getMessage does not exist"
            )));
        }
        return Err(Thrown {
            class: "Error",
            message: format!("Call to undefined method {class}::getMessage()"),
        });
    }
    Err(Thrown {
        class: "Error",
        message: format!(
            "Call to a member function getMessage() on {}",
            php_member_call_type(v)
        ),
    })
}

fn extract_part(v: &Value) -> Result<MessagePart, Thrown> {
    if let Some(mp) = MessagePart::from_value(v) {
        return Ok(mp);
    }
    if let Value::Object { class, .. } = v {
        if enum_def(class).is_some() {
            return Err(bad_method_call(format!(
                "Method {class}::getChannel does not exist"
            )));
        }
        return Err(Thrown {
            class: "Error",
            message: format!("Call to undefined method {class}::getChannel()"),
        });
    }
    Err(Thrown {
        class: "Error",
        message: format!(
            "Call to a member function getChannel() on {}",
            php_member_call_type(v)
        ),
    })
}

// ============================================================================
// GenerativeAiResult
// ============================================================================

#[derive(Clone, Debug)]
pub struct GenerativeAiResult {
    pub id: Vec<u8>,
    pub candidates: PhpArray,
    pub token_usage: TokenUsage,
    pub provider_metadata: ProviderMetadata,
    pub model_metadata: ModelMetadata,
    pub additional_data: PhpArray,
}

impl GenerativeAiResult {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Results\\DTO\\GenerativeAiResult";

    pub fn new(args: &[Value], strict: bool) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let a = |i: usize| args.get(i).unwrap_or(&null);
        let id = text(strict, &f, 1, "id", a(0))?;
        let candidates = req_array(&f, 2, "candidates", a(1))?;
        let token_usage = TokenUsage::from_value(a(2))
            .ok_or_else(|| type_error(&f, 3, "tokenUsage", TokenUsage::CLASS, a(2)))?;
        let provider_metadata = ProviderMetadata::from_value(a(3))
            .ok_or_else(|| type_error(&f, 4, "providerMetadata", ProviderMetadata::CLASS, a(3)))?;
        let model_metadata = ModelMetadata::from_value(a(4))
            .ok_or_else(|| type_error(&f, 5, "modelMetadata", ModelMetadata::CLASS, a(4)))?;
        let additional_data = if args.len() > 5 {
            req_array(&f, 6, "additionalData", a(5))?
        } else {
            PhpArray::new()
        };
        if candidates.is_empty() {
            return Err(invalid_arg("At least one candidate must be provided"));
        }
        Ok(Self {
            id,
            candidates,
            token_usage,
            provider_metadata,
            model_metadata,
            additional_data,
        })
    }

    pub fn get_id(&self) -> Vec<u8> {
        self.id.clone()
    }

    pub fn get_candidates(&self) -> Value {
        Value::Array(self.candidates.clone())
    }

    pub fn get_token_usage(&self) -> Value {
        self.token_usage.to_value()
    }

    pub fn get_provider_metadata(&self) -> Value {
        self.provider_metadata.to_value()
    }

    pub fn get_model_metadata(&self) -> Value {
        self.model_metadata.to_value()
    }

    pub fn get_additional_data(&self) -> Value {
        Value::Array(self.additional_data.clone())
    }

    pub fn get_candidate_count(&self) -> i64 {
        self.candidates.iter().count() as i64
    }

    pub fn has_multiple_candidates(&self) -> bool {
        self.get_candidate_count() > 1
    }

    fn first_message(&self) -> Result<Message, Thrown> {
        let first = self.candidates.get(&Key::Int(0)).unwrap_or(&Value::Null);
        call_get_message(first)
    }

    pub fn to_text(&self) -> Result<Vec<u8>, Thrown> {
        let msg = self.first_message()?;
        for (_, part) in msg.parts.iter() {
            let mp = extract_part(part)?;
            if mp.channel.value == b"content"
                && let Some(t) = mp.text
            {
                return Ok(t);
            }
        }
        Err(ai_runtime("No text content found in first candidate"))
    }

    pub fn to_file(&self) -> Result<File, Thrown> {
        let msg = self.first_message()?;
        for (_, part) in msg.parts.iter() {
            let mp = extract_part(part)?;
            if mp.channel.value == b"content"
                && let Some(f) = mp.file
            {
                return Ok(f);
            }
        }
        Err(ai_runtime("No file content found in first candidate"))
    }

    pub fn to_image_file(&self) -> Result<File, Thrown> {
        let file = self.to_file()?;
        if !file.is_image() {
            return Err(ai_runtime(format!(
                "File is not an image. MIME type: {}",
                String::from_utf8_lossy(&file.mime_type.to_string_bytes())
            )));
        }
        Ok(file)
    }

    pub fn to_audio_file(&self) -> Result<File, Thrown> {
        let file = self.to_file()?;
        if !file.is_audio() {
            return Err(ai_runtime(format!(
                "File is not an audio file. MIME type: {}",
                String::from_utf8_lossy(&file.mime_type.to_string_bytes())
            )));
        }
        Ok(file)
    }

    pub fn to_video_file(&self) -> Result<File, Thrown> {
        let file = self.to_file()?;
        if !file.is_video() {
            return Err(ai_runtime(format!(
                "File is not a video file. MIME type: {}",
                String::from_utf8_lossy(&file.mime_type.to_string_bytes())
            )));
        }
        Ok(file)
    }

    pub fn to_message(&self) -> Result<Message, Thrown> {
        self.first_message()
    }

    pub fn to_texts(&self) -> Result<PhpArray, Thrown> {
        let mut texts = Vec::new();
        for (_, cand) in self.candidates.iter() {
            let msg = call_get_message(cand)?;
            for (_, part) in msg.parts.iter() {
                let mp = extract_part(part)?;
                if mp.channel.value == b"content"
                    && let Some(t) = mp.text
                {
                    texts.push(Value::String(t));
                    break;
                }
            }
        }
        Ok(list(texts))
    }

    pub fn to_files_vec(&self) -> Result<Vec<File>, Thrown> {
        let mut files = Vec::new();
        for (_, cand) in self.candidates.iter() {
            let msg = call_get_message(cand)?;
            for (_, part) in msg.parts.iter() {
                let mp = extract_part(part)?;
                if mp.channel.value == b"content"
                    && let Some(f) = mp.file
                {
                    files.push(f);
                    break;
                }
            }
        }
        Ok(files)
    }

    pub fn to_files(&self) -> Result<PhpArray, Thrown> {
        Ok(list(
            self.to_files_vec()?
                .into_iter()
                .map(|f| f.to_value())
                .collect(),
        ))
    }

    pub fn to_image_files(&self) -> Result<PhpArray, Thrown> {
        Ok(list(
            self.to_files_vec()?
                .into_iter()
                .filter(File::is_image)
                .map(|f| f.to_value())
                .collect(),
        ))
    }

    pub fn to_audio_files(&self) -> Result<PhpArray, Thrown> {
        Ok(list(
            self.to_files_vec()?
                .into_iter()
                .filter(File::is_audio)
                .map(|f| f.to_value())
                .collect(),
        ))
    }

    pub fn to_video_files(&self) -> Result<PhpArray, Thrown> {
        Ok(list(
            self.to_files_vec()?
                .into_iter()
                .filter(File::is_video)
                .map(|f| f.to_value())
                .collect(),
        ))
    }

    pub fn to_messages(&self) -> Result<PhpArray, Thrown> {
        let f = format!("{}::{}\\{{closure}}", Self::CLASS, ns_of(Self::CLASS));
        let mut msgs = Vec::new();
        for (_, cand) in self.candidates.iter() {
            object_arg(&f, 1, "candidate", Candidate::CLASS, false, cand)?;
            let c = Candidate::from_value(cand)
                .ok_or_else(|| type_error(&f, 1, "candidate", Candidate::CLASS, cand))?;
            msgs.push(c.message.to_value());
        }
        Ok(list(msgs))
    }

    pub fn get_json_schema() -> PhpArray {
        kv(&[
            ("type", s("object")),
            (
                "properties",
                Value::Array(kv(&[
                    (
                        "id",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            ("description", s("Unique identifier for this result.")),
                        ])),
                    ),
                    (
                        "candidates",
                        Value::Array(kv(&[
                            ("type", s("array")),
                            ("items", Value::Array(Candidate::get_json_schema())),
                            ("minItems", Value::Int(1)),
                            ("description", s("The generated candidates.")),
                        ])),
                    ),
                    ("tokenUsage", Value::Array(TokenUsage::get_json_schema())),
                    (
                        "providerMetadata",
                        Value::Array(ProviderMetadata::get_json_schema()),
                    ),
                    (
                        "modelMetadata",
                        Value::Array(ModelMetadata::get_json_schema()),
                    ),
                    (
                        "additionalData",
                        Value::Array(kv(&[
                            ("type", s("object")),
                            ("additionalProperties", Value::Bool(true)),
                            (
                                "description",
                                s("Additional data included in the API response."),
                            ),
                        ])),
                    ),
                ])),
            ),
            (
                "required",
                Value::Array(list(vec![
                    s("id"),
                    s("candidates"),
                    s("tokenUsage"),
                    s("providerMetadata"),
                    s("modelMetadata"),
                ])),
            ),
        ])
    }

    pub fn to_array(&self) -> Result<PhpArray, Thrown> {
        let f = format!("{}::{}\\{{closure}}", Self::CLASS, ns_of(Self::CLASS));
        let mut cands = PhpArray::new();
        for (k, v) in self.candidates.iter() {
            object_arg(&f, 1, "candidate", Candidate::CLASS, false, v)?;
            let c = Candidate::from_value(v)
                .ok_or_else(|| type_error(&f, 1, "candidate", Candidate::CLASS, v))?;
            cands.insert(k.clone(), Value::Array(c.to_array()?));
        }
        Ok(kv(&[
            ("id", Value::String(self.id.clone())),
            ("candidates", Value::Array(cands)),
            ("tokenUsage", Value::Array(self.token_usage.to_array())),
            (
                "providerMetadata",
                Value::Array(self.provider_metadata.to_array()),
            ),
            (
                "modelMetadata",
                Value::Array(self.model_metadata.to_array()?),
            ),
            ("additionalData", Value::Array(self.additional_data.clone())),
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
            &[
                "id",
                "candidates",
                "tokenUsage",
                "providerMetadata",
                "modelMetadata",
            ],
        )?;
        let cands_in = array_map_input(get(array, "candidates").unwrap_or(&Value::Null))?;
        let mut cands = PhpArray::new();
        for (k, v) in cands_in.iter() {
            let Value::Array(data) = v else {
                return Err(closure_type_error(Self::CLASS, "candidateData", "array", v));
            };
            cands.insert(k.clone(), Candidate::from_array(data)?.to_value());
        }
        let tu = TokenUsage::from_array_value(get(array, "tokenUsage").unwrap_or(&Value::Null))?;
        let pm = ProviderMetadata::from_array_value(
            get(array, "providerMetadata").unwrap_or(&Value::Null),
        )?;
        let mm =
            ModelMetadata::from_array_value(get(array, "modelMetadata").unwrap_or(&Value::Null))?;
        let add = match get_set(array, "additionalData") {
            Some(v) => v.clone(),
            None => Value::Array(PhpArray::new()),
        };
        Self::new(
            &[
                get(array, "id").cloned().unwrap_or(Value::Null),
                Value::Array(cands),
                tu.to_value(),
                pm.to_value(),
                mm.to_value(),
                add,
            ],
            true,
        )
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        is_array_shape(Self::from_array(&shape_array(arg)?))
    }

    pub fn clone_php(&self) -> Result<Self, Thrown> {
        let mut cloned = Vec::new();
        for (_, v) in self.candidates.iter() {
            cloned.push(clone_php_value(v)?);
        }
        Ok(Self {
            id: self.id.clone(),
            candidates: list(cloned),
            token_usage: self.token_usage.clone(),
            provider_metadata: self.provider_metadata.clone(),
            model_metadata: self.model_metadata.clone_php()?,
            additional_data: self.additional_data.clone(),
        })
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("additionalData", Value::Array(self.additional_data.clone())),
                ("candidates", Value::Array(self.candidates.clone())),
                ("id", Value::String(self.id.clone())),
                ("modelMetadata", self.model_metadata.to_value()),
                ("providerMetadata", self.provider_metadata.to_value()),
                ("tokenUsage", self.token_usage.to_value()),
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
        let Value::String(id) = get(properties, "id")? else {
            return None;
        };
        let Value::Array(candidates) = get(properties, "candidates")? else {
            return None;
        };
        let token_usage = TokenUsage::from_value(get(properties, "tokenUsage")?)?;
        let provider_metadata = ProviderMetadata::from_value(get(properties, "providerMetadata")?)?;
        let model_metadata = ModelMetadata::from_value(get(properties, "modelMetadata")?)?;
        let Value::Array(additional_data) = get(properties, "additionalData")? else {
            return None;
        };
        Some(Self {
            id: id.clone(),
            candidates: candidates.clone(),
            token_usage,
            provider_metadata,
            model_metadata,
            additional_data: additional_data.clone(),
        })
    }
}

// ============================================================================
// GenerativeAiOperation
// ============================================================================

#[derive(Clone, Debug)]
pub struct GenerativeAiOperation {
    pub id: Vec<u8>,
    pub state: EnumInstance,
    pub result: Option<GenerativeAiResult>,
}

impl GenerativeAiOperation {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Operations\\DTO\\GenerativeAiOperation";

    pub fn new(args: &[Value], strict: bool) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let a = |i: usize| args.get(i).unwrap_or(&null);
        let id = text(strict, &f, 1, "id", a(0))?;
        let state = enum_arg(&f, 2, "state", STATE_ENUM, false, a(1))?.unwrap();
        let result = match a(2) {
            Value::Null => None,
            v => Some(GenerativeAiResult::from_value(v).ok_or_else(|| {
                type_error(
                    &f,
                    3,
                    "result",
                    &format!("?{}", GenerativeAiResult::CLASS),
                    v,
                )
            })?),
        };
        Ok(Self { id, state, result })
    }

    pub fn clone_php(&self) -> Result<Self, Thrown> {
        let result = match &self.result {
            Some(r) => Some(r.clone_php()?),
            None => None,
        };
        Ok(Self {
            id: self.id.clone(),
            state: self.state.clone(),
            result,
        })
    }

    pub fn get_id(&self) -> Vec<u8> {
        self.id.clone()
    }

    pub fn get_state(&self) -> Value {
        self.state.to_value()
    }

    pub fn get_result(&self) -> Value {
        self.result
            .as_ref()
            .map_or(Value::Null, GenerativeAiResult::to_value)
    }

    pub fn get_json_schema() -> PhpArray {
        let succeeded = Value::Array(kv(&[
            ("type", s("object")),
            (
                "properties",
                Value::Array(kv(&[
                    (
                        "id",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            ("description", s("Unique identifier for this operation.")),
                        ])),
                    ),
                    (
                        "state",
                        Value::Array(kv(&[("type", s("string")), ("const", s("succeeded"))])),
                    ),
                    (
                        "result",
                        Value::Array(GenerativeAiResult::get_json_schema()),
                    ),
                ])),
            ),
            (
                "required",
                Value::Array(list(vec![s("id"), s("state"), s("result")])),
            ),
            ("additionalProperties", Value::Bool(false)),
        ]));
        let other = Value::Array(kv(&[
            ("type", s("object")),
            (
                "properties",
                Value::Array(kv(&[
                    (
                        "id",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            ("description", s("Unique identifier for this operation.")),
                        ])),
                    ),
                    (
                        "state",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            (
                                "enum",
                                Value::Array(list(vec![
                                    s("starting"),
                                    s("processing"),
                                    s("failed"),
                                    s("canceled"),
                                ])),
                            ),
                            ("description", s("The current state of the operation.")),
                        ])),
                    ),
                ])),
            ),
            ("required", Value::Array(list(vec![s("id"), s("state")]))),
            ("additionalProperties", Value::Bool(false)),
        ]));
        kv(&[("oneOf", Value::Array(list(vec![succeeded, other])))])
    }

    pub fn to_array(&self) -> Result<PhpArray, Thrown> {
        let mut data = kv(&[
            ("id", Value::String(self.id.clone())),
            ("state", Value::String(self.state.value.clone())),
        ]);
        if let Some(r) = &self.result {
            data.insert(key(b"result"), Value::Array(r.to_array()?));
        }
        Ok(data)
    }

    pub fn from_array_value(arg: &Value) -> Result<Self, Thrown> {
        let f = format!("{}::fromArray", Self::CLASS);
        Self::from_array(&req_array(&f, 1, "array", arg)?)
    }

    pub fn from_array(array: &PhpArray) -> Result<Self, Thrown> {
        validate_from_array_data(Self::CLASS, array, &["id", "state"])?;
        let state = enum_from_strict(STATE_ENUM, get(array, "state").unwrap_or(&Value::Null))?;
        if state.value == b"succeeded" {
            validate_from_array_data(Self::CLASS, array, &["result"])?;
        }
        let result_val = match get_set(array, "result") {
            Some(v) => GenerativeAiResult::from_array_value(v)?.to_value(),
            None => Value::Null,
        };
        Self::new(
            &[
                get(array, "id").cloned().unwrap_or(Value::Null),
                state.to_value(),
                result_val,
            ],
            true,
        )
    }

    pub fn is_array_shape(arg: &Value) -> Result<bool, Thrown> {
        is_array_shape(Self::from_array(&shape_array(arg)?))
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("id", Value::String(self.id.clone())),
                ("result", self.get_result()),
                ("state", self.state.to_value()),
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
        let Value::String(id) = get(properties, "id")? else {
            return None;
        };
        let state = EnumInstance::from_value(get(properties, "state")?)?;
        let result = get(properties, "result").and_then(GenerativeAiResult::from_value);
        Some(Self {
            id: id.clone(),
            state,
            result,
        })
    }
}
