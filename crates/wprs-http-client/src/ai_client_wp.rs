//! WordPress AI Client integration classes (`wp-includes/ai-client/`):
//! - `WP_AI_Client_Cache`
//! - `WP_AI_Client_Discovery_Strategy`
//! - `WP_AI_Client_Event_Dispatcher`
//! - `WP_AI_Client_HTTP_Client`
//! - `WP_AI_Client_Ability_Function_Resolver`
//! - `WP_AI_Client_Prompt_Builder`

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value as Json, json};
use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

use crate::{HttpContext, RequestArgs, wp_safe_remote_request};

// =========================================================================
// 1. WP_AI_Client_Cache
// =========================================================================

/// TTL parameter for `WP_AI_Client_Cache`.
#[derive(Debug, Clone, Copy)]
pub enum CacheTtl {
    None,
    Seconds(i64),
    IntervalSeconds(i64),
}

/// Rust port of `WP_AI_Client_Cache` (`wp-includes/ai-client/adapters/class-wp-ai-client-cache.php`).
#[derive(Debug, Clone, Default)]
pub struct WpAiClientCache {
    store: BTreeMap<String, BTreeMap<String, Value>>,
    supports_flush_group: bool,
}

impl WpAiClientCache {
    pub const CACHE_GROUP: &'static str = "wp_ai_client";

    pub fn new() -> Self {
        Self {
            store: BTreeMap::new(),
            supports_flush_group: true,
        }
    }

    pub fn with_flush_group_support(mut self, supported: bool) -> Self {
        self.supports_flush_group = supported;
        self
    }

    /// `WP_AI_Client_Cache::get_cache_group()`
    pub fn get_cache_group<C: HookContext>(&self, ctx: &mut C) -> String {
        let v = apply_filters(
            ctx,
            "wp_ai_client_cache_group",
            Value::String(Self::CACHE_GROUP.as_bytes().to_vec()),
            &[],
        );
        String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
    }

    /// `WP_AI_Client_Cache::ttl_to_seconds( $ttl )`
    pub fn ttl_to_seconds(ttl: CacheTtl) -> i64 {
        match ttl {
            CacheTtl::None => 0,
            CacheTtl::Seconds(s) => s.max(0),
            CacheTtl::IntervalSeconds(s) => s,
        }
    }

    /// `WP_AI_Client_Cache::iterable_to_array( $items )`
    pub fn iterable_to_array<T>(items: impl IntoIterator<Item = T>) -> Vec<T> {
        items.into_iter().collect()
    }

    /// `WP_AI_Client_Cache::get( $key, $default_value = null )`
    pub fn get<C: HookContext>(&self, ctx: &mut C, key: &str, default_value: Value) -> Value {
        let group = self.get_cache_group(ctx);
        self.store
            .get(&group)
            .and_then(|g| g.get(key))
            .cloned()
            .unwrap_or(default_value)
    }

    /// `WP_AI_Client_Cache::set( $key, $value, $ttl = null )`
    pub fn set<C: HookContext>(
        &mut self,
        ctx: &mut C,
        key: &str,
        value: Value,
        ttl: CacheTtl,
    ) -> bool {
        let _expire = Self::ttl_to_seconds(ttl);
        let group = self.get_cache_group(ctx);
        self.store
            .entry(group)
            .or_default()
            .insert(key.to_string(), value);
        true
    }

    /// `WP_AI_Client_Cache::delete( $key )`
    pub fn delete<C: HookContext>(&mut self, ctx: &mut C, key: &str) -> bool {
        let group = self.get_cache_group(ctx);
        self.store
            .get_mut(&group)
            .and_then(|g| g.remove(key))
            .is_some()
    }

    /// `WP_AI_Client_Cache::clear()`
    pub fn clear<C: HookContext>(&mut self, ctx: &mut C) -> bool {
        if !self.supports_flush_group {
            return false;
        }
        let group = self.get_cache_group(ctx);
        self.store.remove(&group);
        true
    }

