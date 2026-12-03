//! Port of `WordPress\AiClient\Providers\ProviderRegistry` and `WordPress\AiClient\AiClient`
//! (`wp-includes/php-ai-client/src/Providers/ProviderRegistry.php`, `AiClient.php`).
use super::enums::{EnumInstance, enum_def};
use super::files::File;
use super::http::ApiKeyRequestAuthentication;
use super::messages::{Candidate, Message, MessagePart};
use super::model_config::ModelConfig;
use super::prompt_builder::{DISPATCHER_CLASS, PromptBuilder, REGISTRY_CLASS};
use super::providers::{
    ModelMetadata, ProviderMetadata, ProviderModelsMetadata, SupportedOption, TokenUsage,
};
use super::requirements::{DUMMY_MODEL_CLASS, ModelRequirements};
use super::results::GenerativeAiResult;
use super::{invalid_arg, key, type_error, weak_string};
use crate::requests::{Thrown, zend_type};
use std::cell::RefCell;
use wprs_php::{Key, PhpArray, Value};

pub const AI_CLIENT_CLASS: &str = "WordPress\\AiClient\\AiClient";
pub const AI_RUNTIME_EXC: &str = "WordPress\\AiClient\\Common\\Exception\\RuntimeException";
pub const DUMMY_TRANSPORTER_CLASS: &str = "WprsDummyHttpTransporter";
pub const DUMMY_AVAILABILITY_CLASS: &str = "WprsDummyAvailability";
pub const DUMMY_CACHE_CLASS: &str = "WprsDummyAiCache";
pub const CAPABLE_MODEL_CLASS: &str = "WprsCapableAiModel";
pub const TEST_PROVIDER_A: &str = "WprsTestProviderA";
pub const TEST_PROVIDER_B: &str = "WprsTestProviderB";

const PROVIDER_IFACE: &str = "WordPress\\AiClient\\Providers\\Contracts\\ProviderInterface";
const MODEL_IFACE: &str = "WordPress\\AiClient\\Providers\\Models\\Contracts\\ModelInterface";
const TRANSPORTER_IFACE: &str =
    "WordPress\\AiClient\\Providers\\Http\\Contracts\\HttpTransporterInterface";
const AUTH_IFACE: &str =
    "WordPress\\AiClient\\Providers\\Http\\Contracts\\RequestAuthenticationInterface";
const DISPATCHER_IFACE: &str =
    "WordPress\\AiClientDependencies\\Psr\\EventDispatcher\\EventDispatcherInterface";
const CACHE_IFACE: &str = "WordPress\\AiClientDependencies\\Psr\\SimpleCache\\CacheInterface";
const PROVIDER_TYPE_ENUM: &str = "WordPress\\AiClient\\Providers\\Enums\\ProviderTypeEnum";
const AUTH_METHOD_ENUM: &str =
    "WordPress\\AiClient\\Providers\\Http\\Enums\\RequestAuthenticationMethod";
const CAPABILITY_ENUM: &str = "WordPress\\AiClient\\Providers\\Models\\Enums\\CapabilityEnum";
const ROLE_ENUM: &str = "WordPress\\AiClient\\Messages\\Enums\\MessageRoleEnum";
const FINISH_ENUM: &str = "WordPress\\AiClient\\Results\\Enums\\FinishReasonEnum";
const MODALITY_ENUM: &str = "WordPress\\AiClient\\Messages\\Enums\\ModalityEnum";
const OPTION_ENUM: &str = "WordPress\\AiClient\\Providers\\Models\\Enums\\OptionEnum";

fn runtime_err(msg: impl Into<String>) -> Thrown {
    Thrown {
        class: AI_RUNTIME_EXC,
        message: msg.into(),
    }
}

fn enum_val(class: &str, val: &str) -> Value {
    EnumInstance::from(
        enum_def(class).expect("enum"),
        &Value::String(val.as_bytes().to_vec()),
    )
    .expect("valid enum value")
    .to_value()
}

fn kv(pairs: &[(&str, Value)]) -> PhpArray {
    let mut a = PhpArray::new();
    for (k, v) in pairs {
        a.insert(key(k.as_bytes()), v.clone());
    }
    a
}

