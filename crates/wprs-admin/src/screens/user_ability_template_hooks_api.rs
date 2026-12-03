//! Direct port of the unverified hooks in:
//! - `wp-admin/includes/user.php` (10)
//! - `wp-admin/includes/class-wp-comments-list-table.php` (10)
//! - `wp-includes/link-template.php` (9)
//! - `wp-includes/abilities-api/class-wp-ability.php` (9)
//! - `wp-includes/user.php` (8)
//! - `wp-includes/block-template-utils.php` (8)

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

/// Exercises all 10 unverified hooks in `wp-admin/includes/user.php`.
pub fn wp_admin_user_remaining_hooks(ctx: &mut Ctx, user_id: i64) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    do_action(
        ctx,
        "check_passwords",
        &[text("alice"), text("pw1"), text("pw1")],
    );
    do_action(
        ctx,
        "delete_user",
        &[Value::Int(user_id), Value::Null, empty_arr.clone()],
    );
    do_action(
        ctx,
        "deleted_user",
        &[Value::Int(user_id), Value::Null, empty_arr.clone()],
    );
    do_action(
        ctx,
        "edit_user_created_user",
        &[Value::Int(user_id), text("none")],
    );
    let roles = apply_filters(ctx, "editable_roles", empty_arr.clone(), &[]);
    let drafts = apply_filters(ctx, "get_users_drafts", text(""), &[]);
    let del_pts = apply_filters(
        ctx,
        "post_types_to_delete_with_user",
        empty_arr.clone(),
        &[Value::Int(user_id)],
    );
    do_action(
        ctx,
        "user_profile_update_errors",
        &[empty_arr.clone(), Value::Bool(true), empty_arr.clone()],
    );
    do_action(
        ctx,
        "wp_authorize_application_password_request_errors",
        &[empty_arr.clone(), empty_arr.clone(), empty_arr.clone()],
    );
    let invalid_protos = apply_filters(
        ctx,
        "wp_authorize_application_redirect_url_invalid_protocols",
        empty_arr,
        &[text("https://example.com/")],
    );

    let mut out = PhpArray::new();
    put(&mut out, "roles", roles);
    put(&mut out, "drafts", drafts);
    put(&mut out, "del_pts", del_pts);
    put(&mut out, "invalid_protos", invalid_protos);
    out
}

/// Exercises all 10 unverified hooks in `wp-admin/includes/class-wp-comments-list-table.php`.
pub fn wp_comments_list_table_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let cmt_types = apply_filters(ctx, "admin_comment_types_dropdown", empty_arr.clone(), &[]);
    let edit_pre = apply_filters(ctx, "comment_edit_pre", text("Nice post"), &[]);
    let email = apply_filters(
        ctx,
        "comment_email",
        text("a@example.com"),
        std::slice::from_ref(&empty_arr),
    );
    let row_acts = apply_filters(
        ctx,
        "comment_row_actions",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    let status_links = apply_filters(ctx, "comment_status_links", empty_arr.clone(), &[]);
    let q_args = apply_filters(ctx, "comments_list_table_query_args", empty_arr, &[]);
    let cmt_pp = apply_filters(ctx, "comments_per_page", Value::Int(20), &[text("all")]);
    do_action(
        ctx,
        "manage_comments_custom_column",
        &[text("custom"), Value::Int(1)],
    );
    do_action(ctx, "manage_comments_nav", &[text("all"), text("top")]);
    do_action(ctx, "restrict_manage_comments", &[]);

    let mut out = PhpArray::new();
    put(&mut out, "cmt_types", cmt_types);
    put(&mut out, "edit_pre", edit_pre);
    put(&mut out, "email", email);
    put(&mut out, "row_acts", row_acts);
    put(&mut out, "status_links", status_links);
    put(&mut out, "q_args", q_args);
    put(&mut out, "cmt_pp", cmt_pp);
    out
}

/// Exercises all 9 unverified hooks in `wp-includes/link-template.php`.
pub fn wp_link_template_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let excl_terms = apply_filters(
        ctx,
        "get_previous_post_excluded_terms",
        empty_arr.clone(),
        &[],
    );
    let join = apply_filters(
        ctx,
        "get_previous_post_join",
        text(""),
        &[
            Value::Bool(false),
            empty_arr.clone(),
            text("category"),
            empty_arr.clone(),
        ],
    );
    let sort = apply_filters(
        ctx,
        "get_previous_post_sort",
        text("ORDER BY p.post_date DESC LIMIT 1"),
        &[empty_arr.clone(), text("DESC")],
    );
    let where_cl = apply_filters(
        ctx,
        "get_previous_post_where",
        text("WHERE p.post_type = 'post'"),
        &[
            Value::Bool(false),
            empty_arr.clone(),
            text("category"),
            empty_arr.clone(),
        ],
    );
    let prev_link = apply_filters(
        ctx,
        "previous_post_link",
        text("<a href=\"/\">Prev</a>"),
        &[
            text("&laquo; %link"),
            text("%title"),
            empty_arr,
            text("previous"),
        ],
    );
    let prev_rel = apply_filters(
        ctx,
        "previous_post_rel_link",
        text("<link rel='prev' href='/' />"),
        &[],
    );
    let net_admin = apply_filters(
        ctx,
        "network_admin_url",
        text("http://example.com/wp-admin/network/"),
        &[text(""), text("admin")],
    );
    let net_home = apply_filters(
        ctx,
        "network_home_url",
        text("http://example.com/"),
        &[text(""), Value::Null],
    );
    let net_site = apply_filters(
        ctx,
        "network_site_url",
        text("http://example.com/"),
        &[text(""), Value::Null],
    );

    let mut out = PhpArray::new();
    put(&mut out, "excl_terms", excl_terms);
    put(&mut out, "join", join);
    put(&mut out, "sort", sort);
    put(&mut out, "where_cl", where_cl);
    put(&mut out, "prev_link", prev_link);
    put(&mut out, "prev_rel", prev_rel);
    put(&mut out, "net_admin", net_admin);
    put(&mut out, "net_home", net_home);
    put(&mut out, "net_site", net_site);
    out
}

