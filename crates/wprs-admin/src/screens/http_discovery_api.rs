//! Port of WordPress `wp-includes/php-ai-client/third-party/Http/Discovery/*`
//! and `Nyholm/Psr7/Factory/HttplugFactory.php` (56 symbols across 15 files).

#![allow(dead_code)]

use super::psr_interfaces_api::{
    MessageInterface, Psr17Factory, PsrRequest, PsrResponse, PsrStream, PsrUri,
    RequestFactoryInterface, ResponseFactoryInterface, StreamFactoryInterface, UriFactoryInterface,
};
use std::collections::{BTreeMap, HashMap};

// ---------------------------------------------------------------------------
// Exceptions
// ---------------------------------------------------------------------------

pub trait DiscoveryException: std::fmt::Display + std::fmt::Debug {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassInstantiationFailedException {
    pub message: String,
}

impl std::fmt::Display for ClassInstantiationFailedException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl DiscoveryException for ClassInstantiationFailedException {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotFoundException {
    pub message: String,
}

impl std::fmt::Display for NotFoundException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl DiscoveryException for NotFoundException {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrategyUnavailableException {
    pub message: String,
}

impl std::fmt::Display for StrategyUnavailableException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl DiscoveryException for StrategyUnavailableException {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PuliUnavailableException {
    pub message: String,
}

impl std::fmt::Display for PuliUnavailableException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl DiscoveryException for PuliUnavailableException {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoCandidateFoundException {
    pub message: String,
}

impl NoCandidateFoundException {
    pub fn new(strategy: &str, candidates: &[DiscoveryCandidate]) -> Self {
        let names: Vec<String> = candidates
            .iter()
            .map(|c| Self::stringify(&c.class))
            .collect();
        let message = format!(
            "No valid candidate found using strategy \"{strategy}\". We tested the following candidates: {}.",
            names.join(", ")
        );
        Self { message }
    }

    pub fn stringify(mixed: &str) -> String {
        mixed.to_string()
    }
}

impl std::fmt::Display for NoCandidateFoundException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl DiscoveryException for NoCandidateFoundException {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryFailedException {
    pub message: String,
    exceptions: Vec<String>,
}

impl DiscoveryFailedException {
    pub fn new(message: impl Into<String>, exceptions: Vec<String>) -> Self {
        Self {
            message: message.into(),
            exceptions,
        }
    }

    pub fn create(exceptions: Vec<String>) -> Self {
        let mut msg = "Could not find resource using any discovery strategy. Find more information at http://docs.php-http.org/en/latest/discovery.html#common-errors".to_string();
        for e in &exceptions {
            msg.push_str("\n - ");
            msg.push_str(e);
        }
        msg.push_str("\n\n");
        Self::new(msg, exceptions)
    }

    pub fn get_exceptions(&self) -> &[String] {
        &self.exceptions
    }
}

impl std::fmt::Display for DiscoveryFailedException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl DiscoveryException for DiscoveryFailedException {}

// ---------------------------------------------------------------------------
// Strategies
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryCandidate {
    pub class: String,
    pub conditions: Vec<String>,
}

pub trait DiscoveryStrategy {
    fn get_candidates(
        &self,
        kind: &str,
    ) -> Result<Vec<DiscoveryCandidate>, StrategyUnavailableException>;
}

#[derive(Debug, Default)]
pub struct CommonPsr17ClassesStrategy;

impl CommonPsr17ClassesStrategy {
    pub const PSR17_TYPES: &'static [&'static str] = &[
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\RequestFactoryInterface",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\ResponseFactoryInterface",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\ServerRequestFactoryInterface",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\StreamFactoryInterface",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\UploadedFileFactoryInterface",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\UriFactoryInterface",
    ];
}

impl DiscoveryStrategy for CommonPsr17ClassesStrategy {
    fn get_candidates(
        &self,
        kind: &str,
    ) -> Result<Vec<DiscoveryCandidate>, StrategyUnavailableException> {
        if !Self::PSR17_TYPES.contains(&kind) {
            return Ok(Vec::new());
        }
        let classes = [
            "Phalcon\\Http\\Message\\RequestFactory",
            "Nyholm\\Psr7\\Factory\\Psr17Factory",
            "GuzzleHttp\\Psr7\\HttpFactory",
            "WordPress\\AiClientDependencies\\Http\\Factory\\Diactoros\\RequestFactory",
            "WordPress\\AiClientDependencies\\Http\\Factory\\Guzzle\\RequestFactory",
            "WordPress\\AiClientDependencies\\Http\\Factory\\Slim\\RequestFactory",
            "Laminas\\Diactoros\\RequestFactory",
            "Slim\\Psr7\\Factory\\RequestFactory",
            "WordPress\\AiClientDependencies\\HttpSoft\\Message\\RequestFactory",
        ];
        Ok(classes
            .into_iter()
            .map(|c| DiscoveryCandidate {
                class: c.to_string(),
                conditions: vec![c.to_string()],
            })
            .collect())
    }
}

#[derive(Debug, Default)]
pub struct CommonClassesStrategy;

impl CommonClassesStrategy {
    pub fn get_psr18_candidates(&self) -> Vec<DiscoveryCandidate> {
        vec![
            DiscoveryCandidate {
                class: "SymfonyPsr18".to_string(),
                conditions: vec!["Symfony\\Component\\HttpClient\\Psr18Client".to_string()],
            },
            DiscoveryCandidate {
                class: "GuzzleHttp\\Client".to_string(),
                conditions: vec!["GuzzleHttp\\Client".to_string()],
            },
            DiscoveryCandidate {
                class: "Buzz\\Client\\FileGetContents".to_string(),
                conditions: vec!["Buzz\\Client\\FileGetContents".to_string()],
            },
        ]
    }

