//! XML-RPC post type and taxonomy inspection methods:
//! `wp_getPostType`, `wp_getPostTypes`, `_prepare_post_type`,
//! `wp_getTaxonomy`, `wp_getTaxonomies`, `_prepare_taxonomy`.

use super::ixr_server::{CallOutcome, IxrError, key, text};
use super::server::{WpXmlrpcServer, extract_credentials};
use crate::Ctx;
use wprs_auth::capabilities::current_user_can;
use wprs_hooks::{apply_filters, do_action};
use wprs_model::registry::{POST_TYPES, TAXONOMIES, object_taxonomies, post_type, taxonomy};
use wprs_php::functions_php::wp_filter_object_list;
use wprs_php::{Key, PhpArray, Value};

/// Extra core `WP_Post_Type` properties read by `_prepare_post_type` and
/// `get_post_types($filter, 'objects')` beyond `wprs_rest::PostTypeObject`.
struct PostTypeExtra {
    show_ui: bool,
    show_in_menu: bool,
    show_in_nav_menus: bool,
    show_in_admin_bar: bool,
    show_in_rest: bool,
    menu_position: i64,
    menu_icon: Option<&'static str>,
    has_archive: bool,
    can_export: bool,
    delete_with_user: Option<bool>,
}

fn post_type_extra(name: &str) -> PostTypeExtra {
    match name {
        "post" => PostTypeExtra {
            show_ui: true,
            show_in_menu: true,
            show_in_nav_menus: true,
            show_in_admin_bar: true,
            show_in_rest: true,
            menu_position: 5,
            menu_icon: Some("dashicons-admin-post"),
            has_archive: false,
            can_export: true,
            delete_with_user: Some(true),
        },
        "page" => PostTypeExtra {
            show_ui: true,
            show_in_menu: true,
            show_in_nav_menus: true,
            show_in_admin_bar: true,
            show_in_rest: true,
            menu_position: 20,
            menu_icon: Some("dashicons-admin-page"),
            has_archive: false,
            can_export: true,
            delete_with_user: Some(true),
        },
        "attachment" => PostTypeExtra {
            show_ui: true,
            show_in_menu: true,
            show_in_nav_menus: false,
            show_in_admin_bar: true,
            show_in_rest: true,
            menu_position: 0,
            menu_icon: Some("dashicons-admin-media"),
            has_archive: false,
            can_export: true,
            delete_with_user: Some(true),
        },
        "revision" => PostTypeExtra {
            show_ui: false,
            show_in_menu: false,
            show_in_nav_menus: false,
            show_in_admin_bar: false,
            show_in_rest: false,
            menu_position: 0,
            menu_icon: None,
            has_archive: false,
            can_export: false,
            delete_with_user: Some(true),
        },
        "nav_menu_item" => PostTypeExtra {
            show_ui: false,
            show_in_menu: false,
            show_in_nav_menus: false,
            show_in_admin_bar: false,
            show_in_rest: true,
            menu_position: 0,
            menu_icon: None,
            has_archive: false,
            can_export: true,
            delete_with_user: Some(false),
        },
        "custom_css" => PostTypeExtra {
            show_ui: false,
            show_in_menu: false,
            show_in_nav_menus: false,
            show_in_admin_bar: false,
            show_in_rest: false,
            menu_position: 0,
            menu_icon: None,
            has_archive: false,
            can_export: true,
            delete_with_user: Some(false),
        },
        "customize_changeset" | "oembed_cache" | "user_request" => PostTypeExtra {
            show_ui: false,
            show_in_menu: false,
            show_in_nav_menus: false,
            show_in_admin_bar: false,
            show_in_rest: false,
            menu_position: 0,
            menu_icon: None,
            has_archive: false,
            can_export: false,
            delete_with_user: Some(false),
        },
        "wp_block" => PostTypeExtra {
            show_ui: true,
            show_in_menu: false,
            show_in_nav_menus: false,
            show_in_admin_bar: false,
            show_in_rest: true,
            menu_position: 0,
            menu_icon: None,
            has_archive: false,
            can_export: true,
            delete_with_user: None,
        },
        "wp_template" | "wp_template_part" | "wp_global_styles" => PostTypeExtra {
            show_ui: false,
            show_in_menu: false,
            show_in_nav_menus: false,
            show_in_admin_bar: false,
            show_in_rest: true,
            menu_position: 0,
            menu_icon: None,
            has_archive: false,
            can_export: true,
            delete_with_user: None,
        },
        "wp_navigation" => PostTypeExtra {
            show_ui: true,
            show_in_menu: false,
            show_in_nav_menus: false,
            show_in_admin_bar: false,
            show_in_rest: true,
            menu_position: 0,
            menu_icon: None,
            has_archive: false,
            can_export: true,
            delete_with_user: None,
        },
        // wp_font_family, wp_font_face
        _ => PostTypeExtra {
            show_ui: false,
            show_in_menu: false,
            show_in_nav_menus: false,
            show_in_admin_bar: false,
            show_in_rest: true,
            menu_position: 0,
            menu_icon: None,
            has_archive: false,
            can_export: true,
            delete_with_user: None,
        },
    }
}

