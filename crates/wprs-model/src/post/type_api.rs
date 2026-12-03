//! `register_post_type`, `unregister_post_type`, `create_initial_post_types`
//! (wp-includes/post.php) and the `WP_Post_Type` methods they run
//! (wp-includes/class-wp-post-type.php): `set_props`, `add_supports`,
//! `remove_supports`, `add_rewrite_rules`, `remove_rewrite_rules`,
//! `register_meta_boxes`, `unregister_meta_boxes`, `add_hooks`, `remove_hooks`,
//! `register_taxonomies`, `unregister_taxonomies`, `get_default_labels`.
//! The request's globals are explicit state in [`PostTypeState`]; the REST
//! controller getters are not ported.

use std::{collections::HashMap, sync::Arc};

use wprs_formatting::{
    query_arg::wp_parse_args, slug::sanitize_title_with_dashes, strings::sanitize_key,
};
use wprs_hooks::{Callback, HookContext, apply_filters, do_action, doing_it_wrong};
use wprs_php::{Key, PhpArray, Value};

use crate::{
    post_api::{PostTypeSupports, add_post_type_support, post_type_supports},
    post_types::{default_post_type_labels, get_post_type_capabilities, get_post_type_labels},
    rewrite_state::{RewriteState, Seq},
    taxonomy_api::{
        TaxonomyRegistry, get_object_taxonomies, register_taxonomy_for_object_type_in,
        unregister_taxonomy_for_object_type_in,
    },
};

/// `WP_Error` from `register_post_type` / `unregister_post_type`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostTypeError {
    pub code: &'static str,
    pub message: &'static str,
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn put(arr: &mut PhpArray, name: &str, value: Value) {
    arr.insert(key(name), value);
}

fn s(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn empty_array() -> Value {
    Value::Array(PhpArray::new())
}

fn is_null(value: &Value) -> bool {
    matches!(value, Value::Null)
}

fn is_false(value: &Value) -> bool {
    matches!(value, Value::Bool(false))
}

fn is_true(value: &Value) -> bool {
    matches!(value, Value::Bool(true))
}

/// `isset( $array[ $name ] )`.
fn isset(arr: &PhpArray, name: &str) -> bool {
    arr.get_bytes(name.as_bytes()).is_some_and(|v| !is_null(v))
}

/// `array_merge( $a, $b )` for string-keyed arrays; integer keys renumber.
fn array_merge(mut base: PhpArray, extra: &PhpArray) -> PhpArray {
    let mut next = base
        .iter()
        .filter_map(|(k, _)| {
            if let Key::Int(i) = k {
                Some(*i + 1)
            } else {
                None
            }
        })
        .max()
        .unwrap_or(0);
    for (k, v) in extra.iter() {
        match k {
            Key::Int(_) => {
                base.insert(Key::Int(next), v.clone());
                next += 1;
            }
            other => base.insert(other.clone(), v.clone()),
        }
    }
    base
}

fn as_array(value: &Value) -> PhpArray {
    match value {
        Value::Array(a) | Value::Object { properties: a, .. } => a.clone(),
        Value::Null => PhpArray::new(),
        other => {
            let mut a = PhpArray::new();
            a.insert(Key::Int(0), other.clone());
            a
        }
    }
}

/// A registered `WP_Post_Type`: its properties in PHP's order.
#[derive(Clone, Debug)]
pub struct PostTypeObject {
    pub name: Vec<u8>,
    pub props: PhpArray,
}

/// The class-declared properties and their defaults, in declaration order.
fn declared_props() -> PhpArray {
    let mut props = PhpArray::new();
    for (name, default) in [
        ("name", Value::Null),
        ("label", Value::Null),
        ("labels", Value::Null),
        ("description", s("")),
        ("public", Value::Bool(false)),
        ("hierarchical", Value::Bool(false)),
        ("exclude_from_search", Value::Null),
        ("publicly_queryable", Value::Null),
        ("embeddable", Value::Null),
        ("show_ui", Value::Null),
        ("show_in_menu", Value::Null),
        ("show_in_nav_menus", Value::Null),
        ("show_in_admin_bar", Value::Null),
        ("menu_position", Value::Null),
        ("menu_icon", Value::Null),
        ("capability_type", s("post")),
        ("map_meta_cap", Value::Bool(false)),
        ("register_meta_box_cb", Value::Null),
        ("taxonomies", empty_array()),
        ("has_archive", Value::Bool(false)),
        ("query_var", Value::Null),
        ("can_export", Value::Bool(true)),
        ("delete_with_user", Value::Null),
        ("template", empty_array()),
        ("template_lock", Value::Bool(false)),
        ("_builtin", Value::Bool(false)),
        ("_edit_link", s("post.php?post=%d")),
        ("cap", Value::Null),
        ("rewrite", Value::Null),
        ("supports", Value::Null),
        ("show_in_rest", Value::Null),
        ("rest_base", Value::Null),
        ("rest_namespace", Value::Null),
        ("rest_controller_class", Value::Null),
        ("rest_controller", Value::Null),
        ("revisions_rest_controller_class", Value::Null),
        ("revisions_rest_controller", Value::Null),
        ("autosave_rest_controller_class", Value::Null),
        ("autosave_rest_controller", Value::Null),
        ("late_route_registration", Value::Null),
    ] {
        put(&mut props, name, default);
    }
    props
}

impl PostTypeObject {
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.props.get_bytes(name.as_bytes())
    }

    fn flag(&self, name: &str) -> bool {
        self.get(name).is_some_and(Value::to_bool)
    }

    /// The object as a `WP_Post_Type`.
    pub fn to_value(&self) -> Value {
        Value::Object {
            class: "WP_Post_Type".to_owned(),
            properties: self.props.clone(),
        }
    }

    /// `(array) $post_type_object`.
    pub fn to_array(&self) -> Value {
        Value::Array(self.props.clone())
    }

    fn is_known_rest_controller_class(class: &[u8]) -> bool {
        matches!(
            class,
            b"WP_REST_Posts_Controller"
                | b"WP_REST_Attachments_Controller"
                | b"WP_REST_Revisions_Controller"
                | b"WP_REST_Autosaves_Controller"
                | b"WP_REST_Templates_Controller"
                | b"WP_REST_Global_Styles_Controller"
                | b"WP_REST_Global_Styles_Revisions_Controller"
                | b"WP_REST_Navigation_Fallback_Controller"
                | b"WP_REST_Template_Revisions_Controller"
                | b"WP_REST_Template_Autosaves_Controller"
                | b"WP_REST_Blocks_Controller"
                | b"WP_REST_Menu_Items_Controller"
                | b"WP_REST_Font_Families_Controller"
                | b"WP_REST_Font_Faces_Controller"
                | b"WP_REST_Post_Meta_Fields"
        )
    }

    fn controller_class_from_prop(&self, prop: &str, default_class: &str) -> Option<Vec<u8>> {
        let raw = self.get(prop);
        let class = match raw {
            Some(v) if v.to_bool() => v.to_string_bytes(),
            _ => default_class.as_bytes().to_vec(),
        };
        if Self::is_known_rest_controller_class(&class) {
            Some(class)
        } else {
            None
        }
    }

    /// `WP_Post_Type::get_rest_controller()`: resolves and caches the REST
    /// controller class name (or `None` when not `show_in_rest` or invalid class).
    pub fn get_rest_controller(&mut self) -> Option<Vec<u8>> {
        if !self.flag("show_in_rest") {
            return None;
        }
        let class =
            self.controller_class_from_prop("rest_controller_class", "WP_REST_Posts_Controller")?;
        let cached = self.get("rest_controller").cloned();
        match cached {
            Some(Value::String(ref existing)) if !existing.is_empty() => {
                if existing == &class {
                    Some(existing.clone())
                } else {
                    None
                }
            }
            _ => {
                put(
                    &mut self.props,
                    "rest_controller",
                    Value::String(class.clone()),
                );
                Some(class)
            }
        }
    }

    /// `WP_Post_Type::get_revisions_rest_controller()`: resolves and caches the
    /// revisions REST controller class name.
    pub fn get_revisions_rest_controller(
        &mut self,
        supports: &PostTypeSupports,
    ) -> Option<Vec<u8>> {
        if !self.flag("show_in_rest") {
            return None;
        }
        if !crate::post_api::post_type_supports(supports, &self.name, b"revisions") {
            return None;
        }
        let class = self.controller_class_from_prop(
            "revisions_rest_controller_class",
            "WP_REST_Revisions_Controller",
        )?;
        let cached = self.get("revisions_rest_controller").cloned();
        match cached {
            Some(Value::String(ref existing)) if !existing.is_empty() => {
                if existing == &class {
                    Some(existing.clone())
                } else {
                    None
                }
            }
            _ => {
                put(
                    &mut self.props,
                    "revisions_rest_controller",
                    Value::String(class.clone()),
                );
                Some(class)
            }
        }
    }

    /// `WP_Post_Type::get_autosave_rest_controller()`: resolves and caches the
    /// autosave REST controller class name.
    pub fn get_autosave_rest_controller(&mut self, supports: &PostTypeSupports) -> Option<Vec<u8>> {
        if !self.flag("show_in_rest") {
            return None;
        }
        if !crate::post_api::post_type_supports(supports, &self.name, b"autosave") {
            return None;
        }
        let class = self.controller_class_from_prop(
            "autosave_rest_controller_class",
            "WP_REST_Autosaves_Controller",
        )?;
        let cached = self.get("autosave_rest_controller").cloned();
        match cached {
            Some(Value::String(ref existing)) if !existing.is_empty() => {
                if existing == &class {
                    Some(existing.clone())
                } else {
                    None
                }
            }
            _ => {
                put(
                    &mut self.props,
                    "autosave_rest_controller",
                    Value::String(class.clone()),
                );
                Some(class)
            }
        }
    }
}