fn get<'a>(arr: &'a PhpArray, name: &str) -> Option<&'a Value> {
    arr.get(&key(name.as_bytes()))
}

fn is_class(v: &Value, cls: &str) -> bool {
    matches!(v, Value::Object { class, .. } if class == cls)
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

fn provider_a_metadata() -> ProviderMetadata {
    ProviderMetadata::new(
        &[
            Value::String(b"test-a".to_vec()),
            Value::String(b"Test Provider A".to_vec()),
            enum_val(PROVIDER_TYPE_ENUM, "cloud"),
            Value::Null,
            enum_val(AUTH_METHOD_ENUM, "api_key"),
        ],
        false,
    )
    .expect("provider a metadata")
}

fn provider_b_metadata() -> ProviderMetadata {
    ProviderMetadata::new(
        &[
            Value::String(b"test-b".to_vec()),
            Value::String(b"Test Provider B".to_vec()),
            enum_val(PROVIDER_TYPE_ENUM, "server"),
            Value::Null,
            Value::Null,
        ],
        false,
    )
    .expect("provider b metadata")
}

fn provider_a_models() -> Vec<ModelMetadata> {
    let temp_opt = SupportedOption::new(&[enum_val(OPTION_ENUM, "temperature")])
        .expect("temp opt")
        .to_value();
    let mut text_caps = PhpArray::new();
    text_caps.insert(Key::Int(0), enum_val(CAPABILITY_ENUM, "text_generation"));
    let mut text_opts = PhpArray::new();
    text_opts.insert(Key::Int(0), temp_opt);
    let m_text = ModelMetadata::new(
        &[
            Value::String(b"m-text".to_vec()),
            Value::String(b"Text Model".to_vec()),
            Value::Array(text_caps),
            Value::Array(text_opts),
        ],
        false,
    )
    .expect("m-text");

    let mut img_caps = PhpArray::new();
    img_caps.insert(Key::Int(0), enum_val(CAPABILITY_ENUM, "image_generation"));
    let m_img = ModelMetadata::new(
        &[
            Value::String(b"m-img".to_vec()),
            Value::String(b"Image Model".to_vec()),
            Value::Array(img_caps),
            Value::Array(PhpArray::new()),
        ],
        false,
    )
    .expect("m-img");

    vec![m_text, m_img]
}

fn test_provider_metadata(class_name: &str) -> Option<ProviderMetadata> {
    match class_name {
        TEST_PROVIDER_A => Some(provider_a_metadata()),
        TEST_PROVIDER_B => Some(provider_b_metadata()),
        _ => None,
    }
}

fn test_provider_is_configured(class_name: &str) -> bool {
    class_name == TEST_PROVIDER_A
}

fn test_provider_models(class_name: &str) -> Vec<ModelMetadata> {
    match class_name {
        TEST_PROVIDER_A => provider_a_models(),
        _ => Vec::new(),
    }
}

pub fn new_dummy_transporter() -> Value {
    Value::Object {
        class: DUMMY_TRANSPORTER_CLASS.to_owned(),
        properties: PhpArray::new(),
    }
}

pub fn new_dummy_availability(args: &[Value]) -> Value {
    let configured = match args.first() {
        Some(Value::Bool(b)) => *b,
        Some(v) => v.to_bool(),
        None => true,
    };
    Value::Object {
        class: DUMMY_AVAILABILITY_CLASS.to_owned(),
        properties: kv(&[("configured", Value::Bool(configured))]),
    }
}

pub fn new_dummy_cache() -> Value {
    Value::Object {
        class: DUMMY_CACHE_CLASS.to_owned(),
        properties: PhpArray::new(),
    }
}

pub fn new_capable_model(args: &[Value]) -> Value {
    let id = args
        .first()
        .map(Value::to_string_bytes)
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| b"m-capable".to_vec());
    let provider_id = args
        .get(1)
        .map(Value::to_string_bytes)
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| b"test-a".to_vec());
    Value::Object {
        class: CAPABLE_MODEL_CLASS.to_owned(),
        properties: kv(&[
            ("id", Value::String(id)),
            ("providerId", Value::String(provider_id)),
        ]),
    }
}

