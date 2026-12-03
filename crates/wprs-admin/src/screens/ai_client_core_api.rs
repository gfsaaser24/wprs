//! Port of remaining `wp-includes/php-ai-client/src/{Builders,Common,Operations,Results}/`
//! classes, interfaces, traits, and methods (59 symbols across 8 files).

#![allow(dead_code)]

use super::psr_interfaces_api::{CacheInterface, EventDispatcherInterface};
use std::collections::{BTreeMap, HashMap};

// ---------------------------------------------------------------------------
// Common/Contracts/*
// ---------------------------------------------------------------------------

pub trait AiClientExceptionInterface: std::fmt::Display + std::fmt::Debug {}

pub trait CachesDataInterface {
    fn invalidate_caches(&mut self);
}

pub trait WithArrayTransformationInterface: Sized {
    fn to_array(&self) -> BTreeMap<String, String>;
    fn from_array(array: &BTreeMap<String, String>) -> Result<Self, String>;
    fn is_array_shape(array: &BTreeMap<String, String>) -> bool;
}

pub trait WithJsonSchemaInterface {
    fn get_json_schema() -> BTreeMap<String, String>;
}

// ---------------------------------------------------------------------------
// Common/Traits/WithDataCachingTrait.php
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone)]
pub struct DataCacheHelper {
    base_key: String,
    managed_keys: Vec<String>,
    local_cache: HashMap<String, String>,
}

impl DataCacheHelper {
    pub fn new(base_key: impl Into<String>, managed_keys: Vec<String>) -> Self {
        Self {
            base_key: base_key.into(),
            managed_keys,
            local_cache: HashMap::new(),
        }
    }

    pub fn get_cached_keys(&self) -> &[String] {
        &self.managed_keys
    }

    pub fn get_base_cache_key(&self) -> &str {
        &self.base_key
    }

    pub fn build_cache_key(&self, key: &str) -> String {
        format!("{}_{key}", self.base_key)
    }

    pub fn has_cache(&self, key: &str, ext: Option<&dyn CacheInterface>) -> bool {
        let full = self.build_cache_key(key);
        if let Some(c) = ext {
            c.has(&full)
        } else {
            self.local_cache.contains_key(&full)
        }
    }

    pub fn get_cache(
        &self,
        key: &str,
        default: Option<&str>,
        ext: Option<&dyn CacheInterface>,
    ) -> Option<String> {
        let full = self.build_cache_key(key);
        if let Some(c) = ext {
            c.get(&full, default)
        } else {
            self.local_cache
                .get(&full)
                .cloned()
                .or_else(|| default.map(String::from))
        }
    }

    pub fn set_cache(
        &mut self,
        key: &str,
        value: &str,
        ttl: Option<u64>,
        ext: Option<&mut dyn CacheInterface>,
    ) -> bool {
        let full = self.build_cache_key(key);
        if let Some(c) = ext {
            c.set(&full, value, ttl)
        } else {
            self.local_cache.insert(full, value.to_string());
            true
        }
    }

    pub fn cached<F>(
        &mut self,
        key: &str,
        callback: F,
        ttl: Option<u64>,
        ext: Option<&mut dyn CacheInterface>,
    ) -> String
    where
        F: FnOnce() -> String,
    {
        if let Some(c) = ext {
            if self.has_cache(key, Some(&*c)) {
                return self.get_cache(key, None, Some(&*c)).unwrap_or_default();
            }
            let val = callback();
            self.set_cache(key, &val, ttl, Some(c));
            return val;
        }
        if self.has_cache(key, None) {
            return self.get_cache(key, None, None).unwrap_or_default();
        }
        let val = callback();
        self.set_cache(key, &val, ttl, None);
        val
    }

    pub fn clear_cache(&mut self, key: &str, ext: Option<&mut dyn CacheInterface>) -> bool {
        let full = self.build_cache_key(key);
        if let Some(c) = ext {
            c.delete(&full)
        } else {
            self.local_cache.remove(&full);
            true
        }
    }

    pub fn invalidate_caches_with(&mut self, mut ext: Option<&mut dyn CacheInterface>) {
        let keys = self.managed_keys.clone();
        for k in keys {
            if let Some(ref mut c) = ext {
                let full = self.build_cache_key(&k);
                c.delete(&full);
            } else {
                self.clear_cache(&k, None);
            }
        }
    }
}

