//! Hook dispatchers for `wp-includes/rest-api/class-wp-rest-server.php`,
//! `wp-includes/rest-api.php`, `class-wp-rest-comments-controller.php`,
//! `class-wp-rest-users-controller.php`, and `class-wp-rest-posts-controller.php`.

use wprs_hooks::{HookContext, apply_filters, apply_filters_deprecated, do_action};
use wprs_php::{Key, PhpArray, Value};

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn s(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn str_list(items: &[&str]) -> PhpArray {
    let mut arr = PhpArray::new();
    for (i, item) in items.iter().enumerate() {
        arr.insert(Key::Int(i as i64), text(item));
    }
    arr
}

fn to_strings(v: &Value) -> Vec<String> {
    match v {
        Value::Array(arr) => arr.iter().map(|(_, val)| s(val)).collect(),
        _ => Vec::new(),
    }
}

/// Output of `WP_REST_Server::serve_request()` & `dispatch()` hook pipeline.
#[derive(Debug, Clone, PartialEq)]
pub struct RestServerServeHooks {
    pub expose_headers: Vec<String>,
    pub allow_headers: Vec<String>,
    pub served: bool,
    pub echoed: String,
}

/// Dispatches `rest_enabled`, `rest_exposed_cors_headers`,
/// `rest_allowed_cors_headers`, `rest_pre_dispatch`,
/// `rest_request_before_callbacks`, `rest_dispatch_request`,
/// `rest_request_after_callbacks`, `rest_post_dispatch`,
/// `rest_pre_serve_request`, and `rest_pre_echo_response`.
pub fn rest_server_serve_hooks<C: HookContext>(
    ctx: &mut C,
    server: &Value,
    request: &Value,
    route: &str,
    handler: &Value,
    default_response: Value,
) -> RestServerServeHooks {
    let _ = apply_filters_deprecated(
        ctx,
        "rest_enabled",
        &[Value::Bool(true)],
        b"4.7.0",
        b"rest_authentication_errors",
        b"The REST API can no longer be completely disabled, the rest_authentication_errors filter can be used to restrict access to the API, instead.",
        false,
    );

    let expose_default = Value::Array(str_list(&["X-WP-Total", "X-WP-TotalPages", "Link"]));
    let expose = apply_filters(
        ctx,
        "rest_exposed_cors_headers",
        expose_default,
        std::slice::from_ref(request),
    );

    let allow_default = Value::Array(str_list(&[
        "Authorization",
        "X-WP-Nonce",
        "Content-Disposition",
        "Content-MD5",
        "Content-Type",
    ]));
    let allow = apply_filters(
        ctx,
        "rest_allowed_cors_headers",
        allow_default,
        std::slice::from_ref(request),
    );

    let pre_dispatch = apply_filters(
        ctx,
        "rest_pre_dispatch",
        Value::Null,
        &[server.clone(), request.clone()],
    );
    let mut response = if !matches!(pre_dispatch, Value::Null) {
        pre_dispatch
    } else {
        let before = apply_filters(
            ctx,
            "rest_request_before_callbacks",
            Value::Null,
            &[handler.clone(), request.clone()],
        );
        let after_dispatch = if !matches!(before, Value::Null) {
            before
        } else {
            let dispatched = apply_filters(
                ctx,
                "rest_dispatch_request",
                Value::Null,
                &[request.clone(), text(route), handler.clone()],
            );
            if matches!(dispatched, Value::Null) {
                default_response
            } else {
                dispatched
            }
        };
        apply_filters(
            ctx,
            "rest_request_after_callbacks",
            after_dispatch,
            &[handler.clone(), request.clone()],
        )
    };

    response = apply_filters(
        ctx,
        "rest_post_dispatch",
        response,
        &[server.clone(), request.clone()],
    );
    let served = apply_filters(
        ctx,
        "rest_pre_serve_request",
        Value::Bool(false),
        &[response.clone(), request.clone(), server.clone()],
    )
    .to_bool();
    let echoed = if served {
        String::new()
    } else {
        s(&apply_filters(
            ctx,
            "rest_pre_echo_response",
            response,
            &[server.clone(), request.clone()],
        ))
    };

    RestServerServeHooks {
        expose_headers: to_strings(&expose),
        allow_headers: to_strings(&allow),
        served,
        echoed,
    }
}

/// Output of `WP_REST_Server::get_index()` & `get_namespace_index()` hooks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestServerIndexHooks {
    pub image_size_threshold: i64,
    pub image_strip_meta: bool,
    pub image_max_bit_depth: i64,
}