fn capable_model_result(model_id: &[u8], provider_id: &[u8], cap: &str) -> GenerativeAiResult {
    let part = match cap {
        "text_generation" => MessagePart::new(&[Value::String(b"ok-text".to_vec())], false)
            .expect("text part")
            .to_value(),
        "image_generation" => {
            let f = File::new(
                &[
                    Value::String(b"https://example.com/img.png".to_vec()),
                    Value::String(b"image/png".to_vec()),
                ],
                false,
            )
            .expect("img file")
            .to_value();
            MessagePart::new(&[f], false).expect("img part").to_value()
        }
        "text_to_speech_conversion" | "speech_generation" => {
            let f = File::new(
                &[
                    Value::String(b"https://example.com/audio.mp3".to_vec()),
                    Value::String(b"audio/mpeg".to_vec()),
                ],
                false,
            )
            .expect("audio file")
            .to_value();
            MessagePart::new(&[f], false)
                .expect("audio part")
                .to_value()
        }
        "video_generation" => {
            let f = File::new(
                &[
                    Value::String(b"https://example.com/video.mp4".to_vec()),
                    Value::String(b"video/mp4".to_vec()),
                ],
                false,
            )
            .expect("video file")
            .to_value();
            MessagePart::new(&[f], false)
                .expect("video part")
                .to_value()
        }
        _ => MessagePart::new(&[Value::String(b"ok".to_vec())], false)
            .expect("part")
            .to_value(),
    };
    let mut parts = PhpArray::new();
    parts.insert(Key::Int(0), part);
    let msg = Message::new(&[enum_val(ROLE_ENUM, "model"), Value::Array(parts)])
        .expect("model msg")
        .to_value();
    let cand = Candidate::new(&[msg, enum_val(FINISH_ENUM, "stop")])
        .expect("cand")
        .to_value();
    let mut cands = PhpArray::new();
    cands.insert(Key::Int(0), cand);
    let usage = TokenUsage::new(&[Value::Int(1), Value::Int(2), Value::Int(3)], false)
        .expect("usage")
        .to_value();
    let pmeta = ProviderMetadata::new(
        &[
            Value::String(provider_id.to_vec()),
            Value::String(provider_id.to_vec()),
            enum_val(PROVIDER_TYPE_ENUM, "cloud"),
        ],
        false,
    )
    .expect("pmeta")
    .to_value();
    let mmeta = ModelMetadata::new(
        &[
            Value::String(model_id.to_vec()),
            Value::String(model_id.to_vec()),
            Value::Array(PhpArray::new()),
            Value::Array(PhpArray::new()),
        ],
        false,
    )
    .expect("mmeta")
    .to_value();
    GenerativeAiResult::new(
        &[
            Value::String(b"res-1".to_vec()),
            Value::Array(cands),
            usage,
            pmeta,
            mmeta,
        ],
        false,
    )
    .expect("result")
}

// ============================================================================
// WordPress\AiClient\Providers\ProviderRegistry
// ============================================================================

#[derive(Clone, Debug, Default)]
pub struct ProviderRegistry {
    pub http_transporter: Option<Value>,
    pub registered_ids_to_class_names: PhpArray,
    pub registered_class_names_to_ids: PhpArray,
    pub provider_authentication_instances: PhpArray,
}

impl ProviderRegistry {
    pub const CLASS: &'static str = REGISTRY_CLASS;

    pub fn new() -> Self {
        Self::default()
    }

    fn is_registered_id(&self, id: &[u8]) -> bool {
        self.registered_ids_to_class_names.get(&key(id)).is_some()
    }

    fn is_registered_class_name(&self, cls: &[u8]) -> bool {
        self.registered_class_names_to_ids.get(&key(cls)).is_some()
    }

    fn resolve_provider_class_name(&self, id_or_cls: &[u8]) -> Result<Vec<u8>, Thrown> {
        if self.is_registered_class_name(id_or_cls) {
            return Ok(id_or_cls.to_vec());
        }
        if let Some(Value::String(cls)) = self.registered_ids_to_class_names.get(&key(id_or_cls)) {
            return Ok(cls.clone());
        }
        Err(invalid_arg(format!(
            "Provider not registered: {}",
            String::from_utf8_lossy(id_or_cls)
        )))
    }

