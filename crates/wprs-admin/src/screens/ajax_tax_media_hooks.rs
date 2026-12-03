//! Ported taxonomy and media symbols from `wp-admin/includes/ajax-actions.php`:
//! - `_wp_ajax_add_hierarchical_term` (+ `post_edit_category_parent_dropdown_args`)
//! - `term_search_min_chars`, `ajax_term_search_results`
//! - `quick_edit_show_taxonomy`
//! - `ajax_query_attachments_args`
//! - `attachment_fields_to_save`
//! - `media_send_to_editor`, `{$type}_send_to_editor_url`
//! - `wp_ajax_crop_image_pre_save`, `wp_create_file_in_uploads`,
//!   `wp_ajax_cropped_attachment_metadata`, `wp_ajax_cropped_attachment_id`

use crate::Ctx;
use crate::admin::meta_boxes_tax_media::wp_popular_terms_checklist_html;
use crate::admin::taxonomy_media_helpers::wp_terms_checklist;
use crate::category_template::wp_dropdown_categories;
use std::collections::HashMap;
use wprs_formatting::slug::sanitize_title;
use wprs_hooks::{apply_filters, do_action};
use wprs_model::taxonomy_api::TaxonomyRegistry;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::taxonomy_functions::{Output, get_term};
use wprs_query::term_writes::wp_insert_term;

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn get_tax_parent_label(reg: &TaxonomyRegistry, tax_name: &str) -> String {
    let Some(tax) = reg.get(tax_name.as_bytes()) else {
        return "Parent Category".to_string();
    };
    let val = tax.to_value();
    if let Value::Object { properties, .. } = val
        && let Some(Value::Object {
            properties: labels, ..
        }) = properties.get(&key("labels"))
        && let Some(v) = labels.get(&key("parent_item"))
    {
        return String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
    }
    "Parent Category".to_string()
}

