//! Ports of `WP_REST_Abilities_V1_Run_Controller` and `WP_REST_Abilities_V1_List_Controller`
//! from pinned:
//! - `wp-includes/rest-api/endpoints/class-wp-rest-abilities-v1-run-controller.php`
//! - `wp-includes/rest-api/endpoints/class-wp-rest-abilities-v1-list-controller.php`
//!
//! Also includes the supporting `wp_prepare_json_schema_for_client` /
//! `wp_get_json_schema_allowed_keywords` helpers from `wp-includes/json-schema.php`
//! and ability filtering helpers from `wp-includes/abilities-api.php`.

use crate::controller::WpRestController;
use crate::request::WpRestRequest;
use crate::response::WpRestResponse;
use crate::rest_misc::rest_is_field_included;
use crate::schema::{rest_sanitize_value_from_schema, rest_validate_value_from_schema};
use crate::search_controller::RestOutcome;
use crate::server_registry::{RestServerRegistry, register_rest_route};
use std::collections::HashSet;
use wprs_formatting::deep::urlencode_deep;
use wprs_formatting::escaping::EscapeContext;
use wprs_formatting::query_arg::add_query_arg;
use wprs_formatting::url::UrlContext;
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::{Key, PhpArray, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn assoc(entries: Vec<(&str, Value)>) -> PhpArray {
    let mut arr = PhpArray::new();
    for (k, v) in entries {
        arr.insert(key(k), v);
    }
    arr
}

fn list_of_strs(items: &[&str]) -> Value {
    let mut arr = PhpArray::new();
    for (i, item) in items.iter().enumerate() {
        arr.insert(Key::Int(i as i64), text(item));
    }
    Value::Array(arr)
}

fn php_empty(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !*b,
        Value::Int(n) => *n == 0,
        Value::Float(f) => *f == 0.0,
        Value::String(s) => s.is_empty() || s == b"0",
        Value::Array(a) => a.iter().next().is_none(),
        Value::Object { .. } => false,
    }
}

fn is_wp_error(v: &Value) -> bool {
    matches!(v, Value::Object { class, .. } if class == "WP_Error")
}

fn wp_error_has_errors(v: &Value) -> bool {
    match v {
        Value::Object { class, properties } if class == "WP_Error" => properties
            .get(&key("code"))
            .is_some_and(|c| !matches!(c, Value::Null) && !c.to_string_bytes().is_empty()),
        _ => false,
    }
}

fn wp_error_object(code: &str, message: &str, status: Option<i64>) -> Value {
    let data = match status {
        Some(s) => Value::Array(assoc(vec![("status", Value::Int(s))])),
        None => Value::String(Vec::new()),
    };
    let props = assoc(vec![
        ("code", text(code)),
        ("message", text(message)),
        ("data", data),
    ]);
    Value::Object {
        class: "WP_Error".into(),
        properties: props,
    }
}

fn wp_error_add_status(mut err: Value, status: i64) -> Value {
    if let Value::Object {
        ref class,
        ref mut properties,
    } = err
        && class == "WP_Error"
    {
        properties.insert(
            key("data"),
            Value::Array(assoc(vec![("status", Value::Int(status))])),
        );
    }
    err
}

fn instance_callable(class: &str, method: &str) -> Value {
    let mut arr = PhpArray::new();
    arr.insert(
        Key::Int(0),
        Value::Object {
            class: class.into(),
            properties: PhpArray::new(),
        },
    );
    arr.insert(Key::Int(1), text(method));
    Value::Array(arr)
}

fn is_numeric_array(arr: &PhpArray) -> bool {
    let mut has_any = false;
    for (k, _) in arr.iter() {
        has_any = true;
        if !matches!(k, Key::Int(_)) {
            return false;
        }
    }
    has_any
}

fn php_array_merge(a: &PhpArray, b: &PhpArray) -> PhpArray {
    let mut out = PhpArray::new();
    let mut next_int = 0i64;
    for part in [a, b] {
        for (k, v) in part.iter() {
            match k {
                Key::Int(_) => {
                    out.insert(Key::Int(next_int), v.clone());
                    next_int += 1;
                }
                Key::String(_) => {
                    out.insert(k.clone(), v.clone());
                }
            }
        }
    }
    out
}

fn array_to_query_pairs(arr: &PhpArray) -> Vec<(Vec<u8>, Value)> {
    arr.iter()
        .map(|(k, v)| {
            let kb = match k {
                Key::Int(n) => n.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            };
            (kb, v.clone())
        })
        .collect()
}

/// Port of `wp-includes/json-schema.php::wp_get_json_schema_allowed_keywords()`.
pub fn wp_get_json_schema_allowed_keywords<C: HookContext>(
    ctx: &mut C,
    schema_profile: &str,
) -> Vec<Vec<u8>> {
    let rest_keywords: Vec<Vec<u8>> = wprs_model::rest_schema::rest_get_allowed_schema_keywords()
        .iter()
        .map(|(_, v)| v.to_string_bytes())
        .collect();

    let keywords = if schema_profile == "draft-04" {
        let mut out: Vec<Vec<u8>> = vec![b"$schema".to_vec(), b"id".to_vec(), b"$ref".to_vec()];
        out.extend(rest_keywords);
        out.extend([
            b"required".to_vec(),
            b"allOf".to_vec(),
            b"not".to_vec(),
            b"definitions".to_vec(),
            b"dependencies".to_vec(),
            b"additionalItems".to_vec(),
        ]);
        out
    } else {
        rest_keywords
    };

    let mut arr = PhpArray::new();
    for (i, kw) in keywords.iter().enumerate() {
        arr.insert(Key::Int(i as i64), Value::String(kw.clone()));
    }
    let filtered = apply_filters(
        ctx,
        "wp_json_schema_allowed_keywords",
        Value::Array(arr),
        &[text(schema_profile)],
    );
    match filtered {
        Value::Array(a) => a.iter().map(|(_, v)| v.to_string_bytes()).collect(),
        _ => keywords,
    }
}

/// Port of `wp-includes/json-schema.php::wp_prepare_json_schema_for_client()`.
pub fn wp_prepare_json_schema_for_client<C: HookContext>(
    ctx: &mut C,
    schema: &PhpArray,
    schema_profile: &str,
) -> PhpArray {
    let allowed: HashSet<Vec<u8>> = wp_get_json_schema_allowed_keywords(ctx, schema_profile)
        .into_iter()
        .collect();
    prepare_json_schema_with_allowed(schema, &allowed)
}

