//! Runtime implementations of `wp-includes/php-ai-client/src` builders, providers,
//! API-based models/directories/availability checks, HTTP transporter, traits, and discovery strategy:
//! - `Builders/PromptBuilder.php` (remaining 31 generation/support/selection/event methods)
//! - `Common/Traits/WithDataCachingTrait.php`
//! - `Providers/AbstractProvider.php`
//! - `Providers/ApiBasedImplementation/AbstractApiProvider.php`
//! - `Providers/ApiBasedImplementation/AbstractApiBasedModel.php`
//! - `Providers/ApiBasedImplementation/AbstractApiBasedModelMetadataDirectory.php`
//! - `Providers/ApiBasedImplementation/GenerateTextApiBasedProviderAvailability.php`
//! - `Providers/ApiBasedImplementation/ListModelsApiBasedProviderAvailability.php`
//! - `Providers/Http/HttpTransporter.php`
//! - `Providers/Http/HttpTransporterFactory.php`
//! - `Providers/Http/Traits/WithHttpTransporterTrait.php`
//! - `Providers/Http/Traits/WithRequestAuthenticationTrait.php`
//! - `Providers/Http/Abstracts/AbstractClientDiscoveryStrategy.php`

use std::collections::{BTreeMap, HashMap};

/// `WordPress\AiClient\AiClient::VERSION`.
pub const AI_CLIENT_VERSION: &str = "1.3.1";

/// Pure-Rust RFC 1321 MD5 hex digest (matching PHP `md5()`).
pub fn md5_hex(input: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    let mut a0: u32 = 0x6745_2301;
    let mut b0: u32 = 0xefcd_ab89;
    let mut c0: u32 = 0x98ba_dcfe;
    let mut d0: u32 = 0x1032_5476;

    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut msg = input.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut m = [0u32; 16];
        for (i, w) in m.iter_mut().enumerate() {
            *w = u32::from_le_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(K[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut digest = [0u8; 16];
    digest[0..4].copy_from_slice(&a0.to_le_bytes());
    digest[4..8].copy_from_slice(&b0.to_le_bytes());
    digest[8..12].copy_from_slice(&c0.to_le_bytes());
    digest[12..16].copy_from_slice(&d0.to_le_bytes());
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(32);
    for b in digest {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0xf) as usize] as char);
    }
    out
}

/// Error returned by AI Client runtime operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiRuntimeError {
    pub class: String,
    pub message: String,
}

impl AiRuntimeError {
    pub fn invalid_arg(msg: impl Into<String>) -> Self {
        Self {
            class: "WordPress\\AiClient\\Common\\Exception\\InvalidArgumentException".to_string(),
            message: msg.into(),
        }
    }

    pub fn runtime(msg: impl Into<String>) -> Self {
        Self {
            class: "WordPress\\AiClient\\Common\\Exception\\RuntimeException".to_string(),
            message: msg.into(),
        }
    }

    pub fn network(msg: impl Into<String>) -> Self {
        Self {
            class: "WordPress\\AiClient\\Providers\\Http\\Exception\\NetworkException".to_string(),
            message: msg.into(),
        }
    }

    pub fn generic(msg: impl Into<String>) -> Self {
        Self {
            class: "Exception".to_string(),
            message: msg.into(),
        }
    }
}

// ============================================================================
// 1. WithDataCachingTrait
// ============================================================================

/// Simple PSR-16 in-memory cache interface backing `AiClient::getCache()`.
#[derive(Debug, Clone, Default)]
pub struct SimpleCache {
    pub store: BTreeMap<String, serde_json::Value>,
    pub ttls: BTreeMap<String, Option<i64>>,
}

impl SimpleCache {
    pub fn has(&self, key: &str) -> bool {
        self.store.contains_key(key)
    }

    pub fn get(&self, key: &str, default: serde_json::Value) -> serde_json::Value {
        self.store.get(key).cloned().unwrap_or(default)
    }

    pub fn set(&mut self, key: &str, value: serde_json::Value, ttl: Option<i64>) -> bool {
        self.store.insert(key.to_string(), value);
        self.ttls.insert(key.to_string(), ttl);
        true
    }

    pub fn delete(&mut self, key: &str) -> bool {
        self.store.remove(key);
        self.ttls.remove(key);
        true
    }
}

/// Port of `WordPress\AiClient\Common\Traits\WithDataCachingTrait`.
#[derive(Debug, Clone)]
pub struct DataCachingState {
    pub base_key: String,
    pub cached_keys: Vec<String>,
    pub local_cache: BTreeMap<String, serde_json::Value>,
}

impl DataCachingState {
    pub fn new(base_key: impl Into<String>, cached_keys: Vec<String>) -> Self {
        Self {
            base_key: base_key.into(),
            cached_keys,
            local_cache: BTreeMap::new(),
        }
    }

    /// `WithDataCachingTrait::getBaseCacheKey()`.
    pub fn get_base_cache_key(&self) -> &str {
        &self.base_key
    }

    /// `WithDataCachingTrait::getCachedKeys()`.
    pub fn get_cached_keys(&self) -> &[String] {
        &self.cached_keys
    }

    /// `WithDataCachingTrait::buildCacheKey( string $key )`.
    pub fn build_cache_key(&self, key: &str) -> String {
        format!("{}_{}", self.get_base_cache_key(), key)
    }

    /// `WithDataCachingTrait::hasCache( string $key )`.
    pub fn has_cache(&self, key: &str, psr_cache: Option<&SimpleCache>) -> bool {
        let full = self.build_cache_key(key);
        if let Some(c) = psr_cache {
            c.has(&full)
        } else {
            self.local_cache.contains_key(&full)
        }
    }

