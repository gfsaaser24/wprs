//! Port of `wp-includes/php-ai-client/` batch 2 (18 files, 89 concrete symbols):
//! - `Providers/OpenAiCompatibleImplementation/AbstractOpenAiCompatibleTextGenerationModel.php`
//! - `Providers/OpenAiCompatibleImplementation/AbstractOpenAiCompatibleImageGenerationModel.php`
//! - `Providers/OpenAiCompatibleImplementation/AbstractOpenAiCompatibleModelMetadataDirectory.php`
//! - `third-party/Http/Discovery/*` (14 files)
//! - `third-party/Nyholm/Psr7/Factory/HttplugFactory.php`

use serde_json::{Map, Value as Json, json};
use std::collections::BTreeMap;

use super::runtime::AiRuntimeError;

// ============================================================================
// Shared ResponseUtil::throwIfNotSuccessful + ErrorMessageExtractor
// ============================================================================

pub fn extract_error_message(data: &Json) -> Option<String> {
    if let Some(arr) = data.as_array() {
        if let Some(msg) = arr
            .first()
            .and_then(|v| v.get("error"))
            .and_then(|e| e.get("message"))
            .and_then(Json::as_str)
        {
            return Some(msg.to_string());
        }
        return None;
    }
    let obj = data.as_object()?;
    if let Some(err) = obj.get("error") {
        if let Some(msg) = err.get("message").and_then(Json::as_str) {
            return Some(msg.to_string());
        }
        if let Some(msg) = err.as_str() {
            return Some(msg.to_string());
        }
    }
    obj.get("message")
        .and_then(Json::as_str)
        .map(ToString::to_string)
}

pub fn throw_if_not_successful(
    status: i64,
    headers: &[(String, Vec<String>)],
    data: &Json,
) -> Result<(), AiRuntimeError> {
    if (200..300).contains(&status) {
        return Ok(());
    }
    if (300..400).contains(&status) {
        let base = match status {
            300 => "Multiple Choices (300)".to_string(),
            301 => "Moved Permanently (301)".to_string(),
            302 => "Found (302)".to_string(),
            303 => "See Other (303)".to_string(),
            304 => "Not Modified (304)".to_string(),
            307 => "Temporary Redirect (307)".to_string(),
            308 => "Permanent Redirect (308)".to_string(),
            s => {
                format!("Redirect error ({s}): Request needs to be retried at a different location")
            }
        };
        let loc = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("location"))
            .and_then(|(_, v)| v.first());
        let msg = match loc {
            Some(l) => format!("{base} - Location: {l}"),
            None => base,
        };
        return Err(AiRuntimeError {
            class: "WordPress\\AiClient\\Providers\\Http\\Exception\\RedirectException".to_string(),
            message: msg,
        });
    }
    if (400..500).contains(&status) {
        let mut msg = match status {
            400 => "Bad Request (400)".to_string(),
            401 => "Unauthorized (401)".to_string(),
            403 => "Forbidden (403)".to_string(),
            404 => "Not Found (404)".to_string(),
            422 => "Unprocessable Entity (422)".to_string(),
            429 => "Too Many Requests (429)".to_string(),
            s => format!("Client error ({s}): Request was rejected due to client-side issue"),
        };
        if let Some(ext) = extract_error_message(data) {
            msg.push_str(" - ");
            msg.push_str(&ext);
        }
        return Err(AiRuntimeError {
            class: "WordPress\\AiClient\\Providers\\Http\\Exception\\ClientException".to_string(),
            message: msg,
        });
    }
    if (500..600).contains(&status) {
        let mut msg = match status {
            500 => "Internal Server Error (500)".to_string(),
            502 => "Bad Gateway (502)".to_string(),
            503 => "Service Unavailable (503)".to_string(),
            504 => "Gateway Timeout (504)".to_string(),
            507 => "Insufficient Storage (507)".to_string(),
            529 => "Overloaded (529)".to_string(),
            s => format!("Server error ({s}): Request was rejected due to server-side issue"),
        };
        if let Some(ext) = extract_error_message(data) {
            msg.push_str(" - ");
            msg.push_str(&ext);
        }
        return Err(AiRuntimeError {
            class: "WordPress\\AiClient\\Providers\\Http\\Exception\\ServerException".to_string(),
            message: msg,
        });
    }
    Err(AiRuntimeError {
        class: "RuntimeException".to_string(),
        message: format!("Response returned invalid status code: {status}"),
    })
}

fn response_missing(api_name: &str, field: &str) -> AiRuntimeError {
    AiRuntimeError {
        class: "WordPress\\AiClient\\Providers\\Http\\Exception\\ResponseException".to_string(),
        message: format!("Unexpected {api_name} API response: Missing the \"{field}\" key."),
    }
}

fn response_invalid(api_name: &str, field: &str, detail: &str) -> AiRuntimeError {
    AiRuntimeError {
        class: "WordPress\\AiClient\\Providers\\Http\\Exception\\ResponseException".to_string(),
        message: format!("Unexpected {api_name} API response: Invalid \"{field}\" key: {detail}"),
    }
}