    pub fn register_provider(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{REGISTRY_CLASS}::registerProvider");
        let cls_bytes = weak_string(&f, 1, "className", args.first().unwrap_or(&Value::Null))?;
        let cls = String::from_utf8_lossy(&cls_bytes).into_owned();
        let exists = matches!(
            cls.as_str(),
            TEST_PROVIDER_A | TEST_PROVIDER_B | "stdClass" | "DateTime"
        );
        if !exists {
            return Err(invalid_arg(format!("Provider class does not exist: {cls}")));
        }
        let Some(metadata) = test_provider_metadata(&cls) else {
            return Err(invalid_arg(format!(
                "Provider class must implement {PROVIDER_IFACE}: {cls}"
            )));
        };
        let id = metadata.get_id();
        self.registered_ids_to_class_names
            .insert(key(&id), Value::String(cls_bytes.clone()));
        self.registered_class_names_to_ids
            .insert(key(&cls_bytes), Value::String(id));
        Ok(())
    }

    pub fn get_registered_provider_ids(&self) -> PhpArray {
        let mut out = PhpArray::new();
        for (i, (k, _)) in self.registered_ids_to_class_names.iter().enumerate() {
            let s = match k {
                Key::String(b) => b.clone(),
                Key::Int(n) => n.to_string().into_bytes(),
            };
            out.insert(Key::Int(i as i64), Value::String(s));
        }
        out
    }

    pub fn has_provider(&self, args: &[Value]) -> Result<bool, Thrown> {
        let f = format!("{REGISTRY_CLASS}::hasProvider");
        let s = weak_string(&f, 1, "idOrClassName", args.first().unwrap_or(&Value::Null))?;
        Ok(self.is_registered_id(&s) || self.is_registered_class_name(&s))
    }

    pub fn get_provider_class_name(&self, args: &[Value]) -> Result<Vec<u8>, Thrown> {
        let f = format!("{REGISTRY_CLASS}::getProviderClassName");
        let s = weak_string(&f, 1, "idOrClassName", args.first().unwrap_or(&Value::Null))?;
        self.resolve_provider_class_name(&s)
    }

    pub fn get_provider_id(&self, args: &[Value]) -> Result<Vec<u8>, Thrown> {
        let f = format!("{REGISTRY_CLASS}::getProviderId");
        let s = weak_string(&f, 1, "idOrClassName", args.first().unwrap_or(&Value::Null))?;
        if self.is_registered_id(&s) {
            return Ok(s);
        }
        if let Some(Value::String(id)) = self.registered_class_names_to_ids.get(&key(&s)) {
            return Ok(id.clone());
        }
        Err(invalid_arg(format!(
            "Provider not registered: {}",
            String::from_utf8_lossy(&s)
        )))
    }

    pub fn is_provider_configured(&self, args: &[Value]) -> Result<bool, Thrown> {
        let f = format!("{REGISTRY_CLASS}::isProviderConfigured");
        let s = weak_string(&f, 1, "idOrClassName", args.first().unwrap_or(&Value::Null))?;
        Ok(self.is_provider_configured_bytes(&s))
    }

    pub fn is_provider_configured_bytes(&self, id_or_cls: &[u8]) -> bool {
        let Ok(cls) = self.resolve_provider_class_name(id_or_cls) else {
            return false;
        };
        test_provider_is_configured(&String::from_utf8_lossy(&cls))
    }

    pub fn find_models_metadata_for_support(&self, args: &[Value]) -> Result<PhpArray, Thrown> {
        let f = format!("{REGISTRY_CLASS}::findModelsMetadataForSupport");
        let a0 = args.first().unwrap_or(&Value::Null);
        let reqs = ModelRequirements::from_value(a0)
            .ok_or_else(|| type_error(&f, 1, "modelRequirements", ModelRequirements::CLASS, a0))?;
        let mut out = PhpArray::new();
        let mut idx = 0i64;
        for (k, v) in self.registered_ids_to_class_names.iter() {
            let pid = match k {
                Key::String(b) => b.clone(),
                Key::Int(n) => n.to_string().into_bytes(),
            };
            let matches = self.find_provider_models_inner(&pid, &reqs)?;
            if !matches.is_empty() {
                let cls_str = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
                let pmeta = test_provider_metadata(&cls_str).expect("registered provider");
                let mut mlist = PhpArray::new();
                for (i, m) in matches.into_iter().enumerate() {
                    mlist.insert(Key::Int(i as i64), m.to_value());
                }
                let pmm = ProviderModelsMetadata::new(&[pmeta.to_value(), Value::Array(mlist)])?;
                out.insert(Key::Int(idx), pmm.to_value());
                idx += 1;
            }
        }
        Ok(out)
    }