fn prepare_json_schema_with_allowed(schema: &PhpArray, allowed: &HashSet<Vec<u8>>) -> PhpArray {
    let mut work = schema.clone();

    if matches!(work.get(&key("type")), Some(Value::String(t)) if t == b"object")
        && let Some(Value::Array(default_arr)) = work.get(&key("default"))
        && default_arr.iter().next().is_none()
    {
        work.insert(
            key("default"),
            Value::Object {
                class: "stdClass".into(),
                properties: PhpArray::new(),
            },
        );
    }

    // array_intersect_key($schema, $allowed_keywords)
    let mut out = PhpArray::new();
    for (k, v) in work.iter() {
        let kb = match k {
            Key::Int(n) => n.to_string().into_bytes(),
            Key::String(s) => s.clone(),
        };
        if allowed.contains(&kb) {
            out.insert(k.clone(), v.clone());
        }
    }

    // Collect draft-03 per-property `required: true` flags into parent `required` array.
    if let Some(Value::Array(props)) = out.get(&key("properties")).cloned() {
        let has_required_array = matches!(out.get(&key("required")), Some(Value::Array(_)));
        let mut required: Vec<String> = Vec::new();
        let mut new_props = PhpArray::new();
        for (prop_key, prop_val) in props.iter() {
            let mut next_val = prop_val.clone();
            if let Value::Array(mut prop_schema) = next_val.clone()
                && !is_numeric_array(&prop_schema)
                && let Some(&Value::Bool(req_flag)) = prop_schema.get(&key("required"))
            {
                if !has_required_array && req_flag {
                    let prop_name = match prop_key {
                        Key::Int(n) => n.to_string(),
                        Key::String(s) => String::from_utf8_lossy(s).into_owned(),
                    };
                    required.push(prop_name);
                }
                prop_schema.remove(&key("required"));
                next_val = Value::Array(prop_schema);
            }
            new_props.insert(prop_key.clone(), next_val);
        }
        out.insert(key("properties"), Value::Array(new_props));
        if !has_required_array && !required.is_empty() {
            let mut req_arr = PhpArray::new();
            for (i, r) in required.iter().enumerate() {
                req_arr.insert(Key::Int(i as i64), text(r));
            }
            out.insert(key("required"), Value::Array(req_arr));
        }
    }

    // Drop boolean `required` outside of an object's property list.
    if matches!(out.get(&key("required")), Some(Value::Bool(_))) {
        out.remove(&key("required"));
    }

    // Sub-schema maps.
    for kw in [
        "properties",
        "patternProperties",
        "definitions",
        "dependencies",
    ] {
        if let Some(Value::Array(map)) = out.get(&key(kw)).cloned() {
            let mut new_map = PhpArray::new();
            for (ck, cv) in map.iter() {
                let next_cv = match cv {
                    Value::Array(child) if !is_numeric_array(child) => {
                        Value::Array(prepare_json_schema_with_allowed(child, allowed))
                    }
                    other => other.clone(),
                };
                new_map.insert(ck.clone(), next_cv);
            }
            out.insert(key(kw), Value::Array(new_map));
        }
    }

    // Single sub-schema keywords.
    for kw in ["not", "additionalProperties", "additionalItems"] {
        if let Some(Value::Array(child)) = out.get(&key(kw)).cloned()
            && !is_numeric_array(&child)
        {
            out.insert(
                key(kw),
                Value::Array(prepare_json_schema_with_allowed(&child, allowed)),
            );
        }
    }

    // Items: single schema or tuple array of schemas.
    if let Some(Value::Array(items)) = out.get(&key("items")).cloned() {
        if !is_numeric_array(&items) {
            out.insert(
                key("items"),
                Value::Array(prepare_json_schema_with_allowed(&items, allowed)),
            );
        } else {
            let mut new_items = PhpArray::new();
            for (ik, iv) in items.iter() {
                let next_iv = match iv {
                    Value::Array(item_schema) if !is_numeric_array(item_schema) => {
                        Value::Array(prepare_json_schema_with_allowed(item_schema, allowed))
                    }
                    other => other.clone(),
                };
                new_items.insert(ik.clone(), next_iv);
            }
            out.insert(key("items"), Value::Array(new_items));
        }
    }

    // Array-of-schemas keywords.
    for kw in ["anyOf", "oneOf", "allOf"] {
        if let Some(Value::Array(subs)) = out.get(&key(kw)).cloned() {
            let mut new_subs = PhpArray::new();
            for (sk, sv) in subs.iter() {
                let next_sv = match sv {
                    Value::Array(sub_schema) if !is_numeric_array(sub_schema) => {
                        Value::Array(prepare_json_schema_with_allowed(sub_schema, allowed))
                    }
                    other => other.clone(),
                };
                new_subs.insert(sk.clone(), next_sv);
            }
            out.insert(key(kw), Value::Array(new_subs));
        }
    }

    out
}

/// Port of `wp-includes/abilities-api.php::_wp_get_abilities_match_meta()`.
pub fn wp_get_abilities_match_meta(meta: &PhpArray, conditions: &PhpArray) -> bool {
    for (k, cond_val) in conditions.iter() {
        let Some(meta_val) = meta.get(k) else {
            return false;
        };
        if let Value::Array(cond_arr) = cond_val {
            let Value::Array(meta_arr) = meta_val else {
                return false;
            };
            if !wp_get_abilities_match_meta(meta_arr, cond_arr) {
                return false;
            }
        } else if meta_val != cond_val {
            return false;
        }
    }
    true
}

/// Representation of a registered `WP_Ability` consumed by the Abilities REST controllers.
#[derive(Clone, Debug)]
pub struct RestAbilitySpec {
    pub name: String,
    pub label: String,
    pub description: String,
    pub category: String,
    pub input_schema: PhpArray,
    pub output_schema: PhpArray,
    pub meta: PhpArray,
}

impl RestAbilitySpec {
    /// Builds a `RestAbilitySpec` with `WP_Ability::prepare_properties()` meta defaults applied.
    pub fn with_default_meta(
        name: String,
        label: String,
        description: String,
        category: String,
        input_schema: PhpArray,
        output_schema: PhpArray,
        raw_meta: PhpArray,
    ) -> Self {
        let default_annotations = assoc(vec![
            ("readonly", Value::Null),
            ("destructive", Value::Null),
            ("idempotent", Value::Null),
        ]);
        let mut meta = php_array_merge(
            &assoc(vec![(
                "annotations",
                Value::Array(default_annotations.clone()),
            )]),
            &raw_meta,
        );
        let merged_ann = match meta.get(&key("annotations")) {
            Some(Value::Array(a)) => php_array_merge(&default_annotations, a),
            _ => default_annotations,
        };
        meta.insert(key("annotations"), Value::Array(merged_ann));

        let public_opt = match meta.get(&key("public")) {
            Some(Value::Bool(b)) => Some(*b),
            _ => None,
        };
        let show_in_rest = match meta.get(&key("show_in_rest")) {
            Some(Value::Bool(b)) => *b,
            _ => public_opt.unwrap_or(false),
        };
        let public = public_opt.unwrap_or(false);
        meta.insert(key("show_in_rest"), Value::Bool(show_in_rest));
        meta.insert(key("public"), Value::Bool(public));

        Self {
            name,
            label,
            description,
            category,
            input_schema,
            output_schema,
            meta,
        }
    }