    /// `WithDataCachingTrait::getCache( string $key, $default = null )`.
    pub fn get_cache(
        &self,
        key: &str,
        default: serde_json::Value,
        psr_cache: Option<&SimpleCache>,
    ) -> serde_json::Value {
        let full = self.build_cache_key(key);
        if let Some(c) = psr_cache {
            c.get(&full, default)
        } else {
            self.local_cache.get(&full).cloned().unwrap_or(default)
        }
    }

    /// `WithDataCachingTrait::setCache( string $key, $value, $ttl = null )`.
    pub fn set_cache(
        &mut self,
        key: &str,
        value: serde_json::Value,
        ttl: Option<i64>,
        psr_cache: Option<&mut SimpleCache>,
    ) -> bool {
        let full = self.build_cache_key(key);
        if let Some(c) = psr_cache {
            c.set(&full, value, ttl)
        } else {
            self.local_cache.insert(full, value);
            true
        }
    }

    /// `WithDataCachingTrait::clearCache( string $key )`.
    pub fn clear_cache(&mut self, key: &str, psr_cache: Option<&mut SimpleCache>) -> bool {
        let full = self.build_cache_key(key);
        if let Some(c) = psr_cache {
            c.delete(&full)
        } else {
            self.local_cache.remove(&full);
            true
        }
    }

    /// `WithDataCachingTrait::cached( string $key, callable $callback, $ttl = null )`.
    pub fn cached<F>(
        &mut self,
        key: &str,
        callback: F,
        ttl: Option<i64>,
        psr_cache: Option<&mut SimpleCache>,
    ) -> serde_json::Value
    where
        F: FnOnce() -> serde_json::Value,
    {
        if self.has_cache(key, psr_cache.as_deref()) {
            return self.get_cache(key, serde_json::Value::Null, psr_cache.as_deref());
        }
        let value = callback();
        self.set_cache(key, value.clone(), ttl, psr_cache);
        value
    }

    /// `WithDataCachingTrait::invalidateCaches()`.
    pub fn invalidate_caches(&mut self, mut psr_cache: Option<&mut SimpleCache>) {
        let keys = self.cached_keys.clone();
        for key in keys {
            self.clear_cache(&key, psr_cache.as_deref_mut());
        }
    }
}

// ============================================================================
// 2. Traits: WithHttpTransporterTrait & WithRequestAuthenticationTrait
// ============================================================================

/// Port of `WordPress\AiClient\Providers\Http\Traits\WithHttpTransporterTrait`.
#[derive(Debug, Clone, Default)]
pub struct WithHttpTransporterState {
    pub transporter_id: Option<String>,
}

impl WithHttpTransporterState {
    /// `WithHttpTransporterTrait::setHttpTransporter` / `ProviderRegistry::setHttpTransporterOriginal`.
    pub fn set_http_transporter(&mut self, id: impl Into<String>) {
        self.transporter_id = Some(id.into());
    }

    /// `WithHttpTransporterTrait::getHttpTransporter` / `ProviderRegistry::getHttpTransporter`.
    pub fn get_http_transporter(&self) -> Result<&str, AiRuntimeError> {
        self.transporter_id.as_deref().ok_or_else(|| {
            AiRuntimeError::runtime(
                "HttpTransporterInterface instance not set. Make sure you use the AiClient class for all requests.",
            )
        })
    }
}

/// Port of `WordPress\AiClient\Providers\Http\Traits\WithRequestAuthenticationTrait`.
#[derive(Debug, Clone, Default)]
pub struct WithRequestAuthenticationState {
    pub auth_id: Option<String>,
}

impl WithRequestAuthenticationState {
    /// `WithRequestAuthenticationTrait::setRequestAuthentication`.
    pub fn set_request_authentication(&mut self, id: impl Into<String>) {
        self.auth_id = Some(id.into());
    }

    /// `WithRequestAuthenticationTrait::getRequestAuthentication`.
    pub fn get_request_authentication(&self) -> Result<&str, AiRuntimeError> {
        self.auth_id.as_deref().ok_or_else(|| {
            AiRuntimeError::runtime(
                "RequestAuthenticationInterface instance not set. Make sure you use the AiClient class for all requests.",
            )
        })
    }
}

// ============================================================================
// 3. HttpTransporter, HttpTransporterFactory, AbstractClientDiscoveryStrategy
// ============================================================================

/// Options mirroring `WordPress\AiClient\Providers\Http\DTO\RequestOptions`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SimpleRequestOptions {
    pub timeout: Option<f64>,
    pub connect_timeout: Option<f64>,
    pub max_redirects: Option<i64>,
}

impl SimpleRequestOptions {
    pub fn allows_redirects(&self) -> Option<bool> {
        self.max_redirects.map(|m| m > 0)
    }
}

/// Request mirroring `WordPress\AiClient\Providers\Http\DTO\Request`.
#[derive(Debug, Clone)]
pub struct SimpleHttpRequest {
    pub method: String,
    pub uri: String,
    pub headers: Vec<(String, Vec<String>)>,
    pub body: Option<String>,
    pub options: Option<SimpleRequestOptions>,
}

/// Response mirroring `WordPress\AiClient\Providers\Http\DTO\Response`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimpleHttpResponse {
    pub status: i64,
    pub headers: Vec<(String, Vec<String>)>,
    pub body: Option<String>,
}

/// Mock PSR-18 client behaviour kinds for `HttpTransporter::send()`.
#[derive(Debug, Clone)]
pub enum Psr18ClientKind {
    Standard { response: SimpleHttpResponse },
    WithOptions { response: SimpleHttpResponse },
    GuzzleShaped { response: SimpleHttpResponse },
    NetworkError { message: String },
    ClientError { message: String },
}

