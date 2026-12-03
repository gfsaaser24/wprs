//! `WordPress\AiClient\Common\AbstractEnum` and all 14 concrete enum subclasses.
use super::{bad_method_call, invalid_arg, key, req_array, type_error, weak_string};
use crate::requests::Thrown;
use wprs_php::{Key, PhpArray, Value};

pub const ABSTRACT_ENUM: &str = "WordPress\\AiClient\\Common\\AbstractEnum";

pub struct EnumDef {
    pub class: &'static str,
    pub constants: &'static [(&'static str, &'static str)],
}

pub const ENUMS: &[EnumDef] = &[
    EnumDef {
        class: "WordPress\\AiClient\\Files\\Enums\\FileTypeEnum",
        constants: &[("INLINE", "inline"), ("REMOTE", "remote")],
    },
    EnumDef {
        class: "WordPress\\AiClient\\Files\\Enums\\MediaOrientationEnum",
        constants: &[
            ("SQUARE", "square"),
            ("LANDSCAPE", "landscape"),
            ("PORTRAIT", "portrait"),
        ],
    },
    EnumDef {
        class: "WordPress\\AiClient\\Messages\\Enums\\MessagePartChannelEnum",
        constants: &[("CONTENT", "content"), ("THOUGHT", "thought")],
    },
    EnumDef {
        class: "WordPress\\AiClient\\Messages\\Enums\\MessagePartTypeEnum",
        constants: &[
            ("TEXT", "text"),
            ("FILE", "file"),
            ("FUNCTION_CALL", "function_call"),
            ("FUNCTION_RESPONSE", "function_response"),
        ],
    },
    EnumDef {
        class: "WordPress\\AiClient\\Messages\\Enums\\MessageRoleEnum",
        constants: &[("USER", "user"), ("MODEL", "model")],
    },
    EnumDef {
        class: "WordPress\\AiClient\\Messages\\Enums\\ModalityEnum",
        constants: &[
            ("TEXT", "text"),
            ("DOCUMENT", "document"),
            ("IMAGE", "image"),
            ("AUDIO", "audio"),
            ("VIDEO", "video"),
        ],
    },
    EnumDef {
        class: "WordPress\\AiClient\\Operations\\Enums\\OperationStateEnum",
        constants: &[
            ("STARTING", "starting"),
            ("PROCESSING", "processing"),
            ("SUCCEEDED", "succeeded"),
            ("FAILED", "failed"),
            ("CANCELED", "canceled"),
        ],
    },
    EnumDef {
        class: "WordPress\\AiClient\\Providers\\Enums\\ProviderTypeEnum",
        constants: &[
            ("CLOUD", "cloud"),
            ("SERVER", "server"),
            ("CLIENT", "client"),
        ],
    },
    EnumDef {
        class: "WordPress\\AiClient\\Providers\\Enums\\ToolTypeEnum",
        constants: &[
            ("FUNCTION_DECLARATIONS", "function_declarations"),
            ("WEB_SEARCH", "web_search"),
        ],
    },
    EnumDef {
        class: "WordPress\\AiClient\\Providers\\Http\\Enums\\HttpMethodEnum",
        constants: &[
            ("GET", "GET"),
            ("POST", "POST"),
            ("PUT", "PUT"),
            ("PATCH", "PATCH"),
            ("DELETE", "DELETE"),
            ("HEAD", "HEAD"),
            ("OPTIONS", "OPTIONS"),
            ("CONNECT", "CONNECT"),
            ("TRACE", "TRACE"),
        ],
    },
    EnumDef {
        class: "WordPress\\AiClient\\Providers\\Http\\Enums\\RequestAuthenticationMethod",
        constants: &[("API_KEY", "api_key")],
    },
    EnumDef {
        class: "WordPress\\AiClient\\Providers\\Models\\Enums\\CapabilityEnum",
        constants: &[
            ("TEXT_GENERATION", "text_generation"),
            ("IMAGE_GENERATION", "image_generation"),
            ("TEXT_TO_SPEECH_CONVERSION", "text_to_speech_conversion"),
            ("SPEECH_GENERATION", "speech_generation"),
            ("MUSIC_GENERATION", "music_generation"),
            ("VIDEO_GENERATION", "video_generation"),
            ("EMBEDDING_GENERATION", "embedding_generation"),
            ("CHAT_HISTORY", "chat_history"),
        ],
    },
    EnumDef {
        class: "WordPress\\AiClient\\Providers\\Models\\Enums\\OptionEnum",
        constants: &[
            ("INPUT_MODALITIES", "inputModalities"),
            ("OUTPUT_MODALITIES", "outputModalities"),
            ("SYSTEM_INSTRUCTION", "systemInstruction"),
            ("CANDIDATE_COUNT", "candidateCount"),
            ("MAX_TOKENS", "maxTokens"),
            ("TEMPERATURE", "temperature"),
            ("TOP_P", "topP"),
            ("TOP_K", "topK"),
            ("STOP_SEQUENCES", "stopSequences"),
            ("PRESENCE_PENALTY", "presencePenalty"),
            ("FREQUENCY_PENALTY", "frequencyPenalty"),
            ("LOGPROBS", "logprobs"),
            ("TOP_LOGPROBS", "topLogprobs"),
            ("FUNCTION_DECLARATIONS", "functionDeclarations"),
            ("WEB_SEARCH", "webSearch"),
            ("OUTPUT_FILE_TYPE", "outputFileType"),
            ("OUTPUT_MIME_TYPE", "outputMimeType"),
            ("OUTPUT_SCHEMA", "outputSchema"),
            ("OUTPUT_MEDIA_ORIENTATION", "outputMediaOrientation"),
            ("OUTPUT_MEDIA_ASPECT_RATIO", "outputMediaAspectRatio"),
            ("OUTPUT_SPEECH_VOICE", "outputSpeechVoice"),
            ("CUSTOM_OPTIONS", "customOptions"),
        ],
    },
    EnumDef {
        class: "WordPress\\AiClient\\Results\\Enums\\FinishReasonEnum",
        constants: &[
            ("STOP", "stop"),
            ("LENGTH", "length"),
            ("CONTENT_FILTER", "content_filter"),
            ("TOOL_CALLS", "tool_calls"),
            ("ERROR", "error"),
        ],
    },
];