    /// `WP_Ability::get_name()`.
    pub fn get_name(&self) -> &str {
        &self.name
    }

    /// `WP_Ability::get_label()`.
    pub fn get_label(&self) -> &str {
        &self.label
    }

    /// `WP_Ability::get_description()`.
    pub fn get_description(&self) -> &str {
        &self.description
    }

    /// `WP_Ability::get_category()`.
    pub fn get_category(&self) -> &str {
        &self.category
    }

    /// `WP_Ability::get_input_schema()`.
    pub fn get_input_schema(&self) -> &PhpArray {
        &self.input_schema
    }

    /// `WP_Ability::get_output_schema()`.
    pub fn get_output_schema(&self) -> &PhpArray {
        &self.output_schema
    }

    /// `WP_Ability::get_meta()`.
    pub fn get_meta(&self) -> &PhpArray {
        &self.meta
    }

    /// `WP_Ability::get_meta_item( $key, $default_value = null )`.
    pub fn get_meta_item(&self, item_key: &str) -> Value {
        self.meta
            .get(&key(item_key))
            .cloned()
            .unwrap_or(Value::Null)
    }

    /// Returns the `annotations` meta sub-array.
    pub fn annotations(&self) -> PhpArray {
        match self.get_meta_item("annotations") {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        }
    }
}

/// Default port of `WP_Ability::normalize_input( $input = null )`.
pub fn default_ability_normalize_input<C: HookContext>(
    ctx: &mut C,
    ability: &RestAbilitySpec,
    mut input: Value,
) -> Value {
    if matches!(input, Value::Null)
        && let Some(def) = ability.input_schema.get(&key("default"))
    {
        input = def.clone();
    }
    let ability_obj = Value::Object {
        class: "WP_Ability".into(),
        properties: assoc(vec![("name", text(&ability.name))]),
    };
    apply_filters(
        ctx,
        "wp_ability_normalize_input",
        input,
        &[text(&ability.name), ability_obj],
    )
}

/// Default port of `WP_Ability::validate_input( $input = null )`.
pub fn default_ability_validate_input<C: EscapeContext + UrlContext>(
    ctx: &mut C,
    ability: &RestAbilitySpec,
    input: &Value,
) -> Value {
    if ability.input_schema.iter().next().is_none() {
        if matches!(input, Value::Null) {
            return Value::Bool(true);
        }
        return wp_error_object(
            "ability_missing_input_schema",
            &format!(
                "Ability \"{}\" does not define an input schema required to validate the provided input.",
                ability.name
            ),
            None,
        );
    }

    let is_valid =
        match rest_validate_value_from_schema(ctx, input, &ability.input_schema, b"input") {
            Ok(()) => Value::Bool(true),
            Err(err) => {
                let reason = String::from_utf8_lossy(&err.message);
                wp_error_object(
                    "ability_invalid_input",
                    &format!(
                        "Ability \"{}\" has invalid input. Reason: {}",
                        ability.name, reason
                    ),
                    None,
                )
            }
        };

    let validity = apply_filters(
        ctx,
        "wp_ability_validate_input",
        is_valid,
        &[input.clone(), text(&ability.name)],
    );
    if matches!(validity, Value::Bool(false)) {
        return wp_error_object("ability_invalid_input", "Invalid input.", None);
    }
    if wp_error_has_errors(&validity) {
        return validity;
    }
    Value::Bool(true)
}

/// Port of `WP_Ability::check_permissions( $input = null )`.
pub fn default_ability_check_permissions<C: HookContext>(
    ctx: &mut C,
    ability: &RestAbilitySpec,
    input: &Value,
    permission: Value,
) -> Value {
    let ability_obj = Value::Object {
        class: "WP_Ability".into(),
        properties: assoc(vec![("name", text(&ability.name))]),
    };
    let result = apply_filters(
        ctx,
        "wp_ability_permission_result",
        permission,
        &[text(&ability.name), input.clone(), ability_obj],
    );
    if !matches!(result, Value::Bool(_)) && !is_wp_error(&result) {
        return Value::Bool(false);
    }
    result
}

/// Port of `WP_Ability::do_execute( $input = null )`.
pub fn default_ability_do_execute<C: HookContext>(
    ctx: &mut C,
    ability: &RestAbilitySpec,
    input: &Value,
    exec_fn: impl FnOnce(&Value) -> Value,
) -> Value {
    let result = exec_fn(input);
    let ability_obj = Value::Object {
        class: "WP_Ability".into(),
        properties: assoc(vec![("name", text(&ability.name))]),
    };
    apply_filters(
        ctx,
        "wp_ability_execute_result",
        result,
        &[text(&ability.name), input.clone(), ability_obj],
    )
}

/// Port of `WP_Ability::validate_output( $output )`.
pub fn default_ability_validate_output<C: EscapeContext + UrlContext>(
    ctx: &mut C,
    ability: &RestAbilitySpec,
    output: &Value,
) -> Value {
    let is_valid = if ability.output_schema.iter().next().is_none() {
        Value::Bool(true)
    } else {
        match rest_validate_value_from_schema(ctx, output, &ability.output_schema, b"output") {
            Ok(()) => Value::Bool(true),
            Err(err) => {
                let reason = String::from_utf8_lossy(&err.message);
                wp_error_object(
                    "ability_invalid_output",
                    &format!(
                        "Ability \"{}\" has invalid output. Reason: {}",
                        ability.name, reason
                    ),
                    None,
                )
            }
        }
    };
    let validity = apply_filters(
        ctx,
        "wp_ability_validate_output",
        is_valid,
        &[output.clone(), text(&ability.name)],
    );
    if matches!(validity, Value::Bool(false)) {
        return wp_error_object("ability_invalid_output", "Invalid output.", None);
    }
    if wp_error_has_errors(&validity) {
        return validity;
    }
    Value::Bool(true)
}

