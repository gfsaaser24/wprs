//! Ports of wp-admin/includes/template.php (16 functions) and
//! wp-admin/includes/misc.php (14 functions).

use std::collections::BTreeSet;
use std::path::Path;

use wprs_formatting::escaping::{EscapeContext, esc_attr, esc_html};
use wprs_formatting::query_arg::add_query_arg;
use wprs_formatting::url::{UrlContext, esc_url};
use wprs_hooks::HookContext;
use wprs_php::{Key, PhpArray, Value};

use crate::admin::plugin_api::php_push;

#[derive(Debug, Default)]
pub(crate) struct AdminTemplateMiscState {
    pub wp_meta_boxes: PhpArray,
    pub wp_settings_sections: PhpArray,
    pub wp_settings_fields: PhpArray,
    pub wp_settings_errors: PhpArray,
    pub settings_updated: bool,
    pub current_screen_id: Option<String>,
    pub request_s: Option<String>,
    pub post_password: Option<String>,
    pub pagenow: String,
    pub admin_url_base: String,
    pub plugin_editor_file: String,
    pub plugin_editor_plugin: String,
    pub is_nginx: bool,
    pub is_caddy: bool,
    pub apache_mod_rewrite: bool,
    pub iis7_permalinks: bool,
    pub get_vars: PhpArray,
    pub post_vars: PhpArray,
    pub globals: PhpArray,
}

fn php_string(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn php_is_empty(v: &Value) -> bool {
    !v.to_bool()
}

fn esc_attr_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_attr(ctx, s.as_bytes())
        .map(|b| php_string(&b))
        .unwrap_or_else(|_| s.to_owned())
}

fn esc_html_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_html(ctx, s.as_bytes())
        .map(|b| php_string(&b))
        .unwrap_or_else(|_| s.to_owned())
}

fn wp_unslash_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                out.push(next);
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn rawurlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Port of `wp-admin/includes/template.php::convert_to_screen`.
pub(crate) fn convert_to_screen(hook_name: &str) -> (String, String) {
    let clean = hook_name.trim_end_matches(".php");
    if clean.is_empty() {
        return ("front".to_owned(), "front".to_owned());
    }
    if clean.starts_with("edit-") {
        return (clean.to_owned(), "edit".to_owned());
    }
    (clean.to_owned(), clean.to_owned())
}