/// `$wp_post_types`, in registration order.
#[derive(Clone, Debug, Default)]
pub struct PostTypeRegistry {
    order: Vec<Vec<u8>>,
    entries: HashMap<Vec<u8>, PostTypeObject>,
}

impl PostTypeRegistry {
    pub fn insert(&mut self, object: PostTypeObject) {
        if !self.entries.contains_key(&object.name) {
            self.order.push(object.name.clone());
        }
        self.entries.insert(object.name.clone(), object);
    }

    pub fn remove(&mut self, name: &[u8]) -> Option<PostTypeObject> {
        let removed = self.entries.remove(name)?;
        self.order.retain(|k| k.as_slice() != name);
        Some(removed)
    }

    pub fn get(&self, name: &[u8]) -> Option<&PostTypeObject> {
        self.entries.get(name)
    }

    pub fn iter(&self) -> impl Iterator<Item = &PostTypeObject> {
        self.order.iter().filter_map(|k| self.entries.get(k))
    }
}

/// The globals post type registration reads and writes.
#[derive(Clone, Debug)]
pub struct PostTypeState {
    pub types: PostTypeRegistry,
    pub supports: PostTypeSupports,
    /// `$post_type_meta_caps`.
    pub meta_caps: PhpArray,
    pub rewrite: RewriteState,
    /// `$wp->public_query_vars`.
    pub query_vars: Seq,
    pub taxonomies: TaxonomyRegistry,
    /// `is_admin()`.
    pub is_admin: bool,
    /// `get_option( 'permalink_structure' )`.
    pub permalink_structure: Vec<u8>,
}

/// `WP::$public_query_vars`.
const PUBLIC_QUERY_VARS: &[&str] = &[
    "m",
    "p",
    "posts",
    "w",
    "cat",
    "withcomments",
    "withoutcomments",
    "s",
    "search",
    "exact",
    "sentence",
    "calendar",
    "page",
    "paged",
    "more",
    "tb",
    "pb",
    "author",
    "order",
    "orderby",
    "year",
    "monthnum",
    "day",
    "hour",
    "minute",
    "second",
    "name",
    "category_name",
    "tag",
    "feed",
    "author_name",
    "pagename",
    "page_id",
    "error",
    "attachment",
    "attachment_id",
    "subpost",
    "subpost_id",
    "preview",
    "robots",
    "favicon",
    "taxonomy",
    "term",
    "cpage",
    "post_type",
    "embed",
];

impl PostTypeState {
    /// A request with no post type registered yet.
    pub fn new(is_admin: bool, permalink_structure: &[u8]) -> Self {
        Self {
            types: PostTypeRegistry::default(),
            supports: PostTypeSupports::default(),
            meta_caps: PhpArray::new(),
            rewrite: RewriteState::new(permalink_structure),
            query_vars: Seq::from_list(PUBLIC_QUERY_VARS),
            taxonomies: TaxonomyRegistry::with_core_defaults(),
            is_admin,
            permalink_structure: permalink_structure.to_vec(),
        }
    }

    /// `post_type_exists( $name )` against this registry.
    pub fn exists(&self, name: &[u8]) -> bool {
        self.types.get(name).is_some()
    }

    fn pretty_permalinks(&self) -> bool {
        self.is_admin || !(self.permalink_structure.is_empty() || self.permalink_structure == b"0")
    }
}

/// `WP_Post_Type::get_default_labels()` (English strings), also what
/// `reset_default_labels()` clears back to.
pub fn get_default_labels() -> PhpArray {
    default_post_type_labels()
}

/// `is_post_type_viewable( $post_type_object )`.
fn is_post_type_viewable<C: HookContext>(ctx: &mut C, object: &PostTypeObject) -> bool {
    let viewable =
        object.flag("publicly_queryable") || (object.flag("_builtin") && object.flag("public"));
    apply_filters(
        ctx,
        "is_post_type_viewable",
        Value::Bool(viewable),
        &[object.to_value()],
    )
    .to_bool()
}

