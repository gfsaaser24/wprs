//! Ported taxonomy and media helpers from `wp-admin/includes/template.php`
//! and `wp-admin/includes/post.php`:
//! - `get_media_states`, `_media_states`, `display_media_states`
//! - `wp_terms_checklist`, `wp_category_checklist`, `wp_terms_checklist_args`, `the_category`
//! - `wp_import_upload_form`, `import_upload_size_limit`
//! - `taxonomy_meta_box_sanitize_cb_checkboxes`, `taxonomy_meta_box_sanitize_cb_input`
//! - `_fix_attachment_links`
//! - `wp_edit_attachments_query_vars`, `wp_edit_attachments_query`
//! - `attachment_fields_to_save`

use crate::Ctx;
use crate::checklist_walkers::WalkerCategoryChecklist;
use std::collections::HashMap;
use std::sync::Arc;
use wprs_auth::cookie::wp_create_nonce;
use wprs_feeds::permalinks::get_attachment_link;
use wprs_formatting::numbers::size_format;
use wprs_formatting::query_arg::wp_nonce_url;
use wprs_hooks::{Callback, HookContext, apply_filters};
use wprs_model::post_api::get_post_mime_types;
use wprs_model::taxonomy_api::TaxonomyRegistry;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext as _;
use wprs_query::post_functions::get_available_post_mime_types;
use wprs_query::taxonomy_functions::{Output, get_term, get_terms, wp_get_object_terms};
use wprs_theme::media_filters::wp_max_upload_size;

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn push_arr(arr: &mut PhpArray, v: Value) {
    let idx = arr.iter().count() as i64;
    arr.insert(Key::Int(idx), v);
}

fn key_to_string(k: &Key) -> String {
    match k {
        Key::Int(n) => n.to_string(),
        Key::String(b) => String::from_utf8_lossy(b).into_owned(),
    }
}

fn option_str(ctx: &mut Ctx, name: &str) -> String {
    wprs_options::get(ctx, name, None)
        .ok()
        .filter(|v| !matches!(v, Value::Bool(false) | Value::Null))
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_default()
}

fn option_int(ctx: &mut Ctx, name: &str) -> i64 {
    wprs_options::get(ctx, name, None)
        .ok()
        .map(|v| v.to_int())
        .unwrap_or(0)
}

fn get_theme_mod_value(ctx: &mut Ctx, mod_name: &str) -> Option<Value> {
    let stylesheet = option_str(ctx, "stylesheet");
    let opt = format!("theme_mods_{stylesheet}");
    let val = wprs_options::get(ctx, &opt, None).ok()?;
    if let Value::Array(arr) = val {
        arr.get(&key(mod_name)).cloned()
    } else {
        None
    }
}