/// Port of `wp-admin/includes/template.php::add_meta_box`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn add_meta_box(
    state: &mut AdminTemplateMiscState,
    id: &str,
    title: &str,
    callback: &str,
    screen: &Value,
    context: &str,
    priority: &str,
    callback_args: Value,
) {
    let screen_ids: Vec<String> = match screen {
        Value::Null | Value::Bool(false) => state.current_screen_id.iter().cloned().collect(),
        Value::String(b) if b.is_empty() => state.current_screen_id.iter().cloned().collect(),
        Value::String(b) => {
            let s = String::from_utf8_lossy(b);
            vec![convert_to_screen(&s).0]
        }
        Value::Array(arr) => {
            for (_, item) in arr.iter() {
                add_meta_box(
                    state,
                    id,
                    title,
                    callback,
                    item,
                    context,
                    priority,
                    callback_args.clone(),
                );
            }
            return;
        }
        _ => return,
    };

    for page in screen_ids {
        let mut title_owned = title.to_owned();
        let mut callback_owned = callback.to_owned();
        let mut args_owned = callback_args.clone();
        let mut prio = priority.to_owned();

        let pkey = Key::from_bytes(page.as_bytes().to_vec());
        let mut page_boxes = match state.wp_meta_boxes.get(&pkey).cloned() {
            Some(Value::Array(a)) => a,
            _ => PhpArray::new(),
        };
        let ckey = Key::from_bytes(context.as_bytes().to_vec());
        if page_boxes.get(&ckey).is_none() {
            page_boxes.insert(ckey.clone(), Value::Array(PhpArray::new()));
        }

        let context_keys: Vec<String> = page_boxes
            .iter()
            .map(|(k, _)| match k {
                Key::Int(i) => i.to_string(),
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
            })
            .collect();

        let mut early_return = false;
        'outer: for a_context in context_keys {
            for a_priority in ["high", "core", "default", "low"] {
                let existing = page_boxes
                    .get_bytes(a_context.as_bytes())
                    .and_then(|v| match v {
                        Value::Array(ctx_arr) => ctx_arr.get_bytes(a_priority.as_bytes()),
                        _ => None,
                    })
                    .and_then(|v| match v {
                        Value::Array(prio_arr) => prio_arr.get_bytes(id.as_bytes()),
                        _ => None,
                    })
                    .cloned();

                let Some(existing_val) = existing else {
                    continue;
                };
                if matches!(existing_val, Value::Null) {
                    continue;
                }

                if (prio == "core" || prio == "sorted") && existing_val == Value::Bool(false) {
                    early_return = true;
                    break 'outer;
                }

                if prio == "core" {
                    if a_priority == "default" {
                        let a_ckey = Key::from_bytes(a_context.as_bytes().to_vec());
                        if let Some(Value::Array(mut ctx_arr)) = page_boxes.get(&a_ckey).cloned() {
                            let mut core_arr = match ctx_arr.get_bytes(b"core").cloned() {
                                Some(Value::Array(a)) => a,
                                _ => PhpArray::new(),
                            };
                            core_arr.insert(
                                Key::from_bytes(id.as_bytes().to_vec()),
                                existing_val.clone(),
                            );
                            ctx_arr
                                .insert(Key::from_bytes(b"core".to_vec()), Value::Array(core_arr));
                            if let Some(Value::Array(mut def_arr)) =
                                ctx_arr.get_bytes(b"default").cloned()
                            {
                                def_arr.remove(&Key::from_bytes(id.as_bytes().to_vec()));
                                ctx_arr.insert(
                                    Key::from_bytes(b"default".to_vec()),
                                    Value::Array(def_arr),
                                );
                            }
                            page_boxes.insert(a_ckey, Value::Array(ctx_arr));
                        }
                    }
                    early_return = true;
                    break 'outer;
                }

                if prio.is_empty() {
                    prio = a_priority.to_owned();
                } else if prio == "sorted"
                    && let Value::Array(ref box_arr) = existing_val
                {
                    title_owned = box_arr
                        .get_bytes(b"title")
                        .map(php_string)
                        .unwrap_or_default();
                    callback_owned = box_arr
                        .get_bytes(b"callback")
                        .map(php_string)
                        .unwrap_or_default();
                    args_owned = box_arr.get_bytes(b"args").cloned().unwrap_or(Value::Null);
                }

                if prio != a_priority || context != a_context {
                    let a_ckey = Key::from_bytes(a_context.as_bytes().to_vec());
                    if let Some(Value::Array(mut ctx_arr)) = page_boxes.get(&a_ckey).cloned() {
                        if let Some(Value::Array(mut p_arr)) =
                            ctx_arr.get_bytes(a_priority.as_bytes()).cloned()
                        {
                            p_arr.remove(&Key::from_bytes(id.as_bytes().to_vec()));
                            ctx_arr.insert(
                                Key::from_bytes(a_priority.as_bytes().to_vec()),
                                Value::Array(p_arr),
                            );
                        }
                        page_boxes.insert(a_ckey, Value::Array(ctx_arr));
                    }
                }
            }
        }

        if early_return {
            state.wp_meta_boxes.insert(pkey, Value::Array(page_boxes));
            continue;
        }

        if prio.is_empty() {
            prio = "low".to_owned();
        }

        let mut ctx_arr = match page_boxes.get(&ckey).cloned() {
            Some(Value::Array(a)) => a,
            _ => PhpArray::new(),
        };
        let mut prio_arr = match ctx_arr.get_bytes(prio.as_bytes()).cloned() {
            Some(Value::Array(a)) => a,
            _ => PhpArray::new(),
        };

        let mut entry = PhpArray::new();
        entry.insert(
            Key::from_bytes(b"id".to_vec()),
            Value::String(id.as_bytes().to_vec()),
        );
        entry.insert(
            Key::from_bytes(b"title".to_vec()),
            Value::String(title_owned.into_bytes()),
        );
        entry.insert(
            Key::from_bytes(b"callback".to_vec()),
            Value::String(callback_owned.into_bytes()),
        );
        entry.insert(Key::from_bytes(b"args".to_vec()), args_owned);

        prio_arr.insert(Key::from_bytes(id.as_bytes().to_vec()), Value::Array(entry));
        ctx_arr.insert(
            Key::from_bytes(prio.as_bytes().to_vec()),
            Value::Array(prio_arr),
        );
        page_boxes.insert(ckey, Value::Array(ctx_arr));
        state.wp_meta_boxes.insert(pkey, Value::Array(page_boxes));
    }
}

/// Port of `wp-admin/includes/template.php::remove_meta_box`.
pub(crate) fn remove_meta_box(
    state: &mut AdminTemplateMiscState,
    id: &str,
    screen: &Value,
    context: &str,
) {
    let screen_ids: Vec<String> = match screen {
        Value::Null | Value::Bool(false) => state.current_screen_id.iter().cloned().collect(),
        Value::String(b) if b.is_empty() => state.current_screen_id.iter().cloned().collect(),
        Value::String(b) => {
            let s = String::from_utf8_lossy(b);
            vec![convert_to_screen(&s).0]
        }
        Value::Array(arr) => {
            for (_, item) in arr.iter() {
                remove_meta_box(state, id, item, context);
            }
            return;
        }
        _ => return,
    };

    for page in screen_ids {
        let pkey = Key::from_bytes(page.as_bytes().to_vec());
        let mut page_boxes = match state.wp_meta_boxes.get(&pkey).cloned() {
            Some(Value::Array(a)) => a,
            _ => PhpArray::new(),
        };
        let ckey = Key::from_bytes(context.as_bytes().to_vec());
        let mut ctx_arr = match page_boxes.get(&ckey).cloned() {
            Some(Value::Array(a)) => a,
            _ => PhpArray::new(),
        };
        for priority in ["high", "core", "default", "low"] {
            let pr_key = Key::from_bytes(priority.as_bytes().to_vec());
            let mut prio_arr = match ctx_arr.get(&pr_key).cloned() {
                Some(Value::Array(a)) => a,
                _ => PhpArray::new(),
            };
            prio_arr.insert(Key::from_bytes(id.as_bytes().to_vec()), Value::Bool(false));
            ctx_arr.insert(pr_key, Value::Array(prio_arr));
        }
        page_boxes.insert(ckey, Value::Array(ctx_arr));
        state.wp_meta_boxes.insert(pkey, Value::Array(page_boxes));
    }
}

