//! The footnotes helpers of wp-includes/blocks.php: sanitizing the
//! `footnotes` post meta and registering that filter for users who may not
//! post unfiltered HTML.
use crate::comment::{addslashes, stripslashes};
use crate::kses::{KsesContext, kses_post};
use crate::strings::sanitize_key;
use std::sync::Arc;
use wprs_hooks::{Callback, HookContext};
use wprs_php::{Key, PhpArray, Value};

const HOOK: &str = "sanitize_post_meta_footnotes";
const CALLBACK: &str = "_wp_filter_post_meta_footnotes";

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn truthy(value: Option<&Value>) -> bool {
    value.is_some_and(Value::to_bool)
}

/// _wp_filter_post_meta_footnotes( $footnotes ): the JSON to store.
pub fn filter_post_meta_footnotes<C: KsesContext + HookContext>(
    ctx: &mut C,
    footnotes: &[u8],
) -> Result<Vec<u8>, String> {
    let decoded: Result<serde_json::Value, _> = serde_json::from_slice(footnotes);
    let Ok(decoded) = decoded else {
        return Ok(Vec::new());
    };
    let Value::Array(decoded) = Value::from_json(decoded) else {
        return Ok(Vec::new());
    };
    let mut sanitized = PhpArray::new();
    for (_, footnote) in decoded.iter() {
        let Value::Array(footnote) = footnote else {
            continue;
        };
        if !truthy(footnote.get(&key("content"))) || !truthy(footnote.get(&key("id"))) {
            continue;
        }
        let id = match footnote.get(&key("id")) {
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string_bytes(),
            None => Vec::new(),
        };
        let Value::String(content) = footnote
            .get(&key("content"))
            .cloned()
            .unwrap_or(Value::Null)
        else {
            return Err("footnote content that is not a string".into());
        };
        // wp_unslash( wp_filter_post_kses( wp_slash( $content ) ) )
        let slashed = addslashes(&content);
        let filtered = addslashes(
            &kses_post(ctx, &stripslashes(&slashed)).map_err(|_| "wp_kses failed".to_string())?,
        );
        let content = stripslashes(&filtered);
        let mut entry = PhpArray::new();
        entry.insert(key("id"), sanitize_key(ctx, &id));
        entry.insert(key("content"), Value::String(content));
        let next = sanitized.iter().count() as i64;
        sanitized.insert(Key::Int(next), Value::Array(entry));
    }
    wprs_php::functions_php::wp_json_encode(&Value::Array(sanitized), 0, 512)
        .ok_or_else(|| "wp_json_encode failed".to_string())
}

/// _wp_footnotes_kses_init_filters()
pub fn footnotes_kses_init_filters<C: KsesContext + HookContext + 'static>(ctx: &mut C) {
    let function = Arc::new(|ctx: &mut C, args: &[Value]| {
        let footnotes = match args.first() {
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string_bytes(),
            None => Vec::new(),
        };
        match filter_post_meta_footnotes(ctx, &footnotes) {
            Ok(json) => Value::String(json),
            Err(_) => Value::Bool(false),
        }
    });
    ctx.hooks().add(
        HOOK,
        CALLBACK,
        10,
        Callback {
            function,
            accepted_args: 1,
        },
    );
}

/// _wp_footnotes_remove_filters()
pub fn footnotes_remove_filters<C: HookContext>(ctx: &mut C) {
    ctx.hooks().remove(HOOK, CALLBACK, 10);
}

/// _wp_footnotes_kses_init(): `unfiltered_html` is current_user_can( 'unfiltered_html' ).
pub fn footnotes_kses_init<C: KsesContext + HookContext + 'static>(
    ctx: &mut C,
    unfiltered_html: bool,
) {
    footnotes_remove_filters(ctx);
    if !unfiltered_html {
        footnotes_kses_init_filters(ctx);
    }
}

/// _wp_footnotes_force_filtered_html_on_import_filter( $arg )
pub fn footnotes_force_filtered_html_on_import_filter<C: KsesContext + HookContext + 'static>(
    ctx: &mut C,
    arg: Value,
) -> Value {
    if arg.to_bool() {
        footnotes_kses_init_filters(ctx);
    }
    arg
}