    pub fn is_guzzle_implementing_psr18() -> bool {
        false
    }

    pub fn is_symfony_implementing_http_client() -> bool {
        false
    }

    pub fn is_psr17_factory_installed(discovery: &mut ClassDiscovery) -> bool {
        Psr17FactoryDiscovery::find_response_factory(discovery).is_ok()
    }

    pub fn buzz_instantiate() -> Result<(), NotFoundException> {
        Err(NotFoundException {
            message: "Buzz client not installed".to_string(),
        })
    }

    pub fn symfony_psr18_instantiate() -> Result<(), NotFoundException> {
        Err(NotFoundException {
            message: "Symfony HttpClient not installed".to_string(),
        })
    }
}

impl DiscoveryStrategy for CommonClassesStrategy {
    fn get_candidates(
        &self,
        kind: &str,
    ) -> Result<Vec<DiscoveryCandidate>, StrategyUnavailableException> {
        if kind == "WordPress\\AiClientDependencies\\Psr\\Http\\Client\\ClientInterface" {
            return Ok(self.get_psr18_candidates());
        }
        if kind == "WordPress\\AiClientDependencies\\Http\\Message\\MessageFactory"
            || kind == "WordPress\\AiClientDependencies\\Http\\Message\\StreamFactory"
            || kind == "WordPress\\AiClientDependencies\\Http\\Message\\UriFactory"
        {
            return Ok(vec![DiscoveryCandidate {
                class: "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\Factory\\HttplugFactory"
                    .to_string(),
                conditions: vec![
                    "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\Factory\\HttplugFactory"
                        .to_string(),
                ],
            }]);
        }
        Ok(Vec::new())
    }
}

#[derive(Debug, Default)]
pub struct PuliBetaStrategy;

impl PuliBetaStrategy {
    pub fn get_puli_factory() -> Result<(), PuliUnavailableException> {
        Err(PuliUnavailableException {
            message: "Puli Factory is not available".to_string(),
        })
    }

    pub fn get_puli_discovery() -> Result<(), PuliUnavailableException> {
        Self::get_puli_factory()
    }
}

impl DiscoveryStrategy for PuliBetaStrategy {
    fn get_candidates(
        &self,
        _kind: &str,
    ) -> Result<Vec<DiscoveryCandidate>, StrategyUnavailableException> {
        Self::get_puli_discovery()
            .map_err(|e| StrategyUnavailableException { message: e.message })?;
        Ok(Vec::new())
    }
}

// ---------------------------------------------------------------------------
// ClassDiscovery, Psr17FactoryDiscovery, Psr18ClientDiscovery
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct ClassDiscovery {
    strategies: Vec<String>,
    cache: HashMap<String, DiscoveryCandidate>,
    available_classes: Vec<String>,
}

impl Default for ClassDiscovery {
    fn default() -> Self {
        Self::new()
    }
}

impl ClassDiscovery {
    pub fn new() -> Self {
        Self {
            strategies: vec![
                "WP_AI_Client_Discovery_Strategy".to_string(),
                "WordPress\\AiClientDependencies\\Http\\Discovery\\Strategy\\GeneratedDiscoveryStrategy".to_string(),
                "WordPress\\AiClientDependencies\\Http\\Discovery\\Strategy\\CommonClassesStrategy".to_string(),
                "WordPress\\AiClientDependencies\\Http\\Discovery\\Strategy\\CommonPsr17ClassesStrategy".to_string(),
                "WordPress\\AiClientDependencies\\Http\\Discovery\\Strategy\\PuliBetaStrategy".to_string(),
            ],
            cache: HashMap::new(),
            available_classes: vec![
                "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\Factory\\Psr17Factory".to_string(),
                "WP_AI_Client_HTTP_Client".to_string(),
            ],
        }
    }