/// `WP_Post_Type::set_props( $args )` on a new object named `name`.
pub fn set_props<C: HookContext>(
    ctx: &mut C,
    state: &mut PostTypeState,
    name: &[u8],
    args_in: &Value,
) -> PostTypeObject {
    let parsed = wp_parse_args(ctx, args_in, &empty_array());
    let name_value = Value::String(name.to_vec());
    let filtered = apply_filters(
        ctx,
        "register_post_type_args",
        Value::Array(parsed),
        std::slice::from_ref(&name_value),
    );
    let dynamic_hook = format!("register_{}_post_type_args", String::from_utf8_lossy(name));
    let filtered = apply_filters(
        ctx,
        &dynamic_hook,
        filtered,
        std::slice::from_ref(&name_value),
    );
    let args_filtered = as_array(&filtered);
    let has_edit_link = args_filtered
        .get_bytes(b"_edit_link")
        .is_some_and(Value::to_bool);

    let mut defaults = PhpArray::new();
    for (k, v) in [
        ("labels", empty_array()),
        ("description", s("")),
        ("public", Value::Bool(false)),
        ("hierarchical", Value::Bool(false)),
        ("exclude_from_search", Value::Null),
        ("publicly_queryable", Value::Null),
        ("embeddable", Value::Null),
        ("show_ui", Value::Null),
        ("show_in_menu", Value::Null),
        ("show_in_nav_menus", Value::Null),
        ("show_in_admin_bar", Value::Null),
        ("menu_position", Value::Null),
        ("menu_icon", Value::Null),
        ("capability_type", s("post")),
        ("capabilities", empty_array()),
        ("map_meta_cap", Value::Null),
        ("supports", empty_array()),
        ("register_meta_box_cb", Value::Null),
        ("taxonomies", empty_array()),
        ("has_archive", Value::Bool(false)),
        ("rewrite", Value::Bool(true)),
        ("query_var", Value::Bool(true)),
        ("can_export", Value::Bool(true)),
        ("delete_with_user", Value::Null),
        ("show_in_rest", Value::Bool(false)),
        ("rest_base", Value::Bool(false)),
        ("rest_namespace", Value::Bool(false)),
        ("rest_controller_class", Value::Bool(false)),
        ("autosave_rest_controller_class", Value::Bool(false)),
        ("revisions_rest_controller_class", Value::Bool(false)),
        ("late_route_registration", Value::Bool(false)),
        ("template", empty_array()),
        ("template_lock", Value::Bool(false)),
        ("_builtin", Value::Bool(false)),
        ("_edit_link", s("post.php?post=%d")),
    ] {
        put(&mut defaults, k, v);
    }
    let mut args = array_merge(defaults, &args_filtered);
    put(&mut args, "name", name_value.clone());

    let get =
        |args: &PhpArray, k: &str| args.get_bytes(k.as_bytes()).cloned().unwrap_or(Value::Null);

    if is_null(&get(&args, "publicly_queryable")) {
        let public = get(&args, "public");
        put(&mut args, "publicly_queryable", public);
    }
    if is_null(&get(&args, "show_ui")) {
        let public = get(&args, "public");
        put(&mut args, "show_ui", public);
    }
    if is_null(&get(&args, "embeddable")) {
        let public = get(&args, "public");
        put(&mut args, "embeddable", public);
    }
    if is_false(&get(&args, "rest_namespace")) && get(&args, "show_in_rest").to_bool() {
        put(&mut args, "rest_namespace", s("wp/v2"));
    }
    if is_null(&get(&args, "show_in_menu")) || !get(&args, "show_ui").to_bool() {
        let show_ui = get(&args, "show_ui");
        put(&mut args, "show_in_menu", show_ui);
    }
    if is_null(&get(&args, "show_in_admin_bar")) {
        let show_in_menu = get(&args, "show_in_menu").to_bool();
        put(&mut args, "show_in_admin_bar", Value::Bool(show_in_menu));
    }
    if is_null(&get(&args, "show_in_nav_menus")) {
        let public = get(&args, "public");
        put(&mut args, "show_in_nav_menus", public);
    }
    if is_null(&get(&args, "exclude_from_search")) {
        let public = get(&args, "public").to_bool();
        put(&mut args, "exclude_from_search", Value::Bool(!public));
    }
    let capabilities = get(&args, "capabilities");
    let capability_type = get(&args, "capability_type");
    let core_type = matches!(&capability_type, Value::String(t) if t == b"post" || t == b"page");
    if !capabilities.to_bool() && is_null(&get(&args, "map_meta_cap")) && core_type {
        put(&mut args, "map_meta_cap", Value::Bool(true));
    }
    if is_null(&get(&args, "map_meta_cap")) {
        put(&mut args, "map_meta_cap", Value::Bool(false));
    }
    if !get(&args, "show_ui").to_bool() && !has_edit_link {
        put(&mut args, "_edit_link", s(""));
    }

    // $this->cap = get_post_type_capabilities( (object) $args ).
    let mut cap_type = capability_type.clone();
    let cap = get_post_type_capabilities(
        &mut state.meta_caps,
        &mut cap_type,
        get(&args, "map_meta_cap").to_bool(),
        &as_array(&capabilities),
    );
    args.remove(&key("capabilities"));

    if let Value::Array(list) = get(&args, "capability_type") {
        let first = list.get(&Key::Int(0)).cloned().unwrap_or(Value::Null);
        put(&mut args, "capability_type", first);
    }

    let query_var = get(&args, "query_var");
    if !is_false(&query_var) {
        let query_var = if is_true(&query_var) {
            name_value.clone()
        } else {
            Value::String(
                sanitize_title_with_dashes::<()>(&query_var.to_string_bytes(), false)
                    .unwrap_or_default(),
            )
        };
        put(&mut args, "query_var", query_var);
    }

    if !is_false(&get(&args, "rewrite")) && state.pretty_permalinks() {
        let mut rewrite = match get(&args, "rewrite") {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };
        if !rewrite.get_bytes(b"slug").is_some_and(Value::to_bool) {
            put(&mut rewrite, "slug", name_value.clone());
        }
        if !isset(&rewrite, "with_front") {
            put(&mut rewrite, "with_front", Value::Bool(true));
        }
        if !isset(&rewrite, "pages") {
            put(&mut rewrite, "pages", Value::Bool(true));
        }
        if !isset(&rewrite, "feeds") || !get(&args, "has_archive").to_bool() {
            let has_archive = get(&args, "has_archive").to_bool();
            put(&mut rewrite, "feeds", Value::Bool(has_archive));
        }
        if !isset(&rewrite, "ep_mask") {
            // EP_PERMALINK is 1.
            let mask = match args.get_bytes(b"permalink_epmask") {
                Some(v) if !is_null(v) => v.clone(),
                _ => Value::Int(1),
            };
            put(&mut rewrite, "ep_mask", mask);
        }
        put(&mut args, "rewrite", Value::Array(rewrite));
    }

    let mut props = declared_props();
    put(&mut props, "name", name_value.clone());
    put(
        &mut props,
        "cap",
        Value::Object {
            class: "stdClass".to_owned(),
            properties: cap,
        },
    );
    for (k, v) in args.iter() {
        props.insert(k.clone(), v.clone());
    }

    let labels_arg = as_array(&get(&props, "labels"));
    let label_arg = props.get_bytes(b"label").cloned();
    let hierarchical = get(&props, "hierarchical").to_bool();
    let labels = get_post_type_labels(ctx, name, label_arg.as_ref(), hierarchical, &labels_arg);
    let label = labels.get_bytes(b"name").cloned().unwrap_or(Value::Null);
    put(
        &mut props,
        "labels",
        Value::Object {
            class: "stdClass".to_owned(),
            properties: labels,
        },
    );
    put(&mut props, "label", label);

    PostTypeObject {
        name: name.to_vec(),
        props,
    }
}

/// `WP_Post_Type::add_supports()`.
pub fn add_supports(state: &mut PostTypeState, object: &mut PostTypeObject) {
    let name = object.name.clone();
    let supports = object
        .props
        .get_bytes(b"supports")
        .cloned()
        .unwrap_or(Value::Null);
    let non_empty = supports.to_bool();
    if non_empty {
        if let Value::Array(list) = &supports {
            for (feature, args) in list.iter() {
                if let Value::Array(_) = args {
                    let feature = match feature {
                        Key::Int(i) => Value::Int(*i),
                        Key::String(b) => Value::String(b.clone()),
                    };
                    add_post_type_support(
                        &mut state.supports,
                        &name,
                        &feature,
                        std::slice::from_ref(args),
                    );
                } else {
                    add_post_type_support(&mut state.supports, &name, args, &[]);
                }
            }
        }
        object.props.remove(&key("supports"));
        if post_type_supports(&state.supports, &name, b"editor")
            && !post_type_supports(&state.supports, &name, b"autosave")
        {
            add_post_type_support(&mut state.supports, &name, &s("autosave"), &[]);
        }
    } else if !is_false(&supports) {
        let mut features = PhpArray::new();
        for (i, f) in ["title", "editor", "autosave"].iter().enumerate() {
            features.insert(Key::Int(i as i64), s(f));
        }
        add_post_type_support(&mut state.supports, &name, &Value::Array(features), &[]);
    }
}

/// `WP_Post_Type::remove_supports()`.
pub fn remove_supports(state: &mut PostTypeState, object: &PostTypeObject) {
    state
        .supports
        .features
        .remove(&Key::from_bytes(object.name.clone()));
}

fn bytes(value: &Value) -> Vec<u8> {
    value.to_string_bytes()
}