/// Port of `wp-admin/includes/template.php::add_settings_section`.
pub(crate) fn add_settings_section(
    state: &mut AdminTemplateMiscState,
    id: &str,
    title: &str,
    callback: &str,
    page: &str,
    args: &PhpArray,
) {
    let mut section = PhpArray::new();
    section.insert(
        Key::from_bytes(b"id".to_vec()),
        Value::String(id.as_bytes().to_vec()),
    );
    section.insert(
        Key::from_bytes(b"title".to_vec()),
        Value::String(title.as_bytes().to_vec()),
    );
    section.insert(
        Key::from_bytes(b"callback".to_vec()),
        Value::String(callback.as_bytes().to_vec()),
    );
    section.insert(
        Key::from_bytes(b"before_section".to_vec()),
        Value::String(Vec::new()),
    );
    section.insert(
        Key::from_bytes(b"after_section".to_vec()),
        Value::String(Vec::new()),
    );
    section.insert(
        Key::from_bytes(b"section_class".to_vec()),
        Value::String(Vec::new()),
    );
    for (k, v) in args.iter() {
        section.insert(k.clone(), v.clone());
    }

    let resolved_page = match page {
        "misc" => "general",
        "privacy" => "reading",
        other => other,
    };

    let pkey = Key::from_bytes(resolved_page.as_bytes().to_vec());
    let mut page_sections = match state.wp_settings_sections.get(&pkey).cloned() {
        Some(Value::Array(a)) => a,
        _ => PhpArray::new(),
    };
    page_sections.insert(
        Key::from_bytes(id.as_bytes().to_vec()),
        Value::Array(section),
    );
    state
        .wp_settings_sections
        .insert(pkey, Value::Array(page_sections));
}

/// Port of `wp-admin/includes/template.php::add_settings_field`.
pub(crate) fn add_settings_field(
    state: &mut AdminTemplateMiscState,
    id: &str,
    title: &str,
    callback: &str,
    page: &str,
    section: &str,
    args: Value,
) {
    let resolved_page = match page {
        "misc" => "general",
        "privacy" => "reading",
        other => other,
    };

    let mut field = PhpArray::new();
    field.insert(
        Key::from_bytes(b"id".to_vec()),
        Value::String(id.as_bytes().to_vec()),
    );
    field.insert(
        Key::from_bytes(b"title".to_vec()),
        Value::String(title.as_bytes().to_vec()),
    );
    field.insert(
        Key::from_bytes(b"callback".to_vec()),
        Value::String(callback.as_bytes().to_vec()),
    );
    field.insert(Key::from_bytes(b"args".to_vec()), args);

    let pkey = Key::from_bytes(resolved_page.as_bytes().to_vec());
    let mut page_fields = match state.wp_settings_fields.get(&pkey).cloned() {
        Some(Value::Array(a)) => a,
        _ => PhpArray::new(),
    };
    let skey = Key::from_bytes(section.as_bytes().to_vec());
    let mut sec_fields = match page_fields.get(&skey).cloned() {
        Some(Value::Array(a)) => a,
        _ => PhpArray::new(),
    };
    sec_fields.insert(Key::from_bytes(id.as_bytes().to_vec()), Value::Array(field));
    page_fields.insert(skey, Value::Array(sec_fields));
    state
        .wp_settings_fields
        .insert(pkey, Value::Array(page_fields));
}

/// Port of `wp-admin/includes/template.php::add_settings_error`.
pub(crate) fn add_settings_error(
    state: &mut AdminTemplateMiscState,
    setting: &str,
    code: &str,
    message: &str,
    err_type: &str,
) {
    let mut entry = PhpArray::new();
    entry.insert(
        Key::from_bytes(b"setting".to_vec()),
        Value::String(setting.as_bytes().to_vec()),
    );
    entry.insert(
        Key::from_bytes(b"code".to_vec()),
        Value::String(code.as_bytes().to_vec()),
    );
    entry.insert(
        Key::from_bytes(b"message".to_vec()),
        Value::String(message.as_bytes().to_vec()),
    );
    entry.insert(
        Key::from_bytes(b"type".to_vec()),
        Value::String(err_type.as_bytes().to_vec()),
    );
    php_push(&mut state.wp_settings_errors, Value::Array(entry));
}

/// Port of `wp-admin/includes/template.php::get_settings_errors`.
pub(crate) fn get_settings_errors(state: &AdminTemplateMiscState, setting: &str) -> PhpArray {
    if state.wp_settings_errors.is_empty() {
        return PhpArray::new();
    }
    if !setting.is_empty() && setting != "0" {
        let mut filtered = PhpArray::new();
        for (_, details) in state.wp_settings_errors.iter() {
            if let Value::Array(arr) = details
                && arr
                    .get_bytes(b"setting")
                    .is_some_and(|v| matches!(v, Value::String(b) if b == setting.as_bytes()))
            {
                php_push(&mut filtered, details.clone());
            }
        }
        return filtered;
    }
    state.wp_settings_errors.clone()
}

