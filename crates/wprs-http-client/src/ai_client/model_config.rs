//! `WordPress\AiClient\Providers\Models\DTO\ModelConfig`.
use super::dto::{convert_empty_arrays_to_objects, is_array_shape};
use super::enums::{EnumInstance, enum_def};
use super::tools::{FunctionDeclaration, WebSearch};
use super::{invalid_arg, key, req_array, strict_string, type_error, weak_string};
use crate::requests::Thrown;
use wprs_php::{Key, PhpArray, Value};

const MODALITY_ENUM: &str = "WordPress\\AiClient\\Messages\\Enums\\ModalityEnum";
const FILE_TYPE_ENUM: &str = "WordPress\\AiClient\\Files\\Enums\\FileTypeEnum";
const ORIENTATION_ENUM: &str = "WordPress\\AiClient\\Files\\Enums\\MediaOrientationEnum";

fn s(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn kv(pairs: &[(&str, Value)]) -> PhpArray {
    let mut a = PhpArray::new();
    for (k, v) in pairs {
        a.insert(key(k.as_bytes()), v.clone());
    }
    a
}

fn array_is_list(arr: &PhpArray) -> bool {
    arr.iter()
        .enumerate()
        .all(|(i, (k, _))| matches!(k, Key::Int(n) if *n == i as i64))
}

pub(crate) fn weak_int(func: &str, pos: usize, name: &str, value: &Value) -> Result<i64, Thrown> {
    let fail = || type_error(func, pos, name, "int", value);
    match value {
        Value::Int(i) => Ok(*i),
        Value::Bool(b) => Ok(i64::from(*b)),
        Value::Float(f) if f.is_finite() && f.abs() < 9.0e18 => Ok(f.trunc() as i64),
        Value::String(_) => match value.numeric_value() {
            Some(Value::Int(i)) => Ok(i),
            Some(Value::Float(f)) if f.is_finite() && f.abs() < 9.0e18 => Ok(f.trunc() as i64),
            _ => Err(fail()),
        },
        _ => Err(fail()),
    }
}

pub(crate) fn strict_int(func: &str, pos: usize, name: &str, value: &Value) -> Result<i64, Thrown> {
    match value {
        Value::Int(i) => Ok(*i),
        other => Err(type_error(func, pos, name, "int", other)),
    }
}

pub(crate) fn weak_float(func: &str, pos: usize, name: &str, value: &Value) -> Result<f64, Thrown> {
    let fail = || type_error(func, pos, name, "float", value);
    match value {
        Value::Int(i) => Ok(*i as f64),
        Value::Float(f) => Ok(*f),
        Value::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        Value::String(_) => match value.numeric_value() {
            Some(Value::Int(i)) => Ok(i as f64),
            Some(Value::Float(f)) => Ok(f),
            _ => Err(fail()),
        },
        _ => Err(fail()),
    }
}

pub(crate) fn strict_float(
    func: &str,
    pos: usize,
    name: &str,
    value: &Value,
) -> Result<f64, Thrown> {
    match value {
        Value::Int(i) => Ok(*i as f64),
        Value::Float(f) => Ok(*f),
        other => Err(type_error(func, pos, name, "float", other)),
    }
}

pub(crate) fn weak_bool(func: &str, pos: usize, name: &str, value: &Value) -> Result<bool, Thrown> {
    match value {
        Value::Null | Value::Array(_) | Value::Object { .. } => {
            Err(type_error(func, pos, name, "bool", value))
        }
        other => Ok(other.to_bool()),
    }
}

pub(crate) fn strict_bool(
    func: &str,
    pos: usize,
    name: &str,
    value: &Value,
) -> Result<bool, Thrown> {
    match value {
        Value::Bool(b) => Ok(*b),
        other => Err(type_error(func, pos, name, "bool", other)),
    }
}

fn is_valid_aspect_ratio(raw: &[u8]) -> bool {
    let body = raw.strip_suffix(b"\n").unwrap_or(raw);
    let Some(colon) = body.iter().position(|&b| b == b':') else {
        return false;
    };
    let left = &body[..colon];
    let right = &body[colon + 1..];
    !left.is_empty()
        && !right.is_empty()
        && left.iter().all(|b| b.is_ascii_digit())
        && right.iter().all(|b| b.is_ascii_digit())
}

fn parse_ratio_num(bytes: &[u8]) -> f64 {
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0)
}