/// `WP_Post_Type::add_rewrite_rules()`.
pub fn add_rewrite_rules<C: HookContext>(
    ctx: &mut C,
    state: &mut PostTypeState,
    object: &PostTypeObject,
) {
    let name = String::from_utf8_lossy(&object.name).into_owned();
    let query_var = object.get("query_var").cloned().unwrap_or(Value::Null);
    if !is_false(&query_var) && is_post_type_viewable(ctx, object) {
        let qv = bytes(&query_var);
        if !state.query_vars.contains(&qv) {
            state.query_vars.push(qv);
        }
    }
    let rewrite = object.get("rewrite").cloned().unwrap_or(Value::Null);
    if is_false(&rewrite) || !state.pretty_permalinks() {
        return;
    }
    let tag = format!("%{name}%");
    let query_prefix = if query_var.to_bool() {
        format!("{}=", String::from_utf8_lossy(&bytes(&query_var)))
    } else if object.flag("hierarchical") {
        format!("post_type={name}&pagename=")
    } else {
        format!("post_type={name}&name=")
    };
    if object.flag("hierarchical") {
        state
            .rewrite
            .tags
            .add(tag.as_bytes(), b"(.+?)", query_prefix.as_bytes());
    } else {
        state
            .rewrite
            .tags
            .add(tag.as_bytes(), b"([^/]+)", query_prefix.as_bytes());
    }
    let rewrite_args = as_array(&rewrite);
    let rewrite_flag = |k: &str| {
        rewrite_args
            .get_bytes(k.as_bytes())
            .is_some_and(Value::to_bool)
    };
    let slug = rewrite_args
        .get_bytes(b"slug")
        .map(bytes)
        .unwrap_or_default();

    let has_archive = object.get("has_archive").cloned().unwrap_or(Value::Null);
    if has_archive.to_bool() {
        let mut archive_slug = if is_true(&has_archive) {
            slug.clone()
        } else {
            bytes(&has_archive)
        };
        if rewrite_flag("with_front") {
            // substr( $wp_rewrite->front, 1 ) . $archive_slug
            let mut front = state.rewrite.front.get(1..).unwrap_or(&[]).to_vec();
            front.extend_from_slice(&archive_slug);
            archive_slug = front;
        } else {
            let mut root = state.rewrite.root.clone();
            root.extend_from_slice(&archive_slug);
            archive_slug = root;
        }
        let archive = String::from_utf8_lossy(&archive_slug).into_owned();
        let post_type_query = format!("index.php?post_type={name}");
        state.rewrite.add_rule(
            ctx,
            format!("{archive}/?$").as_bytes(),
            &Value::String(post_type_query.clone().into_bytes()),
            &s("top"),
        );
        if rewrite_flag("feeds") && !state.rewrite.feeds.is_empty() {
            let joined: Vec<String> = state
                .rewrite
                .feeds
                .iter()
                .map(|f| String::from_utf8_lossy(f).into_owned())
                .collect();
            let feeds = format!("({})", joined.join("|").trim());
            let feed_query = format!("{post_type_query}&feed=$matches[1]");
            state.rewrite.add_rule(
                ctx,
                format!("{archive}/feed/{feeds}/?$").as_bytes(),
                &Value::String(feed_query.clone().into_bytes()),
                &s("top"),
            );
            state.rewrite.add_rule(
                ctx,
                format!("{archive}/{feeds}/?$").as_bytes(),
                &Value::String(feed_query.into_bytes()),
                &s("top"),
            );
        }
        if rewrite_flag("pages") {
            let base = String::from_utf8_lossy(&state.rewrite.pagination_base).into_owned();
            state.rewrite.add_rule(
                ctx,
                format!("{archive}/{base}/([0-9]{{1,}})/?$").as_bytes(),
                &Value::String(format!("{post_type_query}&paged=$matches[1]").into_bytes()),
                &s("top"),
            );
        }
    }

    let mut permastruct_args = rewrite_args.clone();
    let feeds = rewrite_args
        .get_bytes(b"feeds")
        .cloned()
        .unwrap_or(Value::Null);
    put(&mut permastruct_args, "feed", feeds);
    let mut structure = slug;
    structure.extend_from_slice(format!("/{tag}").as_bytes());
    state
        .rewrite
        .add_permastruct(&object.name, &structure, &permastruct_args);
}

/// `WP_Post_Type::remove_rewrite_rules()`.
pub fn remove_rewrite_rules(state: &mut PostTypeState, object: &PostTypeObject) {
    let name = String::from_utf8_lossy(&object.name).into_owned();
    let query_var = object.get("query_var").cloned().unwrap_or(Value::Null);
    if !is_false(&query_var) {
        state.query_vars.without(&bytes(&query_var));
    }
    let rewrite = object.get("rewrite").cloned().unwrap_or(Value::Null);
    if !is_false(&rewrite) {
        state.rewrite.tags.remove(format!("%{name}%").as_bytes());
        state.rewrite.remove_permastruct(&object.name);
        let needle = format!("index.php?post_type={name}");
        let doomed: Vec<Key> = state
            .rewrite
            .extra_rules_top
            .iter()
            .filter(|(_, query)| String::from_utf8_lossy(&bytes(query)).contains(needle.as_str()))
            .map(|(k, _)| k.clone())
            .collect();
        for k in doomed {
            state.rewrite.extra_rules_top.remove(&k);
        }
    }
    if let Some(Value::Object { properties, .. }) = object.get("cap") {
        for (_, cap) in properties.iter() {
            if let Some(k) = scalar_key(cap) {
                state.meta_caps.remove(&k);
            }
        }
    }
}

fn scalar_key(value: &Value) -> Option<Key> {
    match value {
        Value::String(b) => Some(Key::from_bytes(b.clone())),
        Value::Int(i) => Some(Key::Int(*i)),
        _ => None,
    }
}

/// The callback id `add_action` derives for a callable (strings only; other
/// callables get a fixed id and a no-op body).
fn callable_id(callback: &Value) -> String {
    match callback {
        Value::String(b) => String::from_utf8_lossy(b).into_owned(),
        _ => "closure".to_owned(),
    }
}

fn noop_callback<C: HookContext>(accepted_args: i64) -> Callback<C> {
    Callback {
        function: Arc::new(move |_, _: &[Value]| Value::Null),
        accepted_args,
    }
}

/// `WP_Post_Type::register_meta_boxes()`.
pub fn register_meta_boxes<C: HookContext>(ctx: &mut C, object: &PostTypeObject) {
    let Some(callback) = object.get("register_meta_box_cb").filter(|v| v.to_bool()) else {
        return;
    };
    let hook = format!("add_meta_boxes_{}", String::from_utf8_lossy(&object.name));
    ctx.hooks()
        .add(&hook, &callable_id(callback), 10, noop_callback(1));
}

/// `WP_Post_Type::unregister_meta_boxes()`.
pub fn unregister_meta_boxes<C: HookContext>(ctx: &mut C, object: &PostTypeObject) {
    let Some(callback) = object.get("register_meta_box_cb").filter(|v| v.to_bool()) else {
        return;
    };
    let hook = format!("add_meta_boxes_{}", String::from_utf8_lossy(&object.name));
    ctx.hooks().remove(&hook, &callable_id(callback), 10);
}

/// `WP_Post_Type::add_hooks()`: `add_action( 'future_{type}', '_future_post_hook', 5, 2 )`.
/// The callback body lives in `wprs_rest::post_api_writes::_future_post_hook`;
/// registration here is for the hook table's bookkeeping.
pub fn add_hooks<C: HookContext>(ctx: &mut C, object: &PostTypeObject) {
    let hook = format!("future_{}", String::from_utf8_lossy(&object.name));
    ctx.hooks()
        .add(&hook, "_future_post_hook", 5, noop_callback(2));
}

/// `WP_Post_Type::remove_hooks()`.
pub fn remove_hooks<C: HookContext>(ctx: &mut C, object: &PostTypeObject) {
    let hook = format!("future_{}", String::from_utf8_lossy(&object.name));
    ctx.hooks().remove(&hook, "_future_post_hook", 5);
}