    /// `WP_AI_Client_Cache::getMultiple( $keys, $default_value = null )`
    pub fn get_multiple<C: HookContext>(
        &self,
        ctx: &mut C,
        keys: impl IntoIterator<Item = String>,
        default_value: Value,
    ) -> BTreeMap<String, Value> {
        let keys_arr = Self::iterable_to_array(keys);
        let mut out = BTreeMap::new();
        for key in keys_arr {
            let v = self.get(ctx, &key, default_value.clone());
            out.insert(key, v);
        }
        out
    }

    /// `WP_AI_Client_Cache::setMultiple( $values, $ttl = null )`
    pub fn set_multiple<C: HookContext>(
        &mut self,
        ctx: &mut C,
        values: impl IntoIterator<Item = (String, Value)>,
        ttl: CacheTtl,
    ) -> bool {
        let items = Self::iterable_to_array(values);
        let mut all_ok = true;
        for (k, v) in items {
            if !self.set(ctx, &k, v, ttl) {
                all_ok = false;
            }
        }
        all_ok
    }

    /// `WP_AI_Client_Cache::deleteMultiple( $keys )`
    pub fn delete_multiple<C: HookContext>(
        &mut self,
        ctx: &mut C,
        keys: impl IntoIterator<Item = String>,
    ) -> bool {
        let keys_arr = Self::iterable_to_array(keys);
        let mut all_ok = true;
        for key in keys_arr {
            if !self.delete(ctx, &key) {
                all_ok = false;
            }
        }
        all_ok
    }

    /// `WP_AI_Client_Cache::has( $key )`
    pub fn has<C: HookContext>(&self, ctx: &mut C, key: &str) -> bool {
        let group = self.get_cache_group(ctx);
        self.store.get(&group).is_some_and(|g| g.contains_key(key))
    }
}

// =========================================================================
// 2. WP_AI_Client_Event_Dispatcher
// =========================================================================

/// Rust port of `WP_AI_Client_Event_Dispatcher`.
#[derive(Debug, Clone, Default)]
pub struct WpAiClientEventDispatcher;

impl WpAiClientEventDispatcher {
    pub fn new() -> Self {
        Self
    }

    /// `WP_AI_Client_Event_Dispatcher::get_hook_name_portion_for_event( object $event )`
    pub fn get_hook_name_portion_for_event(class_name: &str) -> String {
        let short = match class_name.rfind('\\') {
            Some(pos) => &class_name[pos + 1..],
            None => class_name,
        };
        let mut snake = String::with_capacity(short.len() + 4);
        let chars: Vec<char> = short.chars().collect();
        for i in 0..chars.len() {
            let c = chars[i];
            if i > 0 && chars[i - 1].is_ascii_lowercase() && c.is_ascii_uppercase() {
                snake.push('_');
            }
            snake.push(c.to_ascii_lowercase());
        }
        if let Some(stripped) = snake.strip_suffix("_event") {
            stripped.to_string()
        } else {
            snake
        }
    }

    /// `WP_AI_Client_Event_Dispatcher::dispatch( object $event )`
    pub fn dispatch<C: HookContext>(
        &self,
        ctx: &mut C,
        event_class_name: &str,
        event_payload: Value,
    ) -> (String, Value) {
        let portion = Self::get_hook_name_portion_for_event(event_class_name);
        let hook = format!("wp_ai_client_{portion}");
        do_action(ctx, &hook, std::slice::from_ref(&event_payload));
        (hook, event_payload)
    }
}

// =========================================================================
// 3. WP_AI_Client_HTTP_Client & WP_AI_Client_Discovery_Strategy
// =========================================================================

/// Minimal PSR-7 request representation for `WP_AI_Client_HTTP_Client`.
#[derive(Debug, Clone)]
pub struct AiPsrRequest {
    pub method: String,
    pub uri: String,
    pub headers: BTreeMap<String, Vec<String>>,
    pub body: String,
    pub protocol_version: String,
}