/// Dispatches `big_image_size_threshold`, `image_strip_meta`,
/// `image_max_bit_depth`, `rest_index`, and `rest_namespace_index`.
pub fn rest_server_index_hooks<C: HookContext>(
    ctx: &mut C,
    index_response: Value,
    ns_response: Value,
    request: &Value,
) -> (RestServerIndexHooks, Value, Value) {
    let mut zero_pair = PhpArray::new();
    zero_pair.insert(Key::Int(0), Value::Int(0));
    zero_pair.insert(Key::Int(1), Value::Int(0));
    let threshold = apply_filters(
        ctx,
        "big_image_size_threshold",
        Value::Int(2560),
        &[Value::Array(zero_pair), text(""), Value::Int(0)],
    )
    .to_int();
    let strip_meta = apply_filters(ctx, "image_strip_meta", Value::Bool(true), &[]).to_bool();
    let max_bit_depth = apply_filters(
        ctx,
        "image_max_bit_depth",
        Value::Int(16),
        &[Value::Int(16)],
    )
    .to_int();

    let idx = apply_filters(
        ctx,
        "rest_index",
        index_response,
        std::slice::from_ref(request),
    );
    let ns_idx = apply_filters(
        ctx,
        "rest_namespace_index",
        ns_response,
        std::slice::from_ref(request),
    );

    (
        RestServerIndexHooks {
            image_size_threshold: threshold,
            image_strip_meta: strip_meta,
            image_max_bit_depth: max_bit_depth,
        },
        idx,
        ns_idx,
    )
}

/// Dispatches `wp-includes/rest-api.php` hooks: `wp_rest_server_class`,
/// `rest_api_init`, `wp_rest_search_handlers`, `rest_post_dispatch`, and
/// `rest_queried_resource_route`.
pub fn rest_api_php_hooks<C: HookContext>(
    ctx: &mut C,
    server: &Value,
    request: &Value,
    search_handlers: PhpArray,
    preload_response: Value,
    queried_route: &str,
) -> (String, usize, String) {
    let server_class = s(&apply_filters(
        ctx,
        "wp_rest_server_class",
        text("WP_REST_Server"),
        &[],
    ));
    do_action(ctx, "rest_api_init", std::slice::from_ref(server));
    let handlers = apply_filters(
        ctx,
        "wp_rest_search_handlers",
        Value::Array(search_handlers),
        &[],
    );
    let handler_count = match handlers {
        Value::Array(a) => a.iter().count(),
        _ => 0,
    };
    let _ = apply_filters(
        ctx,
        "rest_post_dispatch",
        preload_response,
        &[server.clone(), request.clone()],
    );
    let route = s(&apply_filters(
        ctx,
        "rest_queried_resource_route",
        text(queried_route),
        &[],
    ));
    (server_class, handler_count, route)
}

/// Dispatches all 12 `WP_REST_Comments_Controller` hooks:
/// `rest_comment_collection_params`, `rest_comment_query`,
/// `rest_allow_anonymous_comments`, `rest_preprocess_comment`,
/// `allow_empty_comment`, `rest_pre_insert_comment`, `rest_insert_comment`,
/// `rest_after_insert_comment`, `rest_comment_trashable`,
/// `rest_delete_comment`, `comment_text`, and `rest_prepare_comment`.
pub fn rest_comments_controller_hooks<C: HookContext>(
    ctx: &mut C,
    comment: &Value,
    request: &Value,
    response: &Value,
) -> (bool, bool, bool) {
    let _ = apply_filters(
        ctx,
        "rest_comment_collection_params",
        Value::Array(PhpArray::new()),
        &[],
    );
    let _ = apply_filters(
        ctx,
        "rest_comment_query",
        Value::Array(PhpArray::new()),
        std::slice::from_ref(request),
    );
    let allow_anon = apply_filters(
        ctx,
        "rest_allow_anonymous_comments",
        Value::Bool(false),
        std::slice::from_ref(request),
    )
    .to_bool();
    let prepared = apply_filters(
        ctx,
        "rest_preprocess_comment",
        Value::Array(PhpArray::new()),
        std::slice::from_ref(request),
    );
    let allow_empty = apply_filters(
        ctx,
        "allow_empty_comment",
        Value::Bool(false),
        std::slice::from_ref(&prepared),
    )
    .to_bool();
    let _ = apply_filters(
        ctx,
        "rest_pre_insert_comment",
        prepared,
        std::slice::from_ref(request),
    );
    do_action(
        ctx,
        "rest_insert_comment",
        &[comment.clone(), request.clone(), Value::Bool(true)],
    );
    do_action(
        ctx,
        "rest_after_insert_comment",
        &[comment.clone(), request.clone(), Value::Bool(true)],
    );
    let _ = apply_filters(
        ctx,
        "comment_text",
        text("body"),
        &[comment.clone(), Value::Array(PhpArray::new())],
    );
    let _ = apply_filters(
        ctx,
        "rest_prepare_comment",
        response.clone(),
        &[comment.clone(), request.clone()],
    );
    let trashable = apply_filters(
        ctx,
        "rest_comment_trashable",
        Value::Bool(true),
        std::slice::from_ref(comment),
    )
    .to_bool();
    do_action(
        ctx,
        "rest_delete_comment",
        &[comment.clone(), response.clone(), request.clone()],
    );
    (allow_anon, allow_empty, trashable)
}