/// `WP_Post_Type::register_taxonomies()`.
pub fn register_taxonomies<C: HookContext>(
    ctx: &mut C,
    state: &mut PostTypeState,
    object: &PostTypeObject,
) {
    let exists = state.exists(&object.name);
    if let Some(Value::Array(list)) = object.get("taxonomies") {
        for (_, taxonomy) in list.iter() {
            register_taxonomy_for_object_type_in(
                ctx,
                &mut state.taxonomies,
                &bytes(taxonomy),
                &object.name,
                exists,
            );
        }
    }
}

/// `WP_Post_Type::unregister_taxonomies()`.
pub fn unregister_taxonomies<C: HookContext>(
    ctx: &mut C,
    state: &mut PostTypeState,
    object: &PostTypeObject,
) {
    let exists = state.exists(&object.name);
    let attached = get_object_taxonomies(
        &state.taxonomies,
        &Value::String(object.name.clone()),
        b"names",
    );
    for (_, taxonomy) in attached.iter() {
        unregister_taxonomy_for_object_type_in(
            ctx,
            &mut state.taxonomies,
            &bytes(taxonomy),
            &object.name,
            exists,
        );
    }
}

/// `register_post_type( $post_type, $args )`.
pub fn register_post_type<C: HookContext>(
    ctx: &mut C,
    state: &mut PostTypeState,
    post_type: &[u8],
    args: &Value,
) -> Result<PostTypeObject, PostTypeError> {
    let sanitized = bytes(&sanitize_key(ctx, post_type));
    if !Value::String(sanitized.clone()).to_bool() || sanitized.len() > 20 {
        doing_it_wrong(
            ctx,
            b"register_post_type",
            b"Post type names must be between 1 and 20 characters in length.",
            b"4.2.0",
            false,
        );
        return Err(PostTypeError {
            code: "post_type_length_invalid",
            message: "Post type names must be between 1 and 20 characters in length.",
        });
    }
    let mut object = set_props(ctx, state, &sanitized, args);
    add_supports(state, &mut object);
    add_rewrite_rules(ctx, state, &object);
    register_meta_boxes(ctx, &object);
    state.types.insert(object.clone());
    add_hooks(ctx, &object);
    register_taxonomies(ctx, state, &object);
    let name = Value::String(sanitized.clone());
    do_action(
        ctx,
        "registered_post_type",
        &[name.clone(), object.to_value()],
    );
    do_action(
        ctx,
        &format!(
            "registered_post_type_{}",
            String::from_utf8_lossy(&sanitized)
        ),
        &[name, object.to_value()],
    );
    Ok(object)
}

/// `unregister_post_type( $post_type )`.
pub fn unregister_post_type<C: HookContext>(
    ctx: &mut C,
    state: &mut PostTypeState,
    post_type: &[u8],
) -> Result<(), PostTypeError> {
    let Some(object) = state.types.get(post_type).cloned() else {
        return Err(PostTypeError {
            code: "invalid_post_type",
            message: "Invalid post type.",
        });
    };
    if object.flag("_builtin") {
        return Err(PostTypeError {
            code: "invalid_post_type",
            message: "Unregistering a built-in post type is not allowed",
        });
    }
    remove_supports(state, &object);
    remove_rewrite_rules(state, &object);
    unregister_meta_boxes(ctx, &object);
    remove_hooks(ctx, &object);
    unregister_taxonomies(ctx, state, &object);
    state.types.remove(post_type);
    do_action(
        ctx,
        "unregistered_post_type",
        &[Value::String(post_type.to_vec())],
    );
    Ok(())
}

/// A PHP array literal: positional entries take the next integer key.
#[derive(Default)]
struct Lit {
    arr: PhpArray,
    next: i64,
}

impl Lit {
    fn new() -> Self {
        Self::default()
    }

    fn pos(mut self, value: Value) -> Self {
        self.arr.insert(Key::Int(self.next), value);
        self.next += 1;
        self
    }

    fn kv(mut self, name: &str, value: Value) -> Self {
        self.arr.insert(key(name), value);
        self
    }

    fn done(self) -> Value {
        Value::Array(self.arr)
    }
}

fn lit_strings(items: &[&str]) -> Value {
    let mut lit = Lit::new();
    for item in items {
        lit = lit.pos(s(item));
    }
    lit.done()
}

fn lit_map(rows: &[(&str, Value)]) -> Value {
    let mut lit = Lit::new();
    for (k, v) in rows {
        lit = lit.kv(k, v.clone());
    }
    lit.done()
}

fn lit_str_map(rows: &[(&str, &str)]) -> Value {
    let mut lit = Lit::new();
    for (k, v) in rows {
        lit = lit.kv(k, s(v));
    }
    lit.done()
}

fn b(value: bool) -> Value {
    Value::Bool(value)
}

/// `supports` for post and page: `'editor' => array( 'notes' => true )` is keyed.
fn supports_with_notes(items: &[&str]) -> Value {
    let mut lit = Lit::new();
    for item in items {
        if *item == "editor" {
            lit = lit.kv("editor", lit_map(&[("notes", b(true))]));
        } else {
            lit = lit.pos(s(item));
        }
    }
    lit.done()
}

const TEMPLATE_CAPS: &[(&str, &str)] = &[
    ("create_posts", "edit_theme_options"),
    ("delete_posts", "edit_theme_options"),
    ("delete_others_posts", "edit_theme_options"),
    ("delete_private_posts", "edit_theme_options"),
    ("delete_published_posts", "edit_theme_options"),
    ("edit_posts", "edit_theme_options"),
    ("edit_others_posts", "edit_theme_options"),
    ("edit_private_posts", "edit_theme_options"),
    ("edit_published_posts", "edit_theme_options"),
    ("publish_posts", "edit_theme_options"),
    ("read", "edit_theme_options"),
    ("read_private_posts", "edit_theme_options"),
];

const FONT_CAPS: &[(&str, &str)] = &[
    ("read", "edit_theme_options"),
    ("read_private_posts", "edit_theme_options"),
    ("create_posts", "edit_theme_options"),
    ("publish_posts", "edit_theme_options"),
    ("edit_posts", "edit_theme_options"),
    ("edit_others_posts", "edit_theme_options"),
    ("edit_published_posts", "edit_theme_options"),
    ("delete_posts", "edit_theme_options"),
    ("delete_others_posts", "edit_theme_options"),
    ("delete_published_posts", "edit_theme_options"),
];

fn register<C: HookContext>(
    ctx: &mut C,
    state: &mut PostTypeState,
    name: &str,
    args: Vec<(&str, Value)>,
) {
    let args = lit_map(&args);
    let _ = register_post_type(ctx, state, name.as_bytes(), &args);
}