/// Minimal PSR-7 response representation returned by `WP_AI_Client_HTTP_Client`.
#[derive(Debug, Clone)]
pub struct AiPsrResponse {
    pub status_code: u16,
    pub reason_phrase: String,
    pub headers: BTreeMap<String, Vec<String>>,
    pub body: String,
}

/// Optional transport overrides (`RequestOptions`).
#[derive(Debug, Clone, Default)]
pub struct AiRequestOptions {
    pub timeout: Option<f64>,
    pub max_redirects: Option<u32>,
}

/// Rust port of `WP_AI_Client_HTTP_Client`.
#[derive(Debug, Clone, Default)]
pub struct WpAiClientHttpClient;

impl WpAiClientHttpClient {
    /// `WP_AI_Client_HTTP_Client::__construct( $response_factory, $stream_factory )`
    pub fn new() -> Self {
        Self
    }

    /// `WP_AI_Client_HTTP_Client::prepare_headers( RequestInterface $request )`
    pub fn prepare_headers(request: &AiPsrRequest) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for (name, values) in &request.headers {
            out.insert(name.clone(), values.join(", "));
        }
        out
    }

    /// `WP_AI_Client_HTTP_Client::prepare_body( RequestInterface $request )`
    pub fn prepare_body(request: &AiPsrRequest) -> Option<String> {
        if request.body.is_empty() {
            None
        } else {
            Some(request.body.clone())
        }
    }

    /// `WP_AI_Client_HTTP_Client::prepare_wp_args( $request, $options = null )`
    pub fn prepare_wp_args(
        request: &AiPsrRequest,
        options: Option<&AiRequestOptions>,
    ) -> RequestArgs {
        let mut args = RequestArgs {
            method: request.method.clone(),
            headers: Self::prepare_headers(request).into_iter().collect(),
            body: Self::prepare_body(request).map(|s| s.into_bytes()),
            httpversion: Some(request.protocol_version.clone()),
            blocking: true,
            ..RequestArgs::default()
        };
        if let Some(opts) = options {
            if let Some(t) = opts.timeout {
                args.timeout = Some(t);
            }
            if let Some(r) = opts.max_redirects {
                args.redirection = Some(r as i32);
            }
        }
        args
    }

    /// `WP_AI_Client_HTTP_Client::create_psr_response( array $wp_response )`
    pub fn create_psr_response(wp_response: &crate::HttpResponse) -> AiPsrResponse {
        let mut headers: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (k, v) in wp_response.headers.iter() {
            headers.insert(
                k.to_string(),
                v.as_vec().into_iter().map(String::from).collect(),
            );
        }
        AiPsrResponse {
            status_code: wp_response.response.code,
            reason_phrase: wp_response.response.message.clone(),
            headers,
            body: String::from_utf8_lossy(&wp_response.body).into_owned(),
        }
    }

    /// `WP_AI_Client_HTTP_Client::sendRequest( RequestInterface $request )`
    pub fn send_request<C: HttpContext>(
        &self,
        ctx: &mut C,
        request: &AiPsrRequest,
    ) -> Result<AiPsrResponse, String> {
        let args = Self::prepare_wp_args(request, None);
        match wp_safe_remote_request(ctx, &request.uri, args) {
            Ok(resp) => Ok(Self::create_psr_response(&resp)),
            Err(e) => Err(format!(
                "Network error occurred while sending {} request to {}: {}",
                request.method, request.uri, e.message
            )),
        }
    }

    /// `WP_AI_Client_HTTP_Client::sendRequestWithOptions( $request, $options )`
    pub fn send_request_with_options<C: HttpContext>(
        &self,
        ctx: &mut C,
        request: &AiPsrRequest,
        options: &AiRequestOptions,
    ) -> Result<AiPsrResponse, String> {
        let args = Self::prepare_wp_args(request, Some(options));
        match wp_safe_remote_request(ctx, &request.uri, args) {
            Ok(resp) => Ok(Self::create_psr_response(&resp)),
            Err(e) => Err(format!(
                "Network error occurred while sending {} request to {}: {}",
                request.method, request.uri, e.message
            )),
        }
    }
}