/// Result of `HttpTransporter::send()` including captured dispatch metadata.
#[derive(Debug, Clone)]
pub struct TransporterSendTrace {
    pub dispatch_mode: String,
    pub psr7_method: String,
    pub psr7_uri: String,
    pub psr7_headers: Vec<(String, Vec<String>)>,
    pub psr7_body: String,
    pub merged_options: Option<SimpleRequestOptions>,
    pub guzzle_options: Option<serde_json::Map<String, serde_json::Value>>,
    pub response: SimpleHttpResponse,
}

/// Port of `WordPress\AiClient\Providers\Http\HttpTransporter`.
#[derive(Debug, Clone)]
pub struct HttpTransporterRuntime {
    pub client: Psr18ClientKind,
}

impl HttpTransporterRuntime {
    /// `HttpTransporter::__construct()`.
    pub fn new(client: Psr18ClientKind) -> Self {
        Self { client }
    }

    /// `HttpTransporterFactory::createTransporter()`.
    pub fn create_transporter(client: Psr18ClientKind) -> Self {
        Self::new(client)
    }

    /// `HttpTransporter::mergeOptions()`.
    pub fn merge_options(
        request_options: Option<&SimpleRequestOptions>,
        parameter_options: Option<&SimpleRequestOptions>,
    ) -> Option<SimpleRequestOptions> {
        match (request_options, parameter_options) {
            (None, None) => None,
            (None, Some(p)) => Some(p.clone()),
            (Some(r), None) => Some(r.clone()),
            (Some(r), Some(p)) => Some(SimpleRequestOptions {
                timeout: p.timeout.or(r.timeout),
                connect_timeout: p.connect_timeout.or(r.connect_timeout),
                max_redirects: p.max_redirects.or(r.max_redirects),
            }),
        }
    }

    /// `HttpTransporter::isGuzzleClient()`.
    pub fn is_guzzle_client(&self) -> bool {
        matches!(self.client, Psr18ClientKind::GuzzleShaped { .. })
    }

    /// `HttpTransporter::buildGuzzleOptions()`.
    pub fn build_guzzle_options(
        options: &SimpleRequestOptions,
    ) -> serde_json::Map<String, serde_json::Value> {
        let mut map = serde_json::Map::new();
        if let Some(t) = options.timeout {
            map.insert("timeout".to_string(), serde_json::json!(t));
        }
        if let Some(ct) = options.connect_timeout {
            map.insert("connect_timeout".to_string(), serde_json::json!(ct));
        }
        if let Some(allow) = options.allows_redirects() {
            if allow {
                if let Some(max) = options.max_redirects {
                    map.insert(
                        "allow_redirects".to_string(),
                        serde_json::json!({ "max": max }),
                    );
                } else {
                    map.insert("allow_redirects".to_string(), serde_json::Value::Bool(true));
                }
            } else {
                map.insert(
                    "allow_redirects".to_string(),
                    serde_json::Value::Bool(false),
                );
            }
        }
        map
    }

    /// `HttpTransporter::convertToPsr7Request()`.
    pub fn convert_to_psr7_request(
        request: &SimpleHttpRequest,
    ) -> (String, String, Vec<(String, Vec<String>)>, String) {
        (
            request.method.clone(),
            request.uri.clone(),
            request.headers.clone(),
            request.body.clone().unwrap_or_default(),
        )
    }

    /// `HttpTransporter::convertFromPsr7Response()`.
    pub fn convert_from_psr7_response(
        status: i64,
        headers: Vec<(String, Vec<String>)>,
        body: &str,
    ) -> SimpleHttpResponse {
        SimpleHttpResponse {
            status,
            headers,
            body: if body.is_empty() {
                None
            } else {
                Some(body.to_string())
            },
        }
    }

    /// `HttpTransporter::send()` & `sendWithGuzzle()`.
    pub fn send(
        &self,
        request: &SimpleHttpRequest,
        options: Option<&SimpleRequestOptions>,
    ) -> Result<TransporterSendTrace, AiRuntimeError> {
        let (psr7_method, psr7_uri, psr7_headers, psr7_body) =
            Self::convert_to_psr7_request(request);
        let merged_options = Self::merge_options(request.options.as_ref(), options);
        let has_options = merged_options.is_some();

        let (dispatch_mode, guzzle_options, raw_resp) = match &self.client {
            Psr18ClientKind::WithOptions { response } if has_options => {
                ("sendRequestWithOptions".to_string(), None, response.clone())
            }
            Psr18ClientKind::GuzzleShaped { response } if has_options => {
                let gopts = Self::build_guzzle_options(merged_options.as_ref().unwrap());
                ("sendWithGuzzle".to_string(), Some(gopts), response.clone())
            }
            Psr18ClientKind::Standard { response }
            | Psr18ClientKind::WithOptions { response }
            | Psr18ClientKind::GuzzleShaped { response } => {
                ("sendRequest".to_string(), None, response.clone())
            }
            Psr18ClientKind::NetworkError { message } => {
                return Err(AiRuntimeError::network(format!(
                    "Network error occurred while sending request to {}: {}",
                    request.uri, message
                )));
            }
            Psr18ClientKind::ClientError { message } => {
                return Err(AiRuntimeError::runtime(format!(
                    "HTTP client error occurred while sending request to {}: {}",
                    request.uri, message
                )));
            }
        };

        let converted = Self::convert_from_psr7_response(
            raw_resp.status,
            raw_resp.headers,
            raw_resp.body.as_deref().unwrap_or(""),
        );

        Ok(TransporterSendTrace {
            dispatch_mode,
            psr7_method,
            psr7_uri,
            psr7_headers,
            psr7_body,
            merged_options,
            guzzle_options,
            response: converted,
        })
    }
}

/// Port of `WordPress\AiClient\Providers\Http\Abstracts\AbstractClientDiscoveryStrategy`.
pub struct AbstractClientDiscoveryStrategyRuntime;