/// Full port of `WP_Ability::execute( $input = null )` dispatching all 9 hooks
/// in exact WordPress 7.1.4 order.
pub fn default_ability_execute<C: EscapeContext + UrlContext>(
    ctx: &mut C,
    ability: &RestAbilitySpec,
    raw_input: Value,
    perm_fn: impl FnOnce(&Value) -> Value,
    exec_fn: impl FnOnce(&Value) -> Value,
) -> Value {
    let ability_obj = Value::Object {
        class: "WP_Ability".into(),
        properties: assoc(vec![("name", text(&ability.name))]),
    };

    // 1. wp_ability_invoked
    wprs_hooks::do_action(
        ctx,
        "wp_ability_invoked",
        &[text(&ability.name), raw_input.clone(), ability_obj.clone()],
    );

    // 2. wp_pre_execute_ability
    let sentinel = Value::Object {
        class: "WP_Filter_Sentinel".into(),
        properties: PhpArray::new(),
    };
    let pre = apply_filters(
        ctx,
        "wp_pre_execute_ability",
        sentinel.clone(),
        &[text(&ability.name), raw_input.clone(), ability_obj.clone()],
    );
    if pre != sentinel {
        return pre;
    }

    // 3. normalize_input -> wp_ability_normalize_input
    let input = default_ability_normalize_input(ctx, ability, raw_input);

    // 4. validate_input -> wp_ability_validate_input
    let valid_in = default_ability_validate_input(ctx, ability, &input);
    if is_wp_error(&valid_in) {
        return valid_in;
    }

    // 5. check_permissions -> wp_ability_permission_result
    let perm = default_ability_check_permissions(ctx, ability, &input, perm_fn(&input));
    if is_wp_error(&perm) {
        return perm;
    }
    if !matches!(perm, Value::Bool(true)) {
        return wp_error_object(
            "ability_invalid_permissions",
            &format!(
                "Ability \"{}\" does not have necessary permission.",
                ability.name
            ),
            None,
        );
    }

    // 6. wp_before_execute_ability
    wprs_hooks::do_action(
        ctx,
        "wp_before_execute_ability",
        &[text(&ability.name), input.clone(), ability_obj.clone()],
    );

    // 7. do_execute -> wp_ability_execute_result
    let result = default_ability_do_execute(ctx, ability, &input, exec_fn);
    if is_wp_error(&result) {
        return result;
    }

    // 8. validate_output -> wp_ability_validate_output
    let valid_out = default_ability_validate_output(ctx, ability, &result);
    if is_wp_error(&valid_out) {
        return valid_out;
    }

    // 9. wp_after_execute_ability
    wprs_hooks::do_action(
        ctx,
        "wp_after_execute_ability",
        &[text(&ability.name), input, result.clone(), ability_obj],
    );

    result
}

/// Default port of `wp_get_abilities( $args )` declarative filtering over a list of abilities.
pub fn filter_abilities(abilities: &[RestAbilitySpec], args: &PhpArray) -> Vec<RestAbilitySpec> {
    let category = match args.get(&key("category")) {
        Some(Value::String(s)) => String::from_utf8_lossy(s).into_owned(),
        _ => String::new(),
    };
    let namespace = match args.get(&key("namespace")) {
        Some(Value::String(s)) => {
            let raw = String::from_utf8_lossy(s);
            let trimmed = raw.trim_end_matches('/');
            format!("{trimmed}/")
        }
        _ => String::new(),
    };
    let meta = match args.get(&key("meta")) {
        Some(Value::Array(a)) => a.clone(),
        _ => PhpArray::new(),
    };

    let mut matched = Vec::new();
    for ability in abilities {
        if !category.is_empty() && ability.category != category {
            continue;
        }
        if !namespace.is_empty() && !ability.name.starts_with(&namespace) {
            continue;
        }
        if meta.iter().next().is_some() && !wp_get_abilities_match_meta(&ability.meta, &meta) {
            continue;
        }
        matched.push(ability.clone());
    }
    matched
}

/// Host context required by [`WpRestAbilitiesV1RunController`] and
/// [`WpRestAbilitiesV1ListController`].
pub trait RestAbilitiesContext: EscapeContext + UrlContext {
    fn additional_fields(&self) -> &PhpArray;
    fn invoke_additional_field_get(
        &mut self,
        callback: &Value,
        object: &PhpArray,
        field_name: &[u8],
        request: &WpRestRequest,
        object_type: &Value,
    ) -> Value;
    fn rest_api_init_done(&self) -> bool {
        true
    }

    fn is_user_logged_in(&self) -> bool;
    fn current_user_can(&self, cap: &str) -> bool;
    fn rest_url(&mut self, path: &str) -> String;

    fn has_ability(&self, name: &str) -> bool;
    fn get_ability(&self, name: &str) -> Option<RestAbilitySpec>;
    fn get_abilities(&mut self, args: &PhpArray) -> Vec<RestAbilitySpec>;

    fn ability_normalize_input(&mut self, ability: &RestAbilitySpec, input: Value) -> Value {
        default_ability_normalize_input(self, ability, input)
    }
    fn ability_validate_input(&mut self, ability: &RestAbilitySpec, input: &Value) -> Value {
        default_ability_validate_input(self, ability, input)
    }
    fn ability_check_permissions(&mut self, ability: &RestAbilitySpec, input: &Value) -> Value;
    fn ability_execute(&mut self, ability: &RestAbilitySpec, input: Value) -> Value;
}

/// Port of `WP_REST_Abilities_V1_Run_Controller`.
#[derive(Clone, Debug)]
pub struct WpRestAbilitiesV1RunController {
    pub base: WpRestController,
}

impl Default for WpRestAbilitiesV1RunController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestAbilitiesV1RunController {
    pub fn new() -> Self {
        let mut base = WpRestController::new();
        base.namespace = text("wp-abilities/v1");
        base.rest_base = text("abilities");
        Self { base }
    }

    fn auth_required_code<C: RestAbilitiesContext>(ctx: &C) -> i64 {
        if ctx.is_user_logged_in() { 403 } else { 401 }
    }

    /// `WP_REST_Abilities_V1_Run_Controller::register_routes()`.
    pub fn register_routes<C: RestAbilitiesContext>(
        &self,
        ctx: &mut C,
        server: &mut RestServerRegistry,
    ) {
        let init_done = ctx.rest_api_init_done();
        let rest_base =
            String::from_utf8_lossy(&self.base.rest_base.to_string_bytes()).into_owned();
        let route = format!("/{rest_base}/(?P<name>[a-zA-Z0-9\\-\\/]+?)/run");

        let route_common_args = assoc(vec![(
            "name",
            Value::Array(assoc(vec![
                ("description", text("Unique identifier for the ability.")),
                ("type", text("string")),
                ("pattern", text("^[a-zA-Z0-9\\-\\/]+$")),
            ])),
        )]);

        let endpoint = assoc(vec![
            ("methods", text("GET, POST, PUT, PATCH, DELETE")),
            (
                "callback",
                instance_callable("WP_REST_Abilities_V1_Run_Controller", "execute_ability"),
            ),
            (
                "permission_callback",
                instance_callable(
                    "WP_REST_Abilities_V1_Run_Controller",
                    "check_ability_permissions",
                ),
            ),
            ("args", Value::Array(self.get_run_args())),
        ]);

        let mut route_args = PhpArray::new();
        route_args.insert(key("args"), Value::Array(route_common_args));
        route_args.insert(Key::Int(0), Value::Array(endpoint));
        route_args.insert(
            key("schema"),
            instance_callable("WP_REST_Abilities_V1_Run_Controller", "get_run_schema"),
        );

        register_rest_route(
            ctx,
            server,
            &self.base.namespace,
            &text(&route),
            &Value::Array(route_args),
            false,
            init_done,
        );
    }