/// Port of `wp-admin/includes/template.php::settings_errors`.
pub(crate) fn settings_errors<C: EscapeContext>(
    ctx: &mut C,
    state: &AdminTemplateMiscState,
    setting: &str,
    hide_on_update: bool,
) -> String {
    if hide_on_update && state.settings_updated {
        return String::new();
    }
    let errs = get_settings_errors(state, setting);
    if errs.is_empty() {
        return String::new();
    }
    let mut output = String::new();
    for (_, details) in errs.iter() {
        let Value::Array(arr) = details else {
            continue;
        };
        let code = arr.get_bytes(b"code").map(php_string).unwrap_or_default();
        let message = arr
            .get_bytes(b"message")
            .map(php_string)
            .unwrap_or_default();
        let mut err_type = arr.get_bytes(b"type").map(php_string).unwrap_or_default();
        if err_type == "updated" {
            err_type = "success".to_owned();
        }
        if matches!(err_type.as_str(), "error" | "success" | "warning" | "info") {
            err_type = format!("notice-{err_type}");
        }
        let css_id = format!("setting-error-{}", esc_attr_str(ctx, &code));
        let css_class = format!(
            "notice {} settings-error is-dismissible",
            esc_attr_str(ctx, &err_type)
        );
        output.push_str(&format!("<div id='{css_id}' class='{css_class}'> \n"));
        output.push_str(&format!("<p><strong>{message}</strong></p>"));
        output.push_str("</div> \n");
    }
    output
}

/// Port of `wp-admin/includes/template.php::get_submit_button`.
pub(crate) fn get_submit_button<C: EscapeContext>(
    ctx: &mut C,
    text: &str,
    btn_type: &Value,
    name: &str,
    wrap: bool,
    other_attributes: &Value,
) -> String {
    let types: Vec<String> = match btn_type {
        Value::Array(arr) => arr.iter().map(|(_, v)| php_string(v)).collect(),
        other => php_string(other)
            .split(' ')
            .map(ToOwned::to_owned)
            .collect(),
    };

    let mut classes: Vec<String> = vec!["button".to_owned()];
    for t in types {
        if t == "secondary" || t == "button-secondary" {
            continue;
        }
        if matches!(t.as_str(), "primary" | "small" | "large" | "compact") {
            classes.push(format!("button-{t}"));
        } else {
            classes.push(t);
        }
    }

    let mut seen = BTreeSet::new();
    let mut unique_classes = Vec::new();
    for c in classes {
        if !c.is_empty() && c != "0" && seen.insert(c.clone()) {
            unique_classes.push(c);
        }
    }
    let class = unique_classes.join(" ");

    let resolved_text = if !text.is_empty() && text != "0" {
        text
    } else {
        "Save Changes"
    };

    let mut id = name.to_owned();
    let mut attributes = String::new();
    match other_attributes {
        Value::Array(arr) => {
            if let Some(id_val) = arr.get_bytes(b"id")
                && !matches!(id_val, Value::Null)
            {
                id = php_string(id_val);
            }
            for (k, v) in arr.iter() {
                let k_str = match k {
                    Key::Int(i) => i.to_string(),
                    Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                };
                if k_str == "id" {
                    continue;
                }
                let v_esc = esc_attr_str(ctx, &php_string(v));
                attributes.push_str(&format!("{k_str}=\"{v_esc}\" "));
            }
        }
        other if !php_is_empty(other) => {
            attributes = php_string(other);
        }
        _ => {}
    }

    let name_attr = if !name.is_empty() && name != "0" {
        format!(" name=\"{}\"", esc_attr_str(ctx, name))
    } else {
        String::new()
    };
    let id_attr = if !id.is_empty() && id != "0" {
        format!(" id=\"{}\"", esc_attr_str(ctx, &id))
    } else {
        String::new()
    };

    let mut button = format!(
        "<input type=\"submit\"{name_attr}{id_attr} class=\"{}\" value=\"{}\" {attributes} />",
        esc_attr_str(ctx, &class),
        esc_attr_str(ctx, resolved_text),
    );
    if wrap {
        button = format!("<p class=\"submit\">{button}</p>");
    }
    button
}

/// Port of `wp-admin/includes/template.php::submit_button`.
pub(crate) fn submit_button<C: EscapeContext>(
    ctx: &mut C,
    text: &str,
    btn_type: &Value,
    name: &str,
    wrap: bool,
    other_attributes: &Value,
) -> String {
    get_submit_button(ctx, text, btn_type, name, wrap, other_attributes)
}

fn format_int_commas(n: i64) -> String {
    let neg = n < 0;
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if neg {
        out.push('-');
    }
    out.chars().rev().collect()
}