pub fn enum_def(class: &str) -> Option<&'static EnumDef> {
    ENUMS.iter().find(|e| e.class == class)
}

/// `AbstractEnum::camelCaseToConstant( string $camelCase ): string`.
pub fn camel_case_to_constant(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() + 4);
    for i in 0..input.len() {
        let b = input[i];
        out.push(b.to_ascii_uppercase());
        if b.is_ascii_lowercase() && i + 1 < input.len() && input[i + 1].is_ascii_uppercase() {
            out.push(b'_');
        }
    }
    out
}

/// An instance of a concrete `AbstractEnum` subclass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumInstance {
    pub class: &'static str,
    pub name: Vec<u8>,
    pub value: Vec<u8>,
}

impl EnumInstance {
    /// `AbstractEnum::__construct( string $value, string $name )`.
    pub fn construct(class: &'static str, value: Vec<u8>, name: Vec<u8>) -> Self {
        Self { class, name, value }
    }

    /// `AbstractEnum::getInstance( string $value, string $name )`.
    pub fn get_instance(class: &'static str, value: &[u8], name: &[u8]) -> Self {
        Self::construct(class, value.to_vec(), name.to_vec())
    }

    /// `AbstractEnum::getConstants()` / `determineClassEnumerations()` / `OptionEnum::determineClassEnumerations()`.
    pub fn determine_class_enumerations(def: &'static EnumDef) -> PhpArray {
        let mut out = PhpArray::new();
        for &(name, val) in def.constants {
            out.insert(key(name.as_bytes()), Value::String(val.as_bytes().to_vec()));
        }
        out
    }