impl AbstractClientDiscoveryStrategyRuntime {
    pub const CLIENT_INTERFACE: &'static str =
        "WordPress\\AiClientDependencies\\Psr\\Http\\Client\\ClientInterface";
    pub const PSR17_FACTORY: &'static str =
        "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\Factory\\Psr17Factory";
    pub const PSR17_INTERFACES: &'static [&'static str] = &[
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\RequestFactoryInterface",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\ResponseFactoryInterface",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\ServerRequestFactoryInterface",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\StreamFactoryInterface",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\UploadedFileFactoryInterface",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\UriFactoryInterface",
    ];

    /// `AbstractClientDiscoveryStrategy::init()` prepends `strategy_class` to `strategies`.
    pub fn init(strategies: &mut Vec<String>, strategy_class: &str) {
        strategies.insert(0, strategy_class.to_string());
    }

    /// `AbstractClientDiscoveryStrategy::getCandidates( $type )`.
    pub fn get_candidates(discovery_type: &str) -> Vec<&'static str> {
        if discovery_type == Self::CLIENT_INTERFACE {
            vec!["callable"]
        } else if Self::PSR17_INTERFACES.contains(&discovery_type) {
            vec![Self::PSR17_FACTORY]
        } else {
            Vec::new()
        }
    }
}

// ============================================================================
// 4. AbstractProvider, AbstractApiProvider, AbstractApiBasedModel,
//    AbstractApiBasedModelMetadataDirectory, Availability classes
// ============================================================================

/// Lightweight model metadata for runtime tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeModelMeta {
    pub id: String,
    pub name: String,
    pub capabilities: Vec<String>,
}

/// Lightweight provider metadata for runtime tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeProviderMeta {
    pub id: String,
    pub name: String,
    pub base_url: String,
}

/// Port of `AbstractApiBasedModel` (includes `WithHttpTransporterTrait` + `WithRequestAuthenticationTrait`).
#[derive(Debug, Clone)]
pub struct AbstractApiBasedModelRuntime {
    pub metadata: RuntimeModelMeta,
    pub provider_metadata: RuntimeProviderMeta,
    pub max_tokens: Option<i64>,
    pub candidate_count: Option<i64>,
    pub output_modalities: Option<Vec<String>>,
    pub request_options: Option<SimpleRequestOptions>,
    pub transporter: WithHttpTransporterState,
    pub auth: WithRequestAuthenticationState,
    pub fail_on_generate: bool,
}

impl AbstractApiBasedModelRuntime {
    /// `AbstractApiBasedModel::__construct( ModelMetadata $metadata, ProviderMetadata $providerMetadata )`.
    pub fn new(metadata: RuntimeModelMeta, provider_metadata: RuntimeProviderMeta) -> Self {
        Self {
            metadata,
            provider_metadata,
            max_tokens: None,
            candidate_count: None,
            output_modalities: None,
            request_options: None,
            transporter: WithHttpTransporterState::default(),
            auth: WithRequestAuthenticationState::default(),
            fail_on_generate: false,
        }
    }

    pub fn metadata(&self) -> &RuntimeModelMeta {
        &self.metadata
    }

    pub fn provider_metadata(&self) -> &RuntimeProviderMeta {
        &self.provider_metadata
    }

    pub fn set_config(&mut self, max_tokens: Option<i64>, candidate_count: Option<i64>) {
        self.max_tokens = max_tokens;
        self.candidate_count = candidate_count;
    }

    pub fn get_config_max_tokens(&self) -> Option<i64> {
        self.max_tokens
    }

    pub fn set_request_options(&mut self, opts: SimpleRequestOptions) {
        self.request_options = Some(opts);
    }

    pub fn get_request_options(&self) -> Option<&SimpleRequestOptions> {
        self.request_options.as_ref()
    }
}

/// Port of `AbstractApiBasedModelMetadataDirectory`.
#[derive(Debug, Clone)]
pub struct AbstractApiBasedModelMetadataDirectoryRuntime {
    pub php_class: String,
    pub models: Vec<RuntimeModelMeta>,
    pub fail_on_list: bool,
    pub list_calls: usize,
    pub cache: DataCachingState,
    pub transporter: WithHttpTransporterState,
    pub auth: WithRequestAuthenticationState,
}

impl AbstractApiBasedModelMetadataDirectoryRuntime {
    pub const MODELS_CACHE_KEY: &'static str = "models";

    pub fn new(php_class: impl Into<String>, models: Vec<RuntimeModelMeta>) -> Self {
        let php_class = php_class.into();
        let base_key = format!(
            "ai_client_{}_{}",
            AI_CLIENT_VERSION,
            md5_hex(php_class.as_bytes())
        );
        Self {
            php_class,
            models,
            fail_on_list: false,
            list_calls: 0,
            cache: DataCachingState::new(base_key, vec![Self::MODELS_CACHE_KEY.to_string()]),
            transporter: WithHttpTransporterState::default(),
            auth: WithRequestAuthenticationState::default(),
        }
    }

    /// `AbstractApiBasedModelMetadataDirectory::getBaseCacheKey()`.
    pub fn get_base_cache_key(&self) -> &str {
        self.cache.get_base_cache_key()
    }

    /// `AbstractApiBasedModelMetadataDirectory::getCachedKeys()`.
    pub fn get_cached_keys(&self) -> &[String] {
        self.cache.get_cached_keys()
    }