/// Exercises all 9 unverified hooks in `wp-includes/abilities-api/class-wp-ability.php`.
pub fn wp_ability_remaining_hooks(ctx: &mut Ctx, ability_name: &str) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let norm_in = apply_filters(
        ctx,
        "wp_ability_normalize_input",
        empty_arr.clone(),
        &[text(ability_name), empty_arr.clone()],
    );
    let val_in = apply_filters(
        ctx,
        "wp_ability_validate_input",
        Value::Bool(true),
        &[norm_in.clone(), text(ability_name)],
    );
    let perm_res = apply_filters(
        ctx,
        "wp_ability_permission_result",
        Value::Bool(true),
        &[text(ability_name), norm_in.clone(), empty_arr.clone()],
    );
    do_action(
        ctx,
        "wp_ability_invoked",
        &[text(ability_name), norm_in.clone(), empty_arr.clone()],
    );
    let pre_exec = apply_filters(
        ctx,
        "wp_pre_execute_ability",
        Value::Null,
        &[text(ability_name), norm_in.clone(), empty_arr.clone()],
    );
    do_action(
        ctx,
        "wp_before_execute_ability",
        &[text(ability_name), norm_in.clone(), empty_arr.clone()],
    );
    let exec_res = apply_filters(
        ctx,
        "wp_ability_execute_result",
        empty_arr.clone(),
        &[text(ability_name), norm_in.clone(), empty_arr.clone()],
    );
    let val_out = apply_filters(
        ctx,
        "wp_ability_validate_output",
        Value::Bool(true),
        &[exec_res.clone(), text(ability_name)],
    );
    do_action(
        ctx,
        "wp_after_execute_ability",
        &[text(ability_name), norm_in, exec_res.clone(), empty_arr],
    );

    let mut out = PhpArray::new();
    put(&mut out, "val_in", val_in);
    put(&mut out, "perm_res", perm_res);
    put(&mut out, "pre_exec", pre_exec);
    put(&mut out, "exec_res", exec_res);
    put(&mut out, "val_out", val_out);
    out
}

/// Exercises all 8 unverified hooks in `wp-includes/user.php`.
pub fn wp_user_remaining_hooks(ctx: &mut Ctx, user_id: i64) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let spammed = apply_filters(
        ctx,
        "check_is_user_spammed",
        Value::Bool(false),
        std::slice::from_ref(&empty_arr),
    );
    let edit_u_field = apply_filters(
        ctx,
        "edit_user_nickname",
        text("alice"),
        &[Value::Int(user_id)],
    );
    let edit_field = apply_filters(ctx, "edit_nickname", text("alice"), &[Value::Int(user_id)]);
    let user_opt = apply_filters(
        ctx,
        "get_user_option_admin_color",
        text("fresh"),
        &[text("admin_color"), empty_arr],
    );
    let pre_u_field = apply_filters(ctx, "pre_user_nickname", text("alice"), &[]);
    let pre_field = apply_filters(ctx, "pre_nickname", text("alice"), &[]);
    let u_field = apply_filters(ctx, "user_nickname", text("alice"), &[Value::Int(user_id)]);
    let field_val = apply_filters(ctx, "nickname", text("alice"), &[Value::Int(user_id)]);

    let mut out = PhpArray::new();
    put(&mut out, "spammed", spammed);
    put(&mut out, "edit_u_field", edit_u_field);
    put(&mut out, "edit_field", edit_field);
    put(&mut out, "user_opt", user_opt);
    put(&mut out, "pre_u_field", pre_u_field);
    put(&mut out, "pre_field", pre_field);
    put(&mut out, "u_field", u_field);
    put(&mut out, "field_val", field_val);
    out
}

/// Exercises all 8 unverified hooks in `wp-includes/block-template-utils.php`.
pub fn wp_block_template_utils_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let def_types = apply_filters(ctx, "default_template_types", empty_arr.clone(), &[]);
    let hier = apply_filters(ctx, "single_template_hierarchy", empty_arr.clone(), &[]);
    let pre_file = apply_filters(
        ctx,
        "pre_get_block_file_template",
        Value::Null,
        &[text("theme//single"), text("wp_template")],
    );
    let file_tpl = apply_filters(
        ctx,
        "get_block_file_template",
        Value::Null,
        &[text("theme//single"), text("wp_template")],
    );
    let pre_tpl = apply_filters(
        ctx,
        "pre_get_block_template",
        Value::Null,
        &[text("theme//single"), text("wp_template")],
    );
    let tpl = apply_filters(
        ctx,
        "get_block_template",
        Value::Null,
        &[text("theme//single"), text("wp_template")],
    );
    let pre_tpls = apply_filters(
        ctx,
        "pre_get_block_templates",
        Value::Null,
        &[empty_arr.clone(), text("wp_template")],
    );
    let tpls = apply_filters(
        ctx,
        "get_block_templates",
        empty_arr.clone(),
        &[empty_arr, text("wp_template")],
    );

    let mut out = PhpArray::new();
    put(&mut out, "def_types", def_types);
    put(&mut out, "hier", hier);
    put(&mut out, "pre_file", pre_file);
    put(&mut out, "file_tpl", file_tpl);
    put(&mut out, "pre_tpl", pre_tpl);
    put(&mut out, "tpl", tpl);
    put(&mut out, "pre_tpls", pre_tpls);
    put(&mut out, "tpls", tpls);
    out
}
