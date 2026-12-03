//! WordPress settings registration API from pinned wp-includes/option.php:
//! register_setting, unregister_setting, get_registered_settings,
//! filter_default_option, register_initial_settings, wp_prime_option_caches_by_group.

use std::sync::Arc;
use wprs_formatting::query_arg::wp_parse_args;
use wprs_hooks::{
    Callback, HookContext, apply_filters, deprecated_argument, do_action, doing_it_wrong,
};
use wprs_php::{Key, PhpArray, Value};

use crate::{OptionError, OptionsContext};

#[derive(Debug, Default, Clone)]
pub struct SettingsRegistry {
    pub new_allowed_options: PhpArray,
    pub wp_registered_settings: PhpArray,
}

pub trait SettingsContext: HookContext {
    fn settings(&mut self) -> &mut SettingsRegistry;
    fn wp_debug(&self) -> bool {
        false
    }
    fn is_multisite(&self) -> bool {
        false
    }
    fn add_sanitize_callback(&mut self, option_name: &str, callback: &Value) {
        let hook = format!("sanitize_option_{option_name}");
        if let Some(id_bytes) = wprs_hooks::filter_build_unique_id(hook.as_bytes(), callback, 10) {
            let id = String::from_utf8_lossy(&id_bytes).into_owned();
            self.hooks().add(
                &hook,
                &id,
                10,
                Callback {
                    function: Arc::new(|_, args| args.first().cloned().unwrap_or(Value::Null)),
                    accepted_args: 1,
                },
            );
        }
    }
    fn remove_sanitize_callback(&mut self, option_name: &str, callback: &Value) {
        let hook = format!("sanitize_option_{option_name}");
        if let Some(id_bytes) = wprs_hooks::filter_build_unique_id(hook.as_bytes(), callback, 10) {
            let id = String::from_utf8_lossy(&id_bytes).into_owned();
            self.hooks().remove(&hook, &id, 10);
        }
    }
}

fn s(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn is_php_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Bool(b) => !*b,
        Value::Int(n) => *n == 0,
        Value::Float(f) => *f == 0.0,
        Value::String(bytes) => bytes.is_empty() || bytes == b"0",
        Value::Array(arr) => arr.is_empty(),
        Value::Object { .. } => false,
    }
}

fn php_array_push(arr: &mut PhpArray, val: Value) {
    let next = arr
        .iter()
        .filter_map(|(k, _)| match k {
            Key::Int(n) => Some(*n),
            Key::String(_) => None,
        })
        .max()
        .map_or(0, |m| m + 1);
    arr.insert(Key::Int(next), val);
}

fn rename_deprecated_group<'a, C: SettingsContext>(
    ctx: &mut C,
    function_name: &[u8],
    option_group: &'a str,
) -> &'a str {
    if option_group == "misc" {
        deprecated_argument(
            ctx,
            function_name,
            b"3.0.0",
            b"The \"misc\" options group has been removed. Use another settings group.",
            ctx.wp_debug(),
        );
        "general"
    } else if option_group == "privacy" {
        deprecated_argument(
            ctx,
            function_name,
            b"3.5.0",
            b"The \"privacy\" options group has been removed. Use another settings group.",
            ctx.wp_debug(),
        );
        "reading"
    } else {
        option_group
    }
}