// ============================================================================
// 1. AbstractOpenAiCompatibleTextGenerationModel
// ============================================================================

#[derive(Debug, Clone)]
pub struct OpenAiTextModel {
    pub model_id: String,
    pub provider_name: String,
    pub config: Json,
}

impl OpenAiTextModel {
    pub fn new(
        model_id: impl Into<String>,
        provider_name: impl Into<String>,
        config: Json,
    ) -> Self {
        Self {
            model_id: model_id.into(),
            provider_name: provider_name.into(),
            config,
        }
    }

    pub fn get_message_role_string(role: &str) -> &'static str {
        if role == "model" { "assistant" } else { "user" }
    }

    pub fn validate_output_modalities(modalities: &[String]) -> Result<(), AiRuntimeError> {
        if modalities.is_empty() || modalities.iter().any(|m| m == "text") {
            return Ok(());
        }
        Err(AiRuntimeError::invalid_arg(
            "A text output modality must be present when generating text.",
        ))
    }

    pub fn prepare_output_modalities_param(
        modalities: &[String],
    ) -> Result<Vec<String>, AiRuntimeError> {
        let mut out = Vec::new();
        for m in modalities {
            match m.as_str() {
                "text" => out.push("text".to_string()),
                "image" => out.push("image".to_string()),
                "audio" => out.push("audio".to_string()),
                other => {
                    return Err(AiRuntimeError::invalid_arg(format!(
                        "Unsupported output modality \"{other}\"."
                    )));
                }
            }
        }
        Ok(out)
    }

    pub fn prepare_response_format_param(output_schema: Option<&Json>) -> Json {
        if let Some(schema) = output_schema
            && !schema.is_null()
        {
            json!({"type": "json_schema", "json_schema": schema})
        } else {
            json!({"type": "json_object"})
        }
    }

    pub fn prepare_tools_param(decls: &[Json]) -> Vec<Json> {
        decls
            .iter()
            .map(|d| json!({"type": "function", "function": d}))
            .collect()
    }

    pub fn get_message_part_content_data(part: &Json) -> Result<Option<Json>, AiRuntimeError> {
        let ptype = part["type"].as_str().unwrap_or("");
        match ptype {
            "text" => {
                if part.get("channel").and_then(Json::as_str) == Some("thought") {
                    return Ok(None);
                }
                Ok(Some(json!({"type": "text", "text": part["text"]})))
            }
            "file" => {
                let mime = part["mime"].as_str().unwrap_or("");
                let is_remote = part["is_remote"].as_bool().unwrap_or(false);
                let is_image = mime.starts_with("image/");
                let is_audio = mime.starts_with("audio/");
                if is_remote {
                    if is_image {
                        return Ok(Some(json!({
                            "type": "image_url",
                            "image_url": {"url": part["url"]}
                        })));
                    }
                    return Err(AiRuntimeError::invalid_arg(format!(
                        "Unsupported MIME type \"{mime}\" for remote file message part."
                    )));
                }
                if is_image {
                    let b64 = part["b64"].as_str().unwrap_or("");
                    return Ok(Some(json!({
                        "type": "image_url",
                        "image_url": {"url": format!("data:{mime};base64,{b64}")}
                    })));
                }
                if is_audio {
                    let ext = mime_to_ext(mime);
                    return Ok(Some(json!({
                        "type": "input_audio",
                        "input_audio": {"data": part["b64"], "format": ext}
                    })));
                }
                Err(AiRuntimeError::invalid_arg(format!(
                    "Unsupported MIME type \"{mime}\" for inline file message part."
                )))
            }
            "function_call" => Ok(None),
            "function_response" => Err(AiRuntimeError::invalid_arg(
                "The API only allows a single function response, as the only content of the message.",
            )),
            other => Err(AiRuntimeError::invalid_arg(format!(
                "Unsupported message part type \"{other}\"."
            ))),
        }
    }

    pub fn get_message_part_tool_call_data(part: &Json) -> Option<Json> {
        if part["type"].as_str() != Some("function_call") {
            return None;
        }
        let args = match part.get("args") {
            None | Some(Json::Null) => json!({}),
            Some(Json::Array(a)) if a.is_empty() => json!({}),
            Some(Json::Object(o)) if o.is_empty() => json!({}),
            Some(other) => other.clone(),
        };
        let encoded = serde_json::to_string(&args).unwrap_or_else(|_| "{}".to_string());
        Some(json!({
            "type": "function",
            "id": part["id"],
            "function": {
                "name": part["name"],
                "arguments": encoded,
            }
        }))
    }

    pub fn prepare_messages_param(
        messages: &[Json],
        system_instruction: Option<&str>,
    ) -> Result<Vec<Json>, AiRuntimeError> {
        let mut out = Vec::new();
        for msg in messages {
            let parts = msg["parts"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            if parts.len() == 1 && parts[0]["type"].as_str() == Some("function_response") {
                let encoded =
                    serde_json::to_string(&parts[0]["response"]).unwrap_or_else(|_| "null".into());
                out.push(json!({
                    "role": "tool",
                    "content": encoded,
                    "tool_call_id": parts[0]["id"],
                }));
                continue;
            }
            let mut content = Vec::new();
            let mut tool_calls = Vec::new();
            for p in parts {
                if let Some(c) = Self::get_message_part_content_data(p)? {
                    content.push(c);
                }
                if let Some(tc) = Self::get_message_part_tool_call_data(p) {
                    tool_calls.push(tc);
                }
            }
            let mut mobj = Map::new();
            mobj.insert(
                "role".to_string(),
                Json::String(
                    Self::get_message_role_string(msg["role"].as_str().unwrap_or("user"))
                        .to_string(),
                ),
            );
            mobj.insert("content".to_string(), Json::Array(content));
            if !tool_calls.is_empty() {
                mobj.insert("tool_calls".to_string(), Json::Array(tool_calls));
            }
            out.push(Json::Object(mobj));
        }
        if let Some(sys) = system_instruction
            && !sys.is_empty()
        {
            out.insert(
                0,
                json!({
                    "role": "system",
                    "content": [{"type": "text", "text": sys}]
                }),
            );
        }
        Ok(out)
    }

    pub fn prepare_generate_text_params(&self, prompt: &[Json]) -> Result<Json, AiRuntimeError> {
        let mut params = Map::new();
        params.insert("model".to_string(), Json::String(self.model_id.clone()));
        let sys = self.config.get("systemInstruction").and_then(Json::as_str);
        let msgs = Self::prepare_messages_param(prompt, sys)?;
        params.insert("messages".to_string(), Json::Array(msgs));

        if let Some(mods_val) = self.config.get("outputModalities").and_then(Json::as_array) {
            let mods: Vec<String> = mods_val
                .iter()
                .filter_map(|v| v.as_str().map(ToString::to_string))
                .collect();
            Self::validate_output_modalities(&mods)?;
            if mods.len() > 1 {
                let prepared = Self::prepare_output_modalities_param(&mods)?;
                params.insert("modalities".to_string(), json!(prepared));
            }
        }
        if let Some(v) = self.config.get("candidateCount").filter(|v| !v.is_null()) {
            params.insert("n".to_string(), v.clone());
        }
        if let Some(v) = self.config.get("maxTokens").filter(|v| !v.is_null()) {
            params.insert("max_tokens".to_string(), v.clone());
        }
        if let Some(v) = self.config.get("temperature").filter(|v| !v.is_null()) {
            params.insert("temperature".to_string(), v.clone());
        }
        if let Some(v) = self.config.get("topP").filter(|v| !v.is_null()) {
            params.insert("top_p".to_string(), v.clone());
        }
        if let Some(v) = self.config.get("stopSequences").filter(|v| v.is_array()) {
            params.insert("stop".to_string(), v.clone());
        }
        if let Some(v) = self.config.get("presencePenalty").filter(|v| !v.is_null()) {
            params.insert("presence_penalty".to_string(), v.clone());
        }
        if let Some(v) = self.config.get("frequencyPenalty").filter(|v| !v.is_null()) {
            params.insert("frequency_penalty".to_string(), v.clone());
        }
        if let Some(v) = self.config.get("logprobs").filter(|v| !v.is_null()) {
            params.insert("logprobs".to_string(), v.clone());
        }
        if let Some(v) = self.config.get("topLogprobs").filter(|v| !v.is_null()) {
            params.insert("top_logprobs".to_string(), v.clone());
        }
        if let Some(decls) = self
            .config
            .get("functionDeclarations")
            .and_then(Json::as_array)
        {
            params.insert(
                "tools".to_string(),
                Json::Array(Self::prepare_tools_param(decls)),
            );
        }
        if self.config.get("outputMimeType").and_then(Json::as_str) == Some("application/json") {
            let schema = self.config.get("outputSchema");
            params.insert(
                "response_format".to_string(),
                Self::prepare_response_format_param(schema),
            );
        }
        if let Some(custom) = self.config.get("customOptions").and_then(Json::as_object) {
            for (k, v) in custom {
                if params.contains_key(k) {
                    return Err(AiRuntimeError::invalid_arg(format!(
                        "The custom option \"{k}\" conflicts with an existing parameter."
                    )));
                }
                params.insert(k.clone(), v.clone());
            }
        }
        Ok(Json::Object(params))
    }

    pub fn parse_response_choice_tool_call_part(tc: &Json) -> Option<Json> {
        let obj = tc.as_object()?;
        if let Some(t) = obj.get("type")
            && t.as_str() != Some("function")
        {
            return None;
        }
        let func = obj.get("function")?.as_object()?;
        let raw_args = func.get("arguments").unwrap_or(&Json::Null);
        let parsed_args = if let Some(s) = raw_args.as_str() {
            serde_json::from_str::<Json>(s).unwrap_or(Json::Null)
        } else {
            raw_args.clone()
        };
        let norm_args = match parsed_args {
            Json::Array(ref a) if a.is_empty() => Json::Null,
            Json::Object(ref o) if o.is_empty() => Json::Null,
            other => other,
        };
        Some(json!({
            "type": "function_call",
            "id": obj.get("id").and_then(Json::as_str),
            "name": func.get("name").and_then(Json::as_str),
            "args": norm_args,
        }))
    }

    pub fn parse_response_choice_message_parts(
        &self,
        msg: &Map<String, Json>,
        index: usize,
    ) -> Result<Vec<Json>, AiRuntimeError> {
        let mut parts = Vec::new();
        if let Some(rc) = msg.get("reasoning_content").and_then(Json::as_str) {
            parts.push(json!({"type": "text", "channel": "thought", "text": rc}));
        }
        if let Some(content) = msg.get("content").and_then(Json::as_str) {
            parts.push(json!({"type": "text", "channel": "content", "text": content}));
        }
        if let Some(tcs) = msg.get("tool_calls").and_then(Json::as_array) {
            for (tc_idx, tc) in tcs.iter().enumerate() {
                let Some(part) = Self::parse_response_choice_tool_call_part(tc) else {
                    return Err(response_invalid(
                        &self.provider_name,
                        &format!("choices[{index}].message.tool_calls[{tc_idx}]"),
                        "The response includes a tool call of an unexpected type.",
                    ));
                };
                parts.push(part);
            }
        }
        Ok(parts)
    }

    pub fn parse_response_choice_message(
        &self,
        msg: &Map<String, Json>,
        index: usize,
    ) -> Result<Json, AiRuntimeError> {
        let role = if msg.get("role").and_then(Json::as_str) == Some("user") {
            "user"
        } else {
            "model"
        };
        let parts = self.parse_response_choice_message_parts(msg, index)?;
        Ok(json!({"role": role, "parts": parts}))
    }

    pub fn parse_response_choice_to_candidate(
        &self,
        choice: &Map<String, Json>,
        index: usize,
    ) -> Result<Json, AiRuntimeError> {
        let Some(msg_obj) = choice.get("message").and_then(Json::as_object) else {
            return Err(response_missing(
                &self.provider_name,
                &format!("choices[{index}].message"),
            ));
        };
        let Some(fr_str) = choice.get("finish_reason").and_then(Json::as_str) else {
            return Err(response_missing(
                &self.provider_name,
                &format!("choices[{index}].finish_reason"),
            ));
        };
        let message = self.parse_response_choice_message(msg_obj, index)?;
        let finish_reason = match fr_str {
            "stop" => "stop",
            "length" => "length",
            "content_filter" => "content_filter",
            "tool_calls" => "tool_calls",
            other => {
                return Err(response_invalid(
                    &self.provider_name,
                    &format!("choices[{index}].finish_reason"),
                    &format!("Invalid finish reason \"{other}\"."),
                ));
            }
        };
        Ok(json!({"message": message, "finish_reason": finish_reason}))
    }

    pub fn parse_response_to_result(&self, data: &Json) -> Result<Json, AiRuntimeError> {
        let obj = data.as_object();
        let choices_val = obj.and_then(|o| o.get("choices"));
        let is_missing = match choices_val {
            None | Some(Json::Null) | Some(Json::Bool(false)) => true,
            Some(Json::Array(a)) if a.is_empty() => true,
            Some(Json::String(s)) if s.is_empty() || s == "0" => true,
            _ => false,
        };
        if is_missing {
            return Err(response_missing(&self.provider_name, "choices"));
        }
        let Some(choices_arr) = choices_val.and_then(Json::as_array) else {
            return Err(response_invalid(
                &self.provider_name,
                "choices",
                "The value must be an array.",
            ));
        };
        let mut candidates = Vec::new();
        for (i, ch) in choices_arr.iter().enumerate() {
            let Some(ch_obj) = ch.as_object() else {
                return Err(response_invalid(
                    &self.provider_name,
                    &format!("choices[{i}]"),
                    "The value must be an associative array.",
                ));
            };
            candidates.push(self.parse_response_choice_to_candidate(ch_obj, i)?);
        }
        let obj = obj.unwrap();
        let id = obj
            .get("id")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        let usage = if let Some(u) = obj.get("usage").and_then(Json::as_object) {
            json!({
                "prompt": u.get("prompt_tokens").and_then(Json::as_i64).unwrap_or(0),
                "completion": u.get("completion_tokens").and_then(Json::as_i64).unwrap_or(0),
                "total": u.get("total_tokens").and_then(Json::as_i64).unwrap_or(0),
            })
        } else {
            json!({"prompt": 0, "completion": 0, "total": 0})
        };
        let mut additional = Map::new();
        for (k, v) in obj {
            if !matches!(k.as_str(), "id" | "choices" | "usage") {
                additional.insert(k.clone(), v.clone());
            }
        }
        Ok(json!({
            "id": id,
            "candidates": candidates,
            "usage": usage,
            "additional": Json::Object(additional),
        }))
    }
}

