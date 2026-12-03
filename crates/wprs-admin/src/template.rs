//! `wp-admin/includes/template.php` remaining local functions and hooks.
//!
//! Ported from pinned WordPress 7.1.4:
//! `_get_plugin_from_callback`, `compression_test`, `do_accordion_sections`,
//! `find_posts_div`, `get_inline_data`, `list_meta`, `meta_form`,
//! `parent_dropdown`, `touch_time`, plus hook dispatchers for
//! `add_inline_data`, `editable_slug`, `postmeta_form_keys`,
//! `postmeta_form_limit`, `display_post_states`, `post_states_html`,
//! `wp_comment_reply`, `admin_xml_ns`, `admin_enqueue_scripts`,
//! `admin_print_styles`, `admin_print_scripts`, `admin_head`,
//! `admin_footer`, `admin_print_footer_scripts`.

use crate::upgrade_helpers::UpgradeDbContext;
use wprs_hooks::{apply_filters, do_action};
use wprs_model::ModelError;
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn str_val(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn val_str(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn esc_html_basic(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
}

fn esc_attr_basic(s: &str) -> String {
    esc_html_basic(s)
}

fn esc_textarea_basic(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
}

fn normalize_path(path: &str) -> String {
    let replaced = path.replace('\\', "/");
    let mut out = String::with_capacity(replaced.len());
    let mut prev_slash = false;
    for ch in replaced.chars() {
        if ch == '/' {
            if !prev_slash {
                out.push('/');
            }
            prev_slash = true;
        } else {
            out.push(ch);
            prev_slash = false;
        }
    }
    out
}

fn get_submit_button_html(
    text: &str,
    type_str: &str,
    name: &str,
    wrap: bool,
    other_attributes: &[(&str, &str)],
) -> String {
    const SHORTHAND: &[&str] = &["primary", "small", "large", "compact"];
    let mut classes: Vec<String> = vec!["button".to_owned()];
    for t in type_str.split(' ') {
        if t.is_empty() || t == "secondary" || t == "button-secondary" {
            continue;
        }
        let mapped = if SHORTHAND.contains(&t) {
            format!("button-{t}")
        } else {
            t.to_owned()
        };
        if !classes.contains(&mapped) {
            classes.push(mapped);
        }
    }
    let class_str = classes.join(" ");
    let label = if text.is_empty() {
        "Save Changes"
    } else {
        text
    };

    let mut id = name.to_owned();
    let mut attrs = String::new();
    for &(k, v) in other_attributes {
        if k == "id" {
            id = v.to_owned();
        } else {
            attrs.push_str(k);
            attrs.push_str("=\"");
            attrs.push_str(&esc_attr_basic(v));
            attrs.push_str("\" ");
        }
    }

    let name_attr = if name.is_empty() {
        String::new()
    } else {
        format!(" name=\"{}\"", esc_attr_basic(name))
    };
    let id_attr = if id.is_empty() {
        String::new()
    } else {
        format!(" id=\"{}\"", esc_attr_basic(&id))
    };

    let button = format!(
        "<input type=\"submit\"{name_attr}{id_attr} class=\"{}\" value=\"{}\" {attrs} />",
        esc_attr_basic(&class_str),
        esc_attr_basic(label),
    );
    if wrap {
        format!("<p class=\"submit\">{button}</p>")
    } else {
        button
    }
}

fn wp_nonce_field_html(name: &str, nonce: &str) -> String {
    format!(
        "<input type=\"hidden\" id=\"{}\" name=\"{}\" value=\"{}\" />",
        esc_attr_basic(name),
        esc_attr_basic(name),
        esc_attr_basic(nonce),
    )
}

fn json_encode_hex_tag(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '<' => out.push_str("\\u003C"),
            '>' => out.push_str("\\u003E"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `wp-admin/includes/template.php::_get_plugin_from_callback()`.
///
/// Given a callback's defining file path (None for internal/unreflectable callables),
/// `WP_PLUGIN_DIR`, and the `get_plugins()` map, returns the matching plugin data
/// array or `Value::Null`.
pub fn get_plugin_from_callback(
    callback_file: Option<&str>,
    plugin_dir: &str,
    plugins: &PhpArray,
) -> Value {
    let Some(raw_file) = callback_file else {
        return Value::Null;
    };
    let filename = normalize_path(raw_file);
    let pdir = normalize_path(plugin_dir);
    if !filename.starts_with(&pdir) {
        return Value::Null;
    }
    let rel = filename.replacen(&pdir, "", 1);
    let prefix = if let Some(rest) = rel.strip_prefix('/') {
        if let Some(slash) = rest.find('/') {
            rest[..=slash].to_owned()
        } else {
            rel
        }
    } else {
        rel
    };

    for (k, plugin) in plugins.iter() {
        let name = match k {
            Key::Int(i) => i.to_string(),
            Key::String(b) => String::from_utf8_lossy(b).into_owned(),
        };
        if name.starts_with(&prefix) {
            return plugin.clone();
        }
    }
    Value::Null
}

/// `wp-admin/includes/template.php::compression_test()`.
pub fn compression_test(nonce: &str) -> String {
    let encoded = json_encode_hex_tag(nonce);
    format!(
        "\t<script>\n\
\tvar compressionNonce = {encoded};\n\
\tvar testCompression = {{\n\
\t\tget : function(test) {{\n\
\t\t\tvar x;\n\
\t\t\tif ( window.XMLHttpRequest ) {{\n\
\t\t\t\tx = new XMLHttpRequest();\n\
\t\t\t}} else {{\n\
\t\t\t\ttry{{x=new ActiveXObject('Msxml2.XMLHTTP');}}catch(e){{try{{x=new ActiveXObject('Microsoft.XMLHTTP');}}catch(e){{}};}}\n\
\t\t\t}}\n\
\n\
\t\t\tif (x) {{\n\
\t\t\t\tx.onreadystatechange = function() {{\n\
\t\t\t\t\tvar r, h;\n\
\t\t\t\t\tif ( x.readyState == 4 ) {{\n\
\t\t\t\t\t\tr = x.responseText.substr(0, 18);\n\
\t\t\t\t\t\th = x.getResponseHeader('Content-Encoding');\n\
\t\t\t\t\t\ttestCompression.check(r, h, test);\n\
\t\t\t\t\t}}\n\
\t\t\t\t}};\n\
\n\
\t\t\t\tx.open('GET', ajaxurl + '?action=wp-compression-test&test='+test+'&_ajax_nonce='+compressionNonce+'&'+(new Date()).getTime(), true);\n\
\t\t\t\tx.send('');\n\
\t\t\t}}\n\
\t\t}},\n\
\n\
\t\tcheck : function(r, h, test) {{\n\
\t\t\tif ( ! r && ! test )\n\
\t\t\t\tthis.get(1);\n\
\n\
\t\t\tif ( 1 == test ) {{\n\
\t\t\t\tif ( h && ( h.match(/deflate/i) || h.match(/gzip/i) ) )\n\
\t\t\t\t\tthis.get('no');\n\
\t\t\t\telse\n\
\t\t\t\t\tthis.get(2);\n\
\n\
\t\t\t\treturn;\n\
\t\t\t}}\n\
\n\
\t\t\tif ( 2 == test ) {{\n\
\t\t\t\tif ( '\"wpCompressionTest' === r )\n\
\t\t\t\t\tthis.get('yes');\n\
\t\t\t\telse\n\
\t\t\t\t\tthis.get('no');\n\
\t\t\t}}\n\
\t\t}}\n\
\t}};\n\
\ttestCompression.check();\n\
\t</script>\n\
\t"
    )
}

/// Accordion box entry for `do_accordion_sections()`.
#[derive(Clone, Debug)]
pub struct AccordionBox {
    pub id: String,
    pub title: String,
    pub priority: String,
    pub content: String,
}

/// `wp-admin/includes/template.php::do_accordion_sections()`.
pub fn do_accordion_sections(boxes: &[AccordionBox], hidden: &[String]) -> (String, usize) {
    let mut out = String::new();
    out.push_str("\t<div id=\"side-sortables\" class=\"accordion-container\">\n\t\t<ul class=\"outer-border\">\n\t");
    let mut count = 0usize;
    let mut first_open = false;

    for priority in ["high", "core", "default", "low"] {
        for b in boxes {
            if b.priority != priority || b.title.is_empty() {
                continue;
            }
            count += 1;
            let hidden_class = if hidden.iter().any(|h| h == &b.id) {
                "hide-if-js"
            } else {
                ""
            };
            let (open_class, aria_expanded) = if !first_open && hidden_class.is_empty() {
                first_open = true;
                ("open", "true")
            } else {
                ("", "false")
            };
            let id_attr = esc_attr_basic(&b.id);
            let title_html = esc_html_basic(&b.title);
            out.push_str(&format!(
                "\t\t\t\t\t<li class=\"control-section accordion-section {hidden_class} {open_class} {id_attr}\" id=\"{id_attr}\">\n\
\t\t\t\t\t\t<h3 class=\"accordion-section-title hndle\">\n\
\t\t\t\t\t\t\t<button type=\"button\" class=\"accordion-trigger\" aria-expanded=\"{aria_expanded}\" aria-controls=\"{id_attr}-content\">\n\
\t\t\t\t\t\t\t\t<span class=\"accordion-title\">\n\
\t\t\t\t\t\t\t\t\t{title_html}\t\t\t\t\t\t\t\t\t<span class=\"dashicons dashicons-arrow-down\" aria-hidden=\"true\"></span>\n\
\t\t\t\t\t\t\t\t</span>\n\
\t\t\t\t\t\t\t</button>\n\
\t\t\t\t\t\t</h3>\n\
\t\t\t\t\t\t<div class=\"accordion-section-content \" id=\"{id_attr}-content\">\n\
\t\t\t\t\t\t\t<div class=\"inside\">\n\
\t\t\t\t\t\t\t\t{}\t\t\t\t\t\t\t</div><!-- .inside -->\n\
\t\t\t\t\t\t</div><!-- .accordion-section-content -->\n\
\t\t\t\t\t</li><!-- .accordion-section -->\n\
\t\t\t\t\t",
                b.content
            ));
        }
    }

    out.push_str("\t\t</ul><!-- .outer-border -->\n\t</div><!-- .accordion-container -->\n\t");
    (out, count)
}

/// `wp-admin/includes/template.php::find_posts_div()`.
pub fn find_posts_div(found_action: &str, nonce: &str) -> String {
    let mut out = String::new();
    out.push_str("\t<div id=\"find-posts\" class=\"find-box\" style=\"display: none;\">\n");
    out.push_str("\t\t<div id=\"find-posts-head\" class=\"find-box-head\">\n");
    out.push_str("\t\t\tAttach to existing content\t\t\t<button type=\"button\" id=\"find-posts-close\"><span class=\"screen-reader-text\">\n");
    out.push_str("\t\t\t\tClose media attachment panel\t\t\t</span></button>\n");
    out.push_str("\t\t</div>\n");
    out.push_str("\t\t<div class=\"find-box-inside\">\n");
    out.push_str("\t\t\t<div class=\"find-box-search\">\n");
    out.push_str("\t\t\t\t");
    if !found_action.is_empty() {
        out.push_str(&format!(
            "\t\t\t\t\t<input type=\"hidden\" name=\"found_action\" value=\"{}\" />\n\t\t\t\t",
            esc_attr_basic(found_action)
        ));
    }
    out.push_str(
        "\t\t\t\t<input type=\"hidden\" name=\"affected\" id=\"affected\" value=\"\" />\n",
    );
    out.push_str("\t\t\t\t");
    out.push_str(&wp_nonce_field_html("_ajax_nonce", nonce));
    out.push_str("\t\t\t\t<label class=\"screen-reader-text\" for=\"find-posts-input\">\n");
    out.push_str("\t\t\t\t\tSearch\t\t\t\t</label>\n");
    out.push_str(
        "\t\t\t\t<input type=\"text\" id=\"find-posts-input\" name=\"ps\" value=\"\" />\n",
    );
    out.push_str("\t\t\t\t<span class=\"spinner\"></span>\n");
    out.push_str("\t\t\t\t<input type=\"button\" id=\"find-posts-search\" value=\"Search\" class=\"button\" />\n");
    out.push_str("\t\t\t\t<div class=\"clear\"></div>\n");
    out.push_str("\t\t\t</div>\n");
    out.push_str("\t\t\t<div id=\"find-posts-response\"></div>\n");
    out.push_str("\t\t</div>\n");
    out.push_str("\t\t<div class=\"find-box-buttons\">\n");
    out.push_str("\t\t\t");
    out.push_str(&get_submit_button_html(
        "Select",
        "primary alignright",
        "find-posts-submit",
        false,
        &[],
    ));
    out.push_str("\t\t\t<div class=\"clear\"></div>\n");
    out.push_str("\t\t</div>\n");
    out.push_str("\t</div>\n\t");
    out
}

/// Taxonomy data for `get_inline_data()`.
#[derive(Clone, Debug)]
pub struct InlineTaxonomy {
    pub name: String,
    pub hierarchical: bool,
    pub show_in_quick_edit: bool,
    pub term_ids: Vec<i64>,
    pub terms_to_edit: String,
}

/// Post snapshot for `get_inline_data()`.
#[derive(Clone, Debug)]
pub struct InlinePostData {
    pub id: i64,
    pub post_type: String,
    pub post_title: String,
    pub post_name: String,
    pub post_author: String,
    pub comment_status: String,
    pub ping_status: String,
    pub post_status: String,
    pub post_date: String,
    pub post_password: String,
    pub post_parent: i64,
    pub page_template: String,
    pub menu_order: i64,
    pub hierarchical: bool,
    pub supports_page_attributes: bool,
    pub supports_post_formats: bool,
    pub is_sticky: bool,
    pub post_format: String,
    pub taxonomies: Vec<InlineTaxonomy>,
}

fn mysql_date_parts(mysql_date: &str) -> (&str, &str, &str, &str, &str, &str) {
    // Expected format: "YYYY-MM-DD HH:MM:SS"
    let b = mysql_date.as_bytes();
    if b.len() >= 19 {
        (
            &mysql_date[0..4],
            &mysql_date[5..7],
            &mysql_date[8..10],
            &mysql_date[11..13],
            &mysql_date[14..16],
            &mysql_date[17..19],
        )
    } else {
        ("0000", "00", "00", "00", "00", "00")
    }
}

/// `wp-admin/includes/template.php::get_inline_data()`.
///
/// Dispatches `editable_slug` filter and `add_inline_data` action.
pub fn get_inline_data<C: UpgradeDbContext>(
    ctx: &mut C,
    post: &InlinePostData,
    can_edit: bool,
    post_val: &Value,
    post_type_val: &Value,
) -> String {
    if !can_edit {
        return String::new();
    }

    let title = esc_textarea_basic(post.post_title.trim());
    let editable_slug = val_str(&apply_filters(
        ctx,
        "editable_slug",
        str_val(&post.post_name),
        std::slice::from_ref(post_val),
    ));
    let (aa, mm, jj, hh, mn, ss) = mysql_date_parts(&post.post_date);

    let mut out = format!(
        "\n<div class=\"hidden\" id=\"inline_{}\">\n\
\t<div class=\"post_title\">{title}</div>\n\
\t<div class=\"post_name\">{editable_slug}</div>\n\
\t<div class=\"post_author\">{}</div>\n\
\t<div class=\"comment_status\">{}</div>\n\
\t<div class=\"ping_status\">{}</div>\n\
\t<div class=\"_status\">{}</div>\n\
\t<div class=\"jj\">{jj}</div>\n\
\t<div class=\"mm\">{mm}</div>\n\
\t<div class=\"aa\">{aa}</div>\n\
\t<div class=\"hh\">{hh}</div>\n\
\t<div class=\"mn\">{mn}</div>\n\
\t<div class=\"ss\">{ss}</div>\n\
\t<div class=\"post_password\">{}</div>",
        post.id,
        post.post_author,
        esc_html_basic(&post.comment_status),
        esc_html_basic(&post.ping_status),
        esc_html_basic(&post.post_status),
        esc_html_basic(&post.post_password),
    );

    if post.hierarchical {
        out.push_str(&format!(
            "<div class=\"post_parent\">{}</div>",
            post.post_parent
        ));
    }

    let tpl = if post.page_template.is_empty() {
        "default".to_owned()
    } else {
        esc_html_basic(&post.page_template)
    };
    out.push_str(&format!("<div class=\"page_template\">{tpl}</div>"));

    if post.supports_page_attributes {
        out.push_str(&format!(
            "<div class=\"menu_order\">{}</div>",
            post.menu_order
        ));
    }

    for tax in &post.taxonomies {
        if !tax.show_in_quick_edit {
            continue;
        }
        if tax.hierarchical {
            let ids: Vec<String> = tax.term_ids.iter().map(ToString::to_string).collect();
            out.push_str(&format!(
                "<div class=\"post_category\" id=\"{}_{}\">{}</div>",
                tax.name,
                post.id,
                ids.join(","),
            ));
        } else {
            let spaced = tax.terms_to_edit.replace(',', ", ");
            out.push_str(&format!(
                "<div class=\"tags_input\" id=\"{}_{}\">{}</div>",
                tax.name,
                post.id,
                esc_html_basic(&spaced),
            ));
        }
    }

    if !post.hierarchical {
        let sticky = if post.is_sticky { "sticky" } else { "" };
        out.push_str(&format!("<div class=\"sticky\">{sticky}</div>"));
    }

    if post.supports_post_formats {
        out.push_str(&format!(
            "<div class=\"post_format\">{}</div>",
            esc_html_basic(&post.post_format)
        ));
    }

    do_action(
        ctx,
        "add_inline_data",
        &[post_val.clone(), post_type_val.clone()],
    );

    out.push_str("</div>");
    out
}

/// Single postmeta entry for `list_meta()`.
#[derive(Clone, Debug)]
pub struct MetaRowInput {
    pub meta_id: i64,
    pub meta_key: String,
    pub meta_value: String,
    pub delete_nonce: String,
}

fn is_protected_meta_key(meta_key: &str) -> bool {
    meta_key.starts_with('_')
}

fn is_serialized_php(data: &str) -> bool {
    let data = data.trim();
    if data == "N;" {
        return true;
    }
    if data.len() < 4 || data.as_bytes()[1] != b':' {
        return false;
    }
    let lastc = data.as_bytes()[data.len() - 1];
    if lastc != b';' && lastc != b'}' {
        return false;
    }
    let token = data.as_bytes()[0];
    match token {
        b's' => data.as_bytes().get(data.len() - 2) == Some(&b'"'),
        b'a' | b'O' | b'E' => true,
        b'b' | b'i' | b'd' => lastc == b';',
        _ => false,
    }
}

fn unserialize_php_string(data: &str) -> Option<String> {
    let data = data.trim();
    if !data.starts_with("s:") || !data.ends_with("\";") {
        return None;
    }
    let rest = &data[2..];
    let colon = rest.find(':')?;
    let len: usize = rest[..colon].parse().ok()?;
    let quoted = &rest[colon + 1..];
    if !quoted.starts_with('"') || !quoted.ends_with("\";") {
        return None;
    }
    let inner = &quoted[1..quoted.len() - 2];
    if inner.len() == len {
        Some(inner.to_owned())
    } else {
        None
    }
}

/// `wp-admin/includes/template.php::list_meta()`.
pub fn list_meta(meta: &[MetaRowInput], update_nonce: &str, change_nonce: &str) -> String {
    if meta.is_empty() {
        return "\n<table id=\"list-table\" style=\"display: none;\">\n\
\t<thead>\n\
\t<tr>\n\
\t\t<th class=\"left\">Name</th>\n\
\t\t<th>Value</th>\n\
\t</tr>\n\
\t</thead>\n\
\t<tbody id=\"the-list\" data-wp-lists=\"list:meta\">\n\
\t<tr><td></td></tr>\n\
\t</tbody>\n\
</table>"
            .to_owned();
    }

    let mut out = String::new();
    out.push_str(
        "<table id=\"list-table\">\n\
\t<thead>\n\
\t<tr>\n\
\t\t<th class=\"left\">Name</th>\n\
\t\t<th>Value</th>\n\
\t</tr>\n\
\t</thead>\n\
\t<tbody id='the-list' data-wp-lists='list:meta'>\n\
\t",
    );

    let mut count = 0i64;
    for entry in meta {
        if is_protected_meta_key(&entry.meta_key) {
            continue;
        }
        count += 1;
        let display_val = if is_serialized_php(&entry.meta_value) {
            if let Some(s) = unserialize_php_string(&entry.meta_value) {
                s
            } else {
                count -= 1;
                continue;
            }
        } else {
            entry.meta_value.clone()
        };
        let _ = count;
        let mk = esc_attr_basic(&entry.meta_key);
        let mv = esc_textarea_basic(&display_val);
        let mid = entry.meta_id;
        let del_attr = format!(
            "delete:the-list:meta-{mid}::_ajax_nonce={}",
            entry.delete_nonce
        );
        let upd_attr = format!("add:the-list:meta-{mid}::_ajax_nonce-add-meta={update_nonce}");

        out.push_str(&format!("\n\t<tr id='meta-{mid}'>"));
        out.push_str(&format!(
            "\n\t\t<td class='left'><label class='screen-reader-text' for='meta-{mid}-key'>Key</label><input name='meta[{mid}][key]' id='meta-{mid}-key' type='text' size='20' value='{mk}' />"
        ));
        out.push_str("\n\t\t<div class='submit'>");
        out.push_str(&get_submit_button_html(
            "Delete",
            "deletemeta small",
            &format!("deletemeta[{mid}]"),
            false,
            &[("data-wp-lists", &del_attr)],
        ));
        out.push_str("\n\t\t");
        out.push_str(&get_submit_button_html(
            "Update",
            "updatemeta small",
            &format!("meta-{mid}-submit"),
            false,
            &[("data-wp-lists", &upd_attr)],
        ));
        out.push_str("</div>");
        out.push_str(&wp_nonce_field_html("_ajax_nonce", change_nonce));
        out.push_str("</td>");
        out.push_str(&format!(
            "\n\t\t<td><label class='screen-reader-text' for='meta-{mid}-value'>Value</label><textarea name='meta[{mid}][value]' id='meta-{mid}-value' rows='2' cols='30'>{mv}</textarea></td>\n\t</tr>"
        ));
    }

    out.push_str("\t</tbody>\n</table>\n\t");
    out
}

/// Natural case-insensitive comparison matching PHP `natcasesort`.
fn natcasecmp(a: &str, b: &str) -> std::cmp::Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let (mut ia, mut ib) = (0usize, 0usize);
    while ia < ab.len() && ib < bb.len() {
        if ab[ia].is_ascii_digit() && bb[ib].is_ascii_digit() {
            // Skip leading zeros for numeric comparison
            let sa = ia;
            let sb = ib;
            while ia < ab.len() && ab[ia] == b'0' {
                ia += 1;
            }
            while ib < bb.len() && bb[ib] == b'0' {
                ib += 1;
            }
            let za = ia;
            let zb = ib;
            while ia < ab.len() && ab[ia].is_ascii_digit() {
                ia += 1;
            }
            while ib < bb.len() && bb[ib].is_ascii_digit() {
                ib += 1;
            }
            let da = &ab[za..ia];
            let db = &bb[zb..ib];
            let ord = da.len().cmp(&db.len()).then_with(|| da.cmp(db));
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
            let lead_ord = (ia - sa).cmp(&(ib - sb));
            if lead_ord != std::cmp::Ordering::Equal {
                return lead_ord;
            }
        } else {
            let ca = ab[ia].to_ascii_lowercase();
            let cb = bb[ib].to_ascii_lowercase();
            if ca != cb {
                return ca.cmp(&cb);
            }
            ia += 1;
            ib += 1;
        }
    }
    ab.len().cmp(&bb.len())
}

/// `wp-admin/includes/template.php::meta_form()`.
///
/// Dispatches `postmeta_form_keys` and `postmeta_form_limit` filters.
pub fn meta_form<C: UpgradeDbContext>(
    ctx: &mut C,
    post_val: &Value,
    can_add_meta: bool,
    add_meta_nonce: &str,
) -> Result<String, ModelError> {
    let filtered = apply_filters(
        ctx,
        "postmeta_form_keys",
        Value::Null,
        std::slice::from_ref(post_val),
    );
    let mut keys: Vec<String> = if matches!(filtered, Value::Null) {
        let limit = apply_filters(ctx, "postmeta_form_limit", Value::Int(30), &[])
            .to_int()
            .max(0);
        let postmeta = ctx.upgrade_table("postmeta")?;
        let rows = ctx.upgrade_query_rows(&format!(
            "SELECT DISTINCT meta_key FROM {postmeta} \
             WHERE meta_key NOT BETWEEN '_' AND '_z' \
             HAVING meta_key NOT LIKE '\\_%' \
             ORDER BY meta_key LIMIT {limit}"
        ))?;
        rows.into_iter()
            .filter_map(|r| {
                r.first()
                    .and_then(|(_, v)| v.as_deref())
                    .map(|b| String::from_utf8_lossy(b).into_owned())
            })
            .collect()
    } else if let Value::Array(arr) = filtered {
        arr.iter().map(|(_, v)| val_str(v)).collect()
    } else {
        Vec::new()
    };

    if !keys.is_empty() {
        keys.sort_by(|a, b| natcasecmp(a, b));
    }

    let mut out = String::new();
    out.push_str(
        "<p><strong>Add Custom Field:</strong></p>\n\
<table id=\"newmeta\">\n\
<thead>\n\
<tr>\n\
<th class=\"left\"><label for=\"metakeyselect\">Name</label></th>\n\
<th><label for=\"metavalue\">Value</label></th>\n\
</tr>\n\
</thead>\n\
\n\
<tbody>\n\
<tr>\n\
<td id=\"newmetaleft\" class=\"left\">\n\
\t",
    );

    if !keys.is_empty() {
        out.push_str("<select id=\"metakeyselect\" name=\"metakeyselect\">\n<option value=\"#NONE#\">&mdash; Select &mdash;</option>\n\t\t");
        for k in &keys {
            if is_protected_meta_key(k) || !can_add_meta {
                continue;
            }
            out.push_str(&format!(
                "\n<option value='{}'>{}</option>",
                esc_attr_basic(k),
                esc_html_basic(k)
            ));
        }
        out.push_str(
            "</select>\n\
<input class=\"hidden\" type=\"text\" id=\"metakeyinput\" name=\"metakeyinput\" value=\"\" aria-label=\"New custom field name\" />\n\
<button type=\"button\" id=\"newmeta-button\" class=\"button button-small hide-if-no-js\" onclick=\"jQuery('#metakeyinput, #metakeyselect, #enternew, #cancelnew').toggleClass('hidden');jQuery('#metakeyinput, #metakeyselect').filter(':visible').trigger('focus');\">\n\
<span id=\"enternew\">Enter new</span>\n\
<span id=\"cancelnew\" class=\"hidden\">Cancel</span></button>\n",
        );
    } else {
        out.push_str(
            "<input type=\"text\" id=\"metakeyinput\" name=\"metakeyinput\" value=\"\" />\n",
        );
    }

    out.push_str("</td>\n<td><textarea id=\"metavalue\" name=\"metavalue\" rows=\"2\" cols=\"25\"></textarea>\n\t");
    out.push_str(&wp_nonce_field_html("_ajax_nonce-add-meta", add_meta_nonce));
    out.push_str("</td>\n</tr>\n</tbody>\n</table>\n<div class=\"submit add-custom-field\">\n\t");
    out.push_str(&get_submit_button_html(
        "Add Custom Field",
        "",
        "addmeta",
        false,
        &[
            ("id", "newmeta-submit"),
            ("data-wp-lists", "add:the-list:newmeta"),
        ],
    ));
    out.push_str("</div>\n\t");

    Ok(out)
}

/// `wp-admin/includes/template.php::parent_dropdown()`.
///
/// Returns `(html, true)` if any child pages were found at this level, else `("", false)`.
pub fn parent_dropdown<C: UpgradeDbContext>(
    ctx: &mut C,
    default_page: i64,
    parent_page: i64,
    level: usize,
    exclude_post_id: Option<i64>,
) -> Result<(String, bool), ModelError> {
    let posts = ctx.upgrade_table("posts")?;
    let rows = ctx.upgrade_query_rows(&format!(
        "SELECT ID, post_parent, post_title FROM {posts} \
         WHERE post_parent = {parent_page} AND post_type = 'page' ORDER BY menu_order"
    ))?;

    if rows.is_empty() {
        return Ok((String::new(), false));
    }

    let mut out = String::new();
    for r in rows {
        let id: i64 = r
            .first()
            .and_then(|(_, v)| v.as_deref())
            .and_then(|b| std::str::from_utf8(b).ok())
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let title = r
            .get(2)
            .and_then(|(_, v)| v.as_deref())
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default();

        if let Some(ex) = exclude_post_id
            && ex > 0
            && id == ex
        {
            continue;
        }

        let pad = "&nbsp;".repeat(level * 3);
        let selected = if default_page == id {
            " selected='selected'"
        } else {
            ""
        };
        out.push_str(&format!(
            "\n\t<option class='level-{level}' value='{id}' {selected}>{pad} {}</option>",
            esc_html_basic(&title)
        ));
        let (sub_html, _) = parent_dropdown(ctx, default_page, id, level + 1, None)?;
        out.push_str(&sub_html);
    }

    Ok((out, true))
}

/// `wp-admin/includes/template.php::touch_time()`.
#[allow(clippy::too_many_arguments)]
pub fn touch_time(
    edit_in: bool,
    for_post: bool,
    post_status: &str,
    post_date_gmt: &str,
    target_date: &str,
    current_date: &str,
    tab_index: i64,
    multi: bool,
) -> String {
    let edit = if for_post {
        !((post_status == "draft" || post_status == "pending")
            && (post_date_gmt.is_empty() || post_date_gmt == "0000-00-00 00:00:00"))
    } else {
        edit_in
    };

    let tab_attr = if tab_index > 0 {
        format!(" tabindex=\"{tab_index}\"")
    } else {
        String::new()
    };

    let (t_aa, t_mm, t_jj, t_hh, t_mn, t_ss) = mysql_date_parts(target_date);
    let (c_aa, c_mm, c_jj, c_hh, c_mn, c_ss) = mysql_date_parts(current_date);

    let (jj, mm, aa, hh, mn, ss) = if edit {
        (t_jj, t_mm, t_aa, t_hh, t_mn, t_ss)
    } else {
        (c_jj, c_mm, c_aa, c_hh, c_mn, c_ss)
    };

    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let id_mm = if multi { "" } else { "id=\"mm\" " };
    let mut month = format!(
        "<label><span class=\"screen-reader-text\">Month</span><select class=\"form-required\" {id_mm}name=\"mm\"{tab_attr}>\n"
    );
    for (idx, mtext) in MONTHS.iter().enumerate() {
        let monthnum = format!("{:02}", idx + 1);
        let sel = if monthnum == mm {
            " selected='selected'"
        } else {
            ""
        };
        month.push_str(&format!(
            "\t\t\t<option value=\"{monthnum}\" data-text=\"{mtext}\" {sel}>{monthnum}-{mtext}</option>\n"
        ));
    }
    month.push_str("</select></label>");

    let id_jj = if multi { "" } else { "id=\"jj\" " };
    let id_aa = if multi { "" } else { "id=\"aa\" " };
    let id_hh = if multi { "" } else { "id=\"hh\" " };
    let id_mn = if multi { "" } else { "id=\"mn\" " };

    let day = format!(
        "<label><span class=\"screen-reader-text\">Day</span><input type=\"text\" {id_jj}name=\"jj\" value=\"{jj}\" size=\"2\" maxlength=\"2\"{tab_attr} autocomplete=\"off\" class=\"form-required\" inputmode=\"numeric\" /></label>"
    );
    let year = format!(
        "<label><span class=\"screen-reader-text\">Year</span><input type=\"text\" {id_aa}name=\"aa\" value=\"{aa}\" size=\"4\" maxlength=\"4\"{tab_attr} autocomplete=\"off\" class=\"form-required\" inputmode=\"numeric\" /></label>"
    );
    let hour = format!(
        "<label><span class=\"screen-reader-text\">Hour</span><input type=\"text\" {id_hh}name=\"hh\" value=\"{hh}\" size=\"2\" maxlength=\"2\"{tab_attr} autocomplete=\"off\" class=\"form-required\" inputmode=\"numeric\" /></label>"
    );
    let minute = format!(
        "<label><span class=\"screen-reader-text\">Minute</span><input type=\"text\" {id_mn}name=\"mn\" value=\"{mn}\" size=\"2\" maxlength=\"2\"{tab_attr} autocomplete=\"off\" class=\"form-required\" inputmode=\"numeric\" /></label>"
    );

    let mut out = format!(
        "<div class=\"timestamp-wrap\">{month} {day}, {year} at {hour}:{minute}</div><input type=\"hidden\" id=\"ss\" name=\"ss\" value=\"{ss}\" />"
    );
    if multi {
        return out;
    }

    out.push_str("\n\n");
    for (unit_name, val, cur) in [
        ("mm", mm, c_mm),
        ("jj", jj, c_jj),
        ("aa", aa, c_aa),
        ("hh", hh, c_hh),
        ("mn", mn, c_mn),
    ] {
        out.push_str(&format!(
            "<input type=\"hidden\" id=\"hidden_{unit_name}\" name=\"hidden_{unit_name}\" value=\"{val}\" />\n"
        ));
        out.push_str(&format!(
            "<input type=\"hidden\" id=\"cur_{unit_name}\" name=\"cur_{unit_name}\" value=\"{cur}\" />\n"
        ));
    }

    out.push_str(
        "\n<p>\n\
<a href=\"#edit_timestamp\" class=\"save-timestamp hide-if-no-js button\">OK</a>\n\
<a href=\"#edit_timestamp\" class=\"cancel-timestamp hide-if-no-js button-cancel\">Cancel</a>\n\
</p>\n\t",
    );
    out
}

/// `wp-admin/includes/template.php::get_post_states()` with `display_post_states` filter.
#[allow(clippy::too_many_arguments)]
pub fn get_post_states_filtered<C: UpgradeDbContext>(
    ctx: &mut C,
    post_id: i64,
    post_status: &str,
    post_password: &str,
    request_post_status: &str,
    is_sticky: bool,
    has_changeset_uuid: bool,
    post_val: &Value,
) -> Result<PhpArray, ModelError> {
    let mut states = PhpArray::new();
    if !post_password.is_empty() {
        states.insert(key("protected"), str_val("Password protected"));
    }
    if post_status == "private" && request_post_status != "private" {
        states.insert(key("private"), str_val("Private"));
    }
    if post_status == "draft" {
        if has_changeset_uuid {
            states.insert(Key::Int(0), str_val("Customization Draft"));
        } else if request_post_status != "draft" {
            states.insert(key("draft"), str_val("Draft"));
        }
    } else if post_status == "trash" && has_changeset_uuid {
        states.insert(Key::Int(0), str_val("Customization Draft"));
    }
    if post_status == "pending" && request_post_status != "pending" {
        states.insert(key("pending"), str_val("Pending"));
    }
    if is_sticky {
        states.insert(key("sticky"), str_val("Sticky"));
    }
    if post_status == "future" {
        states.insert(key("scheduled"), str_val("Scheduled"));
    }
    let show_on_front = val_str(&wprs_options::get(ctx, "show_on_front", None)?);
    if show_on_front == "page" {
        let pof = wprs_options::get(ctx, "page_on_front", None)?.to_int();
        if pof == post_id {
            states.insert(key("page_on_front"), str_val("Front Page"));
        }
        let pfp = wprs_options::get(ctx, "page_for_posts", None)?.to_int();
        if pfp == post_id {
            states.insert(key("page_for_posts"), str_val("Posts Page"));
        }
    }
    let privacy_page = wprs_options::get(ctx, "wp_page_for_privacy_policy", None)?.to_int();
    if privacy_page == post_id {
        states.insert(
            key("page_for_privacy_policy"),
            str_val("Privacy Policy Page"),
        );
    }

    let filtered = apply_filters(
        ctx,
        "display_post_states",
        Value::Array(states),
        std::slice::from_ref(post_val),
    );
    Ok(match filtered {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    })
}

/// `wp-admin/includes/template.php::_post_states()` with `post_states_html` filter.
pub fn post_states_html_filtered<C: UpgradeDbContext>(
    ctx: &mut C,
    post_states: &PhpArray,
    post_val: &Value,
) -> String {
    let mut html = String::new();
    let count = post_states.iter().count();
    if count > 0 {
        html.push_str(" &mdash; ");
        for (i, (_, state)) in post_states.iter().enumerate() {
            let suffix = if i + 1 < count { ", " } else { "" };
            html.push_str(&format!(
                "<span class='post-state'>{}{suffix}</span>",
                val_str(state)
            ));
        }
    }
    val_str(&apply_filters(
        ctx,
        "post_states_html",
        str_val(&html),
        &[Value::Array(post_states.clone()), post_val.clone()],
    ))
}

/// `wp-admin/includes/template.php::wp_comment_reply()` filter short-circuit.
pub fn wp_comment_reply_filter<C: UpgradeDbContext>(
    ctx: &mut C,
    position: i64,
    checkbox: bool,
    mode: &str,
) -> String {
    let mut args = PhpArray::new();
    args.insert(key("position"), Value::Int(position));
    args.insert(key("checkbox"), Value::Bool(checkbox));
    args.insert(key("mode"), str_val(mode));
    val_str(&apply_filters(
        ctx,
        "wp_comment_reply",
        str_val(""),
        &[Value::Array(args)],
    ))
}

/// `wp-admin/includes/template.php::_wp_admin_html_begin()` `admin_xml_ns` hook dispatch.
pub fn dispatch_admin_xml_ns<C: UpgradeDbContext>(ctx: &mut C) {
    do_action(ctx, "admin_xml_ns", &[]);
}

/// `wp-admin/includes/template.php::iframe_header()` hook sequence.
pub fn dispatch_iframe_header_hooks<C: UpgradeDbContext>(ctx: &mut C, hook_suffix: &str) {
    do_action(ctx, "admin_enqueue_scripts", &[str_val(hook_suffix)]);
    do_action(ctx, &format!("admin_print_styles-{hook_suffix}"), &[]);
    do_action(ctx, "admin_print_styles", &[]);
    do_action(ctx, &format!("admin_print_scripts-{hook_suffix}"), &[]);
    do_action(ctx, "admin_print_scripts", &[]);
    do_action(ctx, &format!("admin_head-{hook_suffix}"), &[]);
    do_action(ctx, "admin_head", &[]);
}

/// `wp-admin/includes/template.php::iframe_footer()` hook sequence.
pub fn dispatch_iframe_footer_hooks<C: UpgradeDbContext>(ctx: &mut C, hook_suffix: &str) {
    do_action(ctx, "admin_footer", &[str_val(hook_suffix)]);
    do_action(
        ctx,
        &format!("admin_print_footer_scripts-{hook_suffix}"),
        &[],
    );
    do_action(ctx, "admin_print_footer_scripts", &[]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_plugin_from_callback_matches_dir_prefix() {
        let mut plugins = PhpArray::new();
        let mut ak = PhpArray::new();
        ak.insert(key("Name"), str_val("Akismet"));
        plugins.insert(key("akismet/akismet.php"), Value::Array(ak));

        let res = get_plugin_from_callback(
            Some("/var/www/wp-content/plugins/akismet/class.akismet.php"),
            "/var/www/wp-content/plugins",
            &plugins,
        );
        assert!(matches!(res, Value::Array(_)));
        let none = get_plugin_from_callback(
            Some("/var/www/wp-includes/post.php"),
            "/var/www/wp-content/plugins",
            &plugins,
        );
        assert!(matches!(none, Value::Null));
    }

    #[test]
    fn natcasecmp_orders_numbers_naturally() {
        let mut v = vec!["item10", "item2", "Item1", "item20"];
        v.sort_by(|a, b| natcasecmp(a, b));
        assert_eq!(v, vec!["Item1", "item2", "item10", "item20"]);
    }
}