struct TaxonomyExtra {
    show_ui: bool,
    show_in_menu: bool,
    show_in_nav_menus: Option<bool>, // None for post_format (depends on theme support)
    show_in_quick_edit: bool,
    show_admin_column: bool,
    show_in_rest: bool,
}

fn taxonomy_extra(name: &str) -> TaxonomyExtra {
    match name {
        "category" | "post_tag" => TaxonomyExtra {
            show_ui: true,
            show_in_menu: true,
            show_in_nav_menus: Some(true),
            show_in_quick_edit: true,
            show_admin_column: true,
            show_in_rest: true,
        },
        "nav_menu" => TaxonomyExtra {
            show_ui: false,
            show_in_menu: false,
            show_in_nav_menus: Some(false),
            show_in_quick_edit: false,
            show_admin_column: false,
            show_in_rest: true,
        },
        "link_category" => TaxonomyExtra {
            show_ui: true,
            show_in_menu: true,
            show_in_nav_menus: Some(false),
            show_in_quick_edit: true,
            show_admin_column: false,
            show_in_rest: false,
        },
        "post_format" => TaxonomyExtra {
            show_ui: false,
            show_in_menu: false,
            show_in_nav_menus: None,
            show_in_quick_edit: false,
            show_admin_column: false,
            show_in_rest: false,
        },
        "wp_theme" | "wp_template_part_area" => TaxonomyExtra {
            show_ui: false,
            show_in_menu: false,
            show_in_nav_menus: Some(false),
            show_in_quick_edit: false,
            show_admin_column: false,
            show_in_rest: false,
        },
        // wp_pattern_category
        _ => TaxonomyExtra {
            show_ui: true,
            show_in_menu: true,
            show_in_nav_menus: Some(false),
            show_in_quick_edit: true,
            show_admin_column: true,
            show_in_rest: true,
        },
    }
}

fn string_list(val: &Value) -> Vec<Vec<u8>> {
    match val {
        Value::Array(arr) => arr.iter().map(|(_, v)| v.to_string_bytes()).collect(),
        _ => Vec::new(),
    }
}

fn has_field(fields: &[Vec<u8>], name: &[u8]) -> bool {
    fields.iter().any(|f| f.as_slice() == name)
}

fn object_props_array(val: Value) -> Value {
    match val {
        Value::Object { properties, .. } => Value::Array(properties),
        other => other,
    }
}