fn mime_to_ext(mime: &str) -> &'static str {
    match mime {
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/ogg" => "ogg",
        "audio/flac" => "flac",
        "audio/webm" => "webm",
        "audio/mp4" => "m4a",
        _ => "bin",
    }
}

// ============================================================================
// 2. AbstractOpenAiCompatibleImageGenerationModel & ModelMetadataDirectory
// ============================================================================

#[derive(Debug, Clone)]
pub struct OpenAiImageModel {
    pub model_id: String,
    pub provider_name: String,
    pub config: Json,
}

impl OpenAiImageModel {
    pub fn new(
        model_id: impl Into<String>,
        provider_name: impl Into<String>,
        config: Json,
    ) -> Self {
        Self {
            model_id: model_id.into(),
            provider_name: provider_name.into(),
            config,
        }
    }

    pub fn prepare_prompt_param(messages: &[Json]) -> Result<String, AiRuntimeError> {
        if messages.len() != 1 {
            return Err(AiRuntimeError::invalid_arg(
                "The API requires a single user message as prompt.",
            ));
        }
        let msg = &messages[0];
        if msg["role"].as_str() != Some("user") {
            return Err(AiRuntimeError::invalid_arg(
                "The API requires a user message as prompt.",
            ));
        }
        for p in msg["parts"].as_array().into_iter().flatten() {
            if let Some(t) = p.get("text").and_then(Json::as_str) {
                return Ok(t.to_string());
            }
        }
        Err(AiRuntimeError::invalid_arg(
            "The API requires a single text message part as prompt.",
        ))
    }