/// Rust port of `WP_AI_Client_Discovery_Strategy`.
#[derive(Debug, Clone, Default)]
pub struct WpAiClientDiscoveryStrategy;

impl WpAiClientDiscoveryStrategy {
    /// `WP_AI_Client_Discovery_Strategy::createClient( Psr17Factory $psr17_factory )`
    pub fn create_client() -> WpAiClientHttpClient {
        WpAiClientHttpClient::new()
    }
}

// =========================================================================
// 4. WP_AI_Client_Ability_Function_Resolver
// =========================================================================

#[derive(Debug, Clone)]
pub struct AiFunctionCall {
    pub id: Option<String>,
    pub name: Option<String>,
    pub args: Option<Json>,
}

#[derive(Debug, Clone)]
pub struct AiFunctionResponse {
    pub id: String,
    pub name: String,
    pub response: Json,
}

/// Rust port of `WP_AI_Client_Ability_Function_Resolver`.
#[derive(Debug, Clone, Default)]
pub struct WpAiClientAbilityFunctionResolver {
    allowed_abilities: BTreeSet<String>,
}

impl WpAiClientAbilityFunctionResolver {
    pub const ABILITY_PREFIX: &'static str = "wpab__";

    /// `WP_AI_Client_Ability_Function_Resolver::__construct( ...$abilities )`
    pub fn new(abilities: impl IntoIterator<Item = String>) -> Self {
        Self {
            allowed_abilities: abilities.into_iter().collect(),
        }
    }

    /// `WP_AI_Client_Ability_Function_Resolver::ability_name_to_function_name( string $ability_name )`
    pub fn ability_name_to_function_name(ability_name: &str) -> String {
        format!(
            "{}{}",
            Self::ABILITY_PREFIX,
            ability_name.replace('/', "__")
        )
    }

    /// `WP_AI_Client_Ability_Function_Resolver::function_name_to_ability_name( string $function_name )`
    pub fn function_name_to_ability_name(function_name: &str) -> String {
        let without = function_name
            .get(Self::ABILITY_PREFIX.len()..)
            .unwrap_or("");
        without.replace("__", "/")
    }

    /// `WP_AI_Client_Ability_Function_Resolver::is_ability_call( FunctionCall $call )`
    pub fn is_ability_call(&self, call: &AiFunctionCall) -> bool {
        call.name
            .as_deref()
            .is_some_and(|n| n.starts_with(Self::ABILITY_PREFIX))
    }

    /// `WP_AI_Client_Ability_Function_Resolver::execute_ability( FunctionCall $call )`
    pub fn execute_ability<F>(
        &self,
        call: &AiFunctionCall,
        mut lookup_and_exec: F,
    ) -> AiFunctionResponse
    where
        F: FnMut(&str, Option<&Json>) -> Option<Result<Json, (String, String)>>,
    {
        let function_name = call.name.clone().unwrap_or_else(|| "unknown".to_string());
        let function_id = call.id.clone().unwrap_or_else(|| "unknown".to_string());

        if !self.is_ability_call(call) {
            return AiFunctionResponse {
                id: function_id,
                name: function_name,
                response: json!({
                    "error": "Not an ability function call",
                    "code": "invalid_ability_call",
                }),
            };
        }

        let ability_name = Self::function_name_to_ability_name(&function_name);
        if !self.allowed_abilities.contains(&ability_name) {
            return AiFunctionResponse {
                id: function_id,
                name: function_name,
                response: json!({
                    "error": format!("Ability \"{ability_name}\" was not specified in the allowed abilities list."),
                    "code": "ability_not_allowed",
                }),
            };
        }

        match lookup_and_exec(&ability_name, call.args.as_ref()) {
            None => AiFunctionResponse {
                id: function_id,
                name: function_name,
                response: json!({
                    "error": format!("Ability \"{ability_name}\" not found"),
                    "code": "ability_not_found",
                }),
            },
            Some(Err((code, message))) => AiFunctionResponse {
                id: function_id,
                name: function_name,
                response: json!({
                    "error": message,
                    "code": code,
                    "data": "",
                }),
            },
            Some(Ok(result)) => AiFunctionResponse {
                id: function_id,
                name: function_name,
                response: result,
            },
        }
    }