/// `WordPress\AiClient\Providers\Models\DTO\ModelConfig`.
#[derive(Clone, Debug, Default)]
pub struct ModelConfig {
    pub output_modalities: Option<Vec<EnumInstance>>,
    pub system_instruction: Option<Vec<u8>>,
    pub candidate_count: Option<i64>,
    pub max_tokens: Option<i64>,
    pub temperature: Option<f64>,
    pub top_p: Option<f64>,
    pub top_k: Option<i64>,
    pub stop_sequences: Option<PhpArray>,
    pub presence_penalty: Option<f64>,
    pub frequency_penalty: Option<f64>,
    pub logprobs: Option<bool>,
    pub top_logprobs: Option<i64>,
    pub function_declarations: Option<Vec<FunctionDeclaration>>,
    pub web_search: Option<WebSearch>,
    pub output_file_type: Option<EnumInstance>,
    pub output_mime_type: Option<Vec<u8>>,
    pub output_schema: Option<PhpArray>,
    pub output_media_orientation: Option<EnumInstance>,
    pub output_media_aspect_ratio: Option<Vec<u8>>,
    pub output_speech_voice: Option<Vec<u8>>,
    pub custom_options: PhpArray,
}

impl ModelConfig {
    pub const CLASS: &'static str = "WordPress\\AiClient\\Providers\\Models\\DTO\\ModelConfig";

    pub fn set_output_modalities(&mut self, arg: &Value) -> Result<(), Thrown> {
        let arr = req_array(
            &format!("{}::setOutputModalities", Self::CLASS),
            1,
            "outputModalities",
            arg,
        )?;
        if !array_is_list(&arr) {
            return Err(invalid_arg("Output modalities must be a list array."));
        }
        let mut out = Vec::new();
        for (_, v) in arr.iter() {
            if let Some(e) = EnumInstance::from_value(v) {
                out.push(e);
            }
        }
        self.output_modalities = Some(out);
        Ok(())
    }

    pub fn get_output_modalities(&self) -> Option<&[EnumInstance]> {
        self.output_modalities.as_deref()
    }

    pub fn set_system_instruction(&mut self, arg: &Value, strict: bool) -> Result<(), Thrown> {
        let f = format!("{}::setSystemInstruction", Self::CLASS);
        self.system_instruction = Some(if strict {
            strict_string(&f, 1, "systemInstruction", arg)?
        } else {
            weak_string(&f, 1, "systemInstruction", arg)?
        });
        Ok(())
    }
    pub fn get_system_instruction(&self) -> Value {
        self.system_instruction
            .clone()
            .map_or(Value::Null, Value::String)
    }

    pub fn set_candidate_count(&mut self, arg: &Value, strict: bool) -> Result<(), Thrown> {
        let f = format!("{}::setCandidateCount", Self::CLASS);
        self.candidate_count = Some(if strict {
            strict_int(&f, 1, "candidateCount", arg)?
        } else {
            weak_int(&f, 1, "candidateCount", arg)?
        });
        Ok(())
    }
    pub fn get_candidate_count(&self) -> Value {
        self.candidate_count.map_or(Value::Null, Value::Int)
    }

    pub fn set_max_tokens(&mut self, arg: &Value, strict: bool) -> Result<(), Thrown> {
        let f = format!("{}::setMaxTokens", Self::CLASS);
        self.max_tokens = Some(if strict {
            strict_int(&f, 1, "maxTokens", arg)?
        } else {
            weak_int(&f, 1, "maxTokens", arg)?
        });
        Ok(())
    }
    pub fn get_max_tokens(&self) -> Value {
        self.max_tokens.map_or(Value::Null, Value::Int)
    }

    pub fn set_temperature(&mut self, arg: &Value, strict: bool) -> Result<(), Thrown> {
        let f = format!("{}::setTemperature", Self::CLASS);
        self.temperature = Some(if strict {
            strict_float(&f, 1, "temperature", arg)?
        } else {
            weak_float(&f, 1, "temperature", arg)?
        });
        Ok(())
    }
    pub fn get_temperature(&self) -> Value {
        self.temperature.map_or(Value::Null, Value::Float)
    }

    pub fn set_top_p(&mut self, arg: &Value, strict: bool) -> Result<(), Thrown> {
        let f = format!("{}::setTopP", Self::CLASS);
        self.top_p = Some(if strict {
            strict_float(&f, 1, "topP", arg)?
        } else {
            weak_float(&f, 1, "topP", arg)?
        });
        Ok(())
    }
    pub fn get_top_p(&self) -> Value {
        self.top_p.map_or(Value::Null, Value::Float)
    }

