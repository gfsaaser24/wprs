//! Ported taxonomy and media meta boxes from `wp-admin/includes/meta-boxes.php`:
//! - `post_categories_meta_box` + `post_edit_category_parent_dropdown_args`
//! - `post_tags_meta_box`
//! - `post_thumbnail_meta_box`
//! - `attachment_submit_meta_box` + `attachment_submitbox_misc_actions`
//! - `attachment_id3_data_meta_box`

use crate::Ctx;
use crate::admin::post_ajax::wp_post_thumbnail_html;
use crate::admin::taxonomy_media_helpers::wp_terms_checklist;
use crate::admin::template_misc_api::submit_button;
use crate::category_template::wp_dropdown_categories;
use crate::link_template::get_delete_post_link;
use std::collections::HashMap;
use wprs_auth::cookie::wp_create_nonce;
use wprs_formatting::escaping::{esc_attr, esc_html};
use wprs_hooks::{apply_filters, do_action};
use wprs_model::taxonomy_api::TaxonomyRegistry;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext as _;
use wprs_query::taxonomy_functions::{get_terms, wp_get_object_terms};
use wprs_query::term_admin::get_terms_to_edit;
use wprs_theme::attachment::{wp_get_attachment_id3_keys, wp_get_attachment_metadata};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn esc_html_str(ctx: &mut Ctx, s: &str) -> String {
    match esc_html(ctx, s.as_bytes()) {
        Ok(v) => String::from_utf8_lossy(&v.to_string_bytes()).into_owned(),
        Err(_) => s.to_string(),
    }
}

fn esc_attr_str(ctx: &mut Ctx, s: &str) -> String {
    match esc_attr(ctx, s.as_bytes()) {
        Ok(v) => String::from_utf8_lossy(&v.to_string_bytes()).into_owned(),
        Err(_) => s.to_string(),
    }
}

fn get_tax_label(reg: &TaxonomyRegistry, tax_name: &str, field: &str, default: &str) -> String {
    let Some(tax) = reg.get(tax_name.as_bytes()) else {
        return default.to_string();
    };
    let val = tax.to_value();
    if let Value::Object { properties, .. } = val
        && let Some(Value::Object {
            properties: labels, ..
        }) = properties.get(&key("labels"))
        && let Some(v) = labels.get(&key(field))
    {
        return String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
    }
    default.to_string()
}