/// `create_initial_post_types()`; the strings are the English originals.
/// `attachment_pages_enabled` is `'1' === get_option( 'wp_attachment_pages_enabled' )`.
/// The post statuses it registers are `PostStatusRegistry::initial()`.
pub fn create_initial_post_types<C: HookContext>(
    ctx: &mut C,
    state: &mut PostTypeState,
    attachment_pages_enabled: bool,
) {
    register(
        ctx,
        state,
        "post",
        vec![
            ("labels", lit_str_map(&[("name_admin_bar", "Post")])),
            ("public", b(true)),
            ("_builtin", b(true)),
            ("_edit_link", s("post.php?post=%d")),
            ("capability_type", s("post")),
            ("map_meta_cap", b(true)),
            ("menu_position", Value::Int(5)),
            ("menu_icon", s("dashicons-admin-post")),
            ("hierarchical", b(false)),
            ("rewrite", b(false)),
            ("query_var", b(false)),
            ("delete_with_user", b(true)),
            (
                "supports",
                supports_with_notes(&[
                    "title",
                    "editor",
                    "author",
                    "thumbnail",
                    "excerpt",
                    "trackbacks",
                    "custom-fields",
                    "comments",
                    "revisions",
                    "post-formats",
                ]),
            ),
            ("show_in_rest", b(true)),
            ("rest_base", s("posts")),
            ("rest_controller_class", s("WP_REST_Posts_Controller")),
        ],
    );
    register(
        ctx,
        state,
        "page",
        vec![
            ("labels", lit_str_map(&[("name_admin_bar", "Page")])),
            ("public", b(true)),
            ("publicly_queryable", b(false)),
            ("_builtin", b(true)),
            ("_edit_link", s("post.php?post=%d")),
            ("capability_type", s("page")),
            ("map_meta_cap", b(true)),
            ("menu_position", Value::Int(20)),
            ("menu_icon", s("dashicons-admin-page")),
            ("hierarchical", b(true)),
            ("rewrite", b(false)),
            ("query_var", b(false)),
            ("delete_with_user", b(true)),
            (
                "supports",
                supports_with_notes(&[
                    "title",
                    "editor",
                    "author",
                    "thumbnail",
                    "page-attributes",
                    "custom-fields",
                    "comments",
                    "revisions",
                ]),
            ),
            ("show_in_rest", b(true)),
            ("rest_base", s("pages")),
            ("rest_controller_class", s("WP_REST_Posts_Controller")),
        ],
    );
    register(
        ctx,
        state,
        "attachment",
        vec![
            (
                "labels",
                lit_str_map(&[
                    ("name", "Media"),
                    ("name_admin_bar", "Media"),
                    ("add_new", "Add Media File"),
                    ("add_new_item", "Add Media File"),
                    ("edit_item", "Edit Media"),
                    (
                        "view_item",
                        if attachment_pages_enabled {
                            "View Attachment Page"
                        } else {
                            "View Media File"
                        },
                    ),
                    ("attributes", "Attachment Attributes"),
                ]),
            ),
            ("public", b(true)),
            ("show_ui", b(true)),
            ("_builtin", b(true)),
            ("_edit_link", s("post.php?post=%d")),
            ("capability_type", s("post")),
            (
                "capabilities",
                lit_str_map(&[("create_posts", "upload_files")]),
            ),
            ("map_meta_cap", b(true)),
            ("menu_icon", s("dashicons-admin-media")),
            ("hierarchical", b(false)),
            ("rewrite", b(false)),
            ("query_var", b(false)),
            ("show_in_nav_menus", b(false)),
            ("delete_with_user", b(true)),
            ("supports", lit_strings(&["title", "author", "comments"])),
            ("show_in_rest", b(true)),
            ("rest_base", s("media")),
            ("rest_controller_class", s("WP_REST_Attachments_Controller")),
        ],
    );
    add_post_type_support(
        &mut state.supports,
        b"attachment:audio",
        &s("thumbnail"),
        &[],
    );
    add_post_type_support(
        &mut state.supports,
        b"attachment:video",
        &s("thumbnail"),
        &[],
    );
    register(
        ctx,
        state,
        "revision",
        vec![
            (
                "labels",
                lit_str_map(&[("name", "Revisions"), ("singular_name", "Revision")]),
            ),
            ("public", b(false)),
            ("_builtin", b(true)),
            ("_edit_link", s("revision.php?revision=%d")),
            ("capability_type", s("post")),
            ("map_meta_cap", b(true)),
            ("hierarchical", b(false)),
            ("rewrite", b(false)),
            ("query_var", b(false)),
            ("can_export", b(false)),
            ("delete_with_user", b(true)),
            ("supports", lit_strings(&["author"])),
        ],
    );
    register(
        ctx,
        state,
        "nav_menu_item",
        vec![
            (
                "labels",
                lit_str_map(&[
                    ("name", "Navigation Menu Items"),
                    ("singular_name", "Navigation Menu Item"),
                ]),
            ),
            ("public", b(false)),
            ("_builtin", b(true)),
            ("hierarchical", b(false)),
            ("rewrite", b(false)),
            ("delete_with_user", b(false)),
            ("query_var", b(false)),
            ("map_meta_cap", b(true)),
            (
                "capability_type",
                lit_strings(&["edit_theme_options", "edit_theme_options"]),
            ),
            (
                "capabilities",
                lit_str_map(&[
                    ("edit_post", "edit_post"),
                    ("read_post", "read_post"),
                    ("delete_post", "delete_post"),
                    ("edit_posts", "edit_theme_options"),
                    ("edit_others_posts", "edit_theme_options"),
                    ("delete_posts", "edit_theme_options"),
                    ("publish_posts", "edit_theme_options"),
                    ("read_private_posts", "edit_theme_options"),
                    ("read", "read"),
                    ("delete_private_posts", "edit_theme_options"),
                    ("delete_published_posts", "edit_theme_options"),
                    ("delete_others_posts", "edit_theme_options"),
                    ("edit_private_posts", "edit_theme_options"),
                    ("edit_published_posts", "edit_theme_options"),
                ]),
            ),
            ("show_in_rest", b(true)),
            ("rest_base", s("menu-items")),
            ("rest_controller_class", s("WP_REST_Menu_Items_Controller")),
        ],
    );
    register(
        ctx,
        state,
        "custom_css",
        vec![
            (
                "labels",
                lit_str_map(&[("name", "Custom CSS"), ("singular_name", "Custom CSS")]),
            ),
            ("public", b(false)),
            ("hierarchical", b(false)),
            ("rewrite", b(false)),
            ("query_var", b(false)),
            ("delete_with_user", b(false)),
            ("can_export", b(true)),
            ("_builtin", b(true)),
            ("supports", lit_strings(&["title", "revisions"])),
            (
                "capabilities",
                lit_str_map(&[
                    ("delete_posts", "edit_theme_options"),
                    ("delete_post", "edit_theme_options"),
                    ("delete_published_posts", "edit_theme_options"),
                    ("delete_private_posts", "edit_theme_options"),
                    ("delete_others_posts", "edit_theme_options"),
                    ("edit_post", "edit_css"),
                    ("edit_posts", "edit_css"),
                    ("edit_others_posts", "edit_css"),
                    ("edit_published_posts", "edit_css"),
                    ("read_post", "read"),
                    ("read_private_posts", "read"),
                    ("publish_posts", "edit_theme_options"),
                ]),
            ),
        ],
    );
    register(
        ctx,
        state,
        "customize_changeset",
        vec![
            (
                "labels",
                lit_str_map(&[
                    ("name", "Changesets"),
                    ("singular_name", "Changeset"),
                    ("add_new", "Add Changeset"),
                    ("add_new_item", "Add Changeset"),
                    ("new_item", "New Changeset"),
                    ("edit_item", "Edit Changeset"),
                    ("view_item", "View Changeset"),
                    ("all_items", "All Changesets"),
                    ("search_items", "Search Changesets"),
                    ("not_found", "No changesets found."),
                    ("not_found_in_trash", "No changesets found in Trash."),
                ]),
            ),
            ("public", b(false)),
            ("_builtin", b(true)),
            ("map_meta_cap", b(true)),
            ("hierarchical", b(false)),
            ("rewrite", b(false)),
            ("query_var", b(false)),
            ("can_export", b(false)),
            ("delete_with_user", b(false)),
            ("supports", lit_strings(&["title", "author"])),
            ("capability_type", s("customize_changeset")),
            (
                "capabilities",
                lit_str_map(&[
                    ("create_posts", "customize"),
                    ("delete_others_posts", "customize"),
                    ("delete_post", "customize"),
                    ("delete_posts", "customize"),
                    ("delete_private_posts", "customize"),
                    ("delete_published_posts", "customize"),
                    ("edit_others_posts", "customize"),
                    ("edit_post", "customize"),
                    ("edit_posts", "customize"),
                    ("edit_private_posts", "customize"),
                    ("edit_published_posts", "do_not_allow"),
                    ("publish_posts", "customize"),
                    ("read", "read"),
                    ("read_post", "customize"),
                    ("read_private_posts", "customize"),
                ]),
            ),
        ],
    );
    register(
        ctx,
        state,
        "oembed_cache",
        vec![
            (
                "labels",
                lit_str_map(&[
                    ("name", "oEmbed Responses"),
                    ("singular_name", "oEmbed Response"),
                ]),
            ),
            ("public", b(false)),
            ("hierarchical", b(false)),
            ("rewrite", b(false)),
            ("query_var", b(false)),
            ("delete_with_user", b(false)),
            ("can_export", b(false)),
            ("_builtin", b(true)),
            ("supports", empty_array()),
        ],
    );
    register(
        ctx,
        state,
        "user_request",
        vec![
            (
                "labels",
                lit_str_map(&[("name", "User Requests"), ("singular_name", "User Request")]),
            ),
            ("public", b(false)),
            ("_builtin", b(true)),
            ("hierarchical", b(false)),
            ("rewrite", b(false)),
            ("query_var", b(false)),
            ("can_export", b(false)),
            ("delete_with_user", b(false)),
            ("supports", empty_array()),
        ],
    );
    register(
        ctx,
        state,
        "wp_block",
        vec![
            (
                "labels",
                lit_str_map(&[
                    ("name", "Patterns"),
                    ("singular_name", "Pattern"),
                    ("add_new", "Add Pattern"),
                    ("add_new_item", "Add Pattern"),
                    ("new_item", "New Pattern"),
                    ("edit_item", "Edit Block Pattern"),
                    ("view_item", "View Pattern"),
                    ("view_items", "View Patterns"),
                    ("all_items", "All Patterns"),
                    ("search_items", "Search Patterns"),
                    ("not_found", "No patterns found."),
                    ("not_found_in_trash", "No patterns found in Trash."),
                    ("filter_items_list", "Filter patterns list"),
                    ("items_list_navigation", "Patterns list navigation"),
                    ("items_list", "Patterns list"),
                    ("item_published", "Pattern published."),
                    ("item_published_privately", "Pattern published privately."),
                    ("item_reverted_to_draft", "Pattern reverted to draft."),
                    ("item_scheduled", "Pattern scheduled."),
                    ("item_updated", "Pattern updated."),
                ]),
            ),
            ("public", b(false)),
            ("_builtin", b(true)),
            ("show_ui", b(true)),
            ("show_in_menu", b(false)),
            ("rewrite", b(false)),
            ("show_in_rest", b(true)),
            ("rest_base", s("blocks")),
            ("rest_controller_class", s("WP_REST_Blocks_Controller")),
            ("capability_type", s("block")),
            (
                "capabilities",
                lit_str_map(&[
                    ("read", "edit_posts"),
                    ("create_posts", "publish_posts"),
                    ("edit_posts", "edit_posts"),
                    ("edit_published_posts", "edit_published_posts"),
                    ("delete_published_posts", "delete_published_posts"),
                    ("delete_posts", "delete_posts"),
                    ("edit_others_posts", "edit_others_posts"),
                    ("delete_others_posts", "delete_others_posts"),
                ]),
            ),
            ("map_meta_cap", b(true)),
            (
                "supports",
                lit_strings(&["title", "excerpt", "editor", "revisions", "custom-fields"]),
            ),
        ],
    );
    let template_edit_link = "site-editor.php?p=/%s/%s&canvas=edit";
    let template_supports =
        lit_strings(&["title", "slug", "excerpt", "editor", "revisions", "author"]);
    register(
        ctx,
        state,
        "wp_template",
        vec![
            (
                "labels",
                lit_str_map(&[
                    ("name", "Templates"),
                    ("singular_name", "Template"),
                    ("add_new", "Add Template"),
                    ("add_new_item", "Add Template"),
                    ("new_item", "New Template"),
                    ("edit_item", "Edit Template"),
                    ("view_item", "View Template"),
                    ("all_items", "Templates"),
                    ("search_items", "Search Templates"),
                    ("parent_item_colon", "Parent Template:"),
                    ("not_found", "No templates found."),
                    ("not_found_in_trash", "No templates found in Trash."),
                    ("archives", "Template archives"),
                    ("insert_into_item", "Insert into template"),
                    ("uploaded_to_this_item", "Uploaded to this template"),
                    ("filter_items_list", "Filter templates list"),
                    ("items_list_navigation", "Templates list navigation"),
                    ("items_list", "Templates list"),
                    ("item_updated", "Template updated."),
                ]),
            ),
            ("description", s("Templates to include in your theme.")),
            ("public", b(false)),
            ("_builtin", b(true)),
            ("_edit_link", s(template_edit_link)),
            ("has_archive", b(false)),
            ("show_ui", b(false)),
            ("show_in_menu", b(false)),
            ("show_in_rest", b(true)),
            ("rewrite", b(false)),
            ("rest_base", s("templates")),
            ("rest_controller_class", s("WP_REST_Templates_Controller")),
            (
                "autosave_rest_controller_class",
                s("WP_REST_Template_Autosaves_Controller"),
            ),
            (
                "revisions_rest_controller_class",
                s("WP_REST_Template_Revisions_Controller"),
            ),
            ("late_route_registration", b(true)),
            ("capability_type", lit_strings(&["template", "templates"])),
            ("capabilities", lit_str_map(TEMPLATE_CAPS)),
            ("map_meta_cap", b(true)),
            ("supports", template_supports.clone()),
        ],
    );
    register(
        ctx,
        state,
        "wp_template_part",
        vec![
            (
                "labels",
                lit_str_map(&[
                    ("name", "Template Parts"),
                    ("singular_name", "Template Part"),
                    ("add_new", "Add Template Part"),
                    ("add_new_item", "Add Template Part"),
                    ("new_item", "New Template Part"),
                    ("edit_item", "Edit Template Part"),
                    ("view_item", "View Template Part"),
                    ("all_items", "Template Parts"),
                    ("search_items", "Search Template Parts"),
                    ("parent_item_colon", "Parent Template Part:"),
                    ("not_found", "No template parts found."),
                    ("not_found_in_trash", "No template parts found in Trash."),
                    ("archives", "Template part archives"),
                    ("insert_into_item", "Insert into template part"),
                    ("uploaded_to_this_item", "Uploaded to this template part"),
                    ("filter_items_list", "Filter template parts list"),
                    ("items_list_navigation", "Template parts list navigation"),
                    ("items_list", "Template parts list"),
                    ("item_updated", "Template part updated."),
                ]),
            ),
            (
                "description",
                s("Template parts to include in your templates."),
            ),
            ("public", b(false)),
            ("_builtin", b(true)),
            ("_edit_link", s(template_edit_link)),
            ("has_archive", b(false)),
            ("show_ui", b(false)),
            ("show_in_menu", b(false)),
            ("show_in_rest", b(true)),
            ("rewrite", b(false)),
            ("rest_base", s("template-parts")),
            ("rest_controller_class", s("WP_REST_Templates_Controller")),
            (
                "autosave_rest_controller_class",
                s("WP_REST_Template_Autosaves_Controller"),
            ),
            (
                "revisions_rest_controller_class",
                s("WP_REST_Template_Revisions_Controller"),
            ),
            ("late_route_registration", b(true)),
            ("map_meta_cap", b(true)),
            ("capabilities", lit_str_map(TEMPLATE_CAPS)),
            ("supports", template_supports),
        ],
    );
    register(
        ctx,
        state,
        "wp_global_styles",
        vec![
            ("label", s("Global Styles")),
            ("description", s("Global styles to include in themes.")),
            ("public", b(false)),
            ("_builtin", b(true)),
            ("_edit_link", s("/site-editor.php?canvas=edit")),
            ("show_ui", b(false)),
            ("show_in_rest", b(true)),
            ("rewrite", b(false)),
            ("rest_base", s("global-styles")),
            (
                "rest_controller_class",
                s("WP_REST_Global_Styles_Controller"),
            ),
            (
                "revisions_rest_controller_class",
                s("WP_REST_Global_Styles_Revisions_Controller"),
            ),
            ("late_route_registration", b(true)),
            (
                "capabilities",
                lit_str_map(&[
                    ("read", "edit_posts"),
                    ("create_posts", "edit_theme_options"),
                    ("edit_posts", "edit_theme_options"),
                    ("edit_published_posts", "edit_theme_options"),
                    ("delete_published_posts", "edit_theme_options"),
                    ("edit_others_posts", "edit_theme_options"),
                    ("delete_others_posts", "edit_theme_options"),
                ]),
            ),
            ("map_meta_cap", b(true)),
            ("supports", lit_strings(&["title", "editor", "revisions"])),
        ],
    );
    crate::post_api::remove_post_type_support(
        &mut state.supports,
        b"wp_global_styles",
        b"autosave",
    );
    let navigation_edit_link = "site-editor.php?p=/wp_navigation/%s&canvas=edit";
    register(
        ctx,
        state,
        "wp_navigation",
        vec![
            (
                "labels",
                lit_str_map(&[
                    ("name", "Navigation Menus"),
                    ("singular_name", "Navigation Menu"),
                    ("add_new", "Add Navigation Menu"),
                    ("add_new_item", "Add Navigation Menu"),
                    ("new_item", "New Navigation Menu"),
                    ("edit_item", "Edit Navigation Menu"),
                    ("view_item", "View Navigation Menu"),
                    ("all_items", "Navigation Menus"),
                    ("search_items", "Search Navigation Menus"),
                    ("parent_item_colon", "Parent Navigation Menu:"),
                    ("not_found", "No Navigation Menu found."),
                    ("not_found_in_trash", "No Navigation Menu found in Trash."),
                    ("archives", "Navigation Menu archives"),
                    ("insert_into_item", "Insert into Navigation Menu"),
                    ("uploaded_to_this_item", "Uploaded to this Navigation Menu"),
                    ("filter_items_list", "Filter Navigation Menu list"),
                    ("items_list_navigation", "Navigation Menus list navigation"),
                    ("items_list", "Navigation Menus list"),
                    ("item_updated", "Navigation Menu updated."),
                ]),
            ),
            (
                "description",
                s("Navigation menus that can be inserted into your site."),
            ),
            ("public", b(false)),
            ("_builtin", b(true)),
            ("_edit_link", s(navigation_edit_link)),
            ("has_archive", b(false)),
            ("show_ui", b(true)),
            ("show_in_menu", b(false)),
            ("show_in_admin_bar", b(false)),
            ("show_in_rest", b(true)),
            ("rewrite", b(false)),
            ("map_meta_cap", b(true)),
            (
                "capabilities",
                lit_str_map(&[
                    ("edit_others_posts", "edit_theme_options"),
                    ("delete_posts", "edit_theme_options"),
                    ("publish_posts", "edit_theme_options"),
                    ("create_posts", "edit_theme_options"),
                    ("read_private_posts", "edit_theme_options"),
                    ("delete_private_posts", "edit_theme_options"),
                    ("delete_published_posts", "edit_theme_options"),
                    ("delete_others_posts", "edit_theme_options"),
                    ("edit_private_posts", "edit_theme_options"),
                    ("edit_published_posts", "edit_theme_options"),
                    ("edit_posts", "edit_theme_options"),
                ]),
            ),
            ("rest_base", s("navigation")),
            ("rest_controller_class", s("WP_REST_Posts_Controller")),
            ("supports", lit_strings(&["title", "editor", "revisions"])),
        ],
    );
    register(
        ctx,
        state,
        "wp_font_family",
        vec![
            (
                "labels",
                lit_str_map(&[("name", "Font Families"), ("singular_name", "Font Family")]),
            ),
            ("public", b(false)),
            ("_builtin", b(true)),
            ("hierarchical", b(false)),
            ("capabilities", lit_str_map(FONT_CAPS)),
            ("map_meta_cap", b(true)),
            ("query_var", b(false)),
            ("rewrite", b(false)),
            ("show_in_rest", b(true)),
            ("rest_base", s("font-families")),
            (
                "rest_controller_class",
                s("WP_REST_Font_Families_Controller"),
            ),
            ("supports", lit_strings(&["title"])),
        ],
    );
    register(
        ctx,
        state,
        "wp_font_face",
        vec![
            (
                "labels",
                lit_str_map(&[("name", "Font Faces"), ("singular_name", "Font Face")]),
            ),
            ("public", b(false)),
            ("_builtin", b(true)),
            ("hierarchical", b(false)),
            ("capabilities", lit_str_map(FONT_CAPS)),
            ("map_meta_cap", b(true)),
            ("query_var", b(false)),
            ("rewrite", b(false)),
            ("show_in_rest", b(true)),
            (
                "rest_base",
                s("font-families/(?P<font_family_id>[\\d]+)/font-faces"),
            ),
            ("rest_controller_class", s("WP_REST_Font_Faces_Controller")),
            ("supports", lit_strings(&["title"])),
        ],
    );
}