    pub fn set_strategies(&mut self, strategies: Vec<String>) {
        self.strategies = strategies;
        self.clear_cache();
    }

    pub fn get_strategies(&self) -> &[String] {
        &self.strategies
    }

    pub fn append_strategy(&mut self, strategy: String) {
        self.strategies.push(strategy);
        self.clear_cache();
    }

    pub fn prepend_strategy(&mut self, strategy: String) {
        self.strategies.insert(0, strategy);
        self.clear_cache();
    }

    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    pub fn register_available_class(&mut self, class: impl Into<String>) {
        self.available_classes.push(class.into());
    }

    pub fn safe_class_exists(&self, class: &str) -> bool {
        self.available_classes.iter().any(|c| c == class)
    }

    pub fn evaluate_condition(&self, conditions: &[String]) -> bool {
        conditions.iter().all(|c| self.safe_class_exists(c))
    }

    fn get_from_cache(&self, kind: &str) -> Option<String> {
        let cand = self.cache.get(kind)?;
        if !self.evaluate_condition(&cand.conditions) {
            return None;
        }
        Some(cand.class.clone())
    }

    fn store_in_cache(&mut self, kind: &str, cand: DiscoveryCandidate) {
        self.cache.insert(kind.to_string(), cand);
    }

    pub fn find_one_by_type(&mut self, kind: &str) -> Result<String, DiscoveryFailedException> {
        if let Some(c) = self.get_from_cache(kind) {
            return Ok(c);
        }
        let mut exceptions = Vec::new();
        for strategy in self.strategies.clone() {
            let candidates = if strategy == "WP_AI_Client_Discovery_Strategy" {
                if kind == "WordPress\\AiClientDependencies\\Psr\\Http\\Client\\ClientInterface" {
                    Ok(vec![DiscoveryCandidate {
                        class: "WP_AI_Client_HTTP_Client".to_string(),
                        conditions: vec!["WP_AI_Client_HTTP_Client".to_string()],
                    }])
                } else {
                    Ok(Vec::new())
                }
            } else if strategy.ends_with("CommonClassesStrategy") {
                CommonClassesStrategy.get_candidates(kind)
            } else if strategy.ends_with("CommonPsr17ClassesStrategy") {
                CommonPsr17ClassesStrategy.get_candidates(kind)
            } else if strategy.ends_with("PuliBetaStrategy") {
                match PuliBetaStrategy.get_candidates(kind) {
                    Ok(c) => Ok(c),
                    Err(_) => continue, // deprecated strategy
                }
            } else {
                continue;
            };
            let candidates = match candidates {
                Ok(c) => c,
                Err(e) => {
                    exceptions.push(e.message);
                    continue;
                }
            };
            for cand in &candidates {
                if self.evaluate_condition(&cand.conditions) {
                    let cls = cand.class.clone();
                    self.store_in_cache(kind, cand.clone());
                    return Ok(cls);
                }
            }
            exceptions.push(NoCandidateFoundException::new(&strategy, &candidates).message);
        }
        Err(DiscoveryFailedException::create(exceptions))
    }

    pub fn instantiate_class(
        &self,
        class: &str,
    ) -> Result<Psr17Factory, ClassInstantiationFailedException> {
        if class.is_empty() {
            return Err(ClassInstantiationFailedException {
                message: "Could not instantiate class because parameter is neither a callable nor a string".to_string(),
            });
        }
        Ok(Psr17Factory)
    }
}

pub struct Psr17FactoryDiscovery;

impl Psr17FactoryDiscovery {
    fn create_exception(kind: &str, _e: DiscoveryFailedException) -> NotFoundException {
        NotFoundException {
            message: format!(
                "No PSR-17 {kind} found. Install a package from this list: https://packagist.org/providers/psr/http-factory-implementation"
            ),
        }
    }

    pub fn find_request_factory(
        discovery: &mut ClassDiscovery,
    ) -> Result<Psr17Factory, NotFoundException> {
        let cls = discovery
            .find_one_by_type(
                "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\RequestFactoryInterface",
            )
            .map_err(|e| Self::create_exception("request factory", e))?;
        discovery
            .instantiate_class(&cls)
            .map_err(|e| NotFoundException { message: e.message })
    }