    /// `AbstractEnum::getValues()`.
    pub fn get_values(def: &'static EnumDef) -> PhpArray {
        let mut out = PhpArray::new();
        for (i, &(_, val)) in def.constants.iter().enumerate() {
            out.insert(Key::Int(i as i64), Value::String(val.as_bytes().to_vec()));
        }
        out
    }

    /// `AbstractEnum::isValidValue( string $value )`.
    pub fn is_valid_value(def: &'static EnumDef, val: &Value) -> Result<bool, Thrown> {
        let s = weak_string(&format!("{ABSTRACT_ENUM}::isValidValue"), 1, "value", val)?;
        Ok(def
            .constants
            .iter()
            .any(|&(_, v)| v.as_bytes() == s.as_slice()))
    }

    /// `AbstractEnum::tryFrom( string $value )`.
    pub fn try_from(def: &'static EnumDef, val: &Value) -> Result<Option<Self>, Thrown> {
        let s = weak_string(&format!("{ABSTRACT_ENUM}::tryFrom"), 1, "value", val)?;
        Ok(def
            .constants
            .iter()
            .find(|&(_, v)| v.as_bytes() == s.as_slice())
            .map(|&(name, v)| Self::get_instance(def.class, v.as_bytes(), name.as_bytes())))
    }

    /// `AbstractEnum::from( string $value )`.
    pub fn from(def: &'static EnumDef, val: &Value) -> Result<Self, Thrown> {
        let s = weak_string(&format!("{ABSTRACT_ENUM}::from"), 1, "value", val)?;
        match Self::try_from(def, &Value::String(s.clone()))? {
            Some(inst) => Ok(inst),
            None => Err(invalid_arg(format!(
                "{} is not a valid backing value for enum {}",
                String::from_utf8_lossy(&s),
                def.class
            ))),
        }
    }

    /// `AbstractEnum::cases()`.
    pub fn cases(def: &'static EnumDef) -> Vec<Self> {
        def.constants
            .iter()
            .map(|&(name, val)| Self::get_instance(def.class, val.as_bytes(), name.as_bytes()))
            .collect()
    }

    /// `AbstractEnum::__callStatic( string $name, array $arguments )`.
    pub fn call_static(
        def: &'static EnumDef,
        name: &Value,
        arguments: &Value,
    ) -> Result<Self, Thrown> {
        let name_bytes = weak_string(&format!("{ABSTRACT_ENUM}::__callStatic"), 1, "name", name)?;
        let _ = req_array(
            &format!("{ABSTRACT_ENUM}::__callStatic"),
            2,
            "arguments",
            arguments,
        )?;
        let const_name = camel_case_to_constant(&name_bytes);
        if let Some(&(k, v)) = def
            .constants
            .iter()
            .find(|&&(k, _)| k.as_bytes() == const_name.as_slice())
        {
            Ok(Self::get_instance(def.class, v.as_bytes(), k.as_bytes()))
        } else {
            Err(bad_method_call(format!(
                "Method {}::{} does not exist",
                def.class,
                String::from_utf8_lossy(&name_bytes)
            )))
        }
    }

    /// `AbstractEnum::__get( string $property )`.
    pub fn get_prop(&self, property: &Value) -> Result<Value, Thrown> {
        let prop = weak_string(&format!("{ABSTRACT_ENUM}::__get"), 1, "property", property)?;
        match prop.as_slice() {
            b"value" => Ok(Value::String(self.value.clone())),
            b"name" => Ok(Value::String(self.name.clone())),
            _ => Err(bad_method_call(format!(
                "Property {}::{} does not exist",
                self.class,
                String::from_utf8_lossy(&prop)
            ))),
        }
    }