    /// `WP_REST_Abilities_V1_Run_Controller::execute_ability( $request )`.
    pub fn execute_ability<C: RestAbilitiesContext>(
        &self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> RestOutcome {
        let name_val = request.get_param(ctx, &text("name"));
        let name = if matches!(name_val, Value::Null) {
            String::new()
        } else {
            String::from_utf8_lossy(&name_val.to_string_bytes()).into_owned()
        };
        let ability = if ctx.has_ability(&name) {
            ctx.get_ability(&name)
        } else {
            None
        };
        let Some(ability) = ability else {
            return RestOutcome::Error(wp_error_object(
                "rest_ability_not_found",
                "Ability not found.",
                Some(404),
            ));
        };

        let input = self.get_input_from_request(request);
        let result = ctx.ability_execute(&ability, input);
        if is_wp_error(&result) {
            return RestOutcome::Error(result);
        }

        RestOutcome::Response(WpRestResponse::new(
            result,
            &Value::Int(200),
            Value::Array(PhpArray::new()),
        ))
    }

    /// `WP_REST_Abilities_V1_Run_Controller::validate_request_method( $request_method, $annotations )`.
    pub fn validate_request_method(&self, request_method: &str, annotations: &PhpArray) -> Value {
        let readonly = annotations
            .get(&key("readonly"))
            .is_some_and(|v| !php_empty(v));
        let destructive = annotations
            .get(&key("destructive"))
            .is_some_and(|v| !php_empty(v));
        let idempotent = annotations
            .get(&key("idempotent"))
            .is_some_and(|v| !php_empty(v));

        let expected_method = if readonly {
            "GET"
        } else if destructive && idempotent {
            "DELETE"
        } else {
            "POST"
        };

        if expected_method == request_method {
            return Value::Bool(true);
        }

        let error_message = match expected_method {
            "GET" => "Read-only abilities require GET method.",
            "DELETE" => "Abilities that perform destructive actions require DELETE method.",
            _ => "Abilities that perform updates require POST method.",
        };

        wp_error_object("rest_ability_invalid_method", error_message, Some(405))
    }

    /// `WP_REST_Abilities_V1_Run_Controller::check_ability_permissions( $request )`.
    pub fn check_ability_permissions<C: RestAbilitiesContext>(
        &self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> Value {
        let name_val = request.get_param(ctx, &text("name"));
        let name = if matches!(name_val, Value::Null) {
            String::new()
        } else {
            String::from_utf8_lossy(&name_val.to_string_bytes()).into_owned()
        };
        let ability = if ctx.has_ability(&name) {
            ctx.get_ability(&name)
        } else {
            None
        };
        let Some(ability) = ability else {
            return wp_error_object("rest_ability_not_found", "Ability not found.", Some(404));
        };
        if php_empty(&ability.get_meta_item("show_in_rest")) {
            return wp_error_object("rest_ability_not_found", "Ability not found.", Some(404));
        }

        let method = String::from_utf8_lossy(request.get_method()).into_owned();
        let is_valid = self.validate_request_method(&method, &ability.annotations());
        if is_wp_error(&is_valid) {
            return is_valid;
        }

        let input = self.get_input_from_request(request);
        let input = ctx.ability_normalize_input(&ability, input);
        if is_wp_error(&input) {
            return self.ensure_error_status(input, 400);
        }

        let is_valid = ctx.ability_validate_input(&ability, &input);
        if is_wp_error(&is_valid) {
            return self.ensure_error_status(is_valid, 400);
        }

        let result = ctx.ability_check_permissions(&ability, &input);
        let auth_code = Self::auth_required_code(ctx);
        if is_wp_error(&result) {
            return wp_error_add_status(result, auth_code);
        }
        if php_empty(&result) {
            return wp_error_object(
                "rest_ability_cannot_execute",
                "Sorry, you are not allowed to execute this ability.",
                Some(auth_code),
            );
        }

        Value::Bool(true)
    }

    /// `WP_REST_Abilities_V1_Run_Controller::ensure_error_status( $error, $status )`.
    pub fn ensure_error_status(&self, error: Value, status: i64) -> Value {
        let has_status = match &error {
            Value::Object { class, properties } if class == "WP_Error" => {
                match properties.get(&key("data")) {
                    Some(Value::Array(a)) => a
                        .get(&key("status"))
                        .is_some_and(|v| !matches!(v, Value::Null)),
                    _ => false,
                }
            }
            _ => return error,
        };
        if !has_status {
            return wp_error_add_status(error, status);
        }
        error
    }

    /// `WP_REST_Abilities_V1_Run_Controller::get_input_from_request( $request )`.
    pub fn get_input_from_request(&self, request: &mut WpRestRequest) -> Value {
        let method = request.get_method();
        if method == b"GET" || method == b"DELETE" {
            let query_params = request.get_query_params();
            return match query_params {
                Value::Array(a) => a.get(&key("input")).cloned().unwrap_or(Value::Null),
                _ => Value::Null,
            };
        }

        let json_params = request.get_json_params();
        match json_params {
            Value::Array(a) => a.get(&key("input")).cloned().unwrap_or(Value::Null),
            _ => Value::Null,
        }
    }

    /// `WP_REST_Abilities_V1_Run_Controller::sanitize_input_for_ability( $input, $request )`.
    pub fn sanitize_input_for_ability<C: RestAbilitiesContext>(
        &self,
        ctx: &mut C,
        input: Value,
        request: &mut WpRestRequest,
    ) -> Value {
        let name_val = request.get_param(ctx, &text("name"));
        let name = if matches!(name_val, Value::Null) {
            String::new()
        } else {
            String::from_utf8_lossy(&name_val.to_string_bytes()).into_owned()
        };
        let ability = if ctx.has_ability(&name) {
            ctx.get_ability(&name)
        } else {
            None
        };
        let Some(ability) = ability else {
            return input;
        };

        self.coerce_input_to_schema(ctx, input, &ability)
    }

    /// `WP_REST_Abilities_V1_Run_Controller::coerce_input_to_schema( $input, $ability )`.
    pub fn coerce_input_to_schema<C: RestAbilitiesContext>(
        &self,
        ctx: &mut C,
        input: Value,
        ability: &RestAbilitySpec,
    ) -> Value {
        if matches!(input, Value::Null) {
            return input;
        }
        if ability.input_schema.iter().next().is_none() {
            return input;
        }
        if is_wp_error(&ctx.ability_validate_input(ability, &input)) {
            return input;
        }

        let sanitized =
            rest_sanitize_value_from_schema(ctx, &input, &ability.input_schema, b"input");
        if self.input_contains_error(&sanitized) {
            return input;
        }

        sanitized
    }

    /// `WP_REST_Abilities_V1_Run_Controller::input_contains_error( $value )`.
    pub fn input_contains_error(&self, value: &Value) -> bool {
        if is_wp_error(value) {
            return true;
        }
        if let Value::Array(arr) = value {
            for (_, item) in arr.iter() {
                if self.input_contains_error(item) {
                    return true;
                }
            }
        }
        false
    }

    /// `WP_REST_Abilities_V1_Run_Controller::get_run_args()`.
    pub fn get_run_args(&self) -> PhpArray {
        assoc(vec![(
            "input",
            Value::Array(assoc(vec![
                (
                    "description",
                    text("Input parameters for the ability execution."),
                ),
                (
                    "type",
                    list_of_strs(&[
                        "integer", "number", "boolean", "string", "array", "object", "null",
                    ]),
                ),
                ("default", Value::Null),
                (
                    "sanitize_callback",
                    instance_callable(
                        "WP_REST_Abilities_V1_Run_Controller",
                        "sanitize_input_for_ability",
                    ),
                ),
            ])),
        )])
    }

    /// `WP_REST_Abilities_V1_Run_Controller::get_run_schema()`.
    pub fn get_run_schema(&self) -> PhpArray {
        let result_prop = assoc(vec![
            ("description", text("The result of the ability execution.")),
            (
                "type",
                list_of_strs(&[
                    "integer", "number", "boolean", "string", "array", "object", "null",
                ]),
            ),
            ("context", list_of_strs(&["view", "edit"])),
            ("readonly", Value::Bool(true)),
        ]);

        assoc(vec![
            ("$schema", text("http://json-schema.org/draft-04/schema#")),
            ("title", text("ability-execution")),
            ("type", text("object")),
            (
                "properties",
                Value::Array(assoc(vec![("result", Value::Array(result_prop))])),
            ),
        ])
    }
}

/// Port of `WP_REST_Abilities_V1_List_Controller`.
#[derive(Clone, Debug)]
pub struct WpRestAbilitiesV1ListController {
    pub base: WpRestController,
}

impl Default for WpRestAbilitiesV1ListController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestAbilitiesV1ListController {
    pub fn new() -> Self {
        let mut base = WpRestController::new();
        base.namespace = text("wp-abilities/v1");
        base.rest_base = text("abilities");
        base.base_schema = Self::build_base_schema();
        Self { base }
    }

    fn build_base_schema() -> PhpArray {
        let annotations_props = assoc(vec![
            (
                "readonly",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text("Whether the ability does not modify its environment."),
                    ),
                    ("type", list_of_strs(&["boolean", "null"])),
                ])),
            ),
            (
                "destructive",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text(
                            "Whether the ability may perform destructive updates to its environment.",
                        ),
                    ),
                    ("type", list_of_strs(&["boolean", "null"])),
                ])),
            ),
            (
                "idempotent",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text(
                            "Whether repeated calls with the same arguments have no additional effect.",
                        ),
                    ),
                    ("type", list_of_strs(&["boolean", "null"])),
                ])),
            ),
        ]);

        let meta_props = assoc(vec![
            (
                "annotations",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text("Behavioral annotations for the ability."),
                    ),
                    ("type", text("object")),
                    ("properties", Value::Array(annotations_props)),
                    ("additionalProperties", Value::Bool(true)),
                ])),
            ),
            (
                "public",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text(
                            "Whether the ability is meant to be available to clients such as the REST API, MCP, or AI agents. Defaults to false, but individual channel settings such as show_in_rest can override it.",
                        ),
                    ),
                    ("type", text("boolean")),
                ])),
            ),
        ]);

        let properties = assoc(vec![
            (
                "name",
                Value::Array(assoc(vec![
                    ("description", text("Unique identifier for the ability.")),
                    ("type", text("string")),
                    ("context", list_of_strs(&["view", "edit", "embed"])),
                    ("readonly", Value::Bool(true)),
                ])),
            ),
            (
                "label",
                Value::Array(assoc(vec![
                    ("description", text("Display label for the ability.")),
                    ("type", text("string")),
                    ("context", list_of_strs(&["view", "edit", "embed"])),
                    ("readonly", Value::Bool(true)),
                ])),
            ),
            (
                "description",
                Value::Array(assoc(vec![
                    ("description", text("Description of the ability.")),
                    ("type", text("string")),
                    ("context", list_of_strs(&["view", "edit"])),
                    ("readonly", Value::Bool(true)),
                ])),
            ),
            (
                "category",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text("Ability category this ability belongs to."),
                    ),
                    ("type", text("string")),
                    ("context", list_of_strs(&["view", "edit", "embed"])),
                    ("readonly", Value::Bool(true)),
                ])),
            ),
            (
                "input_schema",
                Value::Array(assoc(vec![
                    ("description", text("JSON Schema for the ability input.")),
                    ("type", text("object")),
                    ("context", list_of_strs(&["view", "edit"])),
                    ("readonly", Value::Bool(true)),
                ])),
            ),
            (
                "output_schema",
                Value::Array(assoc(vec![
                    ("description", text("JSON Schema for the ability output.")),
                    ("type", text("object")),
                    ("context", list_of_strs(&["view", "edit"])),
                    ("readonly", Value::Bool(true)),
                ])),
            ),
            (
                "meta",
                Value::Array(assoc(vec![
                    ("description", text("Meta information about the ability.")),
                    ("type", text("object")),
                    ("properties", Value::Array(meta_props)),
                    ("context", list_of_strs(&["view", "edit"])),
                    ("readonly", Value::Bool(true)),
                ])),
            ),
        ]);

        assoc(vec![
            ("$schema", text("http://json-schema.org/draft-04/schema#")),
            ("title", text("ability")),
            ("type", text("object")),
            ("properties", Value::Array(properties)),
        ])
    }

    /// `WP_REST_Abilities_V1_List_Controller::register_routes()`.
    pub fn register_routes<C: RestAbilitiesContext>(
        &mut self,
        ctx: &mut C,
        server: &mut RestServerRegistry,
    ) {
        let init_done = ctx.rest_api_init_done();
        let rest_base =
            String::from_utf8_lossy(&self.base.rest_base.to_string_bytes()).into_owned();

        let collection_endpoint = assoc(vec![
            ("methods", text("GET")),
            (
                "callback",
                instance_callable("WP_REST_Abilities_V1_List_Controller", "get_items"),
            ),
            (
                "permission_callback",
                instance_callable(
                    "WP_REST_Abilities_V1_List_Controller",
                    "get_items_permissions_check",
                ),
            ),
            ("args", Value::Array(self.get_collection_params(ctx))),
        ]);
        let mut col_route_args = PhpArray::new();
        col_route_args.insert(Key::Int(0), Value::Array(collection_endpoint));
        col_route_args.insert(
            key("schema"),
            instance_callable(
                "WP_REST_Abilities_V1_List_Controller",
                "get_public_item_schema",
            ),
        );
        register_rest_route(
            ctx,
            server,
            &self.base.namespace,
            &text(&format!("/{rest_base}")),
            &Value::Array(col_route_args),
            false,
            init_done,
        );

        let item_common_args = assoc(vec![(
            "name",
            Value::Array(assoc(vec![
                ("description", text("Unique identifier for the ability.")),
                ("type", text("string")),
                ("pattern", text("^[a-zA-Z0-9\\-\\/]+$")),
            ])),
        )]);
        let item_endpoint = assoc(vec![
            ("methods", text("GET")),
            (
                "callback",
                instance_callable("WP_REST_Abilities_V1_List_Controller", "get_item"),
            ),
            (
                "permission_callback",
                instance_callable(
                    "WP_REST_Abilities_V1_List_Controller",
                    "get_item_permissions_check",
                ),
            ),
        ]);
        let mut item_route_args = PhpArray::new();
        item_route_args.insert(key("args"), Value::Array(item_common_args));
        item_route_args.insert(Key::Int(0), Value::Array(item_endpoint));
        item_route_args.insert(
            key("schema"),
            instance_callable(
                "WP_REST_Abilities_V1_List_Controller",
                "get_public_item_schema",
            ),
        );
        register_rest_route(
            ctx,
            server,
            &self.base.namespace,
            &text(&format!("/{rest_base}/(?P<name>[a-zA-Z0-9\\-\\/]+)")),
            &Value::Array(item_route_args),
            false,
            init_done,
        );
    }

    /// `WP_REST_Abilities_V1_List_Controller::get_items( $request )`.
    pub fn get_items<C: RestAbilitiesContext>(
        &mut self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> WpRestResponse {
        let mut meta_filter = assoc(vec![("show_in_rest", Value::Bool(true))]);
        let mut query_args = PhpArray::new();

        let cat = request.get_param(ctx, &text("category"));
        if !php_empty(&cat) {
            query_args.insert(key("category"), cat);
        }
        let ns = request.get_param(ctx, &text("namespace"));
        if !php_empty(&ns) {
            query_args.insert(key("namespace"), ns);
        }
        if let Value::Array(caller_meta) = request.get_param(ctx, &text("meta"))
            && caller_meta.iter().next().is_some()
        {
            // Merge caller meta first so forced show_in_rest => true wins.
            meta_filter = php_array_merge(&caller_meta, &meta_filter);
        }
        query_args.insert(key("meta"), Value::Array(meta_filter));

        let abilities = ctx.get_abilities(&query_args);

        let page_val = request.get_param(ctx, &text("page"));
        let page = if matches!(page_val, Value::Null) {
            1
        } else {
            page_val.to_int()
        };
        let per_page_val = request.get_param(ctx, &text("per_page"));
        let per_page = if matches!(per_page_val, Value::Null) {
            50
        } else {
            per_page_val.to_int()
        };
        let offset = ((page - 1) * per_page).max(0) as usize;

        let total_abilities = abilities.len() as i64;
        let max_pages = if per_page > 0 {
            ((total_abilities as f64) / (per_page as f64)).ceil() as i64
        } else {
            0
        };

        let mut response = if request.get_method() == b"HEAD" {
            WpRestResponse::new(
                Value::Array(PhpArray::new()),
                &Value::Int(200),
                Value::Array(PhpArray::new()),
            )
        } else {
            let take_n = per_page.max(0) as usize;
            let slice = if offset < abilities.len() {
                let end = (offset + take_n).min(abilities.len());
                &abilities[offset..end]
            } else {
                &[]
            };
            let mut data = PhpArray::new();
            for (i, ability) in slice.iter().enumerate() {
                let item = self.prepare_item_for_response(ctx, ability, request);
                let col_item = self.base.prepare_response_for_collection(ctx, &item);
                data.insert(Key::Int(i as i64), Value::Array(col_item));
            }
            WpRestResponse::new(
                Value::Array(data),
                &Value::Int(200),
                Value::Array(PhpArray::new()),
            )
        };

        response.header(
            &text("X-WP-Total"),
            &text(&total_abilities.to_string()),
            true,
        );
        response.header(
            &text("X-WP-TotalPages"),
            &text(&max_pages.to_string()),
            true,
        );

        let ns_str = String::from_utf8_lossy(&self.base.namespace.to_string_bytes()).into_owned();
        let base_str = String::from_utf8_lossy(&self.base.rest_base.to_string_bytes()).into_owned();
        let collection_url = ctx.rest_url(&format!("{ns_str}/{base_str}"));
        let encoded_qp = urlencode_deep(request.get_query_params().clone());
        let qp_pairs = match encoded_qp {
            Value::Array(a) => array_to_query_pairs(&a),
            _ => Vec::new(),
        };
        let base_url = add_query_arg(ctx, &qp_pairs, collection_url.as_bytes())
            .unwrap_or_else(|_| collection_url.into_bytes());

        if page > 1 {
            let prev_page = page - 1;
            let prev_link =
                add_query_arg(ctx, &[(b"page".to_vec(), Value::Int(prev_page))], &base_url)
                    .unwrap_or_else(|_| base_url.clone());
            response.link_header(b"prev", &prev_link, &PhpArray::new());
        }

        if page < max_pages {
            let next_page = page + 1;
            let next_link =
                add_query_arg(ctx, &[(b"page".to_vec(), Value::Int(next_page))], &base_url)
                    .unwrap_or_else(|_| base_url.clone());
            response.link_header(b"next", &next_link, &PhpArray::new());
        }

        response
    }

    /// `WP_REST_Abilities_V1_List_Controller::get_item( $request )`.
    pub fn get_item<C: RestAbilitiesContext>(
        &mut self,
        ctx: &mut C,
        request: &mut WpRestRequest,
    ) -> RestOutcome {
        let name_val = request.get_param(ctx, &text("name"));
        let name = if matches!(name_val, Value::Null) {
            String::new()
        } else {
            String::from_utf8_lossy(&name_val.to_string_bytes()).into_owned()
        };
        let ability = if ctx.has_ability(&name) {
            ctx.get_ability(&name)
        } else {
            None
        };
        let Some(ability) = ability else {
            return RestOutcome::Error(wp_error_object(
                "rest_ability_not_found",
                "Ability not found.",
                Some(404),
            ));
        };
        if php_empty(&ability.get_meta_item("show_in_rest")) {
            return RestOutcome::Error(wp_error_object(
                "rest_ability_not_found",
                "Ability not found.",
                Some(404),
            ));
        }

        let response = self.prepare_item_for_response(ctx, &ability, request);
        RestOutcome::Response(response)
    }

    /// `WP_REST_Abilities_V1_List_Controller::get_items_permissions_check( $request )`.
    pub fn get_items_permissions_check<C: RestAbilitiesContext>(
        &self,
        ctx: &C,
        _request: &WpRestRequest,
    ) -> bool {
        ctx.current_user_can("read")
    }

    /// `WP_REST_Abilities_V1_List_Controller::get_item_permissions_check( $request )`.
    pub fn get_item_permissions_check<C: RestAbilitiesContext>(
        &self,
        ctx: &C,
        _request: &WpRestRequest,
    ) -> bool {
        ctx.current_user_can("read")
    }

    /// `WP_REST_Abilities_V1_List_Controller::prepare_item_for_response( $ability, $request )`.
    pub fn prepare_item_for_response<C: RestAbilitiesContext>(
        &mut self,
        ctx: &mut C,
        ability: &RestAbilitySpec,
        request: &mut WpRestRequest,
    ) -> WpRestResponse {
        let input_schema =
            wp_prepare_json_schema_for_client(ctx, &ability.input_schema, "draft-04");
        let output_schema =
            wp_prepare_json_schema_for_client(ctx, &ability.output_schema, "draft-04");

        let mut data = assoc(vec![
            ("name", text(&ability.name)),
            ("label", text(&ability.label)),
            ("description", text(&ability.description)),
            ("category", text(&ability.category)),
            ("input_schema", Value::Array(input_schema)),
            ("output_schema", Value::Array(output_schema)),
            ("meta", Value::Array(ability.meta.clone())),
        ]);

        let ctx_val = request.get_param(ctx, &text("context"));
        let context = if !matches!(ctx_val, Value::Null) {
            ctx_val.to_string_bytes()
        } else {
            b"view".to_vec()
        };

        let additional = ctx.additional_fields().clone();
        let fields_arr = self.base.get_fields_for_response(ctx, request, &additional);
        let fields: Vec<Vec<u8>> = fields_arr
            .iter()
            .map(|(_, v)| v.to_string_bytes())
            .collect();

        let additional_fields = self.base.get_additional_fields(None, &additional);
        let object_type = self.base.get_object_type(&additional);
        for (field_name, field_options) in additional_fields.iter() {
            let Value::Array(opts) = field_options else {
                continue;
            };
            let Some(get_cb) = opts.get_bytes(b"get_callback").filter(|v| !php_empty(v)) else {
                continue;
            };
            let field_bytes = match field_name {
                Key::Int(n) => n.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            };
            if !rest_is_field_included(&field_bytes, &fields) {
                continue;
            }
            let val =
                ctx.invoke_additional_field_get(get_cb, &data, &field_bytes, request, &object_type);
            data.insert(field_name.clone(), val);
        }

        let data =
            self.base
                .filter_response_by_context(ctx, &Value::Array(data), &context, &additional);

        let mut response =
            WpRestResponse::new(data, &Value::Int(200), Value::Array(PhpArray::new()));

        if rest_is_field_included(b"_links", &fields)
            || rest_is_field_included(b"_embedded", &fields)
        {
            let ns_str =
                String::from_utf8_lossy(&self.base.namespace.to_string_bytes()).into_owned();
            let base_str =
                String::from_utf8_lossy(&self.base.rest_base.to_string_bytes()).into_owned();
            let self_href = ctx.rest_url(&format!("{ns_str}/{base_str}/{}", ability.name));
            let col_href = ctx.rest_url(&format!("{ns_str}/{base_str}"));
            let run_href = ctx.rest_url(&format!("{ns_str}/{base_str}/{}/run", ability.name));

            let links = assoc(vec![
                (
                    "self",
                    Value::Array(assoc(vec![("href", text(&self_href))])),
                ),
                (
                    "collection",
                    Value::Array(assoc(vec![("href", text(&col_href))])),
                ),
                (
                    "wp:action-run",
                    Value::Array(assoc(vec![("href", text(&run_href))])),
                ),
            ]);
            response.add_links(&links);
        }

        response
    }

    /// `WP_REST_Abilities_V1_List_Controller::get_item_schema()`.
    pub fn get_item_schema<C: RestAbilitiesContext>(&self, ctx: &C) -> PhpArray {
        self.base.get_item_schema(ctx.additional_fields())
    }

    /// `WP_REST_Abilities_V1_List_Controller::get_public_item_schema()`.
    pub fn get_public_item_schema<C: RestAbilitiesContext>(&self, ctx: &C) -> PhpArray {
        self.base.get_public_item_schema(ctx.additional_fields())
    }

    /// `WP_REST_Abilities_V1_List_Controller::get_collection_params()`.
    pub fn get_collection_params<C: RestAbilitiesContext>(&self, ctx: &mut C) -> PhpArray {
        let additional = ctx.additional_fields().clone();
        let context_param = self
            .base
            .get_context_param(&assoc(vec![("default", text("view"))]), &additional);

        let annotations_props = assoc(vec![
            (
                "readonly",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text("Whether the ability does not modify its environment."),
                    ),
                    ("type", list_of_strs(&["boolean", "null"])),
                ])),
            ),
            (
                "destructive",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text(
                            "Whether the ability may perform destructive updates to its environment.",
                        ),
                    ),
                    ("type", list_of_strs(&["boolean", "null"])),
                ])),
            ),
            (
                "idempotent",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text(
                            "Whether repeated calls with the same arguments have no additional effect.",
                        ),
                    ),
                    ("type", list_of_strs(&["boolean", "null"])),
                ])),
            ),
        ]);

        let query_params = assoc(vec![
            ("context", Value::Array(context_param)),
            (
                "page",
                Value::Array(assoc(vec![
                    ("description", text("Current page of the collection.")),
                    ("type", text("integer")),
                    ("default", Value::Int(1)),
                    ("minimum", Value::Int(1)),
                ])),
            ),
            (
                "per_page",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text("Maximum number of items to be returned in result set."),
                    ),
                    ("type", text("integer")),
                    ("default", Value::Int(50)),
                    ("minimum", Value::Int(1)),
                    ("maximum", Value::Int(100)),
                ])),
            ),
            (
                "category",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text("Limit results to abilities in specific ability category."),
                    ),
                    ("type", text("string")),
                    ("sanitize_callback", text("sanitize_key")),
                    ("validate_callback", text("rest_validate_request_arg")),
                ])),
            ),
            (
                "namespace",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text("Limit results to abilities in a specific namespace."),
                    ),
                    ("type", text("string")),
                    ("sanitize_callback", text("sanitize_key")),
                    ("validate_callback", text("rest_validate_request_arg")),
                ])),
            ),
            (
                "meta",
                Value::Array(assoc(vec![
                    (
                        "description",
                        text("Limit results to abilities matching all of the given meta fields."),
                    ),
                    ("type", text("object")),
                    (
                        "properties",
                        Value::Array(assoc(vec![(
                            "annotations",
                            Value::Array(assoc(vec![
                                (
                                    "description",
                                    text(
                                        "Limit results to abilities matching the given behavioral annotations.",
                                    ),
                                ),
                                ("type", text("object")),
                                ("properties", Value::Array(annotations_props)),
                                ("additionalProperties", Value::Bool(true)),
                            ])),
                        )])),
                    ),
                    ("additionalProperties", Value::Bool(true)),
                ])),
            ),
        ]);

        match apply_filters(
            ctx,
            "rest_abilities_collection_params",
            Value::Array(query_params.clone()),
            &[],
        ) {
            Value::Array(a) => a,
            _ => query_params,
        }
    }
}