/// Port of `wp-admin/includes/template.php::wp_star_rating`.
pub(crate) fn wp_star_rating(args: &PhpArray) -> (String, String) {
    let rating_raw = args
        .get_bytes(b"rating")
        .map(php_string)
        .unwrap_or_else(|| "0".to_owned());
    let rating_type = args
        .get_bytes(b"type")
        .map(php_string)
        .unwrap_or_else(|| "rating".to_owned());
    let number: i64 = args
        .get_bytes(b"number")
        .map(|v| match v {
            Value::Int(i) => *i,
            Value::Float(f) => *f as i64,
            other => php_string(other).parse::<i64>().unwrap_or(0),
        })
        .unwrap_or(0);
    let echo = args.get_bytes(b"echo").is_none_or(Value::to_bool);

    let mut rating: f64 = rating_raw
        .replace(',', ".")
        .trim()
        .parse::<f64>()
        .unwrap_or(0.0);
    if rating_type == "percent" {
        rating = (rating / 10.0).round() / 2.0;
    }

    let full_stars = rating.floor() as i64;
    let half_stars = (rating - (full_stars as f64)).ceil() as i64;
    let empty_stars = 5 - full_stars - half_stars;

    let rating_fmt = format!("{rating:.1}");
    let title = if number != 0 {
        let num_fmt = format_int_commas(number);
        if number == 1 {
            format!("{rating_fmt} rating based on {num_fmt} rating")
        } else {
            format!("{rating_fmt} rating based on {num_fmt} ratings")
        }
    } else {
        format!("{rating_fmt} rating")
    };

    let mut output = String::new();
    output.push_str("<div class=\"star-rating\">");
    output.push_str(&format!(
        "<span class=\"screen-reader-text\">{title}</span>"
    ));
    for _ in 0..full_stars.max(0) {
        output.push_str("<div class=\"star star-full\" aria-hidden=\"true\"></div>");
    }
    for _ in 0..half_stars.max(0) {
        output.push_str("<div class=\"star star-half\" aria-hidden=\"true\"></div>");
    }
    for _ in 0..empty_stars.max(0) {
        output.push_str("<div class=\"star star-empty\" aria-hidden=\"true\"></div>");
    }
    output.push_str("</div>");

    let echoed = if echo { output.clone() } else { String::new() };
    (output, echoed)
}

/// Port of `wp-admin/includes/template.php::_local_storage_notice`.
pub(crate) fn local_storage_notice() -> String {
    let msg = "<p class=\"local-restore\">The backup of this post in your browser is different from the version below.<button type=\"button\" class=\"button restore-backup\">Restore the backup</button></p><p class=\"help\">This will replace the current editor content with the last backup version. You can use undo and redo in the editor to get the old content back or to return to the restored version.</p>";
    format!("<div id=\"local-storage-notice\" class=\"notice is-dismissible hidden\">{msg}</div>")
}

/// Port of `wp-admin/includes/template.php::_wp_posts_page_notice`.
pub(crate) fn wp_posts_page_notice() -> String {
    "<div class=\"notice notice-warning inline\"><p>You are currently editing the page that shows your latest posts.</p></div>".to_owned()
}

/// Port of `wp-admin/includes/template.php::_admin_search_query`.
pub(crate) fn admin_search_query<C: EscapeContext>(
    ctx: &mut C,
    state: &AdminTemplateMiscState,
) -> String {
    match state.request_s.as_deref() {
        Some(s) => esc_attr_str(ctx, &wp_unslash_str(s)),
        None => String::new(),
    }
}

/// Port of `wp-admin/includes/template.php::wp_comment_trashnotice`.
pub(crate) fn wp_comment_trashnotice() -> String {
    "<div class=\"hidden\" id=\"trash-undo-holder\">\n\t<div class=\"trash-undo-inside\">\n\t\tComment by <strong></strong> moved to the Trash.\t\t<span class=\"undo untrash\"><a href=\"#\">Undo</a></span>\n\t</div>\n</div>\n<div class=\"hidden\" id=\"spam-undo-holder\">\n\t<div class=\"spam-undo-inside\">\n\t\tComment by <strong></strong> marked as spam.\t\t<span class=\"undo unspam\"><a href=\"#\">Undo</a></span>\n\t</div>\n</div>\n\t".to_owned()
}

/// Port of `wp-admin/includes/template.php::the_post_password`.
pub(crate) fn the_post_password<C: EscapeContext>(
    ctx: &mut C,
    state: &AdminTemplateMiscState,
) -> String {
    match state.post_password.as_deref() {
        Some(pw) => esc_attr_str(ctx, pw),
        None => String::new(),
    }
}

/// Port of `wp-admin/includes/misc.php::extract_from_markers`.
pub(crate) fn extract_from_markers(filename: &str, marker: &str) -> PhpArray {
    let mut result = PhpArray::new();
    let Ok(bytes) = std::fs::read(Path::new(filename)) else {
        return result;
    };
    let text = String::from_utf8_lossy(&bytes);
    let end_pat = format!("# END {marker}");
    let begin_pat = format!("# BEGIN {marker}");

    let mut state = false;
    for line in text.split('\n') {
        if line.contains(&end_pat) {
            state = false;
        }
        if state {
            if line.starts_with('#') {
                continue;
            }
            php_push(&mut result, Value::String(line.as_bytes().to_vec()));
        }
        if line.contains(&begin_pat) {
            state = true;
        }
    }
    result
}