/// wp-includes/option.php::register_setting
pub fn register_setting<C: SettingsContext + 'static>(
    ctx: &mut C,
    option_group: &str,
    option_name: &str,
    mut args: Value,
    args_is_callable: bool,
) {
    let mut defaults = PhpArray::new();
    defaults.insert(Key::from_bytes(b"type".to_vec()), s("string"));
    defaults.insert(Key::from_bytes(b"group".to_vec()), s(option_group));
    defaults.insert(Key::from_bytes(b"label".to_vec()), s(""));
    defaults.insert(Key::from_bytes(b"description".to_vec()), s(""));
    defaults.insert(Key::from_bytes(b"sanitize_callback".to_vec()), Value::Null);
    defaults.insert(
        Key::from_bytes(b"show_in_rest".to_vec()),
        Value::Bool(false),
    );

    if args_is_callable {
        let mut wrapped = PhpArray::new();
        wrapped.insert(Key::from_bytes(b"sanitize_callback".to_vec()), args);
        args = Value::Array(wrapped);
    }

    let defaults_val = Value::Array(defaults);
    let filtered = apply_filters(
        ctx,
        "register_setting_args",
        args,
        &[defaults_val.clone(), s(option_group), s(option_name)],
    );
    let parsed = wp_parse_args(ctx, &filtered, &defaults_val);

    let show_in_rest = parsed.get_bytes(b"show_in_rest");
    let is_array_type =
        matches!(parsed.get_bytes(b"type"), Some(Value::String(b)) if b == b"array");
    let show_in_rest_enabled = !matches!(show_in_rest, Some(Value::Bool(false)) | None);
    if show_in_rest_enabled && is_array_type {
        let has_items = match show_in_rest {
            Some(Value::Array(sir)) => match sir.get_bytes(b"schema") {
                Some(Value::Array(schema)) => schema
                    .get_bytes(b"items")
                    .is_some_and(|v| !matches!(v, Value::Null)),
                _ => false,
            },
            _ => false,
        };
        if !has_items {
            doing_it_wrong(
                ctx,
                b"register_setting",
                b"When registering an \"array\" setting to show in the REST API, you must specify the schema for each array item in \"show_in_rest.schema.items\".",
                b"5.4.0",
                ctx.wp_debug(),
            );
        }
    }

    let group = rename_deprecated_group(ctx, b"register_setting", option_group);

    let group_key = Key::from_bytes(group.as_bytes().to_vec());
    {
        let allowed = &mut ctx.settings().new_allowed_options;
        if !matches!(allowed.get(&group_key), Some(Value::Array(_))) {
            allowed.insert(group_key.clone(), Value::Array(PhpArray::new()));
        }
        if let Some(Value::Array(list)) = allowed.get_mut(&group_key) {
            php_array_push(list, s(option_name));
        }
    }

    if let Some(cb) = parsed.get_bytes(b"sanitize_callback")
        && !is_php_empty(cb)
    {
        ctx.add_sanitize_callback(option_name, cb);
    }

    if parsed.get_bytes(b"default").is_some() {
        ctx.hooks().add(
            &format!("default_option_{option_name}"),
            "filter_default_option",
            10,
            Callback {
                function: Arc::new(|ctx: &mut C, args: &[Value]| {
                    let default_val = args.first().cloned().unwrap_or(Value::Bool(false));
                    let opt = match args.get(1) {
                        Some(Value::String(bytes)) => String::from_utf8_lossy(bytes).into_owned(),
                        _ => String::new(),
                    };
                    let passed = match args.get(2) {
                        Some(v) => !is_php_empty(v),
                        None => false,
                    };
                    filter_default_option(ctx, default_val, &opt, passed)
                }),
                accepted_args: 3,
            },
        );
    }

    do_action(
        ctx,
        "register_setting",
        &[s(group), s(option_name), Value::Array(parsed.clone())],
    );

    ctx.settings().wp_registered_settings.insert(
        Key::from_bytes(option_name.as_bytes().to_vec()),
        Value::Array(parsed),
    );
}

/// wp-includes/option.php::unregister_setting
pub fn unregister_setting<C: SettingsContext>(
    ctx: &mut C,
    option_group: &str,
    option_name: &str,
    deprecated: &Value,
) {
    let group = rename_deprecated_group(ctx, b"unregister_setting", option_group);
    let group_key = Key::from_bytes(group.as_bytes().to_vec());
    let target = s(option_name);
    if let Some(Value::Array(list)) = ctx.settings().new_allowed_options.get_mut(&group_key) {
        let found_key = list
            .iter()
            .find(|(_, v)| **v == target)
            .map(|(k, _)| k.clone());
        if let Some(k) = found_key {
            list.remove(&k);
        }
    }

    if deprecated != &Value::String(Vec::new()) {
        deprecated_argument(
            ctx,
            b"unregister_setting",
            b"4.7.0",
            b"<code>$sanitize_callback</code> is deprecated. The callback from <code>register_setting()</code> is used instead.",
            ctx.wp_debug(),
        );
        ctx.remove_sanitize_callback(option_name, deprecated);
    }

    let opt_key = Key::from_bytes(option_name.as_bytes().to_vec());
    let existing = ctx
        .settings()
        .wp_registered_settings
        .get(&opt_key)
        .filter(|v| !matches!(v, Value::Null))
        .cloned();

    if let Some(entry) = existing {
        if let Value::Array(ref arr) = entry {
            if let Some(cb) = arr.get_bytes(b"sanitize_callback")
                && !is_php_empty(cb)
            {
                ctx.remove_sanitize_callback(option_name, cb);
            }
            if arr.get_bytes(b"default").is_some() {
                ctx.hooks().remove(
                    &format!("default_option_{option_name}"),
                    "filter_default_option",
                    10,
                );
            }
        }
        do_action(ctx, "unregister_setting", &[s(group), s(option_name)]);
        ctx.settings().wp_registered_settings.remove(&opt_key);
    }
}