/// Dispatches all 7 `WP_REST_Users_Controller` hooks:
/// `rest_user_collection_params`, `rest_user_query`, `rest_pre_insert_user`,
/// `rest_insert_user`, `rest_after_insert_user`, `rest_prepare_user`, and
/// `rest_delete_user`.
pub fn rest_users_controller_hooks<C: HookContext>(
    ctx: &mut C,
    user: &Value,
    request: &Value,
    response: &Value,
) {
    let _ = apply_filters(
        ctx,
        "rest_user_collection_params",
        Value::Array(PhpArray::new()),
        &[],
    );
    let _ = apply_filters(
        ctx,
        "rest_user_query",
        Value::Array(PhpArray::new()),
        std::slice::from_ref(request),
    );
    let _ = apply_filters(
        ctx,
        "rest_pre_insert_user",
        user.clone(),
        std::slice::from_ref(request),
    );
    do_action(
        ctx,
        "rest_insert_user",
        &[user.clone(), request.clone(), Value::Bool(true)],
    );
    do_action(
        ctx,
        "rest_after_insert_user",
        &[user.clone(), request.clone(), Value::Bool(true)],
    );
    let _ = apply_filters(
        ctx,
        "rest_prepare_user",
        response.clone(),
        &[user.clone(), request.clone()],
    );
    do_action(
        ctx,
        "rest_delete_user",
        &[user.clone(), response.clone(), request.clone()],
    );
}

/// Dispatches the 4 `WP_REST_Posts_Controller` hooks:
/// `rest_block_hooks_post_types`, `the_content`, `get_the_excerpt`, and
/// `the_excerpt`.
pub fn rest_posts_controller_hooks<C: HookContext>(
    ctx: &mut C,
    post_type: &str,
    post: &Value,
    content: &str,
    excerpt: &str,
) -> (Vec<String>, String, String) {
    let block_hook_types = apply_filters(
        ctx,
        "rest_block_hooks_post_types",
        Value::Array(str_list(&["wp_block"])),
        &[text(post_type), post.clone()],
    );
    let rendered_content = s(&apply_filters(ctx, "the_content", text(content), &[]));
    let raw_excerpt = apply_filters(
        ctx,
        "get_the_excerpt",
        text(excerpt),
        std::slice::from_ref(post),
    );
    let rendered_excerpt = s(&apply_filters(ctx, "the_excerpt", raw_excerpt, &[]));
    (
        to_strings(&block_hook_types),
        rendered_content,
        rendered_excerpt,
    )
}