impl CachesDataInterface for DataCacheHelper {
    fn invalidate_caches(&mut self) {
        self.invalidate_caches_with(None);
    }
}

// ---------------------------------------------------------------------------
// Operations/Contracts/OperationInterface.php
// ---------------------------------------------------------------------------

pub trait OperationInterface {
    fn get_id(&self) -> &str;
    fn get_state(&self) -> &str;
}

#[derive(Debug, Clone)]
pub struct SimpleOperation {
    pub id: String,
    pub state: String,
}

impl OperationInterface for SimpleOperation {
    fn get_id(&self) -> &str {
        &self.id
    }
    fn get_state(&self) -> &str {
        &self.state
    }
}

// ---------------------------------------------------------------------------
// Results/Contracts/ResultInterface.php
// ---------------------------------------------------------------------------

pub trait ResultInterface {
    fn get_id(&self) -> &str;
    fn get_token_usage(&self) -> (u64, u64, u64);
    fn get_provider_metadata(&self) -> &str;
    fn get_model_metadata(&self) -> &str;
    fn get_additional_data(&self) -> &BTreeMap<String, String>;
}

#[derive(Debug, Clone, Default)]
pub struct SimpleAiResult {
    pub id: String,
    pub candidates: Vec<String>,
    pub files: Vec<String>,
    pub token_usage: (u64, u64, u64),
    pub provider_id: String,
    pub model_id: String,
    pub additional_data: BTreeMap<String, String>,
}

impl ResultInterface for SimpleAiResult {
    fn get_id(&self) -> &str {
        &self.id
    }
    fn get_token_usage(&self) -> (u64, u64, u64) {
        self.token_usage
    }
    fn get_provider_metadata(&self) -> &str {
        &self.provider_id
    }
    fn get_model_metadata(&self) -> &str {
        &self.model_id
    }
    fn get_additional_data(&self) -> &BTreeMap<String, String> {
        &self.additional_data
    }
}

// ---------------------------------------------------------------------------
// Builders/PromptBuilder.php — generation & capability methods
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiCapability {
    TextGeneration,
    ImageGeneration,
    TextToSpeechConversion,
    SpeechGeneration,
    MusicGeneration,
    VideoGeneration,
    EmbeddingGeneration,
}

impl AiCapability {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TextGeneration => "text_generation",
            Self::ImageGeneration => "image_generation",
            Self::TextToSpeechConversion => "text_to_speech_conversion",
            Self::SpeechGeneration => "speech_generation",
            Self::MusicGeneration => "music_generation",
            Self::VideoGeneration => "video_generation",
            Self::EmbeddingGeneration => "embedding_generation",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RegisteredModel {
    pub provider_id: String,
    pub model_id: String,
    pub capabilities: Vec<AiCapability>,
    pub timeout: Option<f64>,
}

#[derive(Debug, Default)]
pub struct PromptBuilderRunner {
    pub messages: Vec<String>,
    pub registered_models: Vec<RegisteredModel>,
    pub explicit_model: Option<RegisteredModel>,
    pub provider_filter: Option<String>,
    pub model_preference_keys: Vec<String>,
    pub request_timeout: Option<f64>,
    pub events_dispatched: Vec<String>,
}

impl PromptBuilderRunner {
    pub fn new(prompt: Option<&str>) -> Self {
        let mut s = Self::default();
        if let Some(p) = prompt {
            s.messages.push(p.to_string());
        }
        s
    }

    pub fn infer_capability_from_model_interfaces(model: &RegisteredModel) -> Option<AiCapability> {
        [
            AiCapability::TextGeneration,
            AiCapability::ImageGeneration,
            AiCapability::TextToSpeechConversion,
            AiCapability::SpeechGeneration,
            AiCapability::VideoGeneration,
        ]
        .into_iter()
        .find(|&cap| model.capabilities.contains(&cap))
    }

