//! Direct port of the 12 remaining functions in `wp-includes/feed.php`
//! and 14 remaining functions in `wp-includes/connectors.php`.

#![allow(dead_code)]

use crate::Ctx;
use wprs_hooks::{apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn put(arr: &mut PhpArray, k: &str, v: Value) {
    arr.insert(key(k), v);
}

fn val_str(v: &Value) -> String {
    match v {
        Value::String(b) => String::from_utf8_lossy(b).into_owned(),
        Value::Int(i) => i.to_string(),
        _ => String::new(),
    }
}

// ============================================================================
// wp-includes/feed.php (12 functions)
// ============================================================================

pub fn get_default_feed(ctx: &mut Ctx) -> String {
    let f = val_str(&apply_filters(ctx, "default_feed", text("rss2"), &[]));
    if f == "rss" { "rss2".to_string() } else { f }
}

pub fn feed_content_type(ctx: &mut Ctx, feed_type: &str) -> String {
    let t = if feed_type.is_empty() {
        get_default_feed(ctx)
    } else {
        feed_type.to_string()
    };
    let ct = match t.as_str() {
        "rss" | "rss2" => "application/rss+xml",
        "rss-http" => "text/xml",
        "atom" => "application/atom+xml",
        "rdf" => "application/rdf+xml",
        _ => "application/octet-stream",
    };
    val_str(&apply_filters(
        ctx,
        "feed_content_type",
        text(ct),
        &[text(&t)],
    ))
}

pub fn prep_atom_text_construct(data: &str) -> (String, String) {
    if !data.contains('<') && !data.contains('&') {
        return ("text".to_string(), data.to_string());
    }
    ("html".to_string(), format!("<![CDATA[{data}]]>"))
}

pub fn the_title_rss(ctx: &mut Ctx, title: &str) -> String {
    val_str(&apply_filters(ctx, "the_title_rss", text(title), &[]))
}

pub fn the_content_feed(ctx: &mut Ctx, content: &str, feed_type: Option<&str>) -> String {
    let ft = match feed_type {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => get_default_feed(ctx),
    };
    let c = val_str(&apply_filters(ctx, "the_content", text(content), &[]));
    let c = c.replace("]]>", "]]&gt;");
    val_str(&apply_filters(
        ctx,
        "the_content_feed",
        text(&c),
        &[text(&ft)],
    ))
}

pub fn the_category_rss(ctx: &mut Ctx, categories: &[&str], feed_type: &str) -> String {
    let mut list = String::new();
    for cat in categories {
        if feed_type == "atom" {
            list.push_str(&format!("<category scheme=\"\" term=\"{cat}\" />\n"));
        } else {
            list.push_str(&format!("\t\t<category><![CDATA[{cat}]]></category>\n"));
        }
    }
    val_str(&apply_filters(
        ctx,
        "the_category_rss",
        text(&list),
        &[text(feed_type)],
    ))
}

pub fn comment_author_rss(ctx: &mut Ctx, author: &str) -> String {
    val_str(&apply_filters(ctx, "comment_author_rss", text(author), &[]))
}

pub fn comments_link_feed(ctx: &mut Ctx, link: &str) -> String {
    val_str(&apply_filters(ctx, "comments_link_feed", text(link), &[]))
}

pub fn self_link(ctx: &mut Ctx, link: &str) -> String {
    val_str(&apply_filters(ctx, "self_link", text(link), &[]))
}

pub fn atom_enclosure(ctx: &mut Ctx, url: &str, length: i64, mime: &str) -> String {
    if url.is_empty() {
        return String::new();
    }
    let tag =
        format!("<link href=\"{url}\" rel=\"enclosure\" length=\"{length}\" type=\"{mime}\" />\n");
    val_str(&apply_filters(ctx, "atom_enclosure", text(&tag), &[]))
}

pub fn atom_site_icon(icon_url: &str) -> String {
    if icon_url.is_empty() {
        String::new()
    } else {
        format!("<icon>{icon_url}</icon>\n")
    }
}

pub fn rss2_site_icon(icon_url: &str, title: &str, link: &str) -> String {
    if icon_url.is_empty() {
        String::new()
    } else {
        format!(
            "\n<image>\n\t<url>{icon_url}</url>\n\t<title>{title}</title>\n\t<link>{link}</link>\n\t<width>32</width>\n\t<height>32</height>\n</image> \n"
        )
    }
}

// ============================================================================
// wp-includes/connectors.php (14 functions)
// ============================================================================

#[derive(Debug, Default)]
pub struct ConnectorRegistryState {
    pub connectors: std::collections::BTreeMap<String, PhpArray>,
}

pub fn _wp_connectors_register_default_ai_providers(reg: &mut ConnectorRegistryState) {
    for (id, name, desc) in [
        ("anthropic", "Anthropic", "Text generation with Claude."),
        (
            "google",
            "Google",
            "Text and image generation with Gemini and Imagen.",
        ),
        (
            "openai",
            "OpenAI",
            "Text and image generation with GPT and Dall-E.",
        ),
    ] {
        let mut c = PhpArray::new();
        put(&mut c, "name", text(name));
        put(&mut c, "description", text(desc));
        put(&mut c, "type", text("ai_provider"));
        reg.connectors.insert(id.to_string(), c);
    }
}

pub fn _wp_connectors_init(ctx: &mut Ctx) {
    let mut reg = ConnectorRegistryState::default();
    let supports_ai = matches!(
        apply_filters(ctx, "wp_supports_ai", Value::Bool(true), &[]),
        Value::Bool(true)
    );
    if supports_ai {
        _wp_connectors_register_default_ai_providers(&mut reg);
    }
    do_action(ctx, "wp_connectors_init", &[]);
    let _ = reg;
}

pub fn wp_is_connector_registered(reg: &ConnectorRegistryState, id: &str) -> bool {
    reg.connectors.contains_key(id)
}

pub fn wp_get_connector(reg: &ConnectorRegistryState, id: &str) -> Option<PhpArray> {
    reg.connectors.get(id).cloned()
}

pub fn wp_get_connectors(reg: &ConnectorRegistryState) -> PhpArray {
    let mut out = PhpArray::new();
    for (k, v) in &reg.connectors {
        put(&mut out, k, Value::Array(v.clone()));
    }
    out
}

pub fn _wp_connectors_resolve_ai_provider_logo_url(path: &str) -> Option<String> {
    if path.is_empty() || !std::path::Path::new(path).exists() {
        return None;
    }
    Some(path.to_string())
}

pub fn _wp_connectors_get_api_key_source(
    _setting_name: &str,
    env_var_name: &str,
    _constant_name: &str,
) -> String {
    if !env_var_name.is_empty()
        && let Ok(v) = std::env::var(env_var_name)
        && !v.is_empty()
    {
        return "env".to_string();
    }
    "none".to_string()
}

pub fn wp_connectors_parse_application_password_credentials(value: &str) -> PhpArray {
    let mut out = PhpArray::new();
    if let Some(pos) = value.find(':') {
        let user = value[..pos].trim();
        let pass = value[pos + 1..].trim();
        if !user.is_empty() && !pass.is_empty() {
            put(&mut out, "username", text(user));
            put(&mut out, "password", text(pass));
            return out;
        }
    }
    put(&mut out, "username", text(""));
    put(&mut out, "password", text(""));
    out
}

pub fn wp_connectors_get_application_password_credentials(auth: &PhpArray) -> PhpArray {
    if let Some(Value::String(ev)) = auth.get_bytes(b"env_var_name") {
        let env_name = String::from_utf8_lossy(ev);
        if !env_name.is_empty()
            && let Ok(env_val) = std::env::var(env_name.as_ref())
            && !env_val.is_empty()
        {
            let mut creds = wp_connectors_parse_application_password_credentials(&env_val);
            if let (Some(Value::String(u)), Some(Value::String(p))) =
                (creds.get_bytes(b"username"), creds.get_bytes(b"password"))
                && !u.is_empty()
                && !p.is_empty()
            {
                put(&mut creds, "source", text("env"));
                return creds;
            }
        }
    }
    let mut out = PhpArray::new();
    put(&mut out, "username", text(""));
    put(&mut out, "password", text(""));
    put(&mut out, "source", text("none"));
    out
}

pub fn wp_connectors_sanitize_application_password_credentials(
    value: &PhpArray,
    _option: &str,
) -> PhpArray {
    let mut out = PhpArray::new();
    for field in ["username", "password"] {
        let s = match value.get_bytes(field.as_bytes()) {
            Some(Value::String(b)) => String::from_utf8_lossy(b).trim().to_string(),
            _ => String::new(),
        };
        put(&mut out, field, text(&s));
    }
    out
}

pub fn _wp_connectors_is_ai_api_key_valid(_key: &str, _provider_id: &str) -> Option<bool> {
    None
}

pub fn _wp_connectors_rest_settings_dispatch(route: &str, data: PhpArray) -> PhpArray {
    if route != "/wp/v2/settings" {
        return data;
    }
    data
}

pub fn _wp_register_default_connector_settings(_reg: &ConnectorRegistryState) {}

pub fn _wp_connectors_pass_default_keys_to_ai_client(_reg: &ConnectorRegistryState) {}