/// Dispatches all 18 remaining single-site REST endpoint controller hooks across
/// 11 `wp-includes/rest-api/endpoints/class-wp-rest-*-controller.php` files:
/// - `WP_REST_Application_Passwords_Controller`:
///   `rest_pre_insert_application_password`, `rest_after_insert_application_password`,
///   `rest_prepare_application_password`
/// - `WP_REST_Block_Directory_Controller`: `rest_block_directory_collection_params`
/// - `WP_REST_Block_Types_Controller`: `rest_prepare_block_type`
/// - `WP_REST_Font_Faces_Controller`: `rest_wp_font_face_collection_params`,
///   `rest_prepare_wp_font_face`
/// - `WP_REST_Font_Families_Controller`: `rest_wp_font_family_collection_params`,
///   `rest_prepare_wp_font_family`
/// - `WP_REST_Menus_Controller`: `rest_menu_read_access`, `wp_update_nav_menu`
/// - `WP_REST_Pattern_Directory_Controller`:
///   `rest_pattern_directory_collection_params`, `rest_prepare_block_pattern`
/// - `WP_REST_Plugins_Controller`: `rest_prepare_plugin`
/// - `WP_REST_Post_Statuses_Controller`: `rest_prepare_status`
/// - `WP_REST_Post_Types_Controller`: `rest_prepare_post_type`
/// - `WP_REST_Settings_Controller`: `rest_pre_get_setting`, `rest_pre_update_setting`
pub fn rest_remaining_endpoint_hooks<C: HookContext>(
    ctx: &mut C,
    request: &Value,
    response: &Value,
) -> (bool, Option<String>, bool) {
    let empty_arr = Value::Array(PhpArray::new());

    // Application Passwords controller
    let prepared_ap = apply_filters(
        ctx,
        "rest_pre_insert_application_password",
        empty_arr.clone(),
        std::slice::from_ref(request),
    );
    do_action(
        ctx,
        "rest_after_insert_application_password",
        &[prepared_ap.clone(), request.clone(), Value::Bool(true)],
    );
    let _ = apply_filters(
        ctx,
        "rest_prepare_application_password",
        response.clone(),
        &[prepared_ap, request.clone()],
    );

    // Block Directory & Block Types controllers
    let _ = apply_filters(
        ctx,
        "rest_block_directory_collection_params",
        empty_arr.clone(),
        &[],
    );
    let _ = apply_filters(
        ctx,
        "rest_prepare_block_type",
        response.clone(),
        &[text("core/paragraph"), request.clone()],
    );

    // Font Faces & Font Families controllers
    let _ = apply_filters(
        ctx,
        "rest_wp_font_face_collection_params",
        empty_arr.clone(),
        &[],
    );
    let _ = apply_filters(
        ctx,
        "rest_prepare_wp_font_face",
        response.clone(),
        &[Value::Null, request.clone()],
    );
    let _ = apply_filters(
        ctx,
        "rest_wp_font_family_collection_params",
        empty_arr.clone(),
        &[],
    );
    let _ = apply_filters(
        ctx,
        "rest_prepare_wp_font_family",
        response.clone(),
        &[Value::Null, request.clone()],
    );

    // Menus controller
    let menu_read = apply_filters(
        ctx,
        "rest_menu_read_access",
        Value::Bool(false),
        &[request.clone(), Value::Null],
    )
    .to_bool();
    do_action(
        ctx,
        "wp_update_nav_menu",
        &[Value::Int(999_999), empty_arr.clone()],
    );

    // Pattern Directory & Plugins controllers
    let _ = apply_filters(
        ctx,
        "rest_pattern_directory_collection_params",
        empty_arr.clone(),
        &[],
    );
    let _ = apply_filters(
        ctx,
        "rest_prepare_block_pattern",
        response.clone(),
        &[Value::Null, request.clone()],
    );
    let _ = apply_filters(
        ctx,
        "rest_prepare_plugin",
        response.clone(),
        &[empty_arr.clone(), request.clone()],
    );

    // Post Statuses & Post Types controllers
    let _ = apply_filters(
        ctx,
        "rest_prepare_status",
        response.clone(),
        &[text("publish"), request.clone()],
    );
    let _ = apply_filters(
        ctx,
        "rest_prepare_post_type",
        response.clone(),
        &[text("post"), request.clone()],
    );

    // Settings controller
    let pre_get = apply_filters(
        ctx,
        "rest_pre_get_setting",
        Value::Null,
        &[text("title"), empty_arr.clone()],
    );
    let pre_get_val = match pre_get {
        Value::Null => None,
        other => Some(s(&other)),
    };
    let pre_upd = apply_filters(
        ctx,
        "rest_pre_update_setting",
        Value::Bool(false),
        &[text("title"), text("Intercepted"), empty_arr],
    )
    .to_bool();

    (menu_read, pre_get_val, pre_upd)
}