/// Port of `wp-admin/includes/misc.php::insert_with_markers`.
pub(crate) fn insert_with_markers(filename: &str, marker: &str, insertion: &Value) -> bool {
    let path = Path::new(filename);
    if !path.exists()
        && std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(path)
            .is_err()
    {
        return false;
    }

    let mut insertion_lines: Vec<String> = match insertion {
        Value::Array(arr) => arr.iter().map(|(_, v)| php_string(v)).collect(),
        other => php_string(other)
            .split('\n')
            .map(ToOwned::to_owned)
            .collect(),
    };

    let instructions = vec![
        format!("# The directives (lines) between \"BEGIN {marker}\" and \"END {marker}\" are"),
        "# dynamically generated, and should only be modified via WordPress filters.".to_owned(),
        "# Any changes to the directives between these markers will be overwritten.".to_owned(),
    ];

    let mut full_insertion = instructions;
    full_insertion.append(&mut insertion_lines);

    let start_marker = format!("# BEGIN {marker}");
    let end_marker = format!("# END {marker}");

    let Ok(existing_bytes) = std::fs::read(path) else {
        return false;
    };
    let existing_text = String::from_utf8_lossy(&existing_bytes);
    let mut lines: Vec<String> = Vec::new();
    if existing_text.is_empty() {
        lines.push(String::new());
    } else {
        for piece in existing_text.split('\n') {
            lines.push(piece.trim_end_matches('\r').to_owned());
        }
    }

    let mut pre_lines = Vec::new();
    let mut post_lines = Vec::new();
    let mut existing_lines = Vec::new();
    let mut found_marker = false;
    let mut found_end_marker = false;

    for line in lines {
        if !found_marker && line.contains(&start_marker) {
            found_marker = true;
            continue;
        } else if !found_end_marker && line.contains(&end_marker) {
            found_end_marker = true;
            continue;
        }
        if !found_marker {
            pre_lines.push(line);
        } else if found_end_marker {
            post_lines.push(line);
        } else {
            existing_lines.push(line);
        }
    }

    if existing_lines == full_insertion {
        return true;
    }

    let mut merged = Vec::new();
    merged.extend(pre_lines);
    merged.push(start_marker);
    merged.extend(full_insertion);
    merged.push(end_marker);
    merged.extend(post_lines);
    let new_data = merged.join("\n");

    std::fs::write(path, new_data.as_bytes()).is_ok()
}

fn insert_tree_path(tree: &mut PhpArray, segments: &[&str], leaf_value: &str) {
    if segments.is_empty() {
        return;
    }
    let key = Key::from_bytes(segments[0].as_bytes().to_vec());
    if segments.len() == 1 {
        tree.insert(key, Value::String(leaf_value.as_bytes().to_vec()));
    } else {
        let mut child = match tree.get(&key).cloned() {
            Some(Value::Array(a)) => a,
            _ => PhpArray::new(),
        };
        insert_tree_path(&mut child, &segments[1..], leaf_value);
        tree.insert(key, Value::Array(child));
    }
}

/// Port of `wp-admin/includes/misc.php::wp_make_theme_file_tree`.
pub(crate) fn wp_make_theme_file_tree(allowed_files: &PhpArray) -> PhpArray {
    let mut tree_list = PhpArray::new();
    for (k, _) in allowed_files.iter() {
        let file_name = match k {
            Key::Int(i) => i.to_string(),
            Key::String(b) => String::from_utf8_lossy(b).into_owned(),
        };
        let parts: Vec<&str> = file_name.split('/').collect();
        insert_tree_path(&mut tree_list, &parts, &file_name);
    }
    tree_list
}

/// Port of `wp-admin/includes/misc.php::wp_make_plugin_file_tree`.
pub(crate) fn wp_make_plugin_file_tree(plugin_editable_files: &PhpArray) -> PhpArray {
    let mut tree_list = PhpArray::new();
    for (_, v) in plugin_editable_files.iter() {
        let plugin_file = php_string(v);
        let stripped = match plugin_file.find('/') {
            Some(pos) if pos > 0 => &plugin_file[pos + 1..],
            _ => plugin_file.as_str(),
        };
        let parts: Vec<&str> = stripped.split('/').collect();
        insert_tree_path(&mut tree_list, &parts, &plugin_file);
    }
    tree_list
}