/// `wp_popular_terms_checklist( $taxonomy, $default_term = 0, $number = 10, $display = true )`
/// Returns `(popular_ids, html)`.
pub(crate) fn wp_popular_terms_checklist_html(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    taxonomy: &str,
    post_id: i64,
    number: i64,
    display: bool,
    can_assign_terms: bool,
) -> (Vec<i64>, String) {
    let checked_terms: Vec<i64> = if post_id > 0 {
        let mut qargs = PhpArray::new();
        qargs.insert(key("fields"), text("ids"));
        match wp_get_object_terms(
            ctx,
            reg,
            &Value::Int(post_id),
            &text(taxonomy),
            &Value::Array(qargs),
        ) {
            Ok(Value::Array(arr)) => arr.iter().map(|(_, v)| v.to_int()).collect(),
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    };

    let mut args = PhpArray::new();
    args.insert(key("taxonomy"), text(taxonomy));
    args.insert(key("orderby"), text("count"));
    args.insert(key("order"), text("DESC"));
    args.insert(key("number"), Value::Int(number));
    args.insert(key("hierarchical"), Value::Bool(false));

    let terms = match get_terms(ctx, reg, &Value::Array(args), &Value::Null) {
        Ok(Value::Array(arr)) => arr,
        _ => PhpArray::new(),
    };

    let mut popular_ids = Vec::new();
    let mut html = String::new();
    let disabled_attr = if !can_assign_terms {
        " disabled='disabled'"
    } else {
        ""
    };

    for (_, term_val) in terms.iter() {
        let (term_id, term_name) = match term_val {
            Value::Object { properties, .. } | Value::Array(properties) => (
                properties
                    .get(&key("term_id"))
                    .map(Value::to_int)
                    .unwrap_or(0),
                properties
                    .get(&key("name"))
                    .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                    .unwrap_or_default(),
            ),
            _ => continue,
        };
        popular_ids.push(term_id);
        if !display {
            continue;
        }
        let id = format!("popular-{taxonomy}-{term_id}");
        let checked = if checked_terms.contains(&term_id) {
            "checked=\"checked\""
        } else {
            ""
        };
        let filtered_name =
            apply_filters(ctx, "the_category", text(&term_name), &[text(""), text("")]);
        let name_str = String::from_utf8_lossy(&filtered_name.to_string_bytes()).into_owned();
        let name_escaped = esc_html_str(ctx, &name_str);
        html.push_str(&format!(
            "\n\t\t<li id=\"{id}\" class=\"popular-category\">\n\t\t\t<label class=\"selectit\">\n\t\t\t\t<input id=\"in-{id}\" type=\"checkbox\" {checked} value=\"{term_id}\" {disabled_attr} />\n\t\t\t\t{name_escaped}\t\t\t</label>\n\t\t</li>\n\n\t\t"
        ));
    }

    (popular_ids, html)
}

/// `post_categories_meta_box( $post, $box )` (`wp-admin/includes/meta-boxes.php`).
pub(crate) fn post_categories_meta_box(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    post_id: i64,
    taxonomy_arg: Option<&str>,
    can_assign_terms: bool,
    can_edit_terms: bool,
    id_counters: &mut HashMap<Vec<u8>, i64>,
) -> String {
    let raw_tax = taxonomy_arg.unwrap_or("category");
    let tax_name = esc_attr_str(ctx, raw_tax);
    let all_items = get_tax_label(reg, raw_tax, "all_items", "All Categories");
    let most_used = get_tax_label(reg, raw_tax, "most_used", "Most Used");
    let most_used_esc = esc_html_str(ctx, &most_used);
    let add_new_item = get_tax_label(reg, raw_tax, "add_new_item", "Add Category");
    let add_new_item_attr = esc_attr_str(ctx, &add_new_item);
    let new_item_name = get_tax_label(reg, raw_tax, "new_item_name", "New Category Name");
    let new_item_name_attr = esc_attr_str(ctx, &new_item_name);
    let parent_item = get_tax_label(reg, raw_tax, "parent_item", "Parent Category");
    let parent_item_colon = get_tax_label(reg, raw_tax, "parent_item_colon", "Parent Category:");

    let (popular_ids, popular_html) =
        wp_popular_terms_checklist_html(ctx, reg, &tax_name, post_id, 10, true, can_assign_terms);

    let input_name = if tax_name == "category" {
        "post_category".to_string()
    } else {
        format!("tax_input[{tax_name}]")
    };

    let mut pop_arr = PhpArray::new();
    for (i, pid) in popular_ids.iter().enumerate() {
        pop_arr.insert(Key::Int(i as i64), Value::Int(*pid));
    }
    let mut cl_args = PhpArray::new();
    cl_args.insert(key("taxonomy"), text(&tax_name));
    cl_args.insert(key("popular_cats"), Value::Array(pop_arr));
    let checklist_html = wp_terms_checklist(
        ctx,
        reg,
        post_id,
        &Value::Array(cl_args),
        can_assign_terms,
        id_counters,
    );

    let mut out = format!(
        "\t<div id=\"taxonomy-{tax_name}\" class=\"categorydiv\">\n\t\t<ul id=\"{tax_name}-tabs\" class=\"category-tabs\" role=\"tablist\">\n\t\t\t<li class=\"tabs\"><a href=\"#{tax_name}-all\" role=\"tab\" aria-selected=\"true\" aria-controls=\"{tax_name}-all\">{all_items}</a></li>\n\t\t\t<li class=\"hide-if-no-js\"><a href=\"#{tax_name}-pop\" role=\"tab\" aria-controls=\"{tax_name}-pop\">{most_used_esc}</a></li>\n\t\t</ul>\n\n\t\t<div id=\"{tax_name}-pop\" class=\"tabs-panel\" style=\"display: none;\" role=\"tabpanel\">\n\t\t\t<ul id=\"{tax_name}checklist-pop\" class=\"categorychecklist form-no-clear\" >\n\t\t\t\t{popular_html}\t\t\t</ul>\n\t\t</div>\n\n\t\t<div id=\"{tax_name}-all\" class=\"tabs-panel\" role=\"tabpanel\">\n\t\t\t<input type='hidden' name='{input_name}[]' value='0' />\t\t\t<ul id=\"{tax_name}checklist\" data-wp-lists=\"list:{tax_name}\" class=\"categorychecklist form-no-clear\">\n\t\t\t\t{checklist_html}\t\t\t</ul>\n\t\t</div>\n\t"
    );

    if can_edit_terms {
        let mut dd_args = PhpArray::new();
        dd_args.insert(key("taxonomy"), text(&tax_name));
        dd_args.insert(key("hide_empty"), Value::Int(0));
        dd_args.insert(key("name"), text(&format!("new{tax_name}_parent")));
        dd_args.insert(key("orderby"), text("name"));
        dd_args.insert(key("hierarchical"), Value::Int(1));
        dd_args.insert(
            key("show_option_none"),
            text(&format!("&mdash; {parent_item} &mdash;")),
        );
        let filtered_dd = apply_filters(
            ctx,
            "post_edit_category_parent_dropdown_args",
            Value::Array(dd_args),
            &[],
        );
        let dropdown_html = match wp_dropdown_categories(ctx, reg, &filtered_dd) {
            Ok((_, bytes)) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(_) => String::new(),
        };
        let nonce_action = format!("add-{tax_name}");
        let nonce_name = format!("_ajax_nonce-add-{tax_name}");
        let nonce_bytes =
            wp_create_nonce(ctx, &text(&nonce_action), ctx.current_user, b"").unwrap_or_default();
        let nonce_val = String::from_utf8_lossy(&nonce_bytes).into_owned();
        let nonce_name_esc = esc_attr_str(ctx, &nonce_name);
        let nonce_val_esc = esc_attr_str(ctx, &nonce_val);
        let nonce_field = format!(
            "<input type=\"hidden\" id=\"{nonce_name_esc}\" name=\"{nonce_name_esc}\" value=\"{nonce_val_esc}\" />"
        );
        out.push_str(&format!(
            "\t\t\t<div id=\"{tax_name}-adder\" class=\"wp-hidden-children\">\n\t\t\t\t<a id=\"{tax_name}-add-toggle\" href=\"#{tax_name}-add\" class=\"hide-if-no-js taxonomy-add-new\">\n\t\t\t\t\t+ {add_new_item}\t\t\t\t</a>\n\t\t\t\t<p id=\"{tax_name}-add\" class=\"category-add wp-hidden-child\">\n\t\t\t\t\t<label class=\"screen-reader-text\" for=\"new{tax_name}\">{add_new_item}</label>\n\t\t\t\t\t<input type=\"text\" name=\"new{tax_name}\" id=\"new{tax_name}\" class=\"form-required form-input-tip\" value=\"{new_item_name_attr}\" aria-required=\"true\" />\n\t\t\t\t\t<label class=\"screen-reader-text\" for=\"new{tax_name}_parent\">\n\t\t\t\t\t\t{parent_item_colon}\t\t\t\t\t</label>\n\t\t\t\t\t{dropdown_html}\t\t\t\t\t<input type=\"button\" id=\"{tax_name}-add-submit\" data-wp-lists=\"add:{tax_name}checklist:{tax_name}-add\" class=\"button category-add-submit\" value=\"{add_new_item_attr}\" />\n\t\t\t\t\t{nonce_field}\t\t\t\t\t<span id=\"{tax_name}-ajax-response\"></span>\n\t\t\t\t</p>\n\t\t\t</div>\n\t\t"
        ));
    }

    out.push_str("\t</div>\n\t");
    out
}

/// `post_tags_meta_box( $post, $box )` (`wp-admin/includes/meta-boxes.php`).
pub(crate) fn post_tags_meta_box(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    post_id: i64,
    taxonomy_arg: Option<&str>,
    can_assign_terms: bool,
) -> String {
    let raw_tax = taxonomy_arg.unwrap_or("post_tag");
    let tax_name = esc_attr_str(ctx, raw_tax);
    let add_or_remove = get_tax_label(reg, raw_tax, "add_or_remove_items", "Add or remove tags");
    let add_new_item = get_tax_label(reg, raw_tax, "add_new_item", "Add Tag");
    let separate_with_commas = get_tax_label(
        reg,
        raw_tax,
        "separate_items_with_commas",
        "Separate tags with commas",
    );
    let no_terms = get_tax_label(reg, raw_tax, "no_terms", "No tags");
    let choose_from_most_used = get_tax_label(
        reg,
        raw_tax,
        "choose_from_most_used",
        "Choose from the most used tags",
    );

    let terms_to_edit = match get_terms_to_edit(ctx, reg, &Value::Int(post_id), tax_name.as_bytes())
    {
        Ok(Value::String(bytes)) => String::from_utf8_lossy(&bytes).into_owned(),
        _ => String::new(),
    };
    let textarea_val = terms_to_edit.replace(',', ", ");
    let disabled_attr = if !can_assign_terms {
        " disabled='disabled'"
    } else {
        ""
    };

    let mut out = format!(
        "<div class=\"tagsdiv\" id=\"{tax_name}\">\n\t<div class=\"jaxtag\">\n\t<div class=\"nojs-tags hide-if-js\">\n\t\t<label for=\"tax-input-{tax_name}\">{add_or_remove}</label>\n\t\t<p><textarea name=\"tax_input[{tax_name}]\" rows=\"3\" cols=\"20\" class=\"the-tags\" id=\"tax-input-{tax_name}\" {disabled_attr} aria-describedby=\"new-tag-{tax_name}-desc\">{textarea_val}</textarea></p>\n\t</div>\n\t"
    );

    if can_assign_terms {
        let add_btn = esc_attr_str(ctx, "Add");
        out.push_str(&format!(
            "\t<div class=\"ajaxtag hide-if-no-js\">\n\t\t<label class=\"screen-reader-text\" for=\"new-tag-{tax_name}\">{add_new_item}</label>\n\t\t<input data-wp-taxonomy=\"{tax_name}\" type=\"text\" id=\"new-tag-{tax_name}\" name=\"newtag[{tax_name}]\" class=\"newtag form-input-tip\" size=\"16\" autocomplete=\"off\" aria-describedby=\"new-tag-{tax_name}-desc\" value=\"\" />\n\t\t<input type=\"button\" class=\"button tagadd\" value=\"{add_btn}\" />\n\t</div>\n\t<p class=\"howto\" id=\"new-tag-{tax_name}-desc\">{separate_with_commas}</p>\n\t"
        ));
    } else if terms_to_edit.is_empty() {
        out.push_str(&format!("\t\t<p>{no_terms}</p>\n\t"));
    }

    out.push_str("\t</div>\n\t<ul class=\"tagchecklist\" role=\"list\"></ul>\n</div>\n\t");

    if can_assign_terms {
        out.push_str(&format!(
            "<p class=\"hide-if-no-js\"><button type=\"button\" class=\"button-link tagcloud-link\" id=\"link-{tax_name}\" aria-expanded=\"false\">{choose_from_most_used}</button></p>\n"
        ));
    }

    out.push('\t');
    out
}

/// `post_thumbnail_meta_box( $post )` (`wp-admin/includes/meta-boxes.php`).
pub(crate) fn post_thumbnail_meta_box(ctx: &mut Ctx, post_id: i64) -> Result<String, String> {
    let p = ctx.table_prefix();
    let tid = ctx
        .query_column(&format!(
            "SELECT meta_value FROM {p}postmeta WHERE post_id = {post_id} AND meta_key = '_thumbnail_id' ORDER BY meta_id ASC LIMIT 1"
        ))
        .map_err(|e| format!("{e:?}"))?
        .into_iter()
        .next()
        .and_then(|b| String::from_utf8_lossy(&b).trim().parse::<i64>().ok())
        .filter(|&id| id != 0);
    wp_post_thumbnail_html(ctx, tid, post_id)
}

fn format_uploaded_on(post_date: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let parts: Vec<&str> = post_date.split_whitespace().collect();
    if parts.len() >= 2 {
        let d: Vec<&str> = parts[0].split('-').collect();
        let t: Vec<&str> = parts[1].split(':').collect();
        if d.len() == 3 && t.len() >= 2 {
            let year = d[0];
            let month_idx = d[1].parse::<usize>().unwrap_or(1).saturating_sub(1);
            let day = d[2].parse::<u32>().unwrap_or(1);
            let month = MONTHS.get(month_idx).copied().unwrap_or("Jan");
            let hour = t[0];
            let min = t[1];
            return format!("{month} {day}, {year} at {hour}:{min}");
        }
    }
    post_date.to_string()
}

/// `attachment_submit_meta_box( $post )` (`wp-admin/includes/meta-boxes.php`).
/// Fires `attachment_submitbox_misc_actions`.
pub(crate) fn attachment_submit_meta_box(
    ctx: &mut Ctx,
    post_id: i64,
    media_trash: bool,
    empty_trash_days: i64,
) -> Result<String, String> {
    let p = ctx.table_prefix();
    let row = ctx
        .query_rows(&format!(
            "SELECT * FROM {p}posts WHERE ID = {post_id} LIMIT 1"
        ))
        .map_err(|e| format!("{e:?}"))?
        .into_iter()
        .next()
        .ok_or_else(|| format!("attachment {post_id} not found"))?;
    let post_date =
        String::from_utf8_lossy(&wprs_feeds::content::field(&row, "post_date")).into_owned();
    let uploaded_on = format_uploaded_on(&post_date);
    let save_btn = submit_button(ctx, "Save", &text(""), "save", true, &text(""));

    // Fire `attachment_submitbox_misc_actions` action (echoed content captured via ctx output buffer if needed).
    let post_val = wprs_feeds::content::post_value(&row);
    do_action(ctx, "attachment_submitbox_misc_actions", &[post_val]);

    let mut delete_html = String::new();
    let can_delete = ctx
        .query_can("delete_post", &[Value::Int(post_id)])
        .map_err(|e| format!("{e:?}"))?;
    if can_delete {
        if empty_trash_days > 0 && media_trash {
            if let Some(href) = get_delete_post_link(ctx, &row, false)? {
                let href_str = String::from_utf8_lossy(&href);
                delete_html = format!(
                    "<a class=\"submitdelete deletion\" href=\"{href_str}\">Move to Trash</a>"
                );
            }
        } else if let Some(href) = get_delete_post_link(ctx, &row, true)? {
            let href_str = String::from_utf8_lossy(&href);
            let confirm = if !media_trash {
                " onclick='return showNotice.warn();'"
            } else {
                ""
            };
            delete_html = format!(
                "<a class=\"submitdelete deletion\"{confirm} href=\"{href_str}\">Delete permanently</a>"
            );
        }
    }

    let update_attr = esc_attr_str(ctx, "Update");
    Ok(format!(
        "<div class=\"submitbox\" id=\"submitpost\">\n\n<div id=\"minor-publishing\">\n\n\t<div style=\"display:none;\">\n\t{save_btn}</div>\n\n\n<div id=\"misc-publishing-actions\">\n\t<div class=\"misc-pub-section curtime misc-pub-curtime\">\n\t\t<span id=\"timestamp\">\n\t\t\tUploaded on: <b>{uploaded_on}</b>\t\t</span>\n\t</div><!-- .misc-pub-section -->\n\n\t</div><!-- #misc-publishing-actions -->\n<div class=\"clear\"></div>\n</div><!-- #minor-publishing -->\n\n<div id=\"major-publishing-actions\">\n\t<div id=\"delete-action\">\n\t{delete_html}\t</div>\n\n\t<div id=\"publishing-action\">\n\t\t<span class=\"spinner\"></span>\n\t\t<input name=\"original_publish\" type=\"hidden\" id=\"original_publish\" value=\"{update_attr}\" />\n\t\t<input name=\"save\" type=\"submit\" class=\"button button-primary button-large\" id=\"publish\" value=\"{update_attr}\" />\n\t</div>\n\t<div class=\"clear\"></div>\n</div><!-- #major-publishing-actions -->\n\n</div>\n\n\t"
    ))
}

/// `attachment_id3_data_meta_box( $post )` (`wp-admin/includes/meta-boxes.php`).
pub(crate) fn attachment_id3_data_meta_box(ctx: &mut Ctx, post_id: i64) -> Result<String, String> {
    let meta = if post_id > 0 {
        wp_get_attachment_metadata(ctx, post_id)
            .map_err(|e| format!("{e:?}"))?
            .unwrap_or_default()
    } else {
        PhpArray::new()
    };

    let keys = wp_get_attachment_id3_keys(ctx, "edit").map_err(|e| format!("{e:?}"))?;
    let mut out = String::new();
    for (k, label) in keys {
        let value = meta
            .get(&key(k))
            .filter(|v| v.to_bool())
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        let k_esc = esc_attr_str(ctx, k);
        let v_esc = esc_attr_str(ctx, &value);
        out.push_str(&format!(
            "\t<p>\n\t\t<label for=\"title\">{label}</label><br />\n\t\t<input type=\"text\" name=\"id3_{k_esc}\" id=\"id3_{k_esc}\" class=\"large-text\" value=\"{v_esc}\" />\n\t</p>\n\t\t"
        ));
    }
    Ok(out)
}