pub(crate) fn post_type_cap_bytes(obj: &wprs_rest::PostTypeObject, cap: &str) -> Vec<u8> {
    match &obj.cap {
        Value::Object { properties, .. } | Value::Array(properties) => properties
            .get(&key(cap))
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

pub(crate) fn post_type_is_internal_only(name: &str, obj: &wprs_rest::PostTypeObject) -> bool {
    let extra = post_type_extra(name);
    !obj.public && !extra.show_in_rest
}

pub(crate) fn post_type_supports_feature(
    ctx: &mut Ctx,
    name: &str,
    feature: &str,
) -> Result<bool, String> {
    let Some(obj) = wprs_rest::post_type_object(ctx, name).map_err(|e| format!("{e:?}"))? else {
        return Ok(false);
    };
    Ok(match &obj.supports {
        Value::Object { properties, .. } | Value::Array(properties) => {
            properties.get(&key(feature)).is_some_and(Value::to_bool)
        }
        _ => false,
    })
}

fn edit_posts_cap_bytes(obj: &wprs_rest::PostTypeObject) -> Vec<u8> {
    post_type_cap_bytes(obj, "edit_posts")
}

fn assign_terms_cap_bytes(obj: &wprs_rest::TaxonomyObject) -> Vec<u8> {
    match &obj.cap {
        Value::Object { properties, .. } | Value::Array(properties) => properties
            .get(&key("assign_terms"))
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Build a filterable `WP_Post_Type`-shaped `PhpArray` for `wp_filter_object_list`.
fn post_type_filter_row(name: &str, obj: &wprs_rest::PostTypeObject) -> Value {
    let reg = post_type(name.as_bytes());
    let extra = post_type_extra(name);
    let mut row = PhpArray::new();
    row.insert(key("name"), text(name));
    row.insert(key("label"), obj.label.clone());
    row.insert(key("description"), text(obj.description));
    row.insert(key("public"), Value::Bool(obj.public));
    row.insert(key("hierarchical"), Value::Bool(obj.hierarchical));
    row.insert(
        key("exclude_from_search"),
        Value::Bool(obj.exclude_from_search),
    );
    row.insert(
        key("publicly_queryable"),
        Value::Bool(obj.publicly_queryable),
    );
    row.insert(key("show_ui"), Value::Bool(extra.show_ui));
    row.insert(key("show_in_menu"), Value::Bool(extra.show_in_menu));
    row.insert(
        key("show_in_nav_menus"),
        Value::Bool(extra.show_in_nav_menus),
    );
    row.insert(
        key("show_in_admin_bar"),
        Value::Bool(extra.show_in_admin_bar),
    );
    row.insert(
        key("menu_position"),
        if extra.menu_position > 0 {
            Value::Int(extra.menu_position)
        } else {
            Value::Null
        },
    );
    row.insert(
        key("menu_icon"),
        extra.menu_icon.map(text).unwrap_or(Value::Null),
    );
    row.insert(key("capability_type"), text(obj.capability_type));
    row.insert(key("map_meta_cap"), Value::Bool(obj.map_meta_cap));
    row.insert(key("has_archive"), Value::Bool(extra.has_archive));
    row.insert(
        key("query_var"),
        reg.and_then(|r| r.query_var)
            .map(text)
            .unwrap_or(Value::Bool(false)),
    );
    row.insert(key("can_export"), Value::Bool(extra.can_export));
    row.insert(
        key("delete_with_user"),
        extra
            .delete_with_user
            .map(Value::Bool)
            .unwrap_or(Value::Null),
    );
    row.insert(key("_builtin"), Value::Bool(true));
    row.insert(key("show_in_rest"), Value::Bool(extra.show_in_rest));
    Value::Array(row)
}

/// `wp_xmlrpc_server::_prepare_post_type( $post_type, $fields )`.
pub fn prepare_post_type(
    ctx: &mut Ctx,
    name: &str,
    obj: wprs_rest::PostTypeObject,
    fields: &[Vec<u8>],
) -> Result<Value, String> {
    let extra = post_type_extra(name);
    let mut out = PhpArray::new();
    out.insert(key("name"), text(name));
    out.insert(key("label"), obj.label);
    out.insert(key("hierarchical"), Value::Bool(obj.hierarchical));
    out.insert(key("public"), Value::Bool(obj.public));
    out.insert(key("show_ui"), Value::Bool(extra.show_ui));
    out.insert(key("_builtin"), Value::Bool(true));
    out.insert(key("has_archive"), Value::Bool(extra.has_archive));
    out.insert(key("supports"), object_props_array(obj.supports));

    if has_field(fields, b"labels") {
        out.insert(key("labels"), object_props_array(obj.labels));
    }
    if has_field(fields, b"cap") {
        out.insert(key("cap"), object_props_array(obj.cap));
        out.insert(key("map_meta_cap"), Value::Bool(obj.map_meta_cap));
    }
    if has_field(fields, b"menu") {
        out.insert(key("menu_position"), Value::Int(extra.menu_position));
        out.insert(
            key("menu_icon"),
            extra.menu_icon.map(text).unwrap_or(Value::Null),
        );
        out.insert(key("show_in_menu"), Value::Bool(extra.show_in_menu));
    }
    if has_field(fields, b"taxonomies") {
        let mut tax_list = PhpArray::new();
        for (i, t) in object_taxonomies(name).into_iter().enumerate() {
            tax_list.insert(Key::Int(i as i64), text(t));
        }
        out.insert(key("taxonomies"), Value::Array(tax_list));
    }
    let mut pt_props = PhpArray::new();
    pt_props.insert(key("name"), text(name));
    let pt_val = Value::Object {
        class: "WP_Post_Type".into(),
        properties: pt_props,
    };
    Ok(apply_filters(
        ctx,
        "xmlrpc_prepare_post_type",
        Value::Array(out),
        &[pt_val],
    ))
}

fn default_posttype_fields(ctx: &mut Ctx, method: &str) -> Vec<Vec<u8>> {
    let mut defaults = PhpArray::new();
    defaults.insert(Key::Int(0), text("labels"));
    defaults.insert(Key::Int(1), text("cap"));
    defaults.insert(Key::Int(2), text("taxonomies"));
    let filtered = apply_filters(
        ctx,
        "xmlrpc_default_posttype_fields",
        Value::Array(defaults),
        &[text(method)],
    );
    string_list(&filtered)
}

/// `wp_xmlrpc_server::wp_getPostType( $args )`.
pub fn wp_get_post_type(
    server: &mut WpXmlrpcServer,
    ctx: &mut Ctx,
    mut args: Value,
) -> CallOutcome {
    if let Err(err) = server.minimum_args(&args, 4) {
        return CallOutcome::Fault(err);
    }
    WpXmlrpcServer::escape(&mut args);
    let (username, password) = extract_credentials(&args, 1, 2);
    let post_type_name = match &args {
        Value::Array(arr) => arr
            .get(&Key::Int(3))
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let fields = match &args {
        Value::Array(arr) if arr.get(&Key::Int(4)).is_some() => {
            string_list(arr.get(&Key::Int(4)).unwrap_or(&Value::Null))
        }
        _ => default_posttype_fields(ctx, "wp.getPostType"),
    };

    if let Err(fail) = server.login(ctx, &username, &password) {
        return fail.into_outcome();
    }
    do_action(ctx, "xmlrpc_call", &[text("wp.getPostType"), args.clone()]);

    let name_str = String::from_utf8_lossy(&post_type_name).into_owned();
    if post_type(&post_type_name).is_none() {
        return CallOutcome::Fault(IxrError::new(403, "Invalid post type."));
    }
    let obj = match wprs_rest::post_type_object(ctx, &name_str) {
        Ok(Some(o)) => o,
        Ok(None) => return CallOutcome::Fault(IxrError::new(403, "Invalid post type.")),
        Err(e) => return CallOutcome::Unsupported(e.to_string()),
    };
    let edit_cap = edit_posts_cap_bytes(&obj);
    match current_user_can(ctx, &edit_cap, &[]) {
        Ok(true) => {}
        Ok(false) => {
            return CallOutcome::Fault(IxrError::new(
                401,
                "Sorry, you are not allowed to edit posts in this post type.",
            ));
        }
        Err(e) => return CallOutcome::Unsupported(format!("{e:?}")),
    }

    match prepare_post_type(ctx, &name_str, obj, &fields) {
        Ok(val) => CallOutcome::Value(val),
        Err(e) => CallOutcome::Unsupported(e),
    }
}

/// `wp_xmlrpc_server::wp_getPostTypes( $args )`.
pub fn wp_get_post_types(
    server: &mut WpXmlrpcServer,
    ctx: &mut Ctx,
    mut args: Value,
) -> CallOutcome {
    if let Err(err) = server.minimum_args(&args, 3) {
        return CallOutcome::Fault(err);
    }
    WpXmlrpcServer::escape(&mut args);
    let (username, password) = extract_credentials(&args, 1, 2);
    let filter = match &args {
        Value::Array(arr) => match arr.get(&Key::Int(3)) {
            Some(Value::Array(f)) => f.clone(),
            Some(_) => PhpArray::new(),
            None => {
                let mut f = PhpArray::new();
                f.insert(key("public"), Value::Bool(true));
                f
            }
        },
        _ => PhpArray::new(),
    };
    let fields = match &args {
        Value::Array(arr) if arr.get(&Key::Int(4)).is_some() => {
            string_list(arr.get(&Key::Int(4)).unwrap_or(&Value::Null))
        }
        _ => default_posttype_fields(ctx, "wp.getPostTypes"),
    };

    if let Err(fail) = server.login(ctx, &username, &password) {
        return fail.into_outcome();
    }
    do_action(ctx, "xmlrpc_call", &[text("wp.getPostTypes"), args.clone()]);

    let mut all_rows = PhpArray::new();
    let mut objects = Vec::new();
    for pt in POST_TYPES {
        let obj = match wprs_rest::post_type_object(ctx, pt.name) {
            Ok(Some(o)) => o,
            Ok(None) => continue,
            Err(e) => return CallOutcome::Unsupported(e.to_string()),
        };
        all_rows.insert(key(pt.name), post_type_filter_row(pt.name, &obj));
        objects.push((pt.name, obj));
    }

    let matched = wp_filter_object_list(
        &Value::Array(all_rows),
        &filter,
        b"and",
        &Value::Bool(false),
    );
    let mut result = PhpArray::new();
    for (name, obj) in objects {
        if matched.get(&key(name)).is_none() {
            continue;
        }
        let edit_cap = edit_posts_cap_bytes(&obj);
        match current_user_can(ctx, &edit_cap, &[]) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(e) => return CallOutcome::Unsupported(format!("{e:?}")),
        }
        match prepare_post_type(ctx, name, obj, &fields) {
            Ok(prepared) => result.insert(key(name), prepared),
            Err(e) => return CallOutcome::Unsupported(e),
        }
    }
    CallOutcome::Value(Value::Array(result))
}

fn taxonomy_filter_row(
    ctx: &mut Ctx,
    name: &str,
    obj: &wprs_rest::TaxonomyObject,
) -> Result<Value, String> {
    let reg = taxonomy(name.as_bytes());
    let extra = taxonomy_extra(name);
    let show_in_nav_menus = match extra.show_in_nav_menus {
        Some(v) => v,
        None => wprs_theme::theme_info::current_theme_supports(ctx, "post-formats")
            .map_err(|e| format!("{e:?}"))?,
    };
    let mut row = PhpArray::new();
    row.insert(key("name"), text(name));
    row.insert(key("label"), obj.label.clone());
    row.insert(key("public"), Value::Bool(obj.public));
    row.insert(
        key("publicly_queryable"),
        Value::Bool(reg.is_some_and(|t| t.publicly_queryable)),
    );
    row.insert(key("hierarchical"), Value::Bool(obj.hierarchical));
    row.insert(key("show_ui"), Value::Bool(extra.show_ui));
    row.insert(key("show_in_menu"), Value::Bool(extra.show_in_menu));
    row.insert(key("show_in_nav_menus"), Value::Bool(show_in_nav_menus));
    row.insert(key("show_tagcloud"), Value::Bool(obj.show_tagcloud));
    row.insert(
        key("show_in_quick_edit"),
        Value::Bool(extra.show_in_quick_edit),
    );
    row.insert(
        key("show_admin_column"),
        Value::Bool(extra.show_admin_column),
    );
    row.insert(
        key("query_var"),
        reg.and_then(|r| r.query_var)
            .map(text)
            .unwrap_or(Value::Bool(false)),
    );
    row.insert(key("_builtin"), Value::Bool(true));
    row.insert(key("show_in_rest"), Value::Bool(extra.show_in_rest));
    Ok(Value::Array(row))
}

/// `wp_xmlrpc_server::_prepare_taxonomy( $taxonomy, $fields )`.
pub fn prepare_taxonomy(
    ctx: &mut Ctx,
    name: &str,
    obj: wprs_rest::TaxonomyObject,
    fields: &[Vec<u8>],
) -> Result<Value, String> {
    let extra = taxonomy_extra(name);
    let mut out = PhpArray::new();
    out.insert(key("name"), text(name));
    out.insert(key("label"), obj.label);
    out.insert(key("hierarchical"), Value::Bool(obj.hierarchical));
    out.insert(key("public"), Value::Bool(obj.public));
    out.insert(key("show_ui"), Value::Bool(extra.show_ui));
    out.insert(key("_builtin"), Value::Bool(true));

    if has_field(fields, b"labels") {
        out.insert(key("labels"), object_props_array(obj.labels));
    }
    if has_field(fields, b"cap") {
        out.insert(key("cap"), object_props_array(obj.cap));
    }
    if has_field(fields, b"menu") {
        out.insert(key("show_in_menu"), Value::Bool(extra.show_in_menu));
    }
    if has_field(fields, b"object_type") {
        let mut obj_types = PhpArray::new();
        if let Some(reg) = taxonomy(name.as_bytes()) {
            for (i, ot) in reg.object_type.iter().enumerate() {
                obj_types.insert(Key::Int(i as i64), text(ot));
            }
        }
        out.insert(key("object_type"), Value::Array(obj_types));
    }
    let mut tax_props = PhpArray::new();
    tax_props.insert(key("name"), text(name));
    let tax_val = Value::Object {
        class: "WP_Taxonomy".into(),
        properties: tax_props,
    };
    let mut fields_arr = PhpArray::new();
    for (i, f) in fields.iter().enumerate() {
        fields_arr.insert(Key::Int(i as i64), Value::String(f.clone()));
    }
    Ok(apply_filters(
        ctx,
        "xmlrpc_prepare_taxonomy",
        Value::Array(out),
        &[tax_val, Value::Array(fields_arr)],
    ))
}

fn default_taxonomy_fields(ctx: &mut Ctx, method: &str) -> Vec<Vec<u8>> {
    let mut defaults = PhpArray::new();
    defaults.insert(Key::Int(0), text("labels"));
    defaults.insert(Key::Int(1), text("cap"));
    defaults.insert(Key::Int(2), text("object_type"));
    let filtered = apply_filters(
        ctx,
        "xmlrpc_default_taxonomy_fields",
        Value::Array(defaults),
        &[text(method)],
    );
    string_list(&filtered)
}

/// `wp_xmlrpc_server::wp_getTaxonomy( $args )`.
pub fn wp_get_taxonomy(server: &mut WpXmlrpcServer, ctx: &mut Ctx, mut args: Value) -> CallOutcome {
    if let Err(err) = server.minimum_args(&args, 4) {
        return CallOutcome::Fault(err);
    }
    WpXmlrpcServer::escape(&mut args);
    let (username, password) = extract_credentials(&args, 1, 2);
    let tax_name = match &args {
        Value::Array(arr) => arr
            .get(&Key::Int(3))
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let fields = match &args {
        Value::Array(arr) if arr.get(&Key::Int(4)).is_some() => {
            string_list(arr.get(&Key::Int(4)).unwrap_or(&Value::Null))
        }
        _ => default_taxonomy_fields(ctx, "wp.getTaxonomy"),
    };

    if let Err(fail) = server.login(ctx, &username, &password) {
        return fail.into_outcome();
    }
    do_action(ctx, "xmlrpc_call", &[text("wp.getTaxonomy"), args.clone()]);

    let name_str = String::from_utf8_lossy(&tax_name).into_owned();
    if taxonomy(&tax_name).is_none() {
        return CallOutcome::Fault(IxrError::new(403, "Invalid taxonomy."));
    }
    let obj = match wprs_rest::taxonomy_object(ctx, &name_str) {
        Ok(Some(o)) => o,
        Ok(None) => return CallOutcome::Fault(IxrError::new(403, "Invalid taxonomy.")),
        Err(e) => return CallOutcome::Unsupported(e.to_string()),
    };
    let assign_cap = assign_terms_cap_bytes(&obj);
    match current_user_can(ctx, &assign_cap, &[]) {
        Ok(true) => {}
        Ok(false) => {
            return CallOutcome::Fault(IxrError::new(
                401,
                "Sorry, you are not allowed to assign terms in this taxonomy.",
            ));
        }
        Err(e) => return CallOutcome::Unsupported(format!("{e:?}")),
    }

    match prepare_taxonomy(ctx, &name_str, obj, &fields) {
        Ok(val) => CallOutcome::Value(val),
        Err(e) => CallOutcome::Unsupported(e),
    }
}

/// `wp_xmlrpc_server::wp_getTaxonomies( $args )`.
pub fn wp_get_taxonomies(
    server: &mut WpXmlrpcServer,
    ctx: &mut Ctx,
    mut args: Value,
) -> CallOutcome {
    if let Err(err) = server.minimum_args(&args, 3) {
        return CallOutcome::Fault(err);
    }
    WpXmlrpcServer::escape(&mut args);
    let (username, password) = extract_credentials(&args, 1, 2);
    let filter = match &args {
        Value::Array(arr) => match arr.get(&Key::Int(3)) {
            Some(Value::Array(f)) => f.clone(),
            Some(_) => PhpArray::new(),
            None => {
                let mut f = PhpArray::new();
                f.insert(key("public"), Value::Bool(true));
                f
            }
        },
        _ => PhpArray::new(),
    };
    let fields = match &args {
        Value::Array(arr) if arr.get(&Key::Int(4)).is_some() => {
            string_list(arr.get(&Key::Int(4)).unwrap_or(&Value::Null))
        }
        _ => default_taxonomy_fields(ctx, "wp.getTaxonomies"),
    };

    if let Err(fail) = server.login(ctx, &username, &password) {
        return fail.into_outcome();
    }
    do_action(
        ctx,
        "xmlrpc_call",
        &[text("wp.getTaxonomies"), args.clone()],
    );

    let mut all_rows = PhpArray::new();
    let mut objects = Vec::new();
    for tax in TAXONOMIES {
        let obj = match wprs_rest::taxonomy_object(ctx, tax.name) {
            Ok(Some(o)) => o,
            Ok(None) => continue,
            Err(e) => return CallOutcome::Unsupported(e.to_string()),
        };
        let row = match taxonomy_filter_row(ctx, tax.name, &obj) {
            Ok(r) => r,
            Err(e) => return CallOutcome::Unsupported(e),
        };
        all_rows.insert(key(tax.name), row);
        objects.push((tax.name, obj));
    }

    let matched = wp_filter_object_list(
        &Value::Array(all_rows),
        &filter,
        b"and",
        &Value::Bool(false),
    );
    let mut result = PhpArray::new();
    let mut idx: i64 = 0;
    for (name, obj) in objects {
        if matched.get(&key(name)).is_none() {
            continue;
        }
        let assign_cap = assign_terms_cap_bytes(&obj);
        match current_user_can(ctx, &assign_cap, &[]) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(e) => return CallOutcome::Unsupported(format!("{e:?}")),
        }
        match prepare_taxonomy(ctx, name, obj, &fields) {
            Ok(prepared) => {
                result.insert(Key::Int(idx), prepared);
                idx += 1;
            }
            Err(e) => return CallOutcome::Unsupported(e),
        }
    }
    CallOutcome::Value(Value::Array(result))
}