    pub fn set_top_k(&mut self, arg: &Value, strict: bool) -> Result<(), Thrown> {
        let f = format!("{}::setTopK", Self::CLASS);
        self.top_k = Some(if strict {
            strict_int(&f, 1, "topK", arg)?
        } else {
            weak_int(&f, 1, "topK", arg)?
        });
        Ok(())
    }
    pub fn get_top_k(&self) -> Value {
        self.top_k.map_or(Value::Null, Value::Int)
    }

    pub fn set_stop_sequences(&mut self, arg: &Value) -> Result<(), Thrown> {
        let arr = req_array(
            &format!("{}::setStopSequences", Self::CLASS),
            1,
            "stopSequences",
            arg,
        )?;
        if !array_is_list(&arr) {
            return Err(invalid_arg("Stop sequences must be a list array."));
        }
        self.stop_sequences = Some(arr);
        Ok(())
    }
    pub fn get_stop_sequences(&self) -> Value {
        self.stop_sequences
            .clone()
            .map_or(Value::Null, Value::Array)
    }

    pub fn set_presence_penalty(&mut self, arg: &Value, strict: bool) -> Result<(), Thrown> {
        let f = format!("{}::setPresencePenalty", Self::CLASS);
        self.presence_penalty = Some(if strict {
            strict_float(&f, 1, "presencePenalty", arg)?
        } else {
            weak_float(&f, 1, "presencePenalty", arg)?
        });
        Ok(())
    }
    pub fn get_presence_penalty(&self) -> Value {
        self.presence_penalty.map_or(Value::Null, Value::Float)
    }

    pub fn set_frequency_penalty(&mut self, arg: &Value, strict: bool) -> Result<(), Thrown> {
        let f = format!("{}::setFrequencyPenalty", Self::CLASS);
        self.frequency_penalty = Some(if strict {
            strict_float(&f, 1, "frequencyPenalty", arg)?
        } else {
            weak_float(&f, 1, "frequencyPenalty", arg)?
        });
        Ok(())
    }
    pub fn get_frequency_penalty(&self) -> Value {
        self.frequency_penalty.map_or(Value::Null, Value::Float)
    }

    pub fn set_logprobs(&mut self, arg: &Value, strict: bool) -> Result<(), Thrown> {
        let f = format!("{}::setLogprobs", Self::CLASS);
        self.logprobs = Some(if strict {
            strict_bool(&f, 1, "logprobs", arg)?
        } else {
            weak_bool(&f, 1, "logprobs", arg)?
        });
        Ok(())
    }
    pub fn get_logprobs(&self) -> Value {
        self.logprobs.map_or(Value::Null, Value::Bool)
    }

    pub fn set_top_logprobs(&mut self, arg: &Value, strict: bool) -> Result<(), Thrown> {
        let f = format!("{}::setTopLogprobs", Self::CLASS);
        self.top_logprobs = Some(if strict {
            strict_int(&f, 1, "topLogprobs", arg)?
        } else {
            weak_int(&f, 1, "topLogprobs", arg)?
        });
        Ok(())
    }
    pub fn get_top_logprobs(&self) -> Value {
        self.top_logprobs.map_or(Value::Null, Value::Int)
    }

    pub fn set_function_declarations_raw(
        &mut self,
        is_list: bool,
        decls: Vec<FunctionDeclaration>,
    ) -> Result<(), Thrown> {
        if !is_list {
            return Err(invalid_arg("Function declarations must be a list array."));
        }
        self.function_declarations = Some(decls);
        Ok(())
    }

    pub fn get_function_declarations(&self) -> Option<&[FunctionDeclaration]> {
        self.function_declarations.as_deref()
    }

    pub fn set_web_search(&mut self, ws: WebSearch) {
        self.web_search = Some(ws);
    }
    pub fn get_web_search(&self) -> Option<&WebSearch> {
        self.web_search.as_ref()
    }

    pub fn set_output_file_type(&mut self, arg: &Value) -> Result<(), Thrown> {
        match EnumInstance::from_value(arg) {
            Some(e) if e.class == FILE_TYPE_ENUM => {
                self.output_file_type = Some(e);
                Ok(())
            }
            _ => Err(type_error(
                &format!("{}::setOutputFileType", Self::CLASS),
                1,
                "outputFileType",
                FILE_TYPE_ENUM,
                arg,
            )),
        }
    }
    pub fn get_output_file_type(&self) -> Option<&EnumInstance> {
        self.output_file_type.as_ref()
    }