/// `WP_Rewrite::add_endpoint( $name, $places, $query_var )`.
pub fn add_endpoint(state: &mut PostTypeState, name: &Value, places: &Value, query_var: &Value) {
    let query_var = if is_true(query_var) || is_null(query_var) {
        name.clone()
    } else {
        query_var.clone()
    };
    state
        .rewrite
        .endpoints
        .push([places.clone(), name.clone(), query_var.clone()]);
    if query_var.to_bool() {
        let qv = query_var.to_string_bytes();
        if !state.query_vars.contains(&qv) {
            state.query_vars.push(qv);
        }
    }
}

/// `add_feed( $feedname, $callback )`: returns the `do_feed_{name}` hook.
pub fn add_feed<C: HookContext>(
    ctx: &mut C,
    state: &mut PostTypeState,
    feedname: &Value,
    callback: &Value,
) -> Vec<u8> {
    let name = feedname.to_string_bytes();
    let known = state
        .rewrite
        .feeds
        .iter()
        .any(|f| matches!(feedname, Value::String(b) if b == f));
    if !known {
        state.rewrite.feeds.push(name.clone());
    }
    let hook = format!("do_feed_{}", String::from_utf8_lossy(&name));
    ctx.hooks().remove(&hook, &hook, 10);
    ctx.hooks()
        .add(&hook, &callable_id(callback), 10, noop_callback(2));
    hook.into_bytes()
}