/// Core logic of `_wp_ajax_add_hierarchical_term()` (`wp-admin/includes/ajax-actions.php`).
/// Inserts comma-separated terms in `$taxonomy`, builds the checklist HTML (either per-term
/// or top-parent subtree when `$parent > 0`), applies `post_edit_category_parent_dropdown_args`,
/// and returns the `WP_Ajax_Response` `$add` payload array.
#[allow(clippy::too_many_arguments)]
pub(crate) fn wp_ajax_add_hierarchical_term_payload(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    taxonomy: &str,
    new_names_csv: &str,
    mut parent: i64,
    existing_checked: &[i64],
    can_assign_terms: bool,
    id_counters: &mut HashMap<Vec<u8>, i64>,
) -> Value {
    if parent < 0 {
        parent = 0;
    }
    let mut checked_categories: Vec<i64> = existing_checked.iter().map(|id| id.abs()).collect();
    let (popular_ids, _) =
        wp_popular_terms_checklist_html(ctx, reg, taxonomy, 0, 10, false, can_assign_terms);

    let mut pop_arr = PhpArray::new();
    for (i, pid) in popular_ids.iter().enumerate() {
        pop_arr.insert(Key::Int(i as i64), Value::Int(*pid));
    }

    let mut add = PhpArray::new();

    for raw_name in new_names_csv.split(',') {
        let name = raw_name.trim();
        let nicename = sanitize_title::<Ctx, ()>(ctx, name.as_bytes(), b"").unwrap_or_default();
        if nicename.is_empty() {
            continue;
        }
        let mut insert_args = PhpArray::new();
        insert_args.insert(key("parent"), Value::Int(parent));
        let Ok(res) = wp_insert_term(
            ctx,
            reg,
            &text(name),
            taxonomy.as_bytes(),
            &Value::Array(insert_args),
        ) else {
            continue;
        };
        let category_id = match res {
            Value::Array(ref arr) => arr.get(&key("term_id")).map(Value::to_int).unwrap_or(0),
            _ => 0,
        };
        if category_id <= 0 {
            continue;
        }
        checked_categories.push(category_id);
        if parent != 0 {
            continue;
        }

        let mut sel_arr = PhpArray::new();
        for (i, cid) in checked_categories.iter().enumerate() {
            sel_arr.insert(Key::Int(i as i64), Value::Int(*cid));
        }
        let mut cl_args = PhpArray::new();
        cl_args.insert(key("taxonomy"), text(taxonomy));
        cl_args.insert(key("descendants_and_self"), Value::Int(category_id));
        cl_args.insert(key("selected_cats"), Value::Array(sel_arr));
        cl_args.insert(key("popular_cats"), Value::Array(pop_arr.clone()));
        let data = wp_terms_checklist(
            ctx,
            reg,
            0,
            &Value::Array(cl_args),
            can_assign_terms,
            id_counters,
        );
        let stripped = data.replace(['\n', '\t'], "");
        add = PhpArray::new();
        add.insert(key("what"), text(taxonomy));
        add.insert(key("id"), Value::Int(category_id));
        add.insert(key("data"), text(&stripped));
        add.insert(key("position"), Value::Int(-1));
    }

    if parent != 0 {
        let mut cur_id = parent;
        let mut top_id = parent;
        loop {
            let Ok(term_val) = get_term(
                ctx,
                reg,
                &Value::Int(cur_id),
                taxonomy.as_bytes(),
                Output::Object,
                b"raw",
            ) else {
                break;
            };
            let next_parent = match term_val {
                Value::Object { properties, .. } | Value::Array(properties) => {
                    top_id = properties
                        .get(&key("term_id"))
                        .map(Value::to_int)
                        .unwrap_or(top_id);
                    properties
                        .get(&key("parent"))
                        .map(Value::to_int)
                        .unwrap_or(0)
                }
                _ => 0,
            };
            if next_parent == 0 {
                break;
            }
            cur_id = next_parent;
        }

        let mut sel_arr = PhpArray::new();
        for (i, cid) in checked_categories.iter().enumerate() {
            sel_arr.insert(Key::Int(i as i64), Value::Int(*cid));
        }
        let mut cl_args = PhpArray::new();
        cl_args.insert(key("taxonomy"), text(taxonomy));
        cl_args.insert(key("descendants_and_self"), Value::Int(top_id));
        cl_args.insert(key("selected_cats"), Value::Array(sel_arr));
        cl_args.insert(key("popular_cats"), Value::Array(pop_arr));
        let data = wp_terms_checklist(
            ctx,
            reg,
            0,
            &Value::Array(cl_args),
            can_assign_terms,
            id_counters,
        );
        let stripped = data.replace(['\n', '\t'], "");
        add = PhpArray::new();
        add.insert(key("what"), text(taxonomy));
        add.insert(key("id"), Value::Int(top_id));
        add.insert(key("data"), text(&stripped));
        add.insert(key("position"), Value::Int(-1));
    }

    let parent_label = get_tax_parent_label(reg, taxonomy);
    let mut dd_args = PhpArray::new();
    dd_args.insert(key("taxonomy"), text(taxonomy));
    dd_args.insert(key("hide_empty"), Value::Int(0));
    dd_args.insert(key("name"), text(&format!("new{taxonomy}_parent")));
    dd_args.insert(key("orderby"), text("name"));
    dd_args.insert(key("hierarchical"), Value::Int(1));
    dd_args.insert(
        key("show_option_none"),
        text(&format!("&mdash; {parent_label} &mdash;")),
    );
    let filtered_dd = apply_filters(
        ctx,
        "post_edit_category_parent_dropdown_args",
        Value::Array(dd_args),
        &[],
    );
    let supplemental_html = match wp_dropdown_categories(ctx, reg, &filtered_dd) {
        Ok((_, bytes)) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(_) => String::new(),
    };

    let mut supp = PhpArray::new();
    supp.insert(key("newcat_parent"), text(&supplemental_html));
    add.insert(key("supplemental"), Value::Array(supp));

    Value::Array(add)
}

/// `term_search_min_chars` filter in `wp_ajax_ajax_tag_search()`.
pub(crate) fn apply_term_search_min_chars(
    ctx: &mut Ctx,
    default_min: i64,
    taxonomy_object: Value,
    search: &str,
) -> i64 {
    apply_filters(
        ctx,
        "term_search_min_chars",
        Value::Int(default_min),
        &[taxonomy_object, text(search)],
    )
    .to_int()
}

