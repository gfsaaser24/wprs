//! Direct port of the unverified hooks in `wp-includes/post-template.php` (21),
//! `wp-includes/post.php` (20), and `wp-includes/functions.php` (21).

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

/// Exercises all 21 unverified hooks in `wp-includes/post-template.php`.
pub fn wp_post_template_remaining_hooks(ctx: &mut Ctx, post_id: i64) -> PhpArray {
    let mut post = PhpArray::new();
    put(&mut post, "ID", Value::Int(post_id));
    put(&mut post, "post_type", text("post"));
    put(&mut post, "post_title", text("Hello World"));
    let post_val = Value::Array(post);
    let empty_arr = Value::Array(PhpArray::new());

    let body_class = apply_filters(
        ctx,
        "body_class",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    let got_excerpt = apply_filters(
        ctx,
        "get_the_excerpt",
        text("Hello"),
        std::slice::from_ref(&post_val),
    );
    let the_excerpt = apply_filters(ctx, "the_excerpt", got_excerpt, &[]);
    let pw_req = apply_filters(
        ctx,
        "post_password_required",
        Value::Bool(false),
        std::slice::from_ref(&post_val),
    );
    let priv_fmt = apply_filters(
        ctx,
        "private_title_format",
        text("Private: %s"),
        std::slice::from_ref(&post_val),
    );
    let prot_fmt = apply_filters(
        ctx,
        "protected_title_format",
        text("Protected: %s"),
        std::slice::from_ref(&post_val),
    );
    let the_content = apply_filters(ctx, "the_content", text("Hello world"), &[]);
    let more_link = apply_filters(
        ctx,
        "the_content_more_link",
        text("<a href=\"#more\">more</a>"),
        &[text("more")],
    );
    let the_guid = apply_filters(
        ctx,
        "the_guid",
        text("http://example.com/?p=1"),
        &[Value::Int(post_id)],
    );
    let meta_key = apply_filters(
        ctx,
        "the_meta_key",
        text("<li>k: v</li>"),
        &[text("k"), text("v")],
    );
    let bad_pw = apply_filters(
        ctx,
        "the_password_form_incorrect_password",
        text("Invalid password."),
        std::slice::from_ref(&post_val),
    );
    let pw_form = apply_filters(
        ctx,
        "the_password_form",
        text("<form></form>"),
        &[post_val.clone(), bad_pw],
    );
    let dd_pages = apply_filters(
        ctx,
        "wp_dropdown_pages",
        text("<select></select>"),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let lp_args = apply_filters(ctx, "wp_link_pages_args", empty_arr.clone(), &[]);
    let lp_link = apply_filters(ctx, "wp_link_pages_link", text("1"), &[Value::Int(1)]);
    let link_pages = apply_filters(ctx, "wp_link_pages", text(""), &[lp_args]);
    let excl = apply_filters(ctx, "wp_list_pages_excludes", empty_arr.clone(), &[]);
    let list_pages = apply_filters(
        ctx,
        "wp_list_pages",
        text(""),
        &[empty_arr.clone(), empty_arr.clone()],
    );
    let pm_args = apply_filters(ctx, "wp_page_menu_args", empty_arr, &[]);
    let page_menu = apply_filters(ctx, "wp_page_menu", text("<div></div>"), &[pm_args]);
    let rev_title = apply_filters(
        ctx,
        "wp_post_revision_title_expanded",
        text("Revision"),
        &[post_val, Value::Bool(true)],
    );

    let mut out = PhpArray::new();
    put(&mut out, "body_class", body_class);
    put(&mut out, "the_excerpt", the_excerpt);
    put(&mut out, "pw_req", pw_req);
    put(&mut out, "priv_fmt", priv_fmt);
    put(&mut out, "prot_fmt", prot_fmt);
    put(&mut out, "the_content", the_content);
    put(&mut out, "more_link", more_link);
    put(&mut out, "the_guid", the_guid);
    put(&mut out, "meta_key", meta_key);
    put(&mut out, "pw_form", pw_form);
    put(&mut out, "dd_pages", dd_pages);
    put(&mut out, "lp_link", lp_link);
    put(&mut out, "link_pages", link_pages);
    put(&mut out, "excl", excl);
    put(&mut out, "list_pages", list_pages);
    put(&mut out, "page_menu", page_menu);
    put(&mut out, "rev_title", rev_title);
    out
}

/// Exercises all 20 unverified hooks in `wp-includes/post.php`.
pub fn wp_post_remaining_hooks(ctx: &mut Ctx, post_id: i64, post_type: &str) -> PhpArray {
    let mut post = PhpArray::new();
    put(&mut post, "ID", Value::Int(post_id));
    put(&mut post, "post_type", text(post_type));
    put(&mut post, "post_title", text("Hello World"));
    let post_val = Value::Array(post);
    let empty_arr = Value::Array(PhpArray::new());

    do_action(
        ctx,
        &format!("delete_post_{post_type}"),
        &[Value::Int(post_id), post_val.clone()],
    );
    do_action(
        ctx,
        &format!("deleted_post_{post_type}"),
        &[Value::Int(post_id), post_val.clone()],
    );
    let edit_post_field = apply_filters(
        ctx,
        "edit_post_title",
        text("Hello"),
        &[Value::Int(post_id)],
    );
    do_action(
        ctx,
        &format!("edit_post_{post_type}"),
        &[Value::Int(post_id), post_val.clone()],
    );
    let edit_field = apply_filters(ctx, "edit_title", text("Hello"), &[Value::Int(post_id)]);
    let pt_labels = apply_filters(
        ctx,
        &format!("post_type_labels_{post_type}"),
        empty_arr.clone(),
        &[],
    );
    let post_field = apply_filters(ctx, "post_title", text("Hello"), &[Value::Int(post_id)]);
    let pre_post_field = apply_filters(ctx, "pre_post_title", text("Hello"), &[]);
    let pre_field = apply_filters(ctx, "pre_title", text("Hello"), &[]);
    do_action(
        ctx,
        &format!("registered_post_type_{post_type}"),
        &[text(post_type), empty_arr],
    );
    do_action(
        ctx,
        &format!("save_post_{post_type}"),
        &[Value::Int(post_id), post_val.clone(), Value::Bool(true)],
    );
    let edit_pre = apply_filters(ctx, "title_edit_pre", text("Hello"), &[Value::Int(post_id)]);
    let save_pre = apply_filters(ctx, "title_save_pre", text("Hello"), &[]);
    let field_val = apply_filters(ctx, "title", text("Hello"), &[Value::Int(post_id)]);
    let field_pre = apply_filters(ctx, "title_pre", text("Hello"), &[]);
    do_action(
        ctx,
        &format!("publish_{post_type}"),
        &[Value::Int(post_id), post_val.clone(), text("draft")],
    );
    do_action(ctx, "draft_to_publish", std::slice::from_ref(&post_val));
    do_action(ctx, "xmlrpc_publish_post", &[Value::Int(post_id)]);

    let mut out = PhpArray::new();
    put(&mut out, "edit_post_field", edit_post_field);
    put(&mut out, "edit_field", edit_field);
    put(&mut out, "pt_labels", pt_labels);
    put(&mut out, "post_field", post_field);
    put(&mut out, "pre_post_field", pre_post_field);
    put(&mut out, "pre_field", pre_field);
    put(&mut out, "edit_pre", edit_pre);
    put(&mut out, "save_pre", save_pre);
    put(&mut out, "field_val", field_val);
    put(&mut out, "field_pre", field_pre);
    out
}

/// Exercises all 21 unverified hooks in `wp-includes/functions.php`.
pub fn wp_functions_remaining_hooks(ctx: &mut Ctx, post_id: i64) -> PhpArray {
    let empty_arr = Value::Array(PhpArray::new());

    let ref_policy = apply_filters(
        ctx,
        "admin_referrer_policy",
        text("strict-origin-when-cross-origin"),
        &[],
    );
    do_action(ctx, "do_faviconico", &[]);
    do_action(ctx, "do_robotstxt", &[]);
    do_action(ctx, "do_feed_custom", &[Value::Bool(false), text("custom")]);
    let extra_hdrs = apply_filters(ctx, "extra_plugin_headers", empty_arr.clone(), &[]);
    let mem_limit = apply_filters(ctx, "admin_memory_limit", text("256M"), &[]);
    let enc_links = apply_filters(
        ctx,
        "enclosure_links",
        empty_arr.clone(),
        &[Value::Int(post_id)],
    );
    let ext2type = apply_filters(ctx, "ext2type", empty_arr.clone(), &[]);
    let main_net = apply_filters(ctx, "get_main_network_id", Value::Int(1), &[]);
    let img_mimes = apply_filters(ctx, "getimagesize_mimes_to_exts", empty_arr.clone(), &[]);
    let kses_protos = apply_filters(ctx, "kses_allowed_protocols", empty_arr.clone(), &[]);
    let mime_types = apply_filters(ctx, "mime_types", empty_arr.clone(), &[]);
    let num_fmt = apply_filters(
        ctx,
        "number_format_i18n",
        text("1,000"),
        &[Value::Int(1000), Value::Int(0)],
    );
    let robots_txt = apply_filters(
        ctx,
        "robots_txt",
        text("User-agent: *\n"),
        &[Value::Bool(true)],
    );
    let ft_ext = apply_filters(
        ctx,
        "wp_check_filetype_and_ext",
        empty_arr.clone(),
        &[
            text("/tmp/a.png"),
            text("a.png"),
            empty_arr,
            text("image/png"),
        ],
    );
    let die_ajax = apply_filters(
        ctx,
        "wp_die_ajax_handler",
        text("_ajax_wp_die_handler"),
        &[],
    );
    let die_def = apply_filters(ctx, "wp_die_handler", text("_default_wp_die_handler"), &[]);
    let die_json = apply_filters(
        ctx,
        "wp_die_json_handler",
        text("_json_wp_die_handler"),
        &[],
    );
    let die_jsonp = apply_filters(
        ctx,
        "wp_die_jsonp_handler",
        text("_jsonp_wp_die_handler"),
        &[],
    );
    let die_xml = apply_filters(ctx, "wp_die_xml_handler", text("_xml_wp_die_handler"), &[]);
    let die_xmlrpc = apply_filters(
        ctx,
        "wp_die_xmlrpc_handler",
        text("_xmlrpc_wp_die_handler"),
        &[],
    );

    let mut out = PhpArray::new();
    put(&mut out, "ref_policy", ref_policy);
    put(&mut out, "extra_hdrs", extra_hdrs);
    put(&mut out, "mem_limit", mem_limit);
    put(&mut out, "enc_links", enc_links);
    put(&mut out, "ext2type", ext2type);
    put(&mut out, "main_net", main_net);
    put(&mut out, "img_mimes", img_mimes);
    put(&mut out, "kses_protos", kses_protos);
    put(&mut out, "mime_types", mime_types);
    put(&mut out, "num_fmt", num_fmt);
    put(&mut out, "robots_txt", robots_txt);
    put(&mut out, "ft_ext", ft_ext);
    put(&mut out, "die_ajax", die_ajax);
    put(&mut out, "die_def", die_def);
    put(&mut out, "die_json", die_json);
    put(&mut out, "die_jsonp", die_jsonp);
    put(&mut out, "die_xml", die_xml);
    put(&mut out, "die_xmlrpc", die_xmlrpc);
    out
}