fn esc_url_attr(url: &str) -> String {
    url.replace('&', "&#038;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

// ===========================================================================
// wp-admin/includes/template.php: get_media_states / _media_states
// ===========================================================================

/// Port of `wp-admin/includes/template.php::get_media_states( $post )`.
pub(crate) fn get_media_states(ctx: &mut Ctx, post_id: i64) -> Vec<String> {
    let mut media_states: Vec<String> = Vec::new();

    if option_int(ctx, "site_icon") == post_id && post_id > 0 {
        media_states.push("Site Icon".to_string());
    }

    if let Some(logo) = get_theme_mod_value(ctx, "custom_logo")
        && logo.to_int() == post_id
        && post_id > 0
    {
        media_states.push("Logo".to_string());
    }

    let mut arr = PhpArray::new();
    for s in &media_states {
        push_arr(&mut arr, text(s));
    }
    let mut post_obj = PhpArray::new();
    post_obj.insert(key("ID"), Value::Int(post_id));
    let filtered = apply_filters(
        ctx,
        "display_media_states",
        Value::Array(arr),
        &[Value::Array(post_obj)],
    );
    match filtered {
        Value::Array(a) => a
            .iter()
            .map(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .collect(),
        _ => media_states,
    }
}

/// Port of `wp-admin/includes/template.php::_media_states( $post, $display = true )`.
pub(crate) fn media_states_html(ctx: &mut Ctx, post_id: i64) -> String {
    let states = get_media_states(ctx, post_id);
    if states.is_empty() {
        return String::new();
    }
    let separator = ", ";
    let count = states.len();
    let mut out = String::from(" &mdash; ");
    for (i, state) in states.iter().enumerate() {
        let suffix = if i + 1 < count { separator } else { "" };
        out.push_str(&format!("<span class='post-state'>{state}{suffix}</span>"));
    }
    out
}

// ===========================================================================
// wp-admin/includes/template.php: wp_terms_checklist / wp_category_checklist
// ===========================================================================

fn walk_checklist_tree(
    ctx: &mut Ctx,
    terms: &[Value],
    args: &Value,
    id_counters: &mut HashMap<Vec<u8>, i64>,
) -> Vec<u8> {
    if terms.is_empty() {
        return Vec::new();
    }
    let mut top_level: Vec<usize> = Vec::new();
    let mut children: HashMap<i64, Vec<usize>> = HashMap::new();
    let mut child_order: Vec<i64> = Vec::new();
    for (idx, t) in terms.iter().enumerate() {
        let parent = term_prop_int(t, "parent");
        if parent == 0 {
            top_level.push(idx);
        } else {
            if !children.contains_key(&parent) {
                child_order.push(parent);
            }
            children.entry(parent).or_default().push(idx);
        }
    }

    // Match Walker::walk(): if no element has parent == 0, use the first element's parent as root.
    if top_level.is_empty() {
        let root_parent = term_prop_int(&terms[0], "parent");
        children.clear();
        child_order.clear();
        for (idx, t) in terms.iter().enumerate() {
            let parent = term_prop_int(t, "parent");
            if parent == root_parent {
                top_level.push(idx);
            } else {
                if !children.contains_key(&parent) {
                    child_order.push(parent);
                }
                children.entry(parent).or_default().push(idx);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_node(
        ctx: &mut Ctx,
        idx: usize,
        depth: i64,
        terms: &[Value],
        children: &mut HashMap<i64, Vec<usize>>,
        args: &Value,
        id_counters: &mut HashMap<Vec<u8>, i64>,
        output: &mut Vec<u8>,
    ) {
        let term = &terms[idx];
        let tid = term_prop_int(term, "term_id");
        WalkerCategoryChecklist::start_el(ctx, output, term, args, id_counters);
        if let Some(kids) = children.remove(&tid)
            && !kids.is_empty()
        {
            WalkerCategoryChecklist::start_lvl(output, depth, args);
            for k in kids {
                walk_node(
                    ctx,
                    k,
                    depth + 1,
                    terms,
                    children,
                    args,
                    id_counters,
                    output,
                );
            }
            WalkerCategoryChecklist::end_lvl(output, depth, args);
        }
        WalkerCategoryChecklist::end_el(output);
    }

    let mut out = Vec::new();
    for &idx in &top_level {
        walk_node(
            ctx,
            idx,
            0,
            terms,
            &mut children,
            args,
            id_counters,
            &mut out,
        );
    }
    let mut empty_children: HashMap<i64, Vec<usize>> = HashMap::new();
    for parent in child_order {
        if let Some(orphans) = children.remove(&parent) {
            for idx in orphans {
                walk_node(
                    ctx,
                    idx,
                    0,
                    terms,
                    &mut empty_children,
                    args,
                    id_counters,
                    &mut out,
                );
            }
        }
    }
    out
}

fn term_prop_int(v: &Value, prop: &str) -> i64 {
    match v {
        Value::Array(a) => a.get(&key(prop)).map(Value::to_int).unwrap_or(0),
        Value::Object { properties, .. } => {
            properties.get(&key(prop)).map(Value::to_int).unwrap_or(0)
        }
        _ => 0,
    }
}

fn value_to_int_vec(v: &Value) -> Vec<i64> {
    match v {
        Value::Array(a) => a.iter().map(|(_, item)| item.to_int()).collect(),
        _ => Vec::new(),
    }
}

/// Port of `wp-admin/includes/template.php::wp_terms_checklist( $post_id = 0, $args = array() )`.
pub(crate) fn wp_terms_checklist(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    post_id: i64,
    args: &Value,
    can_assign_terms: bool,
    id_counters: &mut HashMap<Vec<u8>, i64>,
) -> String {
    let filtered = apply_filters(
        ctx,
        "wp_terms_checklist_args",
        args.clone(),
        &[Value::Int(post_id)],
    );

    let get_arg = |name: &str| -> Option<Value> {
        match &filtered {
            Value::Array(a) => a.get(&key(name)).cloned(),
            _ => None,
        }
    };

    let taxonomy = get_arg("taxonomy")
        .filter(|v| v.to_bool())
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
        .unwrap_or_else(|| "category".to_string());
    let descendants_and_self = get_arg("descendants_and_self")
        .map(|v| v.to_int())
        .unwrap_or(0);
    let checked_ontop = get_arg("checked_ontop")
        .map(|v| v.to_bool())
        .unwrap_or(true);
    let list_only = get_arg("list_only").map(|v| v.to_bool()).unwrap_or(false);

    let selected_cats: Vec<i64> = match get_arg("selected_cats") {
        Some(v @ Value::Array(_)) => value_to_int_vec(&v),
        _ if post_id > 0 => {
            let mut q = PhpArray::new();
            q.insert(key("taxonomy"), text(&taxonomy));
            q.insert(key("fields"), text("ids"));
            match wp_get_object_terms(
                ctx,
                reg,
                &Value::Int(post_id),
                &text(&taxonomy),
                &Value::Array(q),
            ) {
                Ok(v) => value_to_int_vec(&v),
                Err(_) => Vec::new(),
            }
        }
        _ => Vec::new(),
    };

    let popular_cats: Vec<i64> = match get_arg("popular_cats") {
        Some(v @ Value::Array(_)) => value_to_int_vec(&v),
        _ => {
            let mut q = PhpArray::new();
            q.insert(key("taxonomy"), text(&taxonomy));
            q.insert(key("fields"), text("ids"));
            q.insert(key("orderby"), text("count"));
            q.insert(key("order"), text("DESC"));
            q.insert(key("number"), Value::Int(10));
            q.insert(key("hierarchical"), Value::Bool(false));
            match get_terms(ctx, reg, &Value::Array(q), &text("")) {
                Ok(v) => value_to_int_vec(&v),
                Err(_) => Vec::new(),
            }
        }
    };

    let mut categories: Vec<Value> = if descendants_and_self > 0 {
        let mut q = PhpArray::new();
        q.insert(key("taxonomy"), text(&taxonomy));
        q.insert(key("child_of"), Value::Int(descendants_and_self));
        q.insert(key("hierarchical"), Value::Int(0));
        q.insert(key("hide_empty"), Value::Int(0));
        let mut list = match get_terms(ctx, reg, &Value::Array(q), &text("")) {
            Ok(Value::Array(a)) => a.iter().map(|(_, v)| v.clone()).collect(),
            _ => Vec::new(),
        };
        if let Ok(self_term) = get_term(
            ctx,
            reg,
            &Value::Int(descendants_and_self),
            taxonomy.as_bytes(),
            Output::Object,
            b"raw",
        ) && !matches!(self_term, Value::Null | Value::Bool(false))
        {
            list.insert(0, self_term);
        }
        list
    } else {
        let mut q = PhpArray::new();
        q.insert(key("taxonomy"), text(&taxonomy));
        q.insert(key("get"), text("all"));
        match get_terms(ctx, reg, &Value::Array(q), &text("")) {
            Ok(Value::Array(a)) => a.iter().map(|(_, v)| v.clone()).collect(),
            _ => Vec::new(),
        }
    };

    let mut walker_args = PhpArray::new();
    walker_args.insert(key("taxonomy"), text(&taxonomy));
    walker_args.insert(key("disabled"), Value::Bool(!can_assign_terms));
    walker_args.insert(key("list_only"), Value::Bool(list_only));
    let mut sel_arr = PhpArray::new();
    for id in &selected_cats {
        push_arr(&mut sel_arr, Value::Int(*id));
    }
    walker_args.insert(key("selected_cats"), Value::Array(sel_arr));
    let mut pop_arr = PhpArray::new();
    for id in &popular_cats {
        push_arr(&mut pop_arr, Value::Int(*id));
    }
    walker_args.insert(key("popular_cats"), Value::Array(pop_arr));
    let walker_args_val = Value::Array(walker_args);

    let mut output = Vec::new();

    if checked_ontop {
        let mut checked = Vec::new();
        let mut unchecked = Vec::new();
        for cat in categories.drain(..) {
            if selected_cats.contains(&term_prop_int(&cat, "term_id")) {
                checked.push(cat);
            } else {
                unchecked.push(cat);
            }
        }
        output.extend_from_slice(&walk_checklist_tree(
            ctx,
            &checked,
            &walker_args_val,
            id_counters,
        ));
        categories = unchecked;
    }

    output.extend_from_slice(&walk_checklist_tree(
        ctx,
        &categories,
        &walker_args_val,
        id_counters,
    ));

    String::from_utf8_lossy(&output).into_owned()
}

/// Port of `wp-admin/includes/template.php::wp_category_checklist(...)`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn wp_category_checklist(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    post_id: i64,
    descendants_and_self: i64,
    selected_cats: Value,
    popular_cats: Value,
    checked_ontop: bool,
    can_assign_terms: bool,
    id_counters: &mut HashMap<Vec<u8>, i64>,
) -> String {
    let mut args = PhpArray::new();
    args.insert(key("taxonomy"), text("category"));
    args.insert(
        key("descendants_and_self"),
        Value::Int(descendants_and_self),
    );
    args.insert(key("selected_cats"), selected_cats);
    args.insert(key("popular_cats"), popular_cats);
    args.insert(key("checked_ontop"), Value::Bool(checked_ontop));
    args.insert(key("echo"), Value::Bool(false));
    wp_terms_checklist(
        ctx,
        reg,
        post_id,
        &Value::Array(args),
        can_assign_terms,
        id_counters,
    )
}

// ===========================================================================
// wp-admin/includes/template.php: wp_import_upload_form
// ===========================================================================

/// Port of `wp-admin/includes/template.php::wp_import_upload_form( $action )`.
pub(crate) fn wp_import_upload_form(
    ctx: &mut Ctx,
    action: &str,
    upload_dir_error: Option<&str>,
) -> String {
    let max_bytes = wp_max_upload_size(ctx);
    let bytes = apply_filters(ctx, "import_upload_size_limit", max_bytes, &[]).to_int();
    let size = String::from_utf8_lossy(
        &size_format(ctx, &Value::Int(bytes), &Value::Int(0)).to_string_bytes(),
    )
    .into_owned();

    let dir_error = upload_dir_error.unwrap_or("");
    if !dir_error.is_empty() {
        return format!(
            "<div class=\"notice error\"><p>Before you can upload your import file, you will need to fix the following error:</p><p><strong>{dir_error}</strong></p></div>"
        );
    }

    let nonce = wp_create_nonce(ctx, &text("import-upload"), 0, b"").unwrap_or_default();
    let nonced = wp_nonce_url(ctx, action.as_bytes(), &nonce, b"_wpnonce")
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_else(|_| action.to_string());
    let form_action = esc_url_attr(&nonced.replace("&amp;", "&"));
    let btn = crate::admin::template_misc_api::submit_button(
        ctx,
        "Upload file and import",
        &text("primary"),
        "submit",
        true,
        &Value::String(Vec::new()),
    );

    format!(
        "<form enctype=\"multipart/form-data\" id=\"import-upload-form\" method=\"post\" class=\"wp-upload-form\" action=\"{form_action}\">\n<p>\n\t\t<label for=\"upload\">Choose a file from your computer:</label> (Maximum size: {size})<input type=\"file\" id=\"upload\" name=\"import\" size=\"25\" />\n<input type=\"hidden\" name=\"action\" value=\"save\" />\n<input type=\"hidden\" name=\"max_file_size\" value=\"{bytes}\" />\n</p>\n\t\t{btn}</form>\n\t\t"
    )
}

// ===========================================================================
// wp-admin/includes/post.php: taxonomy_meta_box_sanitize_cb_*
// ===========================================================================

/// Port of `wp-admin/includes/post.php::taxonomy_meta_box_sanitize_cb_checkboxes( $taxonomy, $terms )`.
pub(crate) fn taxonomy_meta_box_sanitize_cb_checkboxes(_taxonomy: &str, terms: &Value) -> PhpArray {
    let mut out = PhpArray::new();
    if let Value::Array(a) = terms {
        for (k, v) in a.iter() {
            out.insert(k.clone(), Value::Int(v.to_int()));
        }
    }
    out
}

/// Port of `wp-admin/includes/post.php::taxonomy_meta_box_sanitize_cb_input( $taxonomy, $terms )`.
pub(crate) fn taxonomy_meta_box_sanitize_cb_input(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    taxonomy: &str,
    terms: &Value,
) -> PhpArray {
    let list: Vec<String> = match terms {
        Value::Array(a) => a
            .iter()
            .map(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .collect(),
        _ => {
            let raw = String::from_utf8_lossy(&terms.to_string_bytes()).into_owned();
            let trimmed = raw.trim_matches(|c: char| {
                matches!(c, ' ' | '\n' | '\t' | '\r' | '\0' | '\x0B' | ',')
            });
            trimmed.split(',').map(|s| s.to_string()).collect()
        }
    };

    let mut clean = PhpArray::new();
    for term in list {
        if term.is_empty() || term == "0" {
            continue;
        }
        let mut q = PhpArray::new();
        q.insert(key("taxonomy"), text(taxonomy));
        q.insert(key("name"), text(&term));
        q.insert(key("fields"), text("ids"));
        q.insert(key("hide_empty"), Value::Bool(false));
        let found = get_terms(ctx, reg, &Value::Array(q), &text("")).ok();
        let first_id = match found {
            Some(Value::Array(ref a)) if !a.is_empty() => a.iter().next().map(|(_, v)| v.to_int()),
            _ => None,
        };
        if let Some(id) = first_id {
            push_arr(&mut clean, Value::Int(id));
        } else {
            push_arr(&mut clean, text(&term));
        }
    }
    clean
}

// ===========================================================================
// wp-admin/includes/post.php: _fix_attachment_links
// ===========================================================================

fn extract_attr_href(attrs: &str) -> Option<(String, char, i64)> {
    let bytes = attrs.as_bytes();
    let mut pos = 0;
    while let Some(idx) = attrs[pos..].find("href=") {
        let start = pos + idx;
        let q_idx = start + 5;
        if q_idx >= bytes.len() {
            break;
        }
        let q = bytes[q_idx] as char;
        if (q == '"' || q == '\'')
            && let Some(end_rel) = attrs[q_idx + 1..].find(q)
        {
            let inner = &attrs[q_idx + 1..q_idx + 1 + end_rel];
            if let Some(att_pos) = inner.find("?attachment_id=") {
                let digits_start = att_pos + "?attachment_id=".len();
                let digits: String = inner[digits_start..]
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if let Ok(id) = digits.parse::<i64>() {
                    let full = attrs[start..=q_idx + 1 + end_rel].to_string();
                    return Some((full, q, id));
                }
            }
        }
        pos = start + 5;
    }
    None
}

fn extract_rel_att_id(attrs: &str) -> Option<i64> {
    let bytes = attrs.as_bytes();
    let mut pos = 0;
    while let Some(idx) = attrs[pos..].find("rel=") {
        let start = pos + idx;
        let q_idx = start + 4;
        if q_idx >= bytes.len() {
            break;
        }
        let q = bytes[q_idx] as char;
        if (q == '"' || q == '\'')
            && let Some(end_rel) = attrs[q_idx + 1..].find(q)
        {
            let inner = &attrs[q_idx + 1..q_idx + 1 + end_rel];
            if let Some(att_pos) = inner.find("wp-att-") {
                let digits_start = att_pos + "wp-att-".len();
                let digits: String = inner[digits_start..]
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if let Ok(id) = digits.parse::<i64>() {
                    return Some(id);
                }
            }
        }
        pos = start + 4;
    }
    None
}

fn find_anchor_links(content: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(rel_start) = content[pos..].find("<a ") {
        let start = pos + rel_start;
        let Some(gt_rel) = content[start + 3..].find('>') else {
            break;
        };
        let attrs_end = start + 3 + gt_rel;
        let attrs = content[start + 3..attrs_end].to_string();
        let Some(close_rel) = content[attrs_end + 1..].find("</a>") else {
            break;
        };
        let end = attrs_end + 1 + close_rel + 4;
        out.push((content[start..end].to_string(), attrs));
        pos = end;
    }
    out
}

/// Port of `wp-admin/includes/post.php::_fix_attachment_links( $post )`.
pub(crate) fn fix_attachment_links(ctx: &mut Ctx, post_id: i64) -> Value {
    let permalink_structure = option_str(ctx, "permalink_structure");
    if permalink_structure.is_empty() {
        return Value::Null;
    }

    let prefix = ctx.table_prefix().to_string();
    let rows = ctx
        .database
        .query_rows(
            &mut ctx.connection,
            &format!(
                "SELECT ID, post_content, post_status FROM {prefix}posts WHERE ID = {post_id}"
            ),
        )
        .unwrap_or_default();
    let Some(row) = rows.into_iter().next() else {
        return Value::Null;
    };

    let col = |r: &[(String, Option<Vec<u8>>)], name: &str| -> String {
        r.iter()
            .find(|(k, _)| k == name)
            .and_then(|(_, v)| v.as_ref())
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default()
    };

    let status = col(&row, "post_status");
    if !matches!(status.as_str(), "publish" | "future" | "private") {
        return Value::Null;
    }

    let mut content = col(&row, "post_content");

    match content.find("?attachment_id=") {
        None | Some(0) => return Value::Null,
        _ => {}
    }

    let matches = find_anchor_links(&content);
    if matches.is_empty() {
        return Value::Null;
    }

    let home = option_str(ctx, "home");
    let site_url = match home.find("://") {
        Some(pos) => &home[pos..],
        None => home.as_str(),
    };

    let mut replaced_any = false;
    for (full_link, attrs) in matches {
        if !attrs.contains("?attachment_id=") || !attrs.contains("wp-att-") {
            continue;
        }
        let Some((full_href, quote, url_id)) = extract_attr_href(&attrs) else {
            continue;
        };
        let Some(rel_id) = extract_rel_att_id(&attrs) else {
            continue;
        };
        if url_id == 0 || rel_id == 0 || url_id != rel_id || !full_href.contains(site_url) {
            continue;
        }
        let att_rows = ctx
            .database
            .query_rows(
                &mut ctx.connection,
                &format!("SELECT * FROM {prefix}posts WHERE ID = {url_id}"),
            )
            .unwrap_or_default();
        let Some(att_row) = att_rows.into_iter().next() else {
            continue;
        };
        let Ok(new_url_bytes) = get_attachment_link(ctx, &att_row) else {
            continue;
        };
        let new_url = String::from_utf8_lossy(&new_url_bytes).into_owned();
        let new_link = full_link.replace(&full_href, &format!("href={quote}{new_url}{quote}"));
        content = content.replace(&full_link, &new_link);
        replaced_any = true;
    }

    if replaced_any {
        let escaped = content.replace('\\', "\\\\").replace('\'', "\\'");
        let _ = ctx.database.execute(
            &mut ctx.connection,
            &format!("UPDATE {prefix}posts SET post_content = '{escaped}' WHERE ID = {post_id}"),
        );
        return Value::Int(post_id);
    }

    Value::Null
}

// ===========================================================================
// wp-admin/includes/post.php: wp_edit_attachments_query_vars / wp_edit_attachments_query
// ===========================================================================

/// Port of `wp-admin/includes/post.php::wp_edit_attachments_query_vars( $q = false )`.
pub(crate) fn wp_edit_attachments_query_vars(
    ctx: &mut Ctx,
    q_input: &Value,
    can_read_private: bool,
    upload_per_page_opt: i64,
    current_user_id: i64,
) -> PhpArray {
    let mut q = match q_input {
        Value::Array(a) => a.clone(),
        _ => PhpArray::new(),
    };

    let m_val = q.get(&key("m")).map(Value::to_int).unwrap_or(0);
    q.insert(key("m"), Value::Int(m_val));
    let cat_val = q.get(&key("cat")).map(Value::to_int).unwrap_or(0);
    q.insert(key("cat"), Value::Int(cat_val));
    q.insert(key("post_type"), text("attachment"));

    let states = if can_read_private {
        "inherit,private"
    } else {
        "inherit"
    };

    let att_filter = q
        .get(&key("attachment-filter"))
        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned());
    let post_status = if att_filter.as_deref() == Some("trash") {
        "trash"
    } else {
        states
    };
    q.insert(key("post_status"), text(post_status));

    let media_per_page = if upload_per_page_opt < 1 {
        20
    } else {
        upload_per_page_opt
    };
    let ppp = apply_filters(ctx, "upload_per_page", Value::Int(media_per_page), &[]);
    q.insert(key("posts_per_page"), ppp);

    let post_mime_types = get_post_mime_types(ctx);
    let mime_keys: Vec<String> = post_mime_types
        .iter()
        .map(|(k, _)| key_to_string(k))
        .collect();

    if let Some(pmt) = q.get(&key("post_mime_type")).cloned() {
        let req_mimes: Vec<String> = match pmt {
            Value::Array(a) => a
                .iter()
                .map(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .collect(),
            other => vec![String::from_utf8_lossy(&other.to_string_bytes()).into_owned()],
        };
        if !req_mimes.iter().any(|m| mime_keys.contains(m)) {
            q.remove(&key("post_mime_type"));
        }
    }

    if let Some(ref af) = att_filter {
        for mtype in &mime_keys {
            if af == &format!("post_mime_type:{mtype}") {
                q.insert(key("post_mime_type"), text(mtype));
                break;
            }
        }
    }

    if q.get(&key("detached")).is_some() || att_filter.as_deref() == Some("detached") {
        q.insert(key("post_parent"), Value::Int(0));
    }

    if q.get(&key("mine")).is_some() || att_filter.as_deref() == Some("mine") {
        q.insert(key("author"), Value::Int(current_user_id));
    }

    if q.get(&key("s")).is_some() {
        ctx.hooks().add(
            "wp_allow_query_attachment_by_filename",
            "__return_true",
            10,
            Callback {
                accepted_args: 0,
                function: Arc::new(|_, _| Value::Bool(true)),
            },
        );
    }

    q
}

/// Port of `wp-admin/includes/post.php::wp_edit_attachments_query( $q = false )`.
pub(crate) fn wp_edit_attachments_query(
    ctx: &mut Ctx,
    q_input: &Value,
    can_read_private: bool,
    upload_per_page_opt: i64,
    current_user_id: i64,
) -> PhpArray {
    let _vars = wp_edit_attachments_query_vars(
        ctx,
        q_input,
        can_read_private,
        upload_per_page_opt,
        current_user_id,
    );
    let post_mime_types = get_post_mime_types(ctx);
    let avail = get_available_post_mime_types(ctx, b"attachment").unwrap_or_default();
    let mut avail_arr = PhpArray::new();
    for m in avail {
        push_arr(&mut avail_arr, Value::String(m));
    }
    let mut out = PhpArray::new();
    push_arr(&mut out, Value::Array(post_mime_types));
    push_arr(&mut out, Value::Array(avail_arr));
    out
}

/// Applies `attachment_fields_to_save` filter as in `wp-admin/includes/post.php::edit_post()`.
pub(crate) fn apply_attachment_fields_to_save(
    ctx: &mut Ctx,
    translated: Value,
    attachment_data: Value,
) -> Value {
    apply_filters(
        ctx,
        "attachment_fields_to_save",
        translated,
        &[attachment_data],
    )
}

/// Normalize `_wpnonce=<hex>` to `_wpnonce=NONCE` for deterministic parity checks.
pub(crate) fn normalize_wpnonce_hex(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find("_wpnonce=") {
        out.push_str(&rest[..pos + "_wpnonce=".len()]);
        let after = &rest[pos + "_wpnonce=".len()..];
        let hex_len = after.bytes().take_while(|b| b.is_ascii_hexdigit()).count();
        if hex_len > 0 {
            out.push_str("NONCE");
            rest = &after[hex_len..];
        } else {
            rest = after;
        }
    }
    out.push_str(rest);
    out
}