    pub fn set_output_mime_type(&mut self, arg: &Value, strict: bool) -> Result<(), Thrown> {
        let f = format!("{}::setOutputMimeType", Self::CLASS);
        self.output_mime_type = Some(if strict {
            strict_string(&f, 1, "outputMimeType", arg)?
        } else {
            weak_string(&f, 1, "outputMimeType", arg)?
        });
        Ok(())
    }
    pub fn get_output_mime_type(&self) -> Value {
        self.output_mime_type
            .clone()
            .map_or(Value::Null, Value::String)
    }

    pub fn set_output_schema(&mut self, arg: &Value) -> Result<(), Thrown> {
        let arr = req_array(
            &format!("{}::setOutputSchema", Self::CLASS),
            1,
            "outputSchema",
            arg,
        )?;
        self.output_schema = Some(arr);
        if self.output_mime_type.is_none() {
            self.output_mime_type = Some(b"application/json".to_vec());
        }
        Ok(())
    }
    pub fn get_output_schema(&self) -> Value {
        self.output_schema.clone().map_or(Value::Null, Value::Array)
    }

    pub fn validate_media_orientation_aspect_ratio_compatibility(
        orientation: &EnumInstance,
        aspect_ratio: &[u8],
    ) -> Result<(), Thrown> {
        let ar = String::from_utf8_lossy(aspect_ratio);
        let mut parts = aspect_ratio.splitn(2, |&b| b == b':');
        let p0 = parts.next().unwrap_or(&[]);
        let p1 = parts.next().unwrap_or(&[]);
        let n0 = parse_ratio_num(p0);
        let n1 = parse_ratio_num(p1);
        if orientation.value == b"square" && p0 != p1 {
            return Err(invalid_arg(format!(
                "The aspect ratio \"{ar}\" is not compatible with the square orientation."
            )));
        }
        if orientation.value == b"landscape" && n0 <= n1 {
            return Err(invalid_arg(format!(
                "The aspect ratio \"{ar}\" is not compatible with the landscape orientation."
            )));
        }
        if orientation.value == b"portrait" && n0 >= n1 {
            return Err(invalid_arg(format!(
                "The aspect ratio \"{ar}\" is not compatible with the portrait orientation."
            )));
        }
        Ok(())
    }

    pub fn set_output_media_orientation(&mut self, arg: &Value) -> Result<(), Thrown> {
        let orient = match EnumInstance::from_value(arg) {
            Some(e) if e.class == ORIENTATION_ENUM => e,
            _ => {
                return Err(type_error(
                    &format!("{}::setOutputMediaOrientation", Self::CLASS),
                    1,
                    "outputMediaOrientation",
                    ORIENTATION_ENUM,
                    arg,
                ));
            }
        };
        if let Some(ar) = &self.output_media_aspect_ratio
            && !ar.is_empty()
        {
            Self::validate_media_orientation_aspect_ratio_compatibility(&orient, ar)?;
        }
        self.output_media_orientation = Some(orient);
        Ok(())
    }
    pub fn get_output_media_orientation(&self) -> Option<&EnumInstance> {
        self.output_media_orientation.as_ref()
    }

    pub fn set_output_media_aspect_ratio(
        &mut self,
        arg: &Value,
        strict: bool,
    ) -> Result<(), Thrown> {
        let f = format!("{}::setOutputMediaAspectRatio", Self::CLASS);
        let ar = if strict {
            strict_string(&f, 1, "outputMediaAspectRatio", arg)?
        } else {
            weak_string(&f, 1, "outputMediaAspectRatio", arg)?
        };
        if !is_valid_aspect_ratio(&ar) {
            return Err(invalid_arg(
                "Output media aspect ratio must be in the format \"width:height\" (e.g. 3:2, 16:9).",
            ));
        }
        if let Some(orient) = &self.output_media_orientation {
            Self::validate_media_orientation_aspect_ratio_compatibility(orient, &ar)?;
        }
        self.output_media_aspect_ratio = Some(ar);
        Ok(())
    }
    pub fn get_output_media_aspect_ratio(&self) -> Value {
        self.output_media_aspect_ratio
            .clone()
            .map_or(Value::Null, Value::String)
    }

    pub fn set_output_speech_voice(&mut self, arg: &Value, strict: bool) -> Result<(), Thrown> {
        let f = format!("{}::setOutputSpeechVoice", Self::CLASS);
        self.output_speech_voice = Some(if strict {
            strict_string(&f, 1, "outputSpeechVoice", arg)?
        } else {
            weak_string(&f, 1, "outputSpeechVoice", arg)?
        });
        Ok(())
    }
    pub fn get_output_speech_voice(&self) -> Value {
        self.output_speech_voice
            .clone()
            .map_or(Value::Null, Value::String)
    }