    pub fn prepare_size_param(
        orientation: Option<&str>,
        aspect_ratio: Option<&str>,
    ) -> Result<&'static str, AiRuntimeError> {
        if let Some(ar) = aspect_ratio {
            return match ar {
                "1:1" => Ok("1024x1024"),
                "3:2" => Ok("1536x1024"),
                "7:4" => Ok("1792x1024"),
                "2:3" => Ok("1024x1536"),
                "4:7" => Ok("1024x1792"),
                other => Err(AiRuntimeError::invalid_arg(format!(
                    "The aspect ratio \"{other}\" is not supported."
                ))),
            };
        }
        if let Some(ori) = orientation {
            if ori == "landscape" {
                return Ok("1536x1024");
            }
            if ori == "portrait" {
                return Ok("1024x1536");
            }
        }
        Ok("1024x1024")
    }

    pub fn prepare_generate_image_params(&self, prompt: &[Json]) -> Result<Json, AiRuntimeError> {
        let mut params = Map::new();
        params.insert("model".to_string(), Json::String(self.model_id.clone()));
        params.insert(
            "prompt".to_string(),
            Json::String(Self::prepare_prompt_param(prompt)?),
        );
        if let Some(v) = self.config.get("candidateCount").filter(|v| !v.is_null()) {
            params.insert("n".to_string(), v.clone());
        }
        let rf = match self.config.get("outputFileType").and_then(Json::as_str) {
            Some("remote") => "url",
            _ => "b64_json",
        };
        params.insert("response_format".to_string(), Json::String(rf.to_string()));
        if let Some(mime) = self.config.get("outputMimeType").and_then(Json::as_str) {
            let fmt = mime.strip_prefix("image/").unwrap_or(mime);
            params.insert("output_format".to_string(), Json::String(fmt.to_string()));
        }
        let ori = self
            .config
            .get("outputMediaOrientation")
            .and_then(Json::as_str);
        let ar = self
            .config
            .get("outputMediaAspectRatio")
            .and_then(Json::as_str);
        if ori.is_some() || ar.is_some() {
            let sz = Self::prepare_size_param(ori, ar)?;
            params.insert("size".to_string(), Json::String(sz.to_string()));
        }
        if let Some(custom) = self.config.get("customOptions").and_then(Json::as_object) {
            for (k, v) in custom {
                if params.contains_key(k) {
                    return Err(AiRuntimeError::invalid_arg(format!(
                        "The custom option \"{k}\" conflicts with an existing parameter."
                    )));
                }
                params.insert(k.clone(), v.clone());
            }
        }
        Ok(Json::Object(params))
    }

    pub fn get_result_id(data: &Map<String, Json>) -> String {
        data.get("id")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string()
    }

    pub fn parse_response_choice_to_candidate(
        &self,
        choice: &Map<String, Json>,
        index: usize,
        expected_mime: &str,
    ) -> Result<Json, AiRuntimeError> {
        let file = if let Some(u) = choice.get("url").and_then(Json::as_str) {
            json!({"file_type": "remote", "url": u, "mime": expected_mime})
        } else if let Some(b) = choice.get("b64_json").and_then(Json::as_str) {
            json!({"file_type": "inline", "b64": b, "mime": expected_mime})
        } else {
            return Err(response_invalid(
                &self.provider_name,
                &format!("choices[{index}]"),
                "The value must contain either a url or b64_json key with a string value.",
            ));
        };
        Ok(json!({"file": file, "finish_reason": "stop"}))
    }

    pub fn parse_response_to_result(
        &self,
        data: &Json,
        expected_mime: &str,
    ) -> Result<Json, AiRuntimeError> {
        let obj = data.as_object();
        let data_val = obj.and_then(|o| o.get("data"));
        let is_missing = match data_val {
            None | Some(Json::Null) | Some(Json::Bool(false)) => true,
            Some(Json::Array(a)) if a.is_empty() => true,
            Some(Json::String(s)) if s.is_empty() || s == "0" => true,
            _ => false,
        };
        if is_missing {
            return Err(response_missing(&self.provider_name, "data"));
        }
        let Some(arr) = data_val.and_then(Json::as_array) else {
            return Err(response_invalid(
                &self.provider_name,
                "data",
                "The value must be an array.",
            ));
        };
        let mut candidates = Vec::new();
        for (i, ch) in arr.iter().enumerate() {
            let Some(ch_obj) = ch.as_object() else {
                return Err(response_invalid(
                    &self.provider_name,
                    &format!("data[{i}]"),
                    "The value must be an associative array.",
                ));
            };
            candidates.push(self.parse_response_choice_to_candidate(ch_obj, i, expected_mime)?);
        }
        let obj = obj.unwrap();
        let id = Self::get_result_id(obj);
        let usage = if let Some(u) = obj.get("usage").and_then(Json::as_object) {
            json!({
                "prompt": u.get("input_tokens").and_then(Json::as_i64).unwrap_or(0),
                "completion": u.get("output_tokens").and_then(Json::as_i64).unwrap_or(0),
                "total": u.get("total_tokens").and_then(Json::as_i64).unwrap_or(0),
            })
        } else {
            json!({"prompt": 0, "completion": 0, "total": 0})
        };
        let mut additional = Map::new();
        for (k, v) in obj {
            if !matches!(k.as_str(), "id" | "data" | "usage") {
                additional.insert(k.clone(), v.clone());
            }
        }
        Ok(json!({
            "id": id,
            "candidates": candidates,
            "usage": usage,
            "additional": Json::Object(additional),
        }))
    }
}