/// `ajax_term_search_results` filter in `wp_ajax_ajax_tag_search()`.
pub(crate) fn apply_ajax_term_search_results(
    ctx: &mut Ctx,
    results: Value,
    taxonomy_object: Value,
    search: &str,
) -> Value {
    apply_filters(
        ctx,
        "ajax_term_search_results",
        results,
        &[taxonomy_object, text(search)],
    )
}

/// `quick_edit_show_taxonomy` filter in `wp_ajax_inline_save()`.
pub(crate) fn apply_quick_edit_show_taxonomy(
    ctx: &mut Ctx,
    show: bool,
    taxonomy: &str,
    post_type: &str,
) -> bool {
    apply_filters(
        ctx,
        "quick_edit_show_taxonomy",
        Value::Bool(show),
        &[text(taxonomy), text(post_type)],
    )
    .to_bool()
}

/// `ajax_query_attachments_args` filter in `wp_ajax_query_attachments()`.
pub(crate) fn apply_ajax_query_attachments_args(ctx: &mut Ctx, query: Value) -> Value {
    apply_filters(ctx, "ajax_query_attachments_args", query, &[])
}

/// `attachment_fields_to_save` filter in `wp_ajax_save_attachment_compat()`.
pub(crate) fn apply_attachment_fields_to_save(
    ctx: &mut Ctx,
    post: Value,
    attachment_data: Value,
) -> Value {
    apply_filters(ctx, "attachment_fields_to_save", post, &[attachment_data])
}

/// `media_send_to_editor` filter in `wp_ajax_send_attachment_to_editor()`.
pub(crate) fn apply_media_send_to_editor(
    ctx: &mut Ctx,
    html: &str,
    attachment_id: i64,
    attachment: Value,
) -> String {
    let v = apply_filters(
        ctx,
        "media_send_to_editor",
        text(html),
        &[Value::Int(attachment_id), attachment],
    );
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

/// `{$type}_send_to_editor_url` filter in `wp_ajax_send_link_to_editor()`.
pub(crate) fn apply_type_send_to_editor_url(
    ctx: &mut Ctx,
    media_type: &str,
    html: &str,
    src: &str,
    link_text: &str,
) -> String {
    let hook = format!("{media_type}_send_to_editor_url");
    let v = apply_filters(ctx, &hook, text(html), &[text(src), text(link_text)]);
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

/// `wp_ajax_crop_image_pre_save` action in `wp_ajax_crop_image()`.
pub(crate) fn do_wp_ajax_crop_image_pre_save(
    ctx: &mut Ctx,
    context: &str,
    attachment_id: i64,
    cropped: &str,
) {
    do_action(
        ctx,
        "wp_ajax_crop_image_pre_save",
        &[text(context), Value::Int(attachment_id), text(cropped)],
    );
}

/// `wp_create_file_in_uploads` filter in `wp_ajax_crop_image()`.
pub(crate) fn apply_wp_create_file_in_uploads(
    ctx: &mut Ctx,
    cropped: &str,
    attachment_id: i64,
) -> String {
    let v = apply_filters(
        ctx,
        "wp_create_file_in_uploads",
        text(cropped),
        &[Value::Int(attachment_id)],
    );
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

/// `wp_ajax_cropped_attachment_metadata` filter in `wp_ajax_crop_image()`.
pub(crate) fn apply_wp_ajax_cropped_attachment_metadata(ctx: &mut Ctx, metadata: Value) -> Value {
    apply_filters(ctx, "wp_ajax_cropped_attachment_metadata", metadata, &[])
}

/// `wp_ajax_cropped_attachment_id` filter in `wp_ajax_crop_image()`.
pub(crate) fn apply_wp_ajax_cropped_attachment_id(
    ctx: &mut Ctx,
    attachment_id: i64,
    context: &str,
) -> i64 {
    apply_filters(
        ctx,
        "wp_ajax_cropped_attachment_id",
        Value::Int(attachment_id),
        &[text(context)],
    )
    .to_int()
}