    pub fn set_custom_option(&mut self, k_arg: &Value, val: &Value) -> Result<(), Thrown> {
        let k = weak_string(
            &format!("{}::setCustomOption", Self::CLASS),
            1,
            "key",
            k_arg,
        )?;
        self.custom_options.insert(key(&k), val.clone());
        Ok(())
    }

    pub fn set_custom_options(&mut self, arg: &Value) -> Result<(), Thrown> {
        let arr = req_array(
            &format!("{}::setCustomOptions", Self::CLASS),
            1,
            "customOptions",
            arg,
        )?;
        self.custom_options = arr;
        Ok(())
    }
    pub fn get_custom_options(&self) -> Value {
        Value::Array(self.custom_options.clone())
    }

    pub fn get_json_schema() -> PhpArray {
        let mod_vals = EnumInstance::get_values(enum_def(MODALITY_ENUM).unwrap());
        let ft_vals = EnumInstance::get_values(enum_def(FILE_TYPE_ENUM).unwrap());
        let or_vals = EnumInstance::get_values(enum_def(ORIENTATION_ENUM).unwrap());
        kv(&[
            ("type", s("object")),
            (
                "properties",
                Value::Array(kv(&[
                    (
                        "outputModalities",
                        Value::Array(kv(&[
                            ("type", s("array")),
                            (
                                "items",
                                Value::Array(kv(&[
                                    ("type", s("string")),
                                    ("enum", Value::Array(mod_vals)),
                                ])),
                            ),
                            ("description", s("Output modalities for the model.")),
                        ])),
                    ),
                    (
                        "systemInstruction",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            ("description", s("System instruction for the model.")),
                        ])),
                    ),
                    (
                        "candidateCount",
                        Value::Array(kv(&[
                            ("type", s("integer")),
                            ("minimum", Value::Int(1)),
                            (
                                "description",
                                s("Number of response candidates to generate."),
                            ),
                        ])),
                    ),
                    (
                        "maxTokens",
                        Value::Array(kv(&[
                            ("type", s("integer")),
                            ("minimum", Value::Int(1)),
                            ("description", s("Maximum number of tokens to generate.")),
                        ])),
                    ),
                    (
                        "temperature",
                        Value::Array(kv(&[
                            ("type", s("number")),
                            ("minimum", Value::Float(0.0)),
                            ("maximum", Value::Float(2.0)),
                            ("description", s("Temperature for randomness.")),
                        ])),
                    ),
                    (
                        "topP",
                        Value::Array(kv(&[
                            ("type", s("number")),
                            ("minimum", Value::Float(0.0)),
                            ("maximum", Value::Float(1.0)),
                            ("description", s("Top-p nucleus sampling parameter.")),
                        ])),
                    ),
                    (
                        "topK",
                        Value::Array(kv(&[
                            ("type", s("integer")),
                            ("minimum", Value::Int(1)),
                            ("description", s("Top-k sampling parameter.")),
                        ])),
                    ),
                    (
                        "stopSequences",
                        Value::Array(kv(&[
                            ("type", s("array")),
                            ("items", Value::Array(kv(&[("type", s("string"))]))),
                            ("description", s("Stop sequences.")),
                        ])),
                    ),
                    (
                        "presencePenalty",
                        Value::Array(kv(&[
                            ("type", s("number")),
                            (
                                "description",
                                s("Presence penalty for reducing repetition."),
                            ),
                        ])),
                    ),
                    (
                        "frequencyPenalty",
                        Value::Array(kv(&[
                            ("type", s("number")),
                            (
                                "description",
                                s("Frequency penalty for reducing repetition."),
                            ),
                        ])),
                    ),
                    (
                        "logprobs",
                        Value::Array(kv(&[
                            ("type", s("boolean")),
                            ("description", s("Whether to return log probabilities.")),
                        ])),
                    ),
                    (
                        "topLogprobs",
                        Value::Array(kv(&[
                            ("type", s("integer")),
                            ("minimum", Value::Int(1)),
                            (
                                "description",
                                s("Number of top log probabilities to return."),
                            ),
                        ])),
                    ),
                    (
                        "functionDeclarations",
                        Value::Array(kv(&[
                            ("type", s("array")),
                            (
                                "items",
                                Value::Array(FunctionDeclaration::get_json_schema()),
                            ),
                            (
                                "description",
                                s("Function declarations available to the model."),
                            ),
                        ])),
                    ),
                    ("webSearch", Value::Array(WebSearch::get_json_schema())),
                    (
                        "outputFileType",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            ("enum", Value::Array(ft_vals)),
                            ("description", s("Output file type.")),
                        ])),
                    ),
                    (
                        "outputMimeType",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            ("description", s("Output MIME type.")),
                        ])),
                    ),
                    (
                        "outputSchema",
                        Value::Array(kv(&[
                            ("type", s("object")),
                            ("additionalProperties", Value::Bool(true)),
                            ("description", s("Output schema (JSON schema).")),
                        ])),
                    ),
                    (
                        "outputMediaOrientation",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            ("enum", Value::Array(or_vals)),
                            ("description", s("Output media orientation.")),
                        ])),
                    ),
                    (
                        "outputMediaAspectRatio",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            ("pattern", s("^\\d+:\\d+$")),
                            ("description", s("Output media aspect ratio.")),
                        ])),
                    ),
                    (
                        "outputSpeechVoice",
                        Value::Array(kv(&[
                            ("type", s("string")),
                            ("description", s("Output speech voice.")),
                        ])),
                    ),
                    (
                        "customOptions",
                        Value::Array(kv(&[
                            ("type", s("object")),
                            ("additionalProperties", Value::Bool(true)),
                            ("description", s("Custom provider-specific options.")),
                        ])),
                    ),
                ])),
            ),
            ("additionalProperties", Value::Bool(false)),
        ])
    }

    pub fn to_array(&self) -> PhpArray {
        let mut data = PhpArray::new();
        if let Some(mods) = &self.output_modalities {
            let mut a = PhpArray::new();
            for (i, m) in mods.iter().enumerate() {
                a.insert(Key::Int(i as i64), Value::String(m.value.clone()));
            }
            data.insert(key(b"outputModalities"), Value::Array(a));
        }
        if let Some(si) = &self.system_instruction {
            data.insert(key(b"systemInstruction"), Value::String(si.clone()));
        }
        if let Some(cc) = self.candidate_count {
            data.insert(key(b"candidateCount"), Value::Int(cc));
        }
        if let Some(mt) = self.max_tokens {
            data.insert(key(b"maxTokens"), Value::Int(mt));
        }
        if let Some(t) = self.temperature {
            data.insert(key(b"temperature"), Value::Float(t));
        }
        if let Some(tp) = self.top_p {
            data.insert(key(b"topP"), Value::Float(tp));
        }
        if let Some(tk) = self.top_k {
            data.insert(key(b"topK"), Value::Int(tk));
        }
        if let Some(ss) = &self.stop_sequences {
            data.insert(key(b"stopSequences"), Value::Array(ss.clone()));
        }
        if let Some(pp) = self.presence_penalty {
            data.insert(key(b"presencePenalty"), Value::Float(pp));
        }
        if let Some(fp) = self.frequency_penalty {
            data.insert(key(b"frequencyPenalty"), Value::Float(fp));
        }
        if let Some(lp) = self.logprobs {
            data.insert(key(b"logprobs"), Value::Bool(lp));
        }
        if let Some(tlp) = self.top_logprobs {
            data.insert(key(b"topLogprobs"), Value::Int(tlp));
        }
        if let Some(fds) = &self.function_declarations {
            let mut a = PhpArray::new();
            for (i, fd) in fds.iter().enumerate() {
                a.insert(Key::Int(i as i64), Value::Array(fd.to_array()));
            }
            data.insert(key(b"functionDeclarations"), Value::Array(a));
        }
        if let Some(ws) = &self.web_search {
            data.insert(key(b"webSearch"), Value::Array(ws.to_array()));
        }
        if let Some(ft) = &self.output_file_type {
            data.insert(key(b"outputFileType"), Value::String(ft.value.clone()));
        }
        if let Some(mt) = &self.output_mime_type {
            data.insert(key(b"outputMimeType"), Value::String(mt.clone()));
        }
        if let Some(os) = &self.output_schema {
            data.insert(key(b"outputSchema"), Value::Array(os.clone()));
        }
        if let Some(mo) = &self.output_media_orientation {
            data.insert(
                key(b"outputMediaOrientation"),
                Value::String(mo.value.clone()),
            );
        }
        if let Some(ar) = &self.output_media_aspect_ratio {
            data.insert(key(b"outputMediaAspectRatio"), Value::String(ar.clone()));
        }
        if let Some(sv) = &self.output_speech_voice {
            data.insert(key(b"outputSpeechVoice"), Value::String(sv.clone()));
        }
        if !self.custom_options.is_empty() {
            data.insert(
                key(b"customOptions"),
                Value::Array(self.custom_options.clone()),
            );
        }
        data
    }

    pub fn from_array(arg: &Value) -> Result<Self, Thrown> {
        let arr = req_array(&format!("{}::fromArray", Self::CLASS), 1, "array", arg)?;
        let mut cfg = ModelConfig::default();
        let get = |k: &[u8]| arr.get(&key(k)).filter(|v| !matches!(v, Value::Null));
        if let Some(v) = get(b"outputModalities") {
            let Value::Array(items) = v else {
                return Err(type_error("array_map", 2, "array", "array", v));
            };
            let def = enum_def(MODALITY_ENUM).unwrap();
            let mut mapped = PhpArray::new();
            for (k, item) in items.iter() {
                let s = strict_string(
                    "WordPress\\AiClient\\Providers\\Models\\DTO\\ModelConfig::{closure}",
                    1,
                    "modality",
                    item,
                )?;
                let e = EnumInstance::from(def, &Value::String(s))?;
                mapped.insert(k.clone(), e.to_value());
            }
            cfg.set_output_modalities(&Value::Array(mapped))?;
        }
        if let Some(v) = get(b"systemInstruction") {
            cfg.set_system_instruction(v, true)?;
        }
        if let Some(v) = get(b"candidateCount") {
            cfg.set_candidate_count(v, true)?;
        }
        if let Some(v) = get(b"maxTokens") {
            cfg.set_max_tokens(v, true)?;
        }
        if let Some(v) = get(b"temperature") {
            cfg.set_temperature(v, true)?;
        }
        if let Some(v) = get(b"topP") {
            cfg.set_top_p(v, true)?;
        }
        if let Some(v) = get(b"topK") {
            cfg.set_top_k(v, true)?;
        }
        if let Some(v) = get(b"stopSequences") {
            cfg.set_stop_sequences(v)?;
        }
        if let Some(v) = get(b"presencePenalty") {
            cfg.set_presence_penalty(v, true)?;
        }
        if let Some(v) = get(b"frequencyPenalty") {
            cfg.set_frequency_penalty(v, true)?;
        }
        if let Some(v) = get(b"logprobs") {
            cfg.set_logprobs(v, true)?;
        }
        if let Some(v) = get(b"topLogprobs") {
            cfg.set_top_logprobs(v, true)?;
        }
        if let Some(v) = get(b"functionDeclarations") {
            let Value::Array(items) = v else {
                return Err(type_error("array_map", 2, "array", "array", v));
            };
            let is_list = array_is_list(items);
            let mut decls = Vec::new();
            for (_, item) in items.iter() {
                decls.push(FunctionDeclaration::from_array(item)?);
            }
            cfg.set_function_declarations_raw(is_list, decls)?;
        }
        if let Some(v) = get(b"webSearch") {
            cfg.set_web_search(WebSearch::from_array(v)?);
        }
        if let Some(v) = get(b"outputFileType") {
            let s = strict_string(
                "WordPress\\AiClient\\Common\\AbstractEnum::from",
                1,
                "value",
                v,
            )?;
            let def = enum_def(FILE_TYPE_ENUM).unwrap();
            let e = EnumInstance::from(def, &Value::String(s))?;
            cfg.set_output_file_type(&e.to_value())?;
        }
        if let Some(v) = get(b"outputMimeType") {
            cfg.set_output_mime_type(v, true)?;
        }
        if let Some(v) = get(b"outputSchema") {
            cfg.set_output_schema(v)?;
        }
        if let Some(v) = get(b"outputMediaOrientation") {
            let s = strict_string(
                "WordPress\\AiClient\\Common\\AbstractEnum::from",
                1,
                "value",
                v,
            )?;
            let def = enum_def(ORIENTATION_ENUM).unwrap();
            let e = EnumInstance::from(def, &Value::String(s))?;
            cfg.set_output_media_orientation(&e.to_value())?;
        }
        if let Some(v) = get(b"outputMediaAspectRatio") {
            cfg.set_output_media_aspect_ratio(v, true)?;
        }
        if let Some(v) = get(b"outputSpeechVoice") {
            cfg.set_output_speech_voice(v, true)?;
        }
        if let Some(v) = get(b"customOptions") {
            cfg.set_custom_options(v)?;
        }
        Ok(cfg)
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
        let list_vals = |items: Vec<Value>| {
            let mut a = PhpArray::new();
            for (i, v) in items.into_iter().enumerate() {
                a.insert(Key::Int(i as i64), v);
            }
            Value::Array(a)
        };
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("candidateCount", self.get_candidate_count()),
                ("customOptions", self.get_custom_options()),
                ("frequencyPenalty", self.get_frequency_penalty()),
                (
                    "functionDeclarations",
                    self.function_declarations
                        .as_ref()
                        .map_or(Value::Null, |fds| {
                            list_vals(fds.iter().map(FunctionDeclaration::to_value).collect())
                        }),
                ),
                ("logprobs", self.get_logprobs()),
                ("maxTokens", self.get_max_tokens()),
                (
                    "outputFileType",
                    self.output_file_type
                        .as_ref()
                        .map_or(Value::Null, EnumInstance::to_value),
                ),
                (
                    "outputMediaAspectRatio",
                    self.get_output_media_aspect_ratio(),
                ),
                (
                    "outputMediaOrientation",
                    self.output_media_orientation
                        .as_ref()
                        .map_or(Value::Null, EnumInstance::to_value),
                ),
                ("outputMimeType", self.get_output_mime_type()),
                (
                    "outputModalities",
                    self.output_modalities.as_ref().map_or(Value::Null, |mods| {
                        list_vals(mods.iter().map(EnumInstance::to_value).collect())
                    }),
                ),
                ("outputSchema", self.get_output_schema()),
                ("outputSpeechVoice", self.get_output_speech_voice()),
                ("presencePenalty", self.get_presence_penalty()),
                ("stopSequences", self.get_stop_sequences()),
                ("systemInstruction", self.get_system_instruction()),
                ("temperature", self.get_temperature()),
                ("topK", self.get_top_k()),
                ("topLogprobs", self.get_top_logprobs()),
                ("topP", self.get_top_p()),
                (
                    "webSearch",
                    self.web_search
                        .as_ref()
                        .map_or(Value::Null, WebSearch::to_value),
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
        let g = |k: &[u8]| properties.get(&key(k));
        let opt_str = |k: &[u8]| match g(k) {
            Some(Value::String(b)) => Some(b.clone()),
            _ => None,
        };
        let opt_int = |k: &[u8]| match g(k) {
            Some(Value::Int(i)) => Some(*i),
            _ => None,
        };
        let opt_flt = |k: &[u8]| match g(k) {
            Some(Value::Float(f)) => Some(*f),
            Some(Value::Int(i)) => Some(*i as f64),
            _ => None,
        };
        let opt_arr = |k: &[u8]| match g(k) {
            Some(Value::Array(a)) => Some(a.clone()),
            _ => None,
        };
        let output_modalities = match g(b"outputModalities") {
            Some(Value::Array(a)) => Some(
                a.iter()
                    .filter_map(|(_, v)| EnumInstance::from_value(v))
                    .collect(),
            ),
            _ => None,
        };
        let function_declarations = match g(b"functionDeclarations") {
            Some(Value::Array(a)) => Some(
                a.iter()
                    .filter_map(|(_, v)| FunctionDeclaration::from_value(v))
                    .collect(),
            ),
            _ => None,
        };
        Some(Self {
            output_modalities,
            system_instruction: opt_str(b"systemInstruction"),
            candidate_count: opt_int(b"candidateCount"),
            max_tokens: opt_int(b"maxTokens"),
            temperature: opt_flt(b"temperature"),
            top_p: opt_flt(b"topP"),
            top_k: opt_int(b"topK"),
            stop_sequences: opt_arr(b"stopSequences"),
            presence_penalty: opt_flt(b"presencePenalty"),
            frequency_penalty: opt_flt(b"frequencyPenalty"),
            logprobs: match g(b"logprobs") {
                Some(Value::Bool(b)) => Some(*b),
                _ => None,
            },
            top_logprobs: opt_int(b"topLogprobs"),
            function_declarations,
            web_search: g(b"webSearch").and_then(WebSearch::from_value),
            output_file_type: g(b"outputFileType").and_then(EnumInstance::from_value),
            output_mime_type: opt_str(b"outputMimeType"),
            output_schema: opt_arr(b"outputSchema"),
            output_media_orientation: g(b"outputMediaOrientation")
                .and_then(EnumInstance::from_value),
            output_media_aspect_ratio: opt_str(b"outputMediaAspectRatio"),
            output_speech_voice: opt_str(b"outputSpeechVoice"),
            custom_options: opt_arr(b"customOptions").unwrap_or_default(),
        })
    }
}