/// Port of `wp-admin/includes/misc.php::wp_print_plugin_file_tree`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn wp_print_plugin_file_tree<C: EscapeContext + UrlContext + HookContext>(
    ctx: &mut C,
    state: &AdminTemplateMiscState,
    tree: &Value,
    label: &str,
    level: i64,
    size: i64,
    index: i64,
    out: &mut String,
) {
    if let Value::Array(arr) = tree {
        let mut idx: i64 = 0;
        let sz = arr.iter().count() as i64;
        for (k, plugin_file) in arr.iter() {
            idx += 1;
            let k_label = match k {
                Key::Int(i) => i.to_string(),
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
            };
            if !matches!(plugin_file, Value::Array(_)) {
                wp_print_plugin_file_tree(ctx, state, plugin_file, &k_label, level, idx, sz, out);
                continue;
            }
            out.push_str("\t\t\t<li role=\"treeitem\" aria-expanded=\"true\" tabindex=\"-1\"\n");
            out.push_str(&format!(
                "\t\t\t\taria-level=\"{}\"\n",
                esc_attr_str(ctx, &level.to_string())
            ));
            out.push_str(&format!(
                "\t\t\t\taria-setsize=\"{}\"\n",
                esc_attr_str(ctx, &sz.to_string())
            ));
            out.push_str(&format!(
                "\t\t\t\taria-posinset=\"{}\">\n",
                esc_attr_str(ctx, &idx.to_string())
            ));
            out.push_str(&format!(
                "\t\t\t\t<span class=\"folder-label\">{} <span class=\"screen-reader-text\">\n",
                esc_html_str(ctx, &k_label)
            ));
            out.push_str("\t\t\t\t\tfolder\t\t\t\t</span><span aria-hidden=\"true\" class=\"icon\"></span></span>\n");
            out.push_str("\t\t\t\t<ul role=\"group\" class=\"tree-folder\">");
            wp_print_plugin_file_tree(ctx, state, plugin_file, "", level + 1, idx, sz, out);
            out.push_str("</ul>\n");
            out.push_str("\t\t\t</li>\n");
            out.push_str("\t\t\t");
        }
    } else {
        let tree_str = php_string(tree);
        let base = if state.admin_url_base.is_empty() {
            "http://127.0.0.1:8889/wp-admin/"
        } else {
            state.admin_url_base.as_str()
        };
        let editor_url = format!(
            "{}plugin-editor.php",
            if base.ends_with('/') {
                base.to_owned()
            } else {
                format!("{base}/")
            }
        );
        let url_bytes = add_query_arg(
            ctx,
            &[
                (
                    b"file".to_vec(),
                    Value::String(rawurlencode(&tree_str).into_bytes()),
                ),
                (
                    b"plugin".to_vec(),
                    Value::String(rawurlencode(&state.plugin_editor_plugin).into_bytes()),
                ),
            ],
            editor_url.as_bytes(),
        )
        .unwrap_or_else(|_| editor_url.into_bytes());
        let escaped_url = esc_url(
            ctx,
            Value::String(url_bytes),
            Value::Null,
            Value::String(b"display".to_vec()),
        )
        .map(|v| php_string(&v))
        .unwrap_or_default();

        let is_current = state.plugin_editor_file == tree_str;
        let cls = if is_current { "current-file" } else { "" };
        let tab = if is_current { "0" } else { "-1" };

        out.push_str(&format!(
            "\t\t<li role=\"none\" class=\"{}\">\n",
            esc_attr_str(ctx, cls)
        ));
        out.push_str(&format!(
            "\t\t\t<a role=\"treeitem\" tabindex=\"{}\"\n",
            esc_attr_str(ctx, tab)
        ));
        out.push_str(&format!("\t\t\t\thref=\"{escaped_url}\"\n"));
        out.push_str(&format!(
            "\t\t\t\taria-level=\"{}\"\n",
            esc_attr_str(ctx, &level.to_string())
        ));
        out.push_str(&format!(
            "\t\t\t\taria-setsize=\"{}\"\n",
            esc_attr_str(ctx, &size.to_string())
        ));
        out.push_str(&format!(
            "\t\t\t\taria-posinset=\"{}\">\n",
            esc_attr_str(ctx, &index.to_string())
        ));
        out.push_str("\t\t\t\t");
        if is_current {
            out.push_str(&format!(
                "<span class=\"notice notice-info\">{}</span>",
                esc_html_str(ctx, label)
            ));
        } else {
            out.push_str(&esc_html_str(ctx, label));
        }
        out.push_str("\t\t\t</a>\n");
        out.push_str("\t\t</li>\n");
        out.push_str("\t\t");
    }
}

/// Port of `wp-admin/includes/misc.php::wp_reset_vars`.
pub(crate) fn wp_reset_vars(state: &mut AdminTemplateMiscState, vars: &PhpArray) {
    for (_, v) in vars.iter() {
        let var = php_string(v);
        let val = match state.post_vars.get_bytes(var.as_bytes()) {
            Some(pv) if !php_is_empty(pv) => pv.clone(),
            _ => match state.get_vars.get_bytes(var.as_bytes()) {
                Some(gv) if !php_is_empty(gv) => gv.clone(),
                _ => Value::String(Vec::new()),
            },
        };
        state.globals.insert(Key::from_bytes(var.into_bytes()), val);
    }
}

/// Port of `wp-admin/includes/misc.php::show_message`.
pub(crate) fn show_message(message: &str, error_data: Option<&str>) -> String {
    let text = match error_data {
        Some(data) if !data.is_empty() && data != "0" => format!("{message}: {data}"),
        _ => message.to_owned(),
    };
    format!("<p>{text}</p>\n")
}

/// Port of `wp-admin/includes/misc.php::wp_admin_viewport_meta`.
pub(crate) fn wp_admin_viewport_meta<C: EscapeContext>(ctx: &mut C, viewport_meta: &str) -> String {
    if viewport_meta.is_empty() || viewport_meta == "0" {
        return String::new();
    }
    format!(
        "<meta name=\"viewport\" content=\"{}\">",
        esc_attr_str(ctx, viewport_meta)
    )
}

/// Port of `wp-admin/includes/misc.php::wp_page_reload_on_back_button_js`.
pub(crate) fn wp_page_reload_on_back_button_js() -> String {
    "\t<script>\n\t\tif ( typeof performance !== 'undefined' && performance.navigation && performance.navigation.type === 2 ) {\n\t\t\tdocument.location.reload( true );\n\t\t}\n\t</script>\n\t".to_owned()
}

/// Port of `wp-admin/includes/misc.php::wp_heartbeat_set_suspension`.
pub(crate) fn wp_heartbeat_set_suspension(
    state: &AdminTemplateMiscState,
    mut settings: PhpArray,
) -> PhpArray {
    if state.pagenow == "post.php" || state.pagenow == "post-new.php" {
        settings.insert(
            Key::from_bytes(b"suspension".to_vec()),
            Value::String(b"disable".to_vec()),
        );
    }
    settings
}