    /// `AbstractApiBasedModelMetadataDirectory::getModelMetadataMap()`.
    fn get_model_metadata_map(
        &mut self,
        psr_cache: Option<&mut SimpleCache>,
    ) -> Result<Vec<(String, RuntimeModelMeta)>, AiRuntimeError> {
        if self
            .cache
            .has_cache(Self::MODELS_CACHE_KEY, psr_cache.as_deref())
        {
            let cached = self.cache.get_cache(
                Self::MODELS_CACHE_KEY,
                serde_json::Value::Null,
                psr_cache.as_deref(),
            );
            if let Some(arr) = cached.as_array() {
                let mut out = Vec::new();
                for item in arr {
                    out.push((
                        item["id"].as_str().unwrap_or("").to_string(),
                        RuntimeModelMeta {
                            id: item["id"].as_str().unwrap_or("").to_string(),
                            name: item["name"].as_str().unwrap_or("").to_string(),
                            capabilities: item["capabilities"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|v| v.as_str().map(ToString::to_string))
                                .collect(),
                        },
                    ));
                }
                return Ok(out);
            }
        }
        self.list_calls += 1;
        if self.fail_on_list {
            return Err(AiRuntimeError::generic("list models failed"));
        }
        let map: Vec<(String, RuntimeModelMeta)> = self
            .models
            .iter()
            .map(|m| (m.id.clone(), m.clone()))
            .collect();
        let serialized = serde_json::Value::Array(
            map.iter()
                .map(|(_, m)| {
                    serde_json::json!({
                        "id": m.id,
                        "name": m.name,
                        "capabilities": m.capabilities,
                    })
                })
                .collect(),
        );
        self.cache
            .set_cache(Self::MODELS_CACHE_KEY, serialized, Some(86400), psr_cache);
        Ok(map)
    }

    /// `AbstractApiBasedModelMetadataDirectory::listModelMetadata()`.
    pub fn list_model_metadata(
        &mut self,
        psr_cache: Option<&mut SimpleCache>,
    ) -> Result<Vec<RuntimeModelMeta>, AiRuntimeError> {
        Ok(self
            .get_model_metadata_map(psr_cache)?
            .into_iter()
            .map(|(_, m)| m)
            .collect())
    }

    /// `AbstractApiBasedModelMetadataDirectory::hasModelMetadata( string $modelId )`.
    pub fn has_model_metadata(
        &mut self,
        model_id: &str,
        psr_cache: Option<&mut SimpleCache>,
    ) -> Result<bool, AiRuntimeError> {
        Ok(self
            .get_model_metadata_map(psr_cache)?
            .iter()
            .any(|(id, _)| id == model_id))
    }

    /// `AbstractApiBasedModelMetadataDirectory::getModelMetadata( string $modelId )`.
    pub fn get_model_metadata(
        &mut self,
        model_id: &str,
        psr_cache: Option<&mut SimpleCache>,
    ) -> Result<RuntimeModelMeta, AiRuntimeError> {
        let map = self.get_model_metadata_map(psr_cache)?;
        map.into_iter()
            .find(|(id, _)| id == model_id)
            .map(|(_, m)| m)
            .ok_or_else(|| {
                AiRuntimeError::invalid_arg(format!(
                    "No model with ID {model_id} was found in the provider"
                ))
            })
    }
}

/// Port of `AbstractProvider` + `AbstractApiProvider`.
#[derive(Debug, Clone)]
pub struct AbstractApiProviderRuntime {
    pub meta: RuntimeProviderMeta,
    pub directory: AbstractApiBasedModelMetadataDirectoryRuntime,
    pub metadata_create_count: usize,
    pub availability_create_count: usize,
    pub directory_create_count: usize,
    metadata_cached: bool,
    availability_cached: bool,
    directory_cached: bool,
}

impl AbstractApiProviderRuntime {
    pub fn new(
        meta: RuntimeProviderMeta,
        directory: AbstractApiBasedModelMetadataDirectoryRuntime,
    ) -> Self {
        Self {
            meta,
            directory,
            metadata_create_count: 0,
            availability_create_count: 0,
            directory_create_count: 0,
            metadata_cached: false,
            availability_cached: false,
            directory_cached: false,
        }
    }

    /// `AbstractApiProvider::baseUrl()`.
    pub fn base_url(&self) -> &str {
        &self.meta.base_url
    }

    /// `AbstractApiProvider::url( string $path = '' )`.
    pub fn url(&self, path: &str) -> String {
        if path.is_empty() {
            self.base_url().to_string()
        } else {
            format!("{}/{}", self.base_url(), path.trim_start_matches('/'))
        }
    }

    /// `AbstractProvider::metadata()` (cached per provider class).
    pub fn metadata(&mut self) -> RuntimeProviderMeta {
        if !self.metadata_cached {
            self.metadata_create_count += 1;
            self.metadata_cached = true;
        }
        self.meta.clone()
    }

    /// `AbstractProvider::availability()` (cached per provider class).
    pub fn availability_cached(&mut self) -> usize {
        if !self.availability_cached {
            self.availability_create_count += 1;
            self.availability_cached = true;
        }
        self.availability_create_count
    }

    /// `AbstractProvider::modelMetadataDirectory()` (cached per provider class).
    pub fn model_metadata_directory(
        &mut self,
    ) -> &mut AbstractApiBasedModelMetadataDirectoryRuntime {
        if !self.directory_cached {
            self.directory_create_count += 1;
            self.directory_cached = true;
        }
        &mut self.directory
    }

    /// `AbstractProvider::model( string $modelId, ?ModelConfig $modelConfig = null )`.
    pub fn model(
        &mut self,
        model_id: &str,
        max_tokens: Option<i64>,
        psr_cache: Option<&mut SimpleCache>,
    ) -> Result<AbstractApiBasedModelRuntime, AiRuntimeError> {
        let prov_meta = self.metadata();
        let model_meta = self
            .model_metadata_directory()
            .get_model_metadata(model_id, psr_cache)?;
        let mut model = AbstractApiBasedModelRuntime::new(model_meta, prov_meta);
        if max_tokens.is_some() {
            model.set_config(max_tokens, None);
        }
        Ok(model)
    }
}