/// wp-includes/option.php::get_registered_settings
pub fn get_registered_settings<C: SettingsContext>(ctx: &mut C) -> PhpArray {
    ctx.settings().wp_registered_settings.clone()
}

/// wp-includes/option.php::filter_default_option
pub fn filter_default_option<C: SettingsContext>(
    ctx: &mut C,
    default_value: Value,
    option: &str,
    passed_default: bool,
) -> Value {
    if passed_default {
        return default_value;
    }
    let Some(entry) = ctx
        .settings()
        .wp_registered_settings
        .get_bytes(option.as_bytes())
    else {
        return default_value;
    };
    if is_php_empty(entry) {
        return default_value;
    }
    if let Value::Array(arr) = entry {
        arr.get_bytes(b"default").cloned().unwrap_or(Value::Null)
    } else {
        default_value
    }
}

/// wp-includes/option.php::wp_prime_option_caches_by_group
pub fn wp_prime_option_caches_by_group<C: OptionsContext + SettingsContext>(
    ctx: &mut C,
    option_group: &str,
) -> Result<(), OptionError> {
    let names: Option<Vec<String>> = ctx
        .settings()
        .new_allowed_options
        .get_bytes(option_group.as_bytes())
        .and_then(|v| match v {
            Value::Array(arr) => Some(
                arr.iter()
                    .filter_map(|(_, val)| match val {
                        Value::String(b) => Some(String::from_utf8_lossy(b).into_owned()),
                        _ => None,
                    })
                    .collect(),
            ),
            _ => None,
        });
    if let Some(names) = names {
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        crate::prime(ctx, &refs)?;
    }
    Ok(())
}

fn arr(pairs: &[(&str, Value)]) -> Value {
    let mut out = PhpArray::new();
    for (k, v) in pairs {
        out.insert(Key::from_bytes(k.as_bytes().to_vec()), v.clone());
    }
    Value::Array(out)
}

fn str_list(items: &[&str]) -> Value {
    let mut out = PhpArray::new();
    for item in items {
        php_array_push(&mut out, s(item));
    }
    Value::Array(out)
}