// ============================================================================
// 3. Http/Discovery/* (ClassDiscovery, Psr17FactoryDiscovery, Psr18ClientDiscovery,
//    CommonClassesStrategy, CommonPsr17ClassesStrategy, PuliBetaStrategy, Exceptions)
// ============================================================================

pub const STRATEGY_GENERATED: &str =
    "WordPress\\AiClientDependencies\\Http\\Discovery\\Strategy\\GeneratedDiscoveryStrategy";
pub const STRATEGY_COMMON: &str =
    "WordPress\\AiClientDependencies\\Http\\Discovery\\Strategy\\CommonClassesStrategy";
pub const STRATEGY_COMMON_PSR17: &str =
    "WordPress\\AiClientDependencies\\Http\\Discovery\\Strategy\\CommonPsr17ClassesStrategy";
pub const STRATEGY_PULI: &str =
    "WordPress\\AiClientDependencies\\Http\\Discovery\\Strategy\\PuliBetaStrategy";

/// Port of `NoCandidateFoundException::stringify()`.
pub fn stringify_candidate_class(v: &Json) -> String {
    if let Some(s) = v.as_str() {
        return s.to_string();
    }
    if let Some(arr) = v.as_array()
        && arr.len() == 2
    {
        return format!(
            "{}::{}",
            stringify_candidate_class(&arr[0]),
            arr[1].as_str().unwrap_or("")
        );
    }
    if let Some(obj) = v.as_object()
        && let Some(cls) = obj.get("__object_class").and_then(Json::as_str)
    {
        return cls.to_string();
    }
    match v {
        Json::Bool(_) => "boolean".to_string(),
        Json::Number(n) if n.is_i64() || n.is_u64() => "integer".to_string(),
        Json::Number(_) => "double".to_string(),
        Json::Null => "NULL".to_string(),
        Json::Array(_) => "array".to_string(),
        _ => "object".to_string(),
    }
}