/// Port of `GenerateTextApiBasedProviderAvailability`.
pub struct GenerateTextAvailabilityRuntime {
    model: AbstractApiBasedModelRuntime,
}

impl GenerateTextAvailabilityRuntime {
    /// `GenerateTextApiBasedProviderAvailability::__construct( ModelInterface $model )`.
    pub fn new(model: AbstractApiBasedModelRuntime) -> Result<Self, AiRuntimeError> {
        if !model
            .metadata
            .capabilities
            .iter()
            .any(|c| c == "text_generation")
        {
            return Err(AiRuntimeError::generic(
                "The model class to check provider availability must implement TextGenerationModelInterface.",
            ));
        }
        Ok(Self { model })
    }

    /// `GenerateTextApiBasedProviderAvailability::isConfigured()`.
    pub fn is_configured(&mut self) -> bool {
        self.model.set_config(Some(1), None);
        !self.model.fail_on_generate
    }
}

/// Port of `ListModelsApiBasedProviderAvailability`.
pub struct ListModelsAvailabilityRuntime<'a> {
    dir: &'a mut AbstractApiBasedModelMetadataDirectoryRuntime,
}

impl<'a> ListModelsAvailabilityRuntime<'a> {
    /// `ListModelsApiBasedProviderAvailability::__construct( ModelMetadataDirectoryInterface $dir )`.
    pub fn new(dir: &'a mut AbstractApiBasedModelMetadataDirectoryRuntime) -> Self {
        Self { dir }
    }

    /// `ListModelsApiBasedProviderAvailability::isConfigured()`.
    pub fn is_configured(&mut self, psr_cache: Option<&mut SimpleCache>) -> bool {
        self.dir.list_model_metadata(psr_cache).is_ok()
    }
}

// ============================================================================
// 5. PromptBuilder remaining 31 methods
// ============================================================================

/// Capabilities supported by a mock model in `PromptBuilderRuntime`.
#[derive(Debug, Clone)]
pub struct RuntimeModelSpec {
    pub provider_id: String,
    pub model_id: String,
    pub capabilities: Vec<String>,
    pub interfaces: Vec<String>,
}

/// Port of the generation, support-checking, candidate selection, and event dispatching
/// methods of `WordPress\AiClient\Builders\PromptBuilder`.
#[derive(Debug, Clone)]
pub struct PromptBuilderRuntime {
    pub providers: Vec<(String, Vec<RuntimeModelSpec>)>,
    pub messages: Vec<(String, Vec<String>)>,
    pub explicit_model: Option<RuntimeModelSpec>,
    pub provider_filter: Option<String>,
    pub preference_keys: Vec<String>,
    pub output_modalities: Option<Vec<String>>,
    pub candidate_count: Option<i64>,
    pub request_options: Option<SimpleRequestOptions>,
    pub dispatched_events: Vec<String>,
    pub bound_request_options: Vec<(String, SimpleRequestOptions)>,
}

impl PromptBuilderRuntime {
    pub fn new(providers: Vec<(String, Vec<RuntimeModelSpec>)>) -> Self {
        Self {
            providers,
            messages: Vec::new(),
            explicit_model: None,
            provider_filter: None,
            preference_keys: Vec::new(),
            output_modalities: None,
            candidate_count: None,
            request_options: None,
            dispatched_events: Vec::new(),
            bound_request_options: Vec::new(),
        }
    }