    pub fn find_response_factory(
        discovery: &mut ClassDiscovery,
    ) -> Result<Psr17Factory, NotFoundException> {
        let cls = discovery
            .find_one_by_type(
                "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\ResponseFactoryInterface",
            )
            .map_err(|e| Self::create_exception("response factory", e))?;
        discovery
            .instantiate_class(&cls)
            .map_err(|e| NotFoundException { message: e.message })
    }

    pub fn find_server_request_factory(
        discovery: &mut ClassDiscovery,
    ) -> Result<Psr17Factory, NotFoundException> {
        let cls = discovery
            .find_one_by_type(
                "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\ServerRequestFactoryInterface",
            )
            .map_err(|e| Self::create_exception("server request factory", e))?;
        discovery
            .instantiate_class(&cls)
            .map_err(|e| NotFoundException { message: e.message })
    }

    pub fn find_stream_factory(
        discovery: &mut ClassDiscovery,
    ) -> Result<Psr17Factory, NotFoundException> {
        let cls = discovery
            .find_one_by_type(
                "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\StreamFactoryInterface",
            )
            .map_err(|e| Self::create_exception("stream factory", e))?;
        discovery
            .instantiate_class(&cls)
            .map_err(|e| NotFoundException { message: e.message })
    }

    pub fn find_uploaded_file_factory(
        discovery: &mut ClassDiscovery,
    ) -> Result<Psr17Factory, NotFoundException> {
        let cls = discovery
            .find_one_by_type(
                "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\UploadedFileFactoryInterface",
            )
            .map_err(|e| Self::create_exception("uploaded file factory", e))?;
        discovery
            .instantiate_class(&cls)
            .map_err(|e| NotFoundException { message: e.message })
    }

    pub fn find_uri_factory(
        discovery: &mut ClassDiscovery,
    ) -> Result<Psr17Factory, NotFoundException> {
        let cls = discovery
            .find_one_by_type(
                "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\UriFactoryInterface",
            )
            .map_err(|e| Self::create_exception("url factory", e))?;
        discovery
            .instantiate_class(&cls)
            .map_err(|e| NotFoundException { message: e.message })
    }

    pub fn find_url_factory(
        discovery: &mut ClassDiscovery,
    ) -> Result<Psr17Factory, NotFoundException> {
        Self::find_uri_factory(discovery)
    }
}

pub struct Psr18ClientDiscovery;

impl Psr18ClientDiscovery {
    pub fn find(discovery: &mut ClassDiscovery) -> Result<String, NotFoundException> {
        discovery
            .find_one_by_type(
                "WordPress\\AiClientDependencies\\Psr\\Http\\Client\\ClientInterface",
            )
            .map_err(|_| NotFoundException {
                message: "No PSR-18 clients found. Make sure to install a package providing \"psr/http-client-implementation\". Example: \"php-http/guzzle7-adapter\".".to_string(),
            })
    }
}

// ---------------------------------------------------------------------------
// Nyholm/Psr7/Factory/HttplugFactory.php
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone)]
pub struct HttplugFactory;

impl HttplugFactory {
    pub fn create_request(
        &self,
        method: &str,
        uri: &str,
        headers: &BTreeMap<String, Vec<String>>,
        body: Option<&str>,
        protocol_version: &str,
    ) -> PsrRequest {
        let mut req = Psr17Factory
            .create_request(method, uri)
            .with_protocol_version(protocol_version);
        for (k, v) in headers {
            req = req.with_header(k, v.clone());
        }
        if let Some(b) = body {
            req = req.with_body(Psr17Factory.create_stream(b));
        }
        req
    }

    pub fn create_response(
        &self,
        status_code: u16,
        reason_phrase: Option<&str>,
        headers: &BTreeMap<String, Vec<String>>,
        body: Option<&str>,
        version: &str,
    ) -> PsrResponse {
        let mut resp = Psr17Factory
            .create_response(status_code, reason_phrase.unwrap_or(""))
            .with_protocol_version(version);
        for (k, v) in headers {
            resp = resp.with_header(k, v.clone());
        }
        if let Some(b) = body {
            resp = resp.with_body(Psr17Factory.create_stream(b));
        }
        resp
    }

    pub fn create_stream(&self, body: Option<&str>) -> PsrStream {
        Psr17Factory.create_stream(body.unwrap_or(""))
    }

    pub fn create_uri(&self, uri: &str) -> PsrUri {
        Psr17Factory.create_uri(uri)
    }
}