/// `add_rewrite_tag( $tag, $regex, $query )`.
pub fn add_rewrite_tag(state: &mut PostTypeState, tag: &[u8], regex: &[u8], query: &[u8]) {
    if tag.len() < 3 || tag[0] != b'%' || tag[tag.len() - 1] != b'%' {
        return;
    }
    let mut query = query.to_vec();
    if !Value::String(query.clone()).to_bool() {
        let qv: Vec<u8> = {
            let mut t = tag;
            while let [b'%', rest @ ..] = t {
                t = rest;
            }
            while let [rest @ .., b'%'] = t {
                t = rest;
            }
            t.to_vec()
        };
        if !state.query_vars.contains(&qv) {
            state.query_vars.push(qv.clone());
        }
        query = qv;
        query.push(b'=');
    }
    state.rewrite.tags.add(tag, regex, &query);
}

/// `add_permastruct( $name, $struct, $args )` (without the 4th argument).
pub fn add_permastruct(state: &mut PostTypeState, name: &[u8], structure: &[u8], args: &Value) {
    let args = match args {
        Value::Array(a) => a.clone(),
        other => {
            let mut a = PhpArray::new();
            put(&mut a, "with_front", other.clone());
            a
        }
    };
    state.rewrite.add_permastruct(name, structure, &args);
}