    /// `WP_AI_Client_Ability_Function_Resolver::has_ability_calls( Message $message )`
    pub fn has_ability_calls(&self, calls: &[AiFunctionCall]) -> bool {
        calls.iter().any(|c| self.is_ability_call(c))
    }

    /// `WP_AI_Client_Ability_Function_Resolver::execute_abilities( Message $message )`
    pub fn execute_abilities<F>(
        &self,
        calls: &[AiFunctionCall],
        mut lookup_and_exec: F,
    ) -> Vec<AiFunctionResponse>
    where
        F: FnMut(&str, Option<&Json>) -> Option<Result<Json, (String, String)>>,
    {
        let mut out = Vec::new();
        for call in calls {
            if self.is_ability_call(call) {
                out.push(self.execute_ability(call, &mut lookup_and_exec));
            }
        }
        out
    }
}

// =========================================================================
// 5. WP_AI_Client_Prompt_Builder
// =========================================================================

#[derive(Debug, Clone)]
pub struct AiPromptError {
    pub code: String,
    pub message: String,
    pub status: u16,
    pub exception_class: Option<String>,
}

/// Rust port of `WP_AI_Client_Prompt_Builder` (`wp-includes/ai-client/class-wp-ai-client-prompt-builder.php`).
#[derive(Debug, Clone)]
pub struct WpAiClientPromptBuilder {
    pub default_timeout: f64,
    pub error: Option<AiPromptError>,
    pub registered_declarations: Vec<String>,
    pub text_parts: Vec<String>,
}