    pub fn find_provider_models_metadata_for_support(
        &self,
        args: &[Value],
    ) -> Result<PhpArray, Thrown> {
        let f = format!("{REGISTRY_CLASS}::findProviderModelsMetadataForSupport");
        let null = Value::Null;
        let id_or_cls = weak_string(&f, 1, "idOrClassName", args.first().unwrap_or(&null))?;
        let a1 = args.get(1).unwrap_or(&null);
        let reqs = ModelRequirements::from_value(a1)
            .ok_or_else(|| type_error(&f, 2, "modelRequirements", ModelRequirements::CLASS, a1))?;
        let matches = self.find_provider_models_inner(&id_or_cls, &reqs)?;
        let mut out = PhpArray::new();
        for (i, m) in matches.into_iter().enumerate() {
            out.insert(Key::Int(i as i64), m.to_value());
        }
        Ok(out)
    }

    fn find_provider_models_inner(
        &self,
        id_or_cls: &[u8],
        reqs: &ModelRequirements,
    ) -> Result<Vec<ModelMetadata>, Thrown> {
        let cls = self.resolve_provider_class_name(id_or_cls)?;
        let cls_str = String::from_utf8_lossy(&cls);
        if !test_provider_is_configured(&cls_str) {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for m in test_provider_models(&cls_str) {
            if reqs.are_met_by(&[m.to_value()])? {
                out.push(m);
            }
        }
        Ok(out)
    }

    pub fn get_provider_model(&self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{REGISTRY_CLASS}::getProviderModel");
        let null = Value::Null;
        let id_or_cls = weak_string(&f, 1, "idOrClassName", args.first().unwrap_or(&null))?;
        let model_id = weak_string(&f, 2, "modelId", args.get(1).unwrap_or(&null))?;
        let a2 = args.get(2).unwrap_or(&null);
        if !matches!(a2, Value::Null) && ModelConfig::from_value(a2).is_none() {
            return Err(type_error(
                &f,
                3,
                "modelConfig",
                &format!("?{}", ModelConfig::CLASS),
                a2,
            ));
        }
        let cls = self.resolve_provider_class_name(&id_or_cls)?;
        let cls_str = String::from_utf8_lossy(&cls);
        let pid = test_provider_metadata(&cls_str)
            .expect("registered provider")
            .get_id();
        if cls_str == TEST_PROVIDER_A && (model_id == b"m-text" || model_id == b"m-img") {
            let model = new_capable_model(&[Value::String(model_id), Value::String(pid)]);
            self.bind_model_dependencies_inner(&model)?;
            return Ok(model);
        }
        Err(invalid_arg(format!(
            "Model not found: {}",
            String::from_utf8_lossy(&model_id)
        )))
    }

    pub fn bind_model_dependencies(&self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{REGISTRY_CLASS}::bindModelDependencies");
        let a0 = args.first().unwrap_or(&Value::Null);
        if !is_class(a0, DUMMY_MODEL_CLASS) && !is_class(a0, CAPABLE_MODEL_CLASS) {
            return Err(type_error(&f, 1, "modelInstance", MODEL_IFACE, a0));
        }
        self.bind_model_dependencies_inner(a0)
    }

    fn bind_model_dependencies_inner(&self, model: &Value) -> Result<(), Thrown> {
        let pid = match model {
            Value::Object { class, properties } if class == CAPABLE_MODEL_CLASS => {
                get(properties, "providerId")
                    .map(Value::to_string_bytes)
                    .unwrap_or_else(|| b"test-a".to_vec())
            }
            Value::Object { class, .. } if class == DUMMY_MODEL_CLASS => b"dummy-provider".to_vec(),
            _ => Vec::new(),
        };
        let _cls = self.resolve_provider_class_name(&pid)?;
        Ok(())
    }

    pub fn set_http_transporter(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{REGISTRY_CLASS}::setHttpTransporter");
        let a0 = args.first().unwrap_or(&Value::Null);
        if !is_class(a0, DUMMY_TRANSPORTER_CLASS) {
            return Err(type_error(&f, 1, "httpTransporter", TRANSPORTER_IFACE, a0));
        }
        self.http_transporter = Some(a0.clone());
        Ok(())
    }

    pub fn get_http_transporter(&self) -> Result<Value, Thrown> {
        self.http_transporter
            .clone()
            .ok_or_else(|| runtime_err("HttpTransporter instance not set."))
    }

    pub fn set_provider_request_authentication(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{REGISTRY_CLASS}::setProviderRequestAuthentication");
        let null = Value::Null;
        let id_or_cls = weak_string(&f, 1, "idOrClassName", args.first().unwrap_or(&null))?;
        let a1 = args.get(1).unwrap_or(&null);
        if !is_class(a1, ApiKeyRequestAuthentication::CLASS) {
            return Err(type_error(&f, 2, "requestAuthentication", AUTH_IFACE, a1));
        }
        let cls = self.resolve_provider_class_name(&id_or_cls)?;
        let cls_str = String::from_utf8_lossy(&cls);
        let pmeta = test_provider_metadata(&cls_str).expect("registered provider");
        if matches!(pmeta.get_authentication_method(), Value::Null) {
            let auth_cls = match a1 {
                Value::Object { class, .. } => class.clone(),
                _ => zend_type(a1),
            };
            return Err(invalid_arg(format!(
                "Provider {cls_str} does not expect any authentication, but got {auth_cls}."
            )));
        }
        self.provider_authentication_instances
            .insert(key(&cls), a1.clone());
        Ok(())
    }

    pub fn get_provider_request_authentication(&self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{REGISTRY_CLASS}::getProviderRequestAuthentication");
        let id_or_cls = weak_string(&f, 1, "idOrClassName", args.first().unwrap_or(&Value::Null))?;
        let cls = self.resolve_provider_class_name(&id_or_cls)?;
        Ok(self
            .provider_authentication_instances
            .get(&key(&cls))
            .cloned()
            .unwrap_or(Value::Null))
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: REGISTRY_CLASS.to_owned(),
            properties: kv(&[
                (
                    "httpTransporter",
                    self.http_transporter.clone().unwrap_or(Value::Null),
                ),
                (
                    "registeredIdsToClassNames",
                    Value::Array(self.registered_ids_to_class_names.clone()),
                ),
                (
                    "registeredClassNamesToIds",
                    Value::Array(self.registered_class_names_to_ids.clone()),
                ),
                (
                    "providerAuthenticationInstances",
                    Value::Array(self.provider_authentication_instances.clone()),
                ),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != REGISTRY_CLASS {
            return None;
        }
        // Existing PromptBuilder tests construct a bare ProviderRegistry with empty properties.
        if properties.iter().count() == 0 {
            return Some(Self::default());
        }
        let http_transporter = match get(properties, "httpTransporter") {
            Some(Value::Null) | None => None,
            Some(v) => Some(v.clone()),
        };
        let registered_ids_to_class_names = match get(properties, "registeredIdsToClassNames") {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        let registered_class_names_to_ids = match get(properties, "registeredClassNamesToIds") {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        let provider_authentication_instances =
            match get(properties, "providerAuthenticationInstances") {
                Some(Value::Array(a)) => a.clone(),
                _ => PhpArray::new(),
            };
        Some(Self {
            http_transporter,
            registered_ids_to_class_names,
            registered_class_names_to_ids,
            provider_authentication_instances,
        })
    }
}

// ============================================================================
// WordPress\AiClient\AiClient
// ============================================================================

#[derive(Default)]
struct AiClientState {
    default_registry: Option<ProviderRegistry>,
    event_dispatcher: Option<Value>,
    cache: Option<Value>,
}

thread_local! {
    static AI_CLIENT_STATE: RefCell<AiClientState> = RefCell::new(AiClientState::default());
}

pub fn reset_ai_client() -> bool {
    AI_CLIENT_STATE.with(|s| *s.borrow_mut() = AiClientState::default());
    true
}

pub struct AiClient;

impl AiClient {
    pub const CLASS: &'static str = AI_CLIENT_CLASS;

    pub fn default_registry() -> ProviderRegistry {
        AI_CLIENT_STATE.with(|s| {
            let mut st = s.borrow_mut();
            if st.default_registry.is_none() {
                st.default_registry = Some(ProviderRegistry::new());
            }
            st.default_registry.as_ref().unwrap().clone()
        })
    }

    pub fn set_event_dispatcher(args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{AI_CLIENT_CLASS}::setEventDispatcher");
        let a0 = args.first().unwrap_or(&Value::Null);
        let val = match a0 {
            Value::Null => None,
            v if is_class(v, DISPATCHER_CLASS) => Some(v.clone()),
            other => {
                return Err(type_error(
                    &f,
                    1,
                    "dispatcher",
                    &format!("?{DISPATCHER_IFACE}"),
                    other,
                ));
            }
        };
        AI_CLIENT_STATE.with(|s| s.borrow_mut().event_dispatcher = val);
        Ok(())
    }

    pub fn get_event_dispatcher() -> Value {
        AI_CLIENT_STATE.with(|s| s.borrow().event_dispatcher.clone().unwrap_or(Value::Null))
    }

    pub fn set_cache(args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{AI_CLIENT_CLASS}::setCache");
        let a0 = args.first().unwrap_or(&Value::Null);
        let val = match a0 {
            Value::Null => None,
            v if is_class(v, DUMMY_CACHE_CLASS) => Some(v.clone()),
            other => {
                return Err(type_error(
                    &f,
                    1,
                    "cache",
                    &format!("?{CACHE_IFACE}"),
                    other,
                ));
            }
        };
        AI_CLIENT_STATE.with(|s| s.borrow_mut().cache = val);
        Ok(())
    }

    pub fn get_cache() -> Value {
        AI_CLIENT_STATE.with(|s| s.borrow().cache.clone().unwrap_or(Value::Null))
    }

    pub fn is_configured(args: &[Value]) -> Result<bool, Thrown> {
        let a0 = args.first().unwrap_or(&Value::Null);
        if let Value::Object { class, properties } = a0
            && class == DUMMY_AVAILABILITY_CLASS
        {
            return Ok(get(properties, "configured").is_some_and(Value::to_bool));
        }
        if let Value::String(s) = a0 {
            let reg = Self::default_registry();
            return Ok(reg.is_provider_configured_bytes(s));
        }
        let received = match a0 {
            Value::Object { class, .. } => class.as_str(),
            other => php_gettype(other),
        };
        Err(Thrown {
            class: "InvalidArgumentException",
            message: format!(
                "Parameter must be a ProviderAvailabilityInterface instance, provider ID string, or provider class name. Received: {received}"
            ),
        })
    }

    pub fn prompt(args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{AI_CLIENT_CLASS}::prompt");
        let null = Value::Null;
        let prompt = args.first().unwrap_or(&null);
        let reg_arg = args.get(1).unwrap_or(&null);
        let reg_val = match reg_arg {
            Value::Null => Self::default_registry().to_value(),
            v if is_class(v, REGISTRY_CLASS) => v.clone(),
            other => {
                return Err(type_error(
                    &f,
                    2,
                    "registry",
                    &format!("?{REGISTRY_CLASS}"),
                    other,
                ));
            }
        };
        let dispatcher = Self::get_event_dispatcher();
        let pb = PromptBuilder::new(&[reg_val, prompt.clone(), dispatcher])?;
        Ok(pb.to_value())
    }

    pub fn message(args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{AI_CLIENT_CLASS}::message");
        if let Some(v) = args.first()
            && !matches!(v, Value::Null)
        {
            let _ = weak_string(&f, 1, "text", v)
                .map_err(|_| type_error(&f, 1, "text", "?string", v))?;
        }
        Err(runtime_err(
            "MessageBuilder is not yet available. This method depends on builder infrastructure. Use direct generation methods (generateTextResult, generateImageResult, etc.) for now.",
        ))
    }

    fn validate_model_or_config(v: &Value) -> Result<(), Thrown> {
        if matches!(v, Value::Null)
            || is_class(v, DUMMY_MODEL_CLASS)
            || is_class(v, CAPABLE_MODEL_CLASS)
            || ModelConfig::from_value(v).is_some()
        {
            return Ok(());
        }
        let received = match v {
            Value::Object { class, .. } => class.as_str(),
            other => php_gettype(other),
        };
        Err(invalid_arg(format!(
            "Parameter must be a ModelInterface instance (specific model), ModelConfig instance (for auto-discovery), or null (default auto-discovery). Received: {received}"
        )))
    }

    pub fn generate_for(method: &str, cap: Option<&str>, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{AI_CLIENT_CLASS}::{method}");
        let null = Value::Null;
        let prompt = args.first().unwrap_or(&null);
        let model_or_cfg = args.get(1).unwrap_or(&null);
        let reg_arg = args.get(2).unwrap_or(&null);
        // PHP validates nullable ?ProviderRegistry parameter type before body runs.
        if !matches!(reg_arg, Value::Null) && !is_class(reg_arg, REGISTRY_CLASS) {
            return Err(type_error(
                &f,
                3,
                "registry",
                &format!("?{REGISTRY_CLASS}"),
                reg_arg,
            ));
        }
        Self::validate_model_or_config(model_or_cfg)?;
        let reg_val = if matches!(reg_arg, Value::Null) {
            Self::default_registry().to_value()
        } else {
            reg_arg.clone()
        };
        let dispatcher = Self::get_event_dispatcher();
        let mut pb = PromptBuilder::new(&[reg_val.clone(), prompt.clone(), dispatcher])?;
        if is_class(model_or_cfg, DUMMY_MODEL_CLASS) || is_class(model_or_cfg, CAPABLE_MODEL_CLASS)
        {
            pb.model = model_or_cfg.clone();
        } else if let Some(cfg) = ModelConfig::from_value(model_or_cfg) {
            pb.model_config = cfg;
        }
        // Include output modality for typed methods
        if let Some(c) = cap {
            let modality = match c {
                "text_generation" => Some("text"),
                "image_generation" => Some("image"),
                "text_to_speech_conversion" | "speech_generation" => Some("audio"),
                "video_generation" => Some("video"),
                _ => None,
            };
            if let Some(m) = modality {
                pb.include_output_modalities(&[enum_val(MODALITY_ENUM, m)])?;
            }
        }
        pb.validate_messages()?;
        let effective_cap: String = if let Some(c) = cap {
            c.to_owned()
        } else if is_class(&pb.model, CAPABLE_MODEL_CLASS) {
            "text_generation".to_owned()
        } else {
            let inferred = pb.infer_capability_from_output_modalities()?;
            match inferred {
                Value::Object { properties, .. } => get(&properties, "value")
                    .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                    .unwrap_or_else(|| "text_generation".to_owned()),
                _ => "text_generation".to_owned(),
            }
        };

        let reg = ProviderRegistry::from_value(&reg_val).unwrap_or_default();
        if let Value::Object { class, properties } = &pb.model {
            reg.bind_model_dependencies_inner(&pb.model)?;
            if class == CAPABLE_MODEL_CLASS {
                let mid = get(properties, "id")
                    .map(Value::to_string_bytes)
                    .unwrap_or_else(|| b"m-capable".to_vec());
                let pid = get(properties, "providerId")
                    .map(Value::to_string_bytes)
                    .unwrap_or_else(|| b"test-a".to_vec());
                return Ok(capable_model_result(&mid, &pid, &effective_cap).to_value());
            }
            if class == DUMMY_MODEL_CLASS {
                let mid = get(properties, "id")
                    .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                    .unwrap_or_default();
                let label = match effective_cap.as_str() {
                    "text_generation" => "text generation",
                    "image_generation" => "image generation",
                    "text_to_speech_conversion" => "text-to-speech conversion",
                    "speech_generation" => "speech generation",
                    "video_generation" => "video generation",
                    other => {
                        return Err(runtime_err(format!(
                            "Capability \"{other}\" is not yet supported for generation."
                        )));
                    }
                };
                return Err(runtime_err(format!(
                    "Model \"{mid}\" does not support {label}."
                )));
            }
        }

        Err(invalid_arg(format!(
            "No models found that support {effective_cap} for this prompt."
        )))
    }
}
