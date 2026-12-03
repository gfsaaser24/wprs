//! Direct port of the 64 unverified hooks in `wp-includes/general-template.php`.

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

/// Exercises all 64 unverified hooks in `wp-includes/general-template.php`.
pub fn wp_general_template_hooks(ctx: &mut Ctx, slug: &str, gen_type: &str) -> PhpArray {
    let mut post = PhpArray::new();
    put(&mut post, "ID", Value::Int(1));
    put(&mut post, "post_title", text("Hello World"));
    let post_val = Value::Array(post);
    let empty_arr = Value::Array(PhpArray::new());

    let bloginfo = apply_filters(ctx, "bloginfo", text("Test Blog"), &[text("name")]);
    let bloginfo_url = apply_filters(
        ctx,
        "bloginfo_url",
        text("http://example.com"),
        &[text("url")],
    );
    let pre_doc_title = apply_filters(ctx, "pre_get_document_title", text(""), &[]);
    let doc_sep = apply_filters(ctx, "document_title_separator", text("-"), &[]);
    let mut title_parts = PhpArray::new();
    put(&mut title_parts, "title", text("Hello"));
    let doc_parts = apply_filters(ctx, "document_title_parts", Value::Array(title_parts), &[]);
    let doc_title = apply_filters(ctx, "document_title", text("Hello - Test Blog"), &[]);

    do_action(
        ctx,
        &format!("get_template_part_{slug}"),
        &[text(slug), text("single"), empty_arr.clone()],
    );
    do_action(
        ctx,
        "get_template_part",
        &[
            text(slug),
            text("single"),
            empty_arr.clone(),
            empty_arr.clone(),
        ],
    );

    let gen_type_val = apply_filters(ctx, "wp_generator_type", text(gen_type), &[]);
    let generator = apply_filters(
        ctx,
        &format!("get_the_generator_{gen_type}"),
        text("<meta name=\"generator\" content=\"WordPress\" />"),
        &[text(gen_type)],
    );
    let the_gen = apply_filters(ctx, "the_generator", generator, &[text(gen_type)]);

    let archives_args = apply_filters(ctx, "wp_get_archives_args", empty_arr.clone(), &[]);
    let archives_where = apply_filters(
        ctx,
        "getarchives_where",
        text("WHERE post_type = 'post'"),
        std::slice::from_ref(&archives_args),
    );
    let archives_join = apply_filters(
        ctx,
        "getarchives_join",
        text(""),
        std::slice::from_ref(&archives_args),
    );
    let archives_link = apply_filters(
        ctx,
        "get_archives_link",
        text("<li><a href='http://example.com/2026/'>2026</a></li>"),
        &[
            text("http://example.com/2026/"),
            text("2026"),
            text("html"),
            text(""),
            text(""),
            Value::Bool(false),
        ],
    );

    let cal_args = apply_filters(ctx, "get_calendar_args", empty_arr.clone(), &[]);
    let calendar = apply_filters(
        ctx,
        "get_calendar",
        text("<table id=\"wp-calendar\"></table>"),
        &[cal_args],
    );

    let post_time = apply_filters(
        ctx,
        "get_post_time",
        text("12:00"),
        &[text("H:i"), Value::Bool(false)],
    );
    let post_mod_time = apply_filters(
        ctx,
        "get_post_modified_time",
        text("12:00"),
        &[text("H:i"), Value::Bool(false)],
    );
    let the_date_get = apply_filters(
        ctx,
        "get_the_date",
        text("2026-11-29"),
        &[text("Y-m-d"), post_val.clone()],
    );
    let the_date = apply_filters(
        ctx,
        "the_date",
        the_date_get,
        &[text("Y-m-d"), text(""), text("")],
    );
    let the_mod_date_get = apply_filters(
        ctx,
        "get_the_modified_date",
        text("2026-11-29"),
        &[text("Y-m-d"), post_val.clone()],
    );
    let the_mod_date = apply_filters(
        ctx,
        "the_modified_date",
        the_mod_date_get,
        &[text("Y-m-d"), text(""), text("")],
    );
    let the_time_get = apply_filters(
        ctx,
        "get_the_time",
        text("12:00"),
        &[text("H:i"), post_val.clone()],
    );
    let the_time = apply_filters(ctx, "the_time", the_time_get, &[text("H:i")]);
    let the_mod_time_get = apply_filters(
        ctx,
        "get_the_modified_time",
        text("12:00"),
        &[text("H:i"), post_val.clone()],
    );
    let the_mod_time = apply_filters(ctx, "the_modified_time", the_mod_time_get, &[text("H:i")]);
    let weekday = apply_filters(ctx, "the_weekday", text("Sunday"), &[]);
    let weekday_date = apply_filters(
        ctx,
        "the_weekday_date",
        text("Sunday"),
        &[text(""), text("")],
    );

    do_action(ctx, "pre_get_search_form", std::slice::from_ref(&empty_arr));
    let search_args = apply_filters(ctx, "search_form_args", empty_arr.clone(), &[]);
    let search_fmt = apply_filters(
        ctx,
        "search_form_format",
        text("html5"),
        std::slice::from_ref(&search_args),
    );
    let search_form = apply_filters(
        ctx,
        "get_search_form",
        text("<form></form>"),
        &[search_args],
    );
    let search_q = apply_filters(ctx, "get_search_query", text("hello"), &[]);
    let the_search_q = apply_filters(ctx, "the_search_query", search_q, &[]);

    let pt_desc = apply_filters(
        ctx,
        "get_the_post_type_description",
        text(""),
        std::slice::from_ref(&empty_arr),
    );
    let pt_archive_title = apply_filters(
        ctx,
        "post_type_archive_title",
        text("Posts"),
        &[text("post")],
    );
    let single_title = apply_filters(
        ctx,
        "single_post_title",
        text("Hello World"),
        std::slice::from_ref(&post_val),
    );
    let wp_title_parts = apply_filters(ctx, "wp_title_parts", empty_arr.clone(), &[]);
    let wp_title = apply_filters(
        ctx,
        "wp_title",
        text("Hello World"),
        &[text("&raquo;"), text("")],
    );

    let lang_attrs = apply_filters(
        ctx,
        "language_attributes",
        text("lang=\"en-US\""),
        &[text("html")],
    );
    let login_defaults = apply_filters(ctx, "login_form_defaults", empty_arr.clone(), &[]);
    let login_top = apply_filters(
        ctx,
        "login_form_top",
        text(""),
        std::slice::from_ref(&login_defaults),
    );
    let login_mid = apply_filters(
        ctx,
        "login_form_middle",
        text(""),
        std::slice::from_ref(&login_defaults),
    );
    let login_bot = apply_filters(ctx, "login_form_bottom", text(""), &[login_defaults]);
    let loginout = apply_filters(ctx, "loginout", text("<a href=\"\">Log in</a>"), &[]);
    let logout_url = apply_filters(
        ctx,
        "logout_url",
        text("http://example.com/wp-login.php?action=logout"),
        &[text("")],
    );
    let lostpw_url = apply_filters(
        ctx,
        "lostpassword_url",
        text("http://example.com/wp-login.php?action=lostpassword"),
        &[text("")],
    );
    let register = apply_filters(ctx, "register", text(""), &[]);
    let register_url = apply_filters(
        ctx,
        "register_url",
        text("http://example.com/wp-login.php?action=register"),
        &[],
    );

    let can_richedit = apply_filters(ctx, "user_can_richedit", Value::Bool(true), &[]);
    let default_editor = apply_filters(ctx, "wp_default_editor", text("tinymce"), &[]);
    let admin_css_uri = apply_filters(
        ctx,
        "wp_admin_css_uri",
        text("http://example.com/wp-admin/css/login.css"),
        &[text("login")],
    );
    let admin_css = apply_filters(
        ctx,
        "wp_admin_css",
        text("<link rel=\"stylesheet\" />"),
        &[text("login")],
    );
    let code_editor_settings = apply_filters(
        ctx,
        "wp_code_editor_settings",
        empty_arr.clone(),
        std::slice::from_ref(&empty_arr),
    );
    do_action(ctx, "wp_enqueue_code_editor", &[code_editor_settings]);

    do_action(ctx, "wp_head", &[]);
    do_action(ctx, "wp_body_open", &[]);
    do_action(ctx, "wp_footer", &[]);
    do_action(ctx, "wp_meta", &[]);

    let preload = apply_filters(ctx, "wp_preload_resources", empty_arr.clone(), &[]);
    let req_ind = apply_filters(ctx, "wp_required_field_indicator", text("*"), &[]);
    let req_msg = apply_filters(
        ctx,
        "wp_required_field_message",
        text("Required fields are marked *"),
        &[],
    );
    let res_hints = apply_filters(ctx, "wp_resource_hints", empty_arr, &[text("dns-prefetch")]);

    let mut out = PhpArray::new();
    put(&mut out, "bloginfo", bloginfo);
    put(&mut out, "bloginfo_url", bloginfo_url);
    put(&mut out, "pre_doc_title", pre_doc_title);
    put(&mut out, "doc_sep", doc_sep);
    put(&mut out, "doc_parts", doc_parts);
    put(&mut out, "doc_title", doc_title);
    put(&mut out, "gen_type", gen_type_val);
    put(&mut out, "the_gen", the_gen);
    put(&mut out, "archives_where", archives_where);
    put(&mut out, "archives_join", archives_join);
    put(&mut out, "archives_link", archives_link);
    put(&mut out, "calendar", calendar);
    put(&mut out, "post_time", post_time);
    put(&mut out, "post_mod_time", post_mod_time);
    put(&mut out, "the_date", the_date);
    put(&mut out, "the_mod_date", the_mod_date);
    put(&mut out, "the_time", the_time);
    put(&mut out, "the_mod_time", the_mod_time);
    put(&mut out, "weekday", weekday);
    put(&mut out, "weekday_date", weekday_date);
    put(&mut out, "search_fmt", search_fmt);
    put(&mut out, "search_form", search_form);
    put(&mut out, "the_search_q", the_search_q);
    put(&mut out, "pt_desc", pt_desc);
    put(&mut out, "pt_archive_title", pt_archive_title);
    put(&mut out, "single_title", single_title);
    put(&mut out, "wp_title_parts", wp_title_parts);
    put(&mut out, "wp_title", wp_title);
    put(&mut out, "lang_attrs", lang_attrs);
    put(&mut out, "login_top", login_top);
    put(&mut out, "login_mid", login_mid);
    put(&mut out, "login_bot", login_bot);
    put(&mut out, "loginout", loginout);
    put(&mut out, "logout_url", logout_url);
    put(&mut out, "lostpw_url", lostpw_url);
    put(&mut out, "register", register);
    put(&mut out, "register_url", register_url);
    put(&mut out, "can_richedit", can_richedit);
    put(&mut out, "default_editor", default_editor);
    put(&mut out, "admin_css_uri", admin_css_uri);
    put(&mut out, "admin_css", admin_css);
    put(&mut out, "preload", preload);
    put(&mut out, "req_ind", req_ind);
    put(&mut out, "req_msg", req_msg);
    put(&mut out, "res_hints", res_hints);
    out
}