impl WpAiClientPromptBuilder {
    const GENERATING_METHODS: &'static [&'static str] = &[
        "generate_result",
        "generate_text_result",
        "generate_image_result",
        "generate_speech_result",
        "convert_text_to_speech_result",
        "generate_video_result",
        "generate_text",
        "generate_texts",
        "generate_image",
        "generate_images",
        "convert_text_to_speech",
        "convert_text_to_speeches",
        "generate_speech",
        "generate_speeches",
        "generate_video",
        "generate_videos",
    ];

    const SUPPORT_CHECK_METHODS: &'static [&'static str] = &[
        "is_supported",
        "is_supported_for_text_generation",
        "is_supported_for_image_generation",
        "is_supported_for_text_to_speech_conversion",
        "is_supported_for_video_generation",
        "is_supported_for_speech_generation",
        "is_supported_for_music_generation",
        "is_supported_for_embedding_generation",
    ];

    const KNOWN_BUILDER_METHODS: &'static [&'static str] = &[
        "withText",
        "withFile",
        "withFunctionResponse",
        "withMessageParts",
        "withHistory",
        "usingModel",
        "usingModelPreference",
        "usingModelConfig",
        "usingProvider",
        "usingSystemInstruction",
        "usingMaxTokens",
        "usingTemperature",
        "usingTopP",
        "usingTopK",
        "usingStopSequences",
        "usingCandidateCount",
        "usingFunctionDeclarations",
        "usingPresencePenalty",
        "usingFrequencyPenalty",
        "usingWebSearch",
        "usingRequestOptions",
        "usingTopLogprobs",
        "asOutputMimeType",
        "asOutputSchema",
        "asOutputModalities",
        "asOutputFileType",
        "asOutputMediaOrientation",
        "asOutputMediaAspectRatio",
        "asOutputSpeechVoice",
        "asJsonResponse",
        "isSupported",
        "isSupportedForTextGeneration",
        "isSupportedForImageGeneration",
        "isSupportedForTextToSpeechConversion",
        "isSupportedForVideoGeneration",
        "isSupportedForSpeechGeneration",
        "isSupportedForMusicGeneration",
        "isSupportedForEmbeddingGeneration",
        "generateResult",
        "generateTextResult",
        "generateImageResult",
        "generateSpeechResult",
        "convertTextToSpeechResult",
        "generateVideoResult",
        "generateText",
        "generateTexts",
        "generateImage",
        "generateImages",
        "convertTextToSpeech",
        "convertTextToSpeeches",
        "generateSpeech",
        "generateSpeeches",
        "generateVideo",
        "generateVideos",
    ];

    /// `WP_AI_Client_Prompt_Builder::__construct( $registry, $prompt = null )`
    pub fn new<C: HookContext>(ctx: &mut C, initial_text: Option<&str>) -> Self {
        let mut default_timeout = 30.0_f64;
        let filtered = apply_filters(
            ctx,
            "wp_ai_client_default_request_timeout",
            Value::Float(default_timeout),
            &[],
        );
        let parsed = match &filtered {
            Value::Int(i) => Some(*i as f64),
            Value::Float(f) if f.is_finite() => Some(*f),
            Value::String(b) => std::str::from_utf8(b)
                .ok()
                .and_then(|s| s.trim().parse::<f64>().ok())
                .filter(|f| f.is_finite()),
            _ => None,
        };
        if let Some(t) = parsed
            && t >= 0.0
        {
            default_timeout = t;
        } else {
            do_action(
                ctx,
                "doing_it_wrong_run",
                &[
                    Value::String(b"WP_AI_Client_Prompt_Builder::__construct".to_vec()),
                    Value::String(
                        b"The <code>wp_ai_client_default_request_timeout</code> filter must return a non-negative number.".to_vec(),
                    ),
                    Value::String(b"7.0.0".to_vec()),
                ],
            );
        }

        let mut text_parts = Vec::new();
        if let Some(t) = initial_text {
            text_parts.push(t.to_string());
        }

        Self {
            default_timeout,
            error: None,
            registered_declarations: Vec::new(),
            text_parts,
        }
    }

    /// `WP_AI_Client_Prompt_Builder::is_generating_method( string $name )`
    pub fn is_generating_method(name: &str) -> bool {
        Self::GENERATING_METHODS.contains(&name)
    }

    /// `WP_AI_Client_Prompt_Builder::is_support_check_method( string $name )`
    pub fn is_support_check_method(name: &str) -> bool {
        Self::SUPPORT_CHECK_METHODS.contains(&name)
    }

    /// `WP_AI_Client_Prompt_Builder::snake_to_camel_case( string $snake_case )`
    pub fn snake_to_camel_case(snake_case: &str) -> String {
        let mut parts = snake_case.split('_');
        let first = parts.next().unwrap_or("");
        let mut out = String::from(first);
        for part in parts {
            let mut chars = part.chars();
            if let Some(c) = chars.next() {
                out.push(c.to_ascii_uppercase());
                out.push_str(chars.as_str());
            }
        }
        out
    }

    /// `WP_AI_Client_Prompt_Builder::get_builder_callable( string $name )`
    pub fn get_builder_callable(name: &str) -> Result<String, String> {
        let camel = Self::snake_to_camel_case(name);
        if Self::KNOWN_BUILDER_METHODS.contains(&camel.as_str()) {
            Ok(camel)
        } else {
            Err(format!(
                "Method {name} does not exist on WordPress\\AiClient\\Builders\\PromptBuilder."
            ))
        }
    }

    /// `WP_AI_Client_Prompt_Builder::exception_to_wp_error( Exception $e )`
    pub fn exception_to_wp_error(
        kind: &str,
        message: &str,
        code: u16,
        class_name: &str,
    ) -> AiPromptError {
        let (error_code, status) = match kind {
            "NetworkException" => ("prompt_network_error", 503),
            "ClientException" => ("prompt_client_error", if code != 0 { code } else { 400 }),
            "ServerException" => (
                "prompt_upstream_server_error",
                if code != 0 { code } else { 500 },
            ),
            "TokenLimitReachedException" => ("prompt_token_limit_reached", 400),
            "InvalidArgumentException" => ("prompt_invalid_argument", 400),
            _ => ("prompt_builder_error", 500),
        };
        AiPromptError {
            code: error_code.to_string(),
            message: message.to_string(),
            status,
            exception_class: Some(class_name.to_string()),
        }
    }

    /// `WP_AI_Client_Prompt_Builder::using_abilities( ...$abilities )`
    pub fn using_abilities<C: HookContext, F>(
        &mut self,
        ctx: &mut C,
        ability_names: &[&str],
        mut exists: F,
    ) -> &mut Self
    where
        F: FnMut(&str) -> bool,
    {
        for &name in ability_names {
            if !exists(name) {
                let msg = format!("The ability <code>{name}</code> was not found.");
                do_action(
                    ctx,
                    "doing_it_wrong_run",
                    &[
                        Value::String(b"WP_AI_Client_Prompt_Builder::using_abilities".to_vec()),
                        Value::String(msg.into_bytes()),
                        Value::String(b"7.0.0".to_vec()),
                    ],
                );
                continue;
            }
            let fn_name = WpAiClientAbilityFunctionResolver::ability_name_to_function_name(name);
            self.registered_declarations.push(fn_name);
        }
        self
    }

    /// `WP_AI_Client_Prompt_Builder::__call( string $name, array $arguments )`
    pub fn call<C: HookContext>(
        &mut self,
        ctx: &mut C,
        name: &str,
        arguments: &[Value],
        wp_supports_ai_flag: bool,
    ) -> Result<Value, AiPromptError> {
        if let Some(ref err) = self.error {
            if Self::is_generating_method(name) {
                return Err(err.clone());
            }
            if Self::is_support_check_method(name) {
                return Ok(Value::Bool(false));
            }
            return Ok(Value::String(b"__self__".to_vec()));
        }

        if Self::is_support_check_method(name) || Self::is_generating_method(name) {
            let is_ai_disabled = !wp_supports_ai_flag;
            let mut prevent = is_ai_disabled;
            if !prevent {
                prevent = apply_filters(
                    ctx,
                    "wp_ai_client_prevent_prompt",
                    Value::Bool(false),
                    &[Value::Null],
                )
                .to_bool();
            }
            if prevent {
                if Self::is_support_check_method(name) {
                    return Ok(Value::Bool(false));
                }
                let msg = if is_ai_disabled {
                    "AI features are not supported in this environment."
                } else {
                    "Prompt execution was prevented by a filter."
                };
                let err = AiPromptError {
                    code: "prompt_prevented".to_string(),
                    message: msg.to_string(),
                    status: 503,
                    exception_class: None,
                };
                self.error = Some(err.clone());
                return Err(err);
            }
        }

        match Self::get_builder_callable(name) {
            Ok(camel) => {
                if camel == "withText"
                    && let Some(first) = arguments.first()
                {
                    self.text_parts
                        .push(String::from_utf8_lossy(&first.to_string_bytes()).into_owned());
                }
                if Self::is_support_check_method(name) {
                    Ok(Value::Bool(false))
                } else {
                    Ok(Value::String(b"__self__".to_vec()))
                }
            }
            Err(msg) => {
                let err = Self::exception_to_wp_error(
                    "BadMethodCallException",
                    &msg,
                    0,
                    "BadMethodCallException",
                );
                self.error = Some(err.clone());
                if Self::is_generating_method(name) {
                    Err(err)
                } else {
                    Ok(Value::String(b"__self__".to_vec()))
                }
            }
        }
    }

    /// Helper for converting an `AiPromptError` into a PHP-style metadata array.
    pub fn error_to_php_array(err: &AiPromptError) -> PhpArray {
        let mut arr = PhpArray::new();
        arr.insert(
            Key::from_bytes(b"code".to_vec()),
            Value::String(err.code.as_bytes().to_vec()),
        );
        arr.insert(
            Key::from_bytes(b"message".to_vec()),
            Value::String(err.message.as_bytes().to_vec()),
        );
        arr.insert(
            Key::from_bytes(b"status".to_vec()),
            Value::Int(i64::from(err.status)),
        );
        arr
    }
}