/// wp-includes/option.php::register_initial_settings
pub fn register_initial_settings<C: SettingsContext + 'static>(ctx: &mut C) {
    let multisite = ctx.is_multisite();

    register_setting(
        ctx,
        "general",
        "blogname",
        arr(&[
            ("show_in_rest", arr(&[("name", s("title"))])),
            ("type", s("string")),
            ("label", s("Title")),
            ("description", s("Site title.")),
        ]),
        false,
    );
    register_setting(
        ctx,
        "general",
        "blogdescription",
        arr(&[
            ("show_in_rest", arr(&[("name", s("description"))])),
            ("type", s("string")),
            ("label", s("Tagline")),
            ("description", s("Site tagline.")),
        ]),
        false,
    );
    if !multisite {
        register_setting(
            ctx,
            "general",
            "siteurl",
            arr(&[
                (
                    "show_in_rest",
                    arr(&[("name", s("url")), ("schema", arr(&[("format", s("uri"))]))]),
                ),
                ("type", s("string")),
                ("description", s("Site URL.")),
            ]),
            false,
        );
        register_setting(
            ctx,
            "general",
            "admin_email",
            arr(&[
                (
                    "show_in_rest",
                    arr(&[
                        ("name", s("email")),
                        ("schema", arr(&[("format", s("email"))])),
                    ]),
                ),
                ("type", s("string")),
                (
                    "description",
                    s("This address is used for admin purposes, like new user notification."),
                ),
            ]),
            false,
        );
    }
    register_setting(
        ctx,
        "general",
        "timezone_string",
        arr(&[
            ("show_in_rest", arr(&[("name", s("timezone"))])),
            ("type", s("string")),
            ("description", s("A city in the same timezone as you.")),
        ]),
        false,
    );
    register_setting(
        ctx,
        "general",
        "date_format",
        arr(&[
            ("show_in_rest", Value::Bool(true)),
            ("type", s("string")),
            ("description", s("A date format for all date strings.")),
        ]),
        false,
    );
    register_setting(
        ctx,
        "general",
        "time_format",
        arr(&[
            ("show_in_rest", Value::Bool(true)),
            ("type", s("string")),
            ("description", s("A time format for all time strings.")),
        ]),
        false,
    );
    register_setting(
        ctx,
        "general",
        "start_of_week",
        arr(&[
            ("show_in_rest", Value::Bool(true)),
            ("type", s("integer")),
            (
                "description",
                s("A day number of the week that the week should start on."),
            ),
        ]),
        false,
    );
    register_setting(
        ctx,
        "general",
        "WPLANG",
        arr(&[
            ("show_in_rest", arr(&[("name", s("language"))])),
            ("type", s("string")),
            ("description", s("WordPress locale code.")),
            ("default", s("en_US")),
        ]),
        false,
    );
    register_setting(
        ctx,
        "writing",
        "use_smilies",
        arr(&[
            ("show_in_rest", Value::Bool(true)),
            ("type", s("boolean")),
            (
                "description",
                s("Convert emoticons like :-) and :-P to graphics on display."),
            ),
            ("default", Value::Bool(true)),
        ]),
        false,
    );
    register_setting(
        ctx,
        "writing",
        "default_category",
        arr(&[
            ("show_in_rest", Value::Bool(true)),
            ("type", s("integer")),
            ("description", s("Default post category.")),
        ]),
        false,
    );
    register_setting(
        ctx,
        "writing",
        "default_post_format",
        arr(&[
            ("show_in_rest", Value::Bool(true)),
            ("type", s("string")),
            ("description", s("Default post format.")),
        ]),
        false,
    );
    register_setting(
        ctx,
        "reading",
        "posts_per_page",
        arr(&[
            ("show_in_rest", Value::Bool(true)),
            ("type", s("integer")),
            ("label", s("Maximum posts per page")),
            ("description", s("Blog pages show at most.")),
            ("default", Value::Int(10)),
        ]),
        false,
    );
    register_setting(
        ctx,
        "reading",
        "show_on_front",
        arr(&[
            ("show_in_rest", Value::Bool(true)),
            ("type", s("string")),
            ("label", s("Show on front")),
            ("description", s("What to show on the front page")),
        ]),
        false,
    );
    register_setting(
        ctx,
        "reading",
        "page_on_front",
        arr(&[
            ("show_in_rest", Value::Bool(true)),
            ("type", s("integer")),
            ("label", s("Page on front")),
            (
                "description",
                s("The ID of the page that should be displayed on the front page"),
            ),
        ]),
        false,
    );
    register_setting(
        ctx,
        "reading",
        "page_for_posts",
        arr(&[
            ("show_in_rest", Value::Bool(true)),
            ("type", s("integer")),
            (
                "description",
                s("The ID of the page that should display the latest posts"),
            ),
        ]),
        false,
    );
    register_setting(
        ctx,
        "discussion",
        "default_ping_status",
        arr(&[
            (
                "show_in_rest",
                arr(&[("schema", arr(&[("enum", str_list(&["open", "closed"]))]))]),
            ),
            ("type", s("string")),
            (
                "description",
                s(
                    "Allow link notifications from other blogs (pingbacks and trackbacks) on new articles.",
                ),
            ),
        ]),
        false,
    );
    register_setting(
        ctx,
        "discussion",
        "default_comment_status",
        arr(&[
            (
                "show_in_rest",
                arr(&[("schema", arr(&[("enum", str_list(&["open", "closed"]))]))]),
            ),
            ("type", s("string")),
            ("label", s("Allow comments on new posts")),
            (
                "description",
                s("Allow people to submit comments on new posts."),
            ),
        ]),
        false,
    );
}