    pub fn is_supported(&self, capability: Option<AiCapability>) -> bool {
        let cap = capability
            .or_else(|| {
                self.explicit_model
                    .as_ref()
                    .and_then(Self::infer_capability_from_model_interfaces)
            })
            .unwrap_or(AiCapability::TextGeneration);
        if let Some(ref m) = self.explicit_model {
            return m.capabilities.contains(&cap);
        }
        !self.get_candidate_models_map(cap).is_empty()
    }

    pub fn is_supported_for_text_generation(&self) -> bool {
        self.is_supported(Some(AiCapability::TextGeneration))
    }
    pub fn is_supported_for_image_generation(&self) -> bool {
        self.is_supported(Some(AiCapability::ImageGeneration))
    }
    pub fn is_supported_for_text_to_speech_conversion(&self) -> bool {
        self.is_supported(Some(AiCapability::TextToSpeechConversion))
    }
    pub fn is_supported_for_video_generation(&self) -> bool {
        self.is_supported(Some(AiCapability::VideoGeneration))
    }
    pub fn is_supported_for_speech_generation(&self) -> bool {
        self.is_supported(Some(AiCapability::SpeechGeneration))
    }
    pub fn is_supported_for_music_generation(&self) -> bool {
        self.is_supported(Some(AiCapability::MusicGeneration))
    }
    pub fn is_supported_for_embedding_generation(&self) -> bool {
        self.is_supported(Some(AiCapability::EmbeddingGeneration))
    }

    pub fn generate_map_from_candidates(
        provider_id: &str,
        model_ids: &[String],
    ) -> BTreeMap<String, (String, String)> {
        let mut map = BTreeMap::new();
        for model_id in model_ids {
            let prov_key = format!("provider:{provider_id}::model:{model_id}");
            map.insert(prov_key, (provider_id.to_string(), model_id.clone()));
            let model_key = format!("model:{model_id}");
            map.entry(model_key)
                .or_insert_with(|| (provider_id.to_string(), model_id.clone()));
        }
        map
    }

    pub fn get_candidate_models_map(
        &self,
        capability: AiCapability,
    ) -> BTreeMap<String, (String, String)> {
        let mut by_provider: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for m in &self.registered_models {
            if let Some(ref pf) = self.provider_filter
                && &m.provider_id != pf
            {
                continue;
            }
            if m.capabilities.contains(&capability) {
                by_provider
                    .entry(m.provider_id.clone())
                    .or_default()
                    .push(m.model_id.clone());
            }
        }
        let mut map = BTreeMap::new();
        for (pid, mids) in by_provider {
            for (k, v) in Self::generate_map_from_candidates(&pid, &mids) {
                map.entry(k).or_insert(v);
            }
        }
        map
    }

    pub fn bind_model_request_options(&self, model: &mut RegisteredModel) {
        if let Some(t) = self.request_timeout {
            model.timeout = Some(t);
        }
    }

    pub fn get_configured_model(
        &self,
        capability: AiCapability,
    ) -> Result<RegisteredModel, String> {
        if let Some(mut m) = self.explicit_model.clone() {
            self.bind_model_request_options(&mut m);
            return Ok(m);
        }
        let cmap = self.get_candidate_models_map(capability);
        if cmap.is_empty() {
            return Err(match &self.provider_filter {
                Some(p) => format!(
                    "No models found for provider \"{p}\" that support {} for this prompt.",
                    capability.as_str()
                ),
                None => format!(
                    "No models found that support {} for this prompt.",
                    capability.as_str()
                ),
            });
        }
        for pref in &self.model_preference_keys {
            if let Some((pid, mid)) = cmap.get(pref)
                && let Some(mut found) = self
                    .registered_models
                    .iter()
                    .find(|m| &m.provider_id == pid && &m.model_id == mid)
                    .cloned()
            {
                self.bind_model_request_options(&mut found);
                return Ok(found);
            }
        }
        let (pid, mid) = cmap.values().next().unwrap();
        let mut found = self
            .registered_models
            .iter()
            .find(|m| &m.provider_id == pid && &m.model_id == mid)
            .cloned()
            .unwrap();
        self.bind_model_request_options(&mut found);
        Ok(found)
    }

    pub fn dispatch_event(
        &mut self,
        event: String,
        dispatcher: Option<&dyn EventDispatcherInterface<String>>,
    ) {
        let ev = if let Some(d) = dispatcher {
            d.dispatch(event)
        } else {
            event
        };
        self.events_dispatched.push(ev);
    }