    /// `AbstractEnum::__set( string $property, $value )`.
    pub fn set_prop(&self, property: &Value) -> Result<(), Thrown> {
        let prop = weak_string(&format!("{ABSTRACT_ENUM}::__set"), 1, "property", property)?;
        Err(bad_method_call(format!(
            "Cannot modify property {}::{} - enum properties are read-only",
            self.class,
            String::from_utf8_lossy(&prop)
        )))
    }

    /// `AbstractEnum::is( self $other )`.
    pub fn is(&self, other: &Value) -> Result<bool, Thrown> {
        match Self::from_value(other) {
            Some(other_inst) => Ok(self == &other_inst),
            None => Err(type_error(
                &format!("{ABSTRACT_ENUM}::is"),
                1,
                "other",
                ABSTRACT_ENUM,
                other,
            )),
        }
    }

    /// `AbstractEnum::equals( $other )`.
    pub fn equals(&self, other: &Value) -> bool {
        if let Some(other_inst) = Self::from_value(other) {
            return self == &other_inst;
        }
        matches!(other, Value::String(s) if *s == self.value)
    }

    /// `AbstractEnum::__call( string $name, array $arguments )`.
    pub fn call_magic(&self, name: &Value, arguments: &Value) -> Result<bool, Thrown> {
        let name_bytes = weak_string(&format!("{ABSTRACT_ENUM}::__call"), 1, "name", name)?;
        let _ = req_array(
            &format!("{ABSTRACT_ENUM}::__call"),
            2,
            "arguments",
            arguments,
        )?;
        if let Some(rest) = name_bytes.strip_prefix(b"is") {
            let const_name = camel_case_to_constant(rest);
            if let Some(def) = enum_def(self.class)
                && let Some(&(_, v)) = def
                    .constants
                    .iter()
                    .find(|&&(k, _)| k.as_bytes() == const_name.as_slice())
            {
                return Ok(self.value == v.as_bytes());
            }
        }
        Err(bad_method_call(format!(
            "Method {}::{} does not exist",
            self.class,
            String::from_utf8_lossy(&name_bytes)
        )))
    }

    /// `AbstractEnum::__toString()` / `jsonSerialize()`.
    pub fn to_string_bytes(&self) -> Vec<u8> {
        self.value.clone()
    }

    /// `HttpMethodEnum::isIdempotent()`.
    pub fn is_idempotent(&self) -> bool {
        matches!(
            self.value.as_slice(),
            b"GET" | b"HEAD" | b"OPTIONS" | b"TRACE" | b"PUT" | b"DELETE"
        )
    }

    /// `HttpMethodEnum::hasBody()`.
    pub fn has_body(&self) -> bool {
        matches!(self.value.as_slice(), b"POST" | b"PUT" | b"PATCH")
    }

    /// `RequestAuthenticationMethod::getImplementationClass()`.
    pub fn get_implementation_class(&self) -> &'static [u8] {
        b"WordPress\\AiClient\\Providers\\Http\\DTO\\ApiKeyRequestAuthentication"
    }

    pub fn to_value(&self) -> Value {
        let mut props = PhpArray::new();
        props.insert(key(b"value"), Value::String(self.value.clone()));
        props.insert(key(b"name"), Value::String(self.name.clone()));
        Value::Object {
            class: self.class.to_owned(),
            properties: props,
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        let def = enum_def(class)?;
        let value = properties.get(&key(b"value"))?.to_string_bytes();
        let name = properties.get(&key(b"name"))?.to_string_bytes();
        Some(Self {
            class: def.class,
            name,
            value,
        })
    }

    pub fn dump(&self) -> Value {
        let mut out = PhpArray::new();
        out.insert(key(b"class"), Value::String(self.class.as_bytes().to_vec()));
        out.insert(key(b"name"), Value::String(self.name.clone()));
        out.insert(key(b"value"), Value::String(self.value.clone()));
        Value::Array(out)
    }
}