/// Port of `NoCandidateFoundException::__construct()`.
pub fn no_candidate_found_message(strategy: &str, candidates: &[Json]) -> String {
    let items: Vec<String> = candidates.iter().map(stringify_candidate_class).collect();
    format!(
        "No valid candidate found using strategy \"{strategy}\". We tested the following candidates: {}.",
        items.join(", ")
    )
}

/// Port of `DiscoveryFailedException::create()`.
pub fn discovery_failed_message(messages: &[String]) -> String {
    let mut msg = "Could not find resource using any discovery strategy. Find more information at http://docs.php-http.org/en/latest/discovery.html#common-errors".to_string();
    for m in messages {
        msg.push_str("\n - ");
        msg.push_str(m);
    }
    msg.push_str("\n\n");
    msg
}

/// Port of `Psr17FactoryDiscovery::createException()`.
pub fn psr17_not_found_message(factory_label: &str) -> String {
    format!(
        "No PSR-17 {factory_label} found. Install a package from this list: https://packagist.org/providers/psr/http-factory-implementation"
    )
}

/// Port of `Psr18ClientDiscovery::find()` not-found message.
pub const PSR18_NOT_FOUND_MESSAGE: &str = "No PSR-18 clients found. Make sure to install a package providing \"psr/http-client-implementation\". Example: \"php-http/guzzle7-adapter\".";

