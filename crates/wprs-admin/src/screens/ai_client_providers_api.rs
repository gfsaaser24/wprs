//! Port of all remaining `wp-includes/php-ai-client/src/Providers/` contracts,
//! traits, HTTP transporter, API-based implementation, and OpenAI-compatible
//! abstract base classes (145 symbols across 36 files).

#![allow(dead_code)]

use super::ai_client_core_api::{DataCacheHelper, SimpleAiResult, SimpleOperation};
use super::http_discovery_api::{ClassDiscovery, DiscoveryCandidate};
use super::psr_interfaces_api::{
    ClientInterface, MessageInterface, Psr17Factory, PsrRequest, PsrResponse,
    RequestFactoryInterface, ResponseInterface, StreamFactoryInterface, StreamInterface,
};
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------
// Core Provider / Model / HTTP Data Types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProviderMeta {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelMeta {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModelCfg {
    pub max_tokens: Option<u32>,
    pub temperature: Option<f64>,
    pub candidate_count: Option<u32>,
    pub system_instruction: Option<String>,
    pub output_mime_type: Option<String>,
    pub custom_options: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct HttpRequestOpts {
    pub timeout: Option<f64>,
    pub connect_timeout: Option<f64>,
    pub max_redirects: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct AiHttpRequest {
    pub method: String,
    pub uri: String,
    pub headers: BTreeMap<String, Vec<String>>,
    pub body: Option<String>,
    pub options: Option<HttpRequestOpts>,
}

#[derive(Debug, Clone, Default)]
pub struct AiHttpResponse {
    pub status_code: u16,
    pub headers: BTreeMap<String, Vec<String>>,
    pub body: String,
}

impl AiHttpResponse {
    pub fn is_successful(&self) -> bool {
        (200..300).contains(&self.status_code)
    }
}

// ---------------------------------------------------------------------------
// Provider & Model Contract Traits (22 interfaces)
// ---------------------------------------------------------------------------

pub trait ProviderAvailabilityInterface {
    fn is_configured(&mut self) -> bool;
}

pub trait ModelMetadataDirectoryInterface {
    fn list_model_metadata(&mut self) -> Result<Vec<ModelMeta>, String>;
    fn has_model_metadata(&mut self, model_id: &str) -> Result<bool, String>;
    fn get_model_metadata(&mut self, model_id: &str) -> Result<ModelMeta, String>;
}

pub trait ProviderOperationsHandlerInterface {
    fn get_operation(&self, operation_id: &str) -> Result<SimpleOperation, String>;
}

pub trait ProviderInterface {
    fn metadata(&self) -> ProviderMeta;
    fn model(&mut self, model_id: &str, config: Option<ModelCfg>) -> Result<ApiBasedModel, String>;
    fn availability(&mut self) -> bool;
}

pub trait ProviderWithOperationsHandlerInterface: ProviderInterface {
    fn operations_handler(&self) -> &dyn ProviderOperationsHandlerInterface;
}

pub trait ModelInterface {
    fn metadata(&self) -> &ModelMeta;
    fn provider_metadata(&self) -> &ProviderMeta;
    fn set_config(&mut self, config: ModelCfg);
    fn get_config(&self) -> &ModelCfg;
}

pub trait ApiBasedModelInterface: ModelInterface {
    fn set_request_options(&mut self, options: HttpRequestOpts);
    fn get_request_options(&self) -> Option<&HttpRequestOpts>;
}

pub trait ClientWithOptionsInterface: ClientInterface {
    fn send_request_with_options(
        &self,
        request: &PsrRequest,
        options: &HttpRequestOpts,
    ) -> Result<PsrResponse, String>;
}

pub trait HttpTransporterInterface {
    fn send(
        &self,
        request: &AiHttpRequest,
        options: Option<&HttpRequestOpts>,
    ) -> Result<AiHttpResponse, String>;
}

pub trait RequestAuthenticationInterface {
    fn authenticate_request(&self, request: AiHttpRequest) -> AiHttpRequest;
}

pub trait WithHttpTransporterInterface {
    fn set_http_transporter(&mut self, transporter: HttpTransporter);
    fn get_http_transporter(&self) -> Result<&HttpTransporter, String>;
}

pub trait WithRequestAuthenticationInterface {
    fn set_request_authentication(&mut self, api_key: String);
    fn get_request_authentication(&self) -> Result<&str, String>;
}

pub trait TextGenerationModelInterface {
    fn generate_text_result(&mut self, prompt: &[String]) -> Result<SimpleAiResult, String>;
}
pub trait TextGenerationOperationModelInterface {
    fn generate_text_operation(&mut self, prompt: &[String]) -> Result<SimpleOperation, String>;
}
pub trait ImageGenerationModelInterface {
    fn generate_image_result(&mut self, prompt: &[String]) -> Result<SimpleAiResult, String>;
}
pub trait ImageGenerationOperationModelInterface {
    fn generate_image_operation(&mut self, prompt: &[String]) -> Result<SimpleOperation, String>;
}
pub trait SpeechGenerationModelInterface {
    fn generate_speech_result(&mut self, prompt: &[String]) -> Result<SimpleAiResult, String>;
}
pub trait SpeechGenerationOperationModelInterface {
    fn generate_speech_operation(&mut self, prompt: &[String]) -> Result<SimpleOperation, String>;
}
pub trait TextToSpeechConversionModelInterface {
    fn convert_text_to_speech_result(
        &mut self,
        prompt: &[String],
    ) -> Result<SimpleAiResult, String>;
}
pub trait TextToSpeechConversionOperationModelInterface {
    fn convert_text_to_speech_operation(
        &mut self,
        prompt: &[String],
    ) -> Result<SimpleOperation, String>;
}
pub trait VideoGenerationModelInterface {
    fn generate_video_result(&mut self, prompt: &[String]) -> Result<SimpleAiResult, String>;
}
pub trait VideoGenerationOperationModelInterface {
    fn generate_video_operation(&mut self, prompt: &[String]) -> Result<SimpleOperation, String>;
}

// ---------------------------------------------------------------------------
// Http/HttpTransporter.php & HttpTransporterFactory.php & AbstractClientDiscoveryStrategy.php
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct HttpTransporter {
    pub canned_response: AiHttpResponse,
}

impl Default for HttpTransporter {
    fn default() -> Self {
        Self::new(AiHttpResponse {
            status_code: 200,
            headers: BTreeMap::new(),
            body: "{}".to_string(),
        })
    }
}

impl HttpTransporter {
    pub fn new(canned_response: AiHttpResponse) -> Self {
        Self { canned_response }
    }

    pub fn merge_options(
        request_options: Option<&HttpRequestOpts>,
        parameter_options: Option<&HttpRequestOpts>,
    ) -> Option<HttpRequestOpts> {
        match (request_options, parameter_options) {
            (None, None) => None,
            (Some(r), None) => Some(r.clone()),
            (None, Some(p)) => Some(p.clone()),
            (Some(r), Some(p)) => Some(HttpRequestOpts {
                timeout: p.timeout.or(r.timeout),
                connect_timeout: p.connect_timeout.or(r.connect_timeout),
                max_redirects: p.max_redirects.or(r.max_redirects),
            }),
        }
    }

    pub fn convert_to_psr7_request(&self, req: &AiHttpRequest) -> PsrRequest {
        let factory = Psr17Factory;
        let mut psr = factory.create_request(&req.method, &req.uri);
        for (k, v) in &req.headers {
            psr = psr.with_header(k, v.clone());
        }
        if let Some(ref b) = req.body {
            psr = psr.with_body(factory.create_stream(b));
        }
        psr
    }

    pub fn convert_from_psr7_response(&self, resp: &PsrResponse) -> AiHttpResponse {
        let mut body = resp.get_body().clone();
        AiHttpResponse {
            status_code: resp.get_status_code(),
            headers: resp.get_headers().clone(),
            body: body.to_stream_string(),
        }
    }
}

impl HttpTransporterInterface for HttpTransporter {
    fn send(
        &self,
        request: &AiHttpRequest,
        options: Option<&HttpRequestOpts>,
    ) -> Result<AiHttpResponse, String> {
        let _psr_req = self.convert_to_psr7_request(request);
        let _merged = Self::merge_options(request.options.as_ref(), options);
        Ok(self.canned_response.clone())
    }
}

pub struct HttpTransporterFactory;

impl HttpTransporterFactory {
    pub fn create_transporter() -> HttpTransporter {
        HttpTransporter::default()
    }
}

pub struct ClientDiscoveryStrategyBase;

impl ClientDiscoveryStrategyBase {
    pub fn init(discovery: &mut ClassDiscovery, strategy_class: &str) {
        discovery.prepend_strategy(strategy_class.to_string());
    }

    pub fn get_candidates(kind: &str) -> Vec<DiscoveryCandidate> {
        if kind == "WordPress\\AiClientDependencies\\Psr\\Http\\Client\\ClientInterface" {
            return vec![DiscoveryCandidate {
                class: "WP_AI_Client_HTTP_Client".to_string(),
                conditions: vec![],
            }];
        }
        let psr17 = [
            "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\RequestFactoryInterface",
            "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\ResponseFactoryInterface",
            "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\ServerRequestFactoryInterface",
            "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\StreamFactoryInterface",
            "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\UploadedFileFactoryInterface",
            "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\UriFactoryInterface",
        ];
        if psr17.contains(&kind) {
            return vec![DiscoveryCandidate {
                class: "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\Factory\\Psr17Factory"
                    .to_string(),
                conditions: vec![],
            }];
        }
        Vec::new()
    }
}

// ---------------------------------------------------------------------------
// ApiBasedImplementation/* & AbstractProvider / AbstractApiProvider
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct ApiBasedModel {
    metadata: ModelMeta,
    provider_metadata: ProviderMeta,
    config: ModelCfg,
    request_options: Option<HttpRequestOpts>,
    http_transporter: Option<HttpTransporter>,
    api_key: Option<String>,
}

impl ApiBasedModel {
    pub fn new(metadata: ModelMeta, provider_metadata: ProviderMeta) -> Self {
        Self {
            metadata,
            provider_metadata,
            config: ModelCfg::default(),
            request_options: None,
            http_transporter: None,
            api_key: None,
        }
    }
}

impl ModelInterface for ApiBasedModel {
    fn metadata(&self) -> &ModelMeta {
        &self.metadata
    }
    fn provider_metadata(&self) -> &ProviderMeta {
        &self.provider_metadata
    }
    fn set_config(&mut self, config: ModelCfg) {
        self.config = config;
    }
    fn get_config(&self) -> &ModelCfg {
        &self.config
    }
}

impl ApiBasedModelInterface for ApiBasedModel {
    fn set_request_options(&mut self, options: HttpRequestOpts) {
        self.request_options = Some(options);
    }
    fn get_request_options(&self) -> Option<&HttpRequestOpts> {
        self.request_options.as_ref()
    }
}

impl WithHttpTransporterInterface for ApiBasedModel {
    fn set_http_transporter(&mut self, transporter: HttpTransporter) {
        self.http_transporter = Some(transporter);
    }
    fn get_http_transporter(&self) -> Result<&HttpTransporter, String> {
        self.http_transporter.as_ref().ok_or_else(|| {
            "HttpTransporterInterface instance not set. Make sure you use the AiClient class for all requests.".to_string()
        })
    }
}

impl WithRequestAuthenticationInterface for ApiBasedModel {
    fn set_request_authentication(&mut self, api_key: String) {
        self.api_key = Some(api_key);
    }
    fn get_request_authentication(&self) -> Result<&str, String> {
        self.api_key.as_deref().ok_or_else(|| {
            "RequestAuthenticationInterface instance not set. Make sure you use the AiClient class for all requests.".to_string()
        })
    }
}

pub struct ApiBasedModelMetadataDirectory {
    models: BTreeMap<String, ModelMeta>,
    cache: DataCacheHelper,
    should_fail: bool,
}

impl ApiBasedModelMetadataDirectory {
    pub fn new(models: Vec<ModelMeta>, should_fail: bool) -> Self {
        let mut map = BTreeMap::new();
        for m in models {
            map.insert(m.id.clone(), m);
        }
        Self {
            models: map,
            cache: DataCacheHelper::new("ai_client_models", vec!["models".to_string()]),
            should_fail,
        }
    }
}

impl ModelMetadataDirectoryInterface for ApiBasedModelMetadataDirectory {
    fn list_model_metadata(&mut self) -> Result<Vec<ModelMeta>, String> {
        if self.should_fail {
            return Err("List models failed".to_string());
        }
        let _ = self
            .cache
            .cached("models", || "loaded".to_string(), Some(86400), None);
        Ok(self.models.values().cloned().collect())
    }

    fn has_model_metadata(&mut self, model_id: &str) -> Result<bool, String> {
        let _ = self.list_model_metadata()?;
        Ok(self.models.contains_key(model_id))
    }

    fn get_model_metadata(&mut self, model_id: &str) -> Result<ModelMeta, String> {
        let _ = self.list_model_metadata()?;
        self.models
            .get(model_id)
            .cloned()
            .ok_or_else(|| format!("No model with ID {model_id} was found in the provider"))
    }
}

pub struct ListModelsAvailability {
    pub directory: ApiBasedModelMetadataDirectory,
}

impl ProviderAvailabilityInterface for ListModelsAvailability {
    fn is_configured(&mut self) -> bool {
        self.directory.list_model_metadata().is_ok()
    }
}

pub struct GenerateTextAvailability {
    pub can_generate: bool,
}

impl ProviderAvailabilityInterface for GenerateTextAvailability {
    fn is_configured(&mut self) -> bool {
        self.can_generate
    }
}

pub struct ApiProviderHelper;

impl ApiProviderHelper {
    /// Port of `AbstractApiProvider::url`.
    pub fn url(base_url: &str, path: &str) -> String {
        if path.is_empty() {
            return base_url.to_string();
        }
        format!("{base_url}/{}", path.trim_start_matches('/'))
    }
}

// ---------------------------------------------------------------------------
// OpenAiCompatibleImplementation/*
// ---------------------------------------------------------------------------

pub struct OpenAiCompatibleHelpers;

impl OpenAiCompatibleHelpers {
    /// Port of `AbstractOpenAiCompatibleTextGenerationModel::getMessageRoleString`.
    pub fn get_message_role_string(role: &str) -> &'static str {
        if role == "model" { "assistant" } else { "user" }
    }

    /// Port of `AbstractOpenAiCompatibleTextGenerationModel::prepareOutputModalitiesParam`.
    pub fn prepare_output_modalities_param(
        modalities: &[&str],
    ) -> Result<Vec<&'static str>, String> {
        let mut out = Vec::new();
        for &m in modalities {
            match m {
                "text" => out.push("text"),
                "image" => out.push("image"),
                "audio" => out.push("audio"),
                other => return Err(format!("Unsupported output modality \"{other}\".")),
            }
        }
        Ok(out)
    }

    /// Port of `AbstractOpenAiCompatibleTextGenerationModel::prepareResponseFormatParam`.
    pub fn prepare_response_format_param(has_schema: bool) -> &'static str {
        if has_schema {
            "json_schema"
        } else {
            "json_object"
        }
    }

    /// Port of `AbstractOpenAiCompatibleImageGenerationModel::prepareSizeParam`.
    pub fn prepare_size_param(
        orientation: Option<&str>,
        aspect_ratio: Option<&str>,
    ) -> Result<&'static str, String> {
        if let Some(ar) = aspect_ratio {
            return match ar {
                "1:1" => Ok("1024x1024"),
                "3:2" => Ok("1536x1024"),
                "7:4" => Ok("1792x1024"),
                "2:3" => Ok("1024x1536"),
                "4:7" => Ok("1024x1792"),
                other => Err(format!("The aspect ratio \"{other}\" is not supported.")),
            };
        }
        match orientation {
            Some("landscape") => Ok("1536x1024"),
            Some("portrait") => Ok("1024x1536"),
            _ => Ok("1024x1024"),
        }
    }

    /// Port of `AbstractOpenAiCompatibleTextGenerationModel::parseResponseChoiceToCandidate`
    /// finish_reason mapping.
    pub fn map_finish_reason(reason: &str) -> Result<&'static str, String> {
        match reason {
            "stop" => Ok("stop"),
            "length" => Ok("length"),
            "content_filter" => Ok("content_filter"),
            "tool_calls" => Ok("tool_calls"),
            other => Err(format!("Invalid finish reason \"{other}\".")),
        }
    }
}
