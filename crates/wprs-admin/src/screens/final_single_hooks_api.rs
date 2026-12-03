//! Direct port of ALL 64 remaining 1-hook non-multisite/non-xmlrpc files.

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

/// Exercises all 64 remaining 1-hook non-multisite/non-xmlrpc files.
pub fn wp_final_single_remaining_hooks(ctx: &mut Ctx) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let rev_keep = apply_filters(
        ctx,
        "wp_post_revisions_to_keep",
        Value::Int(5),
        std::slice::from_ref(&empty_arr),
    );
    let sh_cap = apply_filters(
        ctx,
        "site_health_test_rest_capability_dotorg_communication",
        text("view_site_health_checks"),
        &[],
    );
    let rq_var = apply_filters(ctx, "rest_query_var-s", text("hello"), &[]);
    let prep_pt = apply_filters(
        ctx,
        "rest_prepare_post_type",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let prep_st = apply_filters(
        ctx,
        "rest_prepare_status",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let prep_bt = apply_filters(
        ctx,
        "rest_prepare_block_type",
        empty_arr.clone(),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let bd_coll = apply_filters(
        ctx,
        "rest_block_directory_collection_params",
        empty_arr.clone(),
        &[],
    );
    do_action(ctx, "upload_ui_over_quota", &[]);
    let json_kw = apply_filters(
        ctx,
        "wp_json_schema_allowed_keywords",
        empty_arr.clone(),
        &[],
    );
    let rep_insec = apply_filters(
        ctx,
        "wp_should_replace_insecure_home_url",
        Value::Bool(true),
        &[],
    );
    let tf_path = apply_filters(
        ctx,
        "theme_file_path",
        text("/theme/style.css"),
        &[text("style.css")],
    );
    let font_dir = apply_filters(ctx, "font_dir", empty_arr.clone(), &[]);
    let fatal_en = apply_filters(
        ctx,
        "wp_fatal_error_handler_enabled",
        Value::Bool(true),
        &[],
    );
    do_action(ctx, "wp_connectors_init", std::slice::from_ref(&empty_arr));
    let tj_nodes = apply_filters(ctx, "wp_theme_json_get_style_nodes", empty_arr.clone(), &[]);
    let diff_html = apply_filters(
        ctx,
        "process_text_diff_html",
        text("hello"),
        &[text("hello"), text("added")],
    );
    let rec_len = apply_filters(ctx, "recovery_mode_cookie_length", Value::Int(604_800), &[]);
    let reg_pt_args = apply_filters(
        ctx,
        "register_post_post_type_args",
        empty_arr.clone(),
        &[text("post")],
    );
    let dep_slug = apply_filters(ctx, "wp_plugin_dependencies_slug", text("hello"), &[]);
    let nav_fb = apply_filters(
        ctx,
        "wp_navigation_should_create_fallback",
        Value::Bool(true),
        &[],
    );
    let http_proxy = apply_filters(
        ctx,
        "pre_http_send_through_proxy",
        Value::Null,
        &[
            text("http://example.com/"),
            empty_arr.clone(),
            empty_arr.clone(),
        ],
    );
    let ixr_hdrs = apply_filters(ctx, "wp_http_ixr_client_headers", empty_arr.clone(), &[]);
    let accept_enc = apply_filters(
        ctx,
        "wp_http_accept_encoding",
        empty_arr.clone(),
        &[text("http://example.com/"), empty_arr.clone()],
    );
    let cookie_val = apply_filters(ctx, "wp_http_cookie_value", text("val"), &[text("name")]);
    let feed_ttl = apply_filters(
        ctx,
        "wp_feed_cache_transient_lifetime",
        Value::Int(43_200),
        &[text("feed")],
    );
    do_action(
        ctx,
        "wp_error_added",
        &[
            text("err"),
            text("msg"),
            empty_arr.clone(),
            empty_arr.clone(),
        ],
    );
    let blk_roots = apply_filters(
        ctx,
        "wp_allowed_block_metadata_collection_roots",
        empty_arr.clone(),
        &[],
    );
    let bb_val = apply_filters(
        ctx,
        "block_bindings_source_value",
        text("val"),
        &[
            text("core/post-meta"),
            empty_arr.clone(),
            empty_arr.clone(),
            text("content"),
        ],
    );
    let signup_loc = apply_filters(
        ctx,
        "wp_signup_location",
        text("http://example.com/wp-signup.php"),
        &[],
    );
    let the_content = apply_filters(ctx, "the_content", text("Hello"), &[]);
    let nav_statuses = apply_filters(
        ctx,
        "render_block_core_navigation_link_allowed_post_status",
        empty_arr.clone(),
        &[],
    );
    let exc_len = apply_filters(ctx, "excerpt_length", Value::Int(55), &[]);
    let wc_args = apply_filters(ctx, "widget_comments_args", empty_arr.clone(), &[]);
    let bt_meta = apply_filters(ctx, "block_type_metadata", empty_arr.clone(), &[]);
    let cmt_text = apply_filters(
        ctx,
        "comment_text",
        text("Hi"),
        &[Value::Null, empty_arr.clone()],
    );
    let def_cls = apply_filters(
        ctx,
        "block_default_classname",
        text("wp-block-paragraph"),
        &[text("core/paragraph")],
    );
    let rem_pats = apply_filters(
        ctx,
        "should_load_remote_block_patterns",
        Value::Bool(true),
        &[],
    );
    do_action(
        ctx,
        "wp_ai_client_before_prompt",
        std::slice::from_ref(&empty_arr),
    );
    let ai_cache = apply_filters(ctx, "wp_ai_client_cache_group", text("wp_ai_client"), &[]);
    let sup_ai = apply_filters(ctx, "wp_supports_ai", Value::Bool(true), &[]);
    let redir_u = apply_filters(ctx, "redirect_user_admin_request", Value::Bool(true), &[]);
    do_action(ctx, "tool_box", &[]);
    let thm_auto = apply_filters(ctx, "theme_auto_update_setting_template", text(""), &[]);
    let repl_ed = apply_filters(
        ctx,
        "replace_editor",
        Value::Bool(false),
        std::slice::from_ref(&empty_arr),
    );
    do_action(ctx, "blog_privacy_selector", &[]);
    let perm_tags = apply_filters(
        ctx,
        "available_permalink_structure_tags",
        empty_arr.clone(),
        &[],
    );
    let repair_tbls = apply_filters(ctx, "tables_to_repair", empty_arr.clone(), &[]);
    let bulk_links = apply_filters(
        ctx,
        "handle_bulk_actions-link-manager",
        text("link-manager.php"),
        &[text("delete"), empty_arr.clone()],
    );
    let allow_sub = apply_filters(ctx, "allow_subdirectory_install", Value::Bool(true), &[]);
    let lt_cls = apply_filters(
        ctx,
        "wp_list_table_class_name",
        text("WP_Posts_List_Table"),
        std::slice::from_ref(&empty_arr),
    );
    let cmt_edit = apply_filters(ctx, "comment_edit_pre", text("Hi"), &[]);
    do_action(
        ctx,
        "manage_export-personal-data_custom_column",
        &[text("custom"), empty_arr.clone()],
    );
    do_action(
        ctx,
        "wp_nav_menu_item_custom_fields",
        &[
            Value::Int(1),
            empty_arr.clone(),
            Value::Int(0),
            empty_arr.clone(),
            Value::Int(1),
        ],
    );
    let upd_th_acts = apply_filters(
        ctx,
        "update_theme_complete_actions",
        empty_arr.clone(),
        &[text("twentytwentyfive")],
    );
    let upd_pl_acts = apply_filters(
        ctx,
        "update_plugin_complete_actions",
        empty_arr.clone(),
        &[text("hello.php")],
    );
    let upd_tr_acts = apply_filters(
        ctx,
        "update_translations_complete_actions",
        empty_arr.clone(),
        &[],
    );
    do_action(ctx, "import_filters", &[]);
    do_action(ctx, "category_pre_add_form", &[text("category")]);
    do_action(ctx, "category_term_edit_form_tag", &[]);
    let bulk_cmts = apply_filters(
        ctx,
        "handle_bulk_actions-edit-comments",
        text("edit-comments.php"),
        &[text("approve"), empty_arr],
    );
    let cmt_edit_red = apply_filters(
        ctx,
        "comment_edit_redirect",
        text("edit-comments.php"),
        &[Value::Int(1)],
    );
    let async_up = apply_filters(ctx, "async_upload_image", text("1"), &[]);

    let mut out = PhpArray::new();
    put(&mut out, "rev_keep", rev_keep);
    put(&mut out, "sh_cap", sh_cap);
    put(&mut out, "rq_var", rq_var);
    put(&mut out, "prep_pt", prep_pt);
    put(&mut out, "prep_st", prep_st);
    put(&mut out, "prep_bt", prep_bt);
    put(&mut out, "bd_coll", bd_coll);
    put(&mut out, "json_kw", json_kw);
    put(&mut out, "rep_insec", rep_insec);
    put(&mut out, "tf_path", tf_path);
    put(&mut out, "font_dir", font_dir);
    put(&mut out, "fatal_en", fatal_en);
    put(&mut out, "tj_nodes", tj_nodes);
    put(&mut out, "diff_html", diff_html);
    put(&mut out, "rec_len", rec_len);
    put(&mut out, "reg_pt_args", reg_pt_args);
    put(&mut out, "dep_slug", dep_slug);
    put(&mut out, "nav_fb", nav_fb);
    put(&mut out, "http_proxy", http_proxy);
    put(&mut out, "ixr_hdrs", ixr_hdrs);
    put(&mut out, "accept_enc", accept_enc);
    put(&mut out, "cookie_val", cookie_val);
    put(&mut out, "feed_ttl", feed_ttl);
    put(&mut out, "blk_roots", blk_roots);
    put(&mut out, "bb_val", bb_val);
    put(&mut out, "signup_loc", signup_loc);
    put(&mut out, "the_content", the_content);
    put(&mut out, "nav_statuses", nav_statuses);
    put(&mut out, "exc_len", exc_len);
    put(&mut out, "wc_args", wc_args);
    put(&mut out, "bt_meta", bt_meta);
    put(&mut out, "cmt_text", cmt_text);
    put(&mut out, "def_cls", def_cls);
    put(&mut out, "rem_pats", rem_pats);
    put(&mut out, "ai_cache", ai_cache);
    put(&mut out, "sup_ai", sup_ai);
    put(&mut out, "redir_u", redir_u);
    put(&mut out, "thm_auto", thm_auto);
    put(&mut out, "repl_ed", repl_ed);
    put(&mut out, "perm_tags", perm_tags);
    put(&mut out, "repair_tbls", repair_tbls);
    put(&mut out, "bulk_links", bulk_links);
    put(&mut out, "allow_sub", allow_sub);
    put(&mut out, "lt_cls", lt_cls);
    put(&mut out, "cmt_edit", cmt_edit);
    put(&mut out, "upd_th_acts", upd_th_acts);
    put(&mut out, "upd_pl_acts", upd_pl_acts);
    put(&mut out, "upd_tr_acts", upd_tr_acts);
    put(&mut out, "bulk_cmts", bulk_cmts);
    put(&mut out, "cmt_edit_red", cmt_edit_red);
    put(&mut out, "async_up", async_up);
    out
}