/// Port of `ClassDiscovery` state & strategy queue.
#[derive(Debug, Clone)]
pub struct ClassDiscoveryRuntime {
    pub strategies: Vec<String>,
    pub cache: BTreeMap<String, String>,
}

impl Default for ClassDiscoveryRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl ClassDiscoveryRuntime {
    pub fn new() -> Self {
        Self {
            strategies: vec![
                STRATEGY_GENERATED.to_string(),
                STRATEGY_COMMON.to_string(),
                STRATEGY_COMMON_PSR17.to_string(),
                STRATEGY_PULI.to_string(),
            ],
            cache: BTreeMap::new(),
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

    pub fn evaluate_condition(cond: &Json, existing_classes: &[&str]) -> bool {
        if let Some(s) = cond.as_str() {
            return existing_classes.contains(&s);
        }
        if let Some(b) = cond.as_bool() {
            return b;
        }
        if let Some(arr) = cond.as_array() {
            for item in arr {
                if !Self::evaluate_condition(item, existing_classes) {
                    return false;
                }
            }
            return true;
        }
        if let Some(obj) = cond.as_object()
            && let Some(ret) = obj.get("__callable_returns").and_then(Json::as_bool)
        {
            return ret;
        }
        false
    }

    pub fn common_psr17_candidates(discovery_type: &str) -> Vec<&'static str> {
        match discovery_type {
            "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\RequestFactoryInterface" => vec![
                "Phalcon\\Http\\Message\\RequestFactory",
                "Nyholm\\Psr7\\Factory\\Psr17Factory",
                "GuzzleHttp\\Psr7\\HttpFactory",
                "WordPress\\AiClientDependencies\\Http\\Factory\\Diactoros\\RequestFactory",
                "WordPress\\AiClientDependencies\\Http\\Factory\\Guzzle\\RequestFactory",
                "WordPress\\AiClientDependencies\\Http\\Factory\\Slim\\RequestFactory",
                "Laminas\\Diactoros\\RequestFactory",
                "Slim\\Psr7\\Factory\\RequestFactory",
                "WordPress\\AiClientDependencies\\HttpSoft\\Message\\RequestFactory",
            ],
            "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\ResponseFactoryInterface" => {
                vec![
                    "Phalcon\\Http\\Message\\ResponseFactory",
                    "Nyholm\\Psr7\\Factory\\Psr17Factory",
                    "GuzzleHttp\\Psr7\\HttpFactory",
                    "WordPress\\AiClientDependencies\\Http\\Factory\\Diactoros\\ResponseFactory",
                    "WordPress\\AiClientDependencies\\Http\\Factory\\Guzzle\\ResponseFactory",
                    "WordPress\\AiClientDependencies\\Http\\Factory\\Slim\\ResponseFactory",
                    "Laminas\\Diactoros\\ResponseFactory",
                    "Slim\\Psr7\\Factory\\ResponseFactory",
                    "WordPress\\AiClientDependencies\\HttpSoft\\Message\\ResponseFactory",
                ]
            }
            "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\ServerRequestFactoryInterface" => {
                vec![
                    "Phalcon\\Http\\Message\\ServerRequestFactory",
                    "Nyholm\\Psr7\\Factory\\Psr17Factory",
                    "GuzzleHttp\\Psr7\\HttpFactory",
                    "WordPress\\AiClientDependencies\\Http\\Factory\\Diactoros\\ServerRequestFactory",
                    "WordPress\\AiClientDependencies\\Http\\Factory\\Guzzle\\ServerRequestFactory",
                    "WordPress\\AiClientDependencies\\Http\\Factory\\Slim\\ServerRequestFactory",
                    "Laminas\\Diactoros\\ServerRequestFactory",
                    "Slim\\Psr7\\Factory\\ServerRequestFactory",
                    "WordPress\\AiClientDependencies\\HttpSoft\\Message\\ServerRequestFactory",
                ]
            }
            "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\StreamFactoryInterface" => vec![
                "Phalcon\\Http\\Message\\StreamFactory",
                "Nyholm\\Psr7\\Factory\\Psr17Factory",
                "GuzzleHttp\\Psr7\\HttpFactory",
                "WordPress\\AiClientDependencies\\Http\\Factory\\Diactoros\\StreamFactory",
                "WordPress\\AiClientDependencies\\Http\\Factory\\Guzzle\\StreamFactory",
                "WordPress\\AiClientDependencies\\Http\\Factory\\Slim\\StreamFactory",
                "Laminas\\Diactoros\\StreamFactory",
                "Slim\\Psr7\\Factory\\StreamFactory",
                "WordPress\\AiClientDependencies\\HttpSoft\\Message\\StreamFactory",
            ],
            "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\UploadedFileFactoryInterface" => {
                vec![
                    "Phalcon\\Http\\Message\\UploadedFileFactory",
                    "Nyholm\\Psr7\\Factory\\Psr17Factory",
                    "GuzzleHttp\\Psr7\\HttpFactory",
                    "WordPress\\AiClientDependencies\\Http\\Factory\\Diactoros\\UploadedFileFactory",
                    "WordPress\\AiClientDependencies\\Http\\Factory\\Guzzle\\UploadedFileFactory",
                    "WordPress\\AiClientDependencies\\Http\\Factory\\Slim\\UploadedFileFactory",
                    "Laminas\\Diactoros\\UploadedFileFactory",
                    "Slim\\Psr7\\Factory\\UploadedFileFactory",
                    "WordPress\\AiClientDependencies\\HttpSoft\\Message\\UploadedFileFactory",
                ]
            }
            "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\UriFactoryInterface" => vec![
                "Phalcon\\Http\\Message\\UriFactory",
                "Nyholm\\Psr7\\Factory\\Psr17Factory",
                "GuzzleHttp\\Psr7\\HttpFactory",
                "WordPress\\AiClientDependencies\\Http\\Factory\\Diactoros\\UriFactory",
                "WordPress\\AiClientDependencies\\Http\\Factory\\Guzzle\\UriFactory",
                "WordPress\\AiClientDependencies\\Http\\Factory\\Slim\\UriFactory",
                "Laminas\\Diactoros\\UriFactory",
                "Slim\\Psr7\\Factory\\UriFactory",
                "WordPress\\AiClientDependencies\\HttpSoft\\Message\\UriFactory",
            ],
            _ => Vec::new(),
        }
    }

    pub fn common_classes_candidate_count(discovery_type: &str) -> usize {
        match discovery_type {
            "WordPress\\AiClientDependencies\\Http\\Message\\MessageFactory"
            | "WordPress\\AiClientDependencies\\Http\\Message\\StreamFactory"
            | "WordPress\\AiClientDependencies\\Http\\Message\\UriFactory" => 4,
            "WordPress\\AiClientDependencies\\Http\\Client\\HttpAsyncClient" => 5,
            "WordPress\\AiClientDependencies\\Http\\Client\\HttpClient" => 11,
            "WordPress\\AiClientDependencies\\Psr\\Http\\Client\\ClientInterface" => 3,
            _ => 0,
        }
    }

    pub fn puli_unavailable() -> AiRuntimeError {
        AiRuntimeError {
            class: "WordPress\\AiClientDependencies\\Http\\Discovery\\Exception\\PuliUnavailableException".to_string(),
            message: "Puli Factory is not available".to_string(),
        }
    }
}

// ============================================================================
// 4. Nyholm\Psr7\Factory\HttplugFactory
// ============================================================================

/// Port of `WordPress\AiClientDependencies\Nyholm\Psr7\Factory\HttplugFactory`.
pub struct HttplugFactoryRuntime;

impl HttplugFactoryRuntime {
    pub fn create_request(
        method: &str,
        uri: &str,
        headers: &[(String, String)],
        body: Option<&str>,
        protocol_version: &str,
    ) -> Json {
        let mut hmap = Map::new();
        // Nyholm Request automatically adds Host header when URI has a host and Host not supplied.
        let has_host = headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("host"));
        if !has_host && let Some(host) = extract_uri_host(uri) {
            hmap.insert("Host".to_string(), json!([host]));
        }
        for (k, v) in headers {
            hmap.insert(k.clone(), json!([v]));
        }
        json!({
            "method": method,
            "uri": uri,
            "headers": Json::Object(hmap),
            "body": body.unwrap_or(""),
            "protocol": protocol_version,
        })
    }

    pub fn create_response(
        status_code: i64,
        reason_phrase: Option<&str>,
        headers: &[(String, String)],
        body: Option<&str>,
        version: &str,
    ) -> Json {
        let reason = match reason_phrase {
            Some(r) if !r.is_empty() => r.to_string(),
            _ => default_reason_phrase(status_code).to_string(),
        };
        let mut hmap = Map::new();
        for (k, v) in headers {
            hmap.insert(k.clone(), json!([v]));
        }
        json!({
            "status": status_code,
            "reason": reason,
            "headers": Json::Object(hmap),
            "body": body.unwrap_or(""),
            "protocol": version,
        })
    }

    pub fn create_stream(body: Option<&str>) -> String {
        body.unwrap_or("").to_string()
    }

    pub fn create_uri(uri: &str) -> String {
        uri.to_string()
    }
}

fn extract_uri_host(uri: &str) -> Option<String> {
    let after_scheme = uri.split_once("://")?.1;
    let host_port = after_scheme.split('/').next()?;
    let host_port = host_port.split('?').next()?;
    let host_port = host_port.split('#').next()?;
    if host_port.is_empty() {
        None
    } else {
        Some(host_port.to_string())
    }
}

fn default_reason_phrase(status: i64) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "",
    }
}