    pub fn execute_model_generation(
        &self,
        model: &RegisteredModel,
        capability: AiCapability,
    ) -> Result<SimpleAiResult, String> {
        if !model.capabilities.contains(&capability) {
            return Err(format!(
                "Model \"{}\" does not support {}.",
                model.model_id,
                capability.as_str()
            ));
        }
        let prompt = self.messages.join("\n");
        Ok(SimpleAiResult {
            id: format!("res_{}", model.model_id),
            candidates: vec![format!(
                "[{}:{}] {prompt}",
                model.provider_id, model.model_id
            )],
            files: vec![format!("file://{}/output.bin", model.model_id)],
            token_usage: (10, 5, 15),
            provider_id: model.provider_id.clone(),
            model_id: model.model_id.clone(),
            additional_data: BTreeMap::new(),
        })
    }

    pub fn generate_result(
        &mut self,
        capability: Option<AiCapability>,
    ) -> Result<SimpleAiResult, String> {
        if self.messages.is_empty() {
            return Err("Prompt cannot be empty.".to_string());
        }
        let cap = capability
            .or_else(|| {
                self.explicit_model
                    .as_ref()
                    .and_then(Self::infer_capability_from_model_interfaces)
            })
            .unwrap_or(AiCapability::TextGeneration);
        let model = self.get_configured_model(cap)?;
        self.dispatch_event(format!("before:{}", cap.as_str()), None);
        let res = self.execute_model_generation(&model, cap)?;
        self.dispatch_event(format!("after:{}", cap.as_str()), None);
        Ok(res)
    }

    pub fn generate_text_result(&mut self) -> Result<SimpleAiResult, String> {
        self.generate_result(Some(AiCapability::TextGeneration))
    }
    pub fn generate_image_result(&mut self) -> Result<SimpleAiResult, String> {
        self.generate_result(Some(AiCapability::ImageGeneration))
    }
    pub fn generate_speech_result(&mut self) -> Result<SimpleAiResult, String> {
        self.generate_result(Some(AiCapability::SpeechGeneration))
    }
    pub fn convert_text_to_speech_result(&mut self) -> Result<SimpleAiResult, String> {
        self.generate_result(Some(AiCapability::TextToSpeechConversion))
    }
    pub fn generate_video_result(&mut self) -> Result<SimpleAiResult, String> {
        self.generate_result(Some(AiCapability::VideoGeneration))
    }

    pub fn generate_text(&mut self) -> Result<String, String> {
        Ok(self
            .generate_text_result()?
            .candidates
            .into_iter()
            .next()
            .unwrap_or_default())
    }
    pub fn generate_texts(&mut self) -> Result<Vec<String>, String> {
        Ok(self.generate_text_result()?.candidates)
    }
    pub fn generate_image(&mut self) -> Result<String, String> {
        Ok(self
            .generate_image_result()?
            .files
            .into_iter()
            .next()
            .unwrap_or_default())
    }
    pub fn generate_images(&mut self) -> Result<Vec<String>, String> {
        Ok(self.generate_image_result()?.files)
    }
    pub fn convert_text_to_speech(&mut self) -> Result<String, String> {
        Ok(self
            .convert_text_to_speech_result()?
            .files
            .into_iter()
            .next()
            .unwrap_or_default())
    }
    pub fn convert_text_to_speeches(&mut self) -> Result<Vec<String>, String> {
        Ok(self.convert_text_to_speech_result()?.files)
    }
    pub fn generate_speech(&mut self) -> Result<String, String> {
        Ok(self
            .generate_speech_result()?
            .files
            .into_iter()
            .next()
            .unwrap_or_default())
    }
    pub fn generate_speeches(&mut self) -> Result<Vec<String>, String> {
        Ok(self.generate_speech_result()?.files)
    }
    pub fn generate_video(&mut self) -> Result<String, String> {
        Ok(self
            .generate_video_result()?
            .files
            .into_iter()
            .next()
            .unwrap_or_default())
    }
    pub fn generate_videos(&mut self) -> Result<Vec<String>, String> {
        Ok(self.generate_video_result()?.files)
    }
}