/// Port of `wp-admin/includes/misc.php::_wp_privacy_settings_filter_draft_page_titles`.
pub(crate) fn wp_privacy_settings_filter_draft_page_titles(
    state: &AdminTemplateMiscState,
    title: &str,
    post_status: &str,
) -> String {
    if post_status == "draft" && state.current_screen_id.as_deref() == Some("privacy") {
        format!("{title} (Draft)")
    } else {
        title.to_owned()
    }
}

/// Port of `wp-admin/includes/misc.php::got_mod_rewrite`.
pub(crate) fn got_mod_rewrite(state: &AdminTemplateMiscState) -> bool {
    state.apache_mod_rewrite
}

/// Port of `wp-admin/includes/misc.php::got_url_rewrite`.
pub(crate) fn got_url_rewrite(state: &AdminTemplateMiscState) -> bool {
    got_mod_rewrite(state) || state.is_nginx || state.is_caddy || state.iis7_permalinks
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PhpTok {
    Char(u8),
    Ident(String),
    ObjOp,
    Other(String),
}

fn tokenize_php_subset(src: &str) -> Vec<PhpTok> {
    let bytes = src.as_bytes();
    let mut i = 0;
    let mut in_php = false;
    let mut tokens = Vec::new();

    while i < bytes.len() {
        if !in_php {
            if bytes[i..].starts_with(b"<?php") {
                tokens.push(PhpTok::Other("<?php".to_owned()));
                i += 5;
                in_php = true;
                if i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
            } else {
                let start = i;
                while i < bytes.len() && !bytes[i..].starts_with(b"<?php") {
                    i += 1;
                }
                tokens.push(PhpTok::Other(
                    String::from_utf8_lossy(&bytes[start..i]).into_owned(),
                ));
            }
            continue;
        }

        if bytes[i..].starts_with(b"?>") {
            tokens.push(PhpTok::Other("?>".to_owned()));
            i += 2;
            in_php = false;
            continue;
        }

        let b = bytes[i];
        if b.is_ascii_whitespace() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            tokens.push(PhpTok::Other(
                String::from_utf8_lossy(&bytes[start..i]).into_owned(),
            ));
            continue;
        }

        if bytes[i..].starts_with(b"//") || b == b'#' {
            let start = i;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            tokens.push(PhpTok::Other(
                String::from_utf8_lossy(&bytes[start..i]).into_owned(),
            ));
            continue;
        }

        if bytes[i..].starts_with(b"/*") {
            let start = i;
            i += 2;
            while i + 1 < bytes.len() && !bytes[i..].starts_with(b"*/") {
                i += 1;
            }
            if i + 1 < bytes.len() {
                i += 2;
            } else {
                i = bytes.len();
            }
            tokens.push(PhpTok::Other(
                String::from_utf8_lossy(&bytes[start..i]).into_owned(),
            ));
            continue;
        }

        if b == b'\'' || b == b'"' {
            let quote = b;
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            tokens.push(PhpTok::Other(
                String::from_utf8_lossy(&bytes[start..i]).into_owned(),
            ));
            continue;
        }

        if bytes[i..].starts_with(b"->") {
            tokens.push(PhpTok::ObjOp);
            i += 2;
            continue;
        }

        if b == b'$' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            tokens.push(PhpTok::Other(
                String::from_utf8_lossy(&bytes[start..i]).into_owned(),
            ));
            continue;
        }

        if b.is_ascii_alphabetic() || b == b'_' || b >= 0x80 {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] >= 0x80)
            {
                i += 1;
            }
            let word = String::from_utf8_lossy(&bytes[start..i]).into_owned();
            let lower = word.to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "function"
                    | "class"
                    | "if"
                    | "else"
                    | "elseif"
                    | "for"
                    | "foreach"
                    | "while"
                    | "switch"
                    | "return"
                    | "echo"
                    | "array"
                    | "isset"
                    | "empty"
                    | "unset"
                    | "new"
                    | "require"
                    | "require_once"
                    | "include"
                    | "include_once"
                    | "list"
            ) {
                tokens.push(PhpTok::Other(word));
            } else {
                tokens.push(PhpTok::Ident(word));
            }
            continue;
        }

        tokens.push(PhpTok::Char(b));
        i += 1;
    }

    tokens
}

/// Port of `wp-admin/includes/misc.php::wp_doc_link_parse`.
pub(crate) fn wp_doc_link_parse(content: &str) -> PhpArray {
    if content.is_empty() || content == "0" {
        return PhpArray::new();
    }
    let tokens = tokenize_php_subset(content);
    let count = tokens.len();
    let mut functions = Vec::new();
    let mut ignore_functions = BTreeSet::new();

    if count >= 3 {
        for t in 0..(count - 2) {
            if let PhpTok::Ident(ref name) = tokens[t]
                && (tokens[t + 1] == PhpTok::Char(b'(') || tokens[t + 2] == PhpTok::Char(b'('))
            {
                let is_def = t >= 2
                    && matches!(
                        &tokens[t - 2],
                        PhpTok::Other(w) if w == "function" || w == "class"
                    );
                let is_method = t >= 2 && tokens[t - 1] == PhpTok::ObjOp;
                if is_def || is_method {
                    ignore_functions.insert(name.clone());
                }
                functions.push(name.clone());
            }
        }
    }

    functions.sort();
    functions.dedup();

    let mut out = PhpArray::new();
    for f in functions {
        if !ignore_functions.contains(&f) {
            php_push(&mut out, Value::String(f.into_bytes()));
        }
    }
    out
}