    /// `PromptBuilder::inferCapabilityFromModelInterfaces( ModelInterface $model )`.
    pub fn infer_capability_from_model_interfaces(
        model: &RuntimeModelSpec,
    ) -> Option<&'static str> {
        for (iface, cap) in [
            ("TextGenerationModelInterface", "text_generation"),
            ("ImageGenerationModelInterface", "image_generation"),
            (
                "TextToSpeechConversionModelInterface",
                "text_to_speech_conversion",
            ),
            ("SpeechGenerationModelInterface", "speech_generation"),
            ("VideoGenerationModelInterface", "video_generation"),
        ] {
            if model.interfaces.iter().any(|i| i == iface) {
                return Some(cap);
            }
        }
        None
    }

    fn infer_capability_from_output_modalities(&self) -> Result<&'static str, AiRuntimeError> {
        let Some(mods) = &self.output_modalities else {
            return Ok("text_generation");
        };
        if mods.is_empty() || mods.len() > 1 {
            return Ok("text_generation");
        }
        match mods[0].as_str() {
            "text" => Ok("text_generation"),
            "image" => Ok("image_generation"),
            "audio" => Ok("speech_generation"),
            "video" => Ok("video_generation"),
            other => Err(AiRuntimeError::runtime(format!(
                "Output modality \"{other}\" is not yet supported."
            ))),
        }
    }

    fn include_output_modality(&mut self, modality: &str) {
        match &mut self.output_modalities {
            None => self.output_modalities = Some(vec![modality.to_string()]),
            Some(list) => {
                if !list.iter().any(|m| m == modality) {
                    list.push(modality.to_string());
                }
            }
        }
    }

    fn resolve_capability(&self, capability: Option<&str>) -> Result<String, AiRuntimeError> {
        if let Some(c) = capability {
            return Ok(c.to_string());
        }
        if let Some(model) = &self.explicit_model
            && let Some(inferred) = Self::infer_capability_from_model_interfaces(model)
        {
            return Ok(inferred.to_string());
        }
        Ok(self.infer_capability_from_output_modalities()?.to_string())
    }

    /// `PromptBuilder::isSupported( ?CapabilityEnum $capability = null )`.
    pub fn is_supported(&self, capability: Option<&str>) -> Result<bool, AiRuntimeError> {
        let cap = self.resolve_capability(capability)?;
        if let Some(model) = &self.explicit_model {
            return Ok(model.capabilities.iter().any(|c| c == &cap));
        }
        Ok(self
            .providers
            .iter()
            .flat_map(|(_, models)| models.iter())
            .any(|m| m.capabilities.iter().any(|c| c == &cap)))
    }

    pub fn is_supported_for_text_generation(&self) -> bool {
        self.is_supported(Some("text_generation")).unwrap_or(false)
    }

    pub fn is_supported_for_image_generation(&self) -> bool {
        self.is_supported(Some("image_generation")).unwrap_or(false)
    }

    pub fn is_supported_for_text_to_speech_conversion(&self) -> bool {
        self.is_supported(Some("text_to_speech_conversion"))
            .unwrap_or(false)
    }

    pub fn is_supported_for_video_generation(&self) -> bool {
        self.is_supported(Some("video_generation")).unwrap_or(false)
    }

    pub fn is_supported_for_speech_generation(&self) -> bool {
        self.is_supported(Some("speech_generation"))
            .unwrap_or(false)
    }

    pub fn is_supported_for_music_generation(&self) -> bool {
        self.is_supported(Some("music_generation")).unwrap_or(false)
    }

    pub fn is_supported_for_embedding_generation(&self) -> bool {
        self.is_supported(Some("embedding_generation"))
            .unwrap_or(false)
    }

    /// `PromptBuilder::generateMapFromCandidates( string $providerId, array $modelsMetadata )`.
    pub fn generate_map_from_candidates(
        provider_id: &str,
        models: &[RuntimeModelSpec],
    ) -> Vec<(String, (String, String))> {
        let mut map = Vec::new();
        for m in models {
            let pm_key = format!("providerModel::{}::{}", provider_id, m.model_id);
            let m_key = format!("model::{}", m.model_id);
            map.push((pm_key, (provider_id.to_string(), m.model_id.clone())));
            map.push((m_key, (provider_id.to_string(), m.model_id.clone())));
        }
        map
    }

    /// `PromptBuilder::getCandidateModelsMap( ModelRequirements $requirements )`.
    pub fn get_candidate_models_map(&self, capability: &str) -> Vec<(String, (String, String))> {
        let mut merged: Vec<(String, (String, String))> = Vec::new();
        let mut seen: HashMap<String, ()> = HashMap::new();

        for (pid, models) in &self.providers {
            if let Some(filter) = &self.provider_filter
                && filter != pid
            {
                continue;
            }
            let matching: Vec<RuntimeModelSpec> = models
                .iter()
                .filter(|m| m.capabilities.iter().any(|c| c == capability))
                .cloned()
                .collect();
            for (k, v) in Self::generate_map_from_candidates(pid, &matching) {
                if !seen.contains_key(&k) {
                    seen.insert(k.clone(), ());
                    merged.push((k, v));
                }
            }
        }
        merged
    }

    /// `PromptBuilder::bindModelRequestOptions( ModelInterface $model )`.
    fn bind_model_request_options(&mut self, model: &RuntimeModelSpec) {
        if let Some(opts) = &self.request_options {
            self.bound_request_options
                .push((model.model_id.clone(), opts.clone()));
        }
    }

    /// `PromptBuilder::getConfiguredModel( CapabilityEnum $capability )`.
    pub fn get_configured_model(
        &mut self,
        capability: &str,
    ) -> Result<RuntimeModelSpec, AiRuntimeError> {
        if let Some(model) = self.explicit_model.clone() {
            self.bind_model_request_options(&model);
            return Ok(model);
        }
        let candidate_map = self.get_candidate_models_map(capability);
        if candidate_map.is_empty() {
            let msg = if let Some(p) = &self.provider_filter {
                format!(
                    "No models found for provider \"{p}\" that support {capability} for this prompt."
                )
            } else {
                format!("No models found that support {capability} for this prompt.")
            };
            return Err(AiRuntimeError::invalid_arg(msg));
        }

        // Preserve preference order against candidate_map.
        let mut chosen: Option<(String, String)> = None;
        for pref in &self.preference_keys {
            if let Some((_, pair)) = candidate_map.iter().find(|(k, _)| k == pref) {
                chosen = Some(pair.clone());
                break;
            }
        }
        let (pid, mid) = chosen.unwrap_or_else(|| candidate_map[0].1.clone());
        let model = self
            .providers
            .iter()
            .find(|(p, _)| p == &pid)
            .and_then(|(_, ms)| ms.iter().find(|m| m.model_id == mid))
            .cloned()
            .ok_or_else(|| AiRuntimeError::invalid_arg("Model not found"))?;
        self.bind_model_request_options(&model);
        Ok(model)
    }

    fn validate_messages(&self) -> Result<(), AiRuntimeError> {
        if self.messages.is_empty() {
            return Err(AiRuntimeError::invalid_arg(
                "Cannot generate from an empty prompt. Add content using withText() or similar methods.",
            ));
        }
        let first = &self.messages[0];
        if first.0 != "user" {
            return Err(AiRuntimeError::invalid_arg(format!(
                "The first message must be from a user role, not from {}",
                first.0
            )));
        }
        let last = self.messages.last().unwrap();
        if last.0 != "user" {
            return Err(AiRuntimeError::invalid_arg(format!(
                "The last message must be from a user role, not from {}",
                last.0
            )));
        }
        if last.1.is_empty() {
            return Err(AiRuntimeError::invalid_arg(
                "The last message must have content parts. Add content using withText() or similar methods.",
            ));
        }
        Ok(())
    }

    /// `PromptBuilder::dispatchEvent( object $event )`.
    fn dispatch_event(&mut self, label: String) {
        self.dispatched_events.push(label);
    }

    /// `PromptBuilder::executeModelGeneration( $model, $capability, $messages )`.
    fn execute_model_generation(
        &self,
        model: &RuntimeModelSpec,
        capability: &str,
    ) -> Result<Vec<String>, AiRuntimeError> {
        let count = self.candidate_count.unwrap_or(1).max(1) as usize;
        let prompt_text = self
            .messages
            .last()
            .and_then(|m| m.1.first())
            .cloned()
            .unwrap_or_default();
        let (req_iface, err_label, kind_tag) = match capability {
            "text_generation" => ("TextGenerationModelInterface", "text generation", "text"),
            "image_generation" => ("ImageGenerationModelInterface", "image generation", "image"),
            "text_to_speech_conversion" => (
                "TextToSpeechConversionModelInterface",
                "text-to-speech conversion",
                "tts",
            ),
            "speech_generation" => (
                "SpeechGenerationModelInterface",
                "speech generation",
                "speech",
            ),
            "video_generation" => ("VideoGenerationModelInterface", "video generation", "video"),
            other => {
                return Err(AiRuntimeError::runtime(format!(
                    "Capability \"{other}\" is not yet supported for generation."
                )));
            }
        };
        if !model.interfaces.iter().any(|i| i == req_iface) {
            return Err(AiRuntimeError::runtime(format!(
                "Model \"{}\" does not support {err_label}.",
                model.model_id
            )));
        }
        Ok((0..count)
            .map(|i| format!("{kind_tag}:{}:{prompt_text}:{i}", model.model_id))
            .collect())
    }

    /// `PromptBuilder::generateResult( ?CapabilityEnum $capability = null )`.
    pub fn generate_result(
        &mut self,
        capability: Option<&str>,
    ) -> Result<(String, Vec<String>), AiRuntimeError> {
        self.validate_messages()?;
        let cap = self.resolve_capability(capability)?;
        let model = self.get_configured_model(&cap)?;
        self.dispatch_event(format!("before:{}:{}", model.model_id, cap));
        let outputs = self.execute_model_generation(&model, &cap)?;
        self.dispatch_event(format!(
            "after:{}:{}:{}",
            model.model_id,
            cap,
            outputs.len()
        ));
        Ok((model.model_id, outputs))
    }

    pub fn generate_text_result(&mut self) -> Result<(String, Vec<String>), AiRuntimeError> {
        self.include_output_modality("text");
        self.generate_result(Some("text_generation"))
    }

    pub fn generate_image_result(&mut self) -> Result<(String, Vec<String>), AiRuntimeError> {
        self.include_output_modality("image");
        self.generate_result(Some("image_generation"))
    }

    pub fn generate_speech_result(&mut self) -> Result<(String, Vec<String>), AiRuntimeError> {
        self.include_output_modality("audio");
        self.generate_result(Some("speech_generation"))
    }

    pub fn convert_text_to_speech_result(
        &mut self,
    ) -> Result<(String, Vec<String>), AiRuntimeError> {
        self.include_output_modality("audio");
        self.generate_result(Some("text_to_speech_conversion"))
    }

    pub fn generate_video_result(&mut self) -> Result<(String, Vec<String>), AiRuntimeError> {
        self.include_output_modality("video");
        self.generate_result(Some("video_generation"))
    }

    pub fn generate_text(&mut self) -> Result<String, AiRuntimeError> {
        let (_, outs) = self.generate_text_result()?;
        Ok(outs.into_iter().next().unwrap_or_default())
    }

    pub fn generate_texts(
        &mut self,
        candidate_count: Option<i64>,
    ) -> Result<Vec<String>, AiRuntimeError> {
        if let Some(c) = candidate_count {
            self.candidate_count = Some(c);
        }
        Ok(self.generate_text_result()?.1)
    }

    pub fn generate_image(&mut self) -> Result<String, AiRuntimeError> {
        let (_, outs) = self.generate_image_result()?;
        Ok(outs.into_iter().next().unwrap_or_default())
    }

    pub fn generate_images(
        &mut self,
        candidate_count: Option<i64>,
    ) -> Result<Vec<String>, AiRuntimeError> {
        if let Some(c) = candidate_count {
            self.candidate_count = Some(c);
        }
        Ok(self.generate_image_result()?.1)
    }

    pub fn convert_text_to_speech(&mut self) -> Result<String, AiRuntimeError> {
        let (_, outs) = self.convert_text_to_speech_result()?;
        Ok(outs.into_iter().next().unwrap_or_default())
    }

    pub fn convert_text_to_speeches(
        &mut self,
        candidate_count: Option<i64>,
    ) -> Result<Vec<String>, AiRuntimeError> {
        if let Some(c) = candidate_count {
            self.candidate_count = Some(c);
        }
        Ok(self.convert_text_to_speech_result()?.1)
    }

    pub fn generate_speech(&mut self) -> Result<String, AiRuntimeError> {
        let (_, outs) = self.generate_speech_result()?;
        Ok(outs.into_iter().next().unwrap_or_default())
    }

    pub fn generate_speeches(
        &mut self,
        candidate_count: Option<i64>,
    ) -> Result<Vec<String>, AiRuntimeError> {
        if let Some(c) = candidate_count {
            self.candidate_count = Some(c);
        }
        Ok(self.generate_speech_result()?.1)
    }

    pub fn generate_video(&mut self) -> Result<String, AiRuntimeError> {
        let (_, outs) = self.generate_video_result()?;
        Ok(outs.into_iter().next().unwrap_or_default())
    }

    pub fn generate_videos(
        &mut self,
        candidate_count: Option<i64>,
    ) -> Result<Vec<String>, AiRuntimeError> {
        if let Some(c) = candidate_count {
            self.candidate_count = Some(c);
        }
        Ok(self.generate_video_result()?.1)
    }
}
