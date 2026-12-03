//! WP_Widget::form() of the core widget classes whose forms are plain
//! fields: search, meta, calendar, archives, categories, recent-posts,
//! recent-comments, pages and custom_html. Other classes refuse.
use crate::{ThemeContext, ThemeError};
use wprs_php::{Key, PhpArray, Value};

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

/// `(string) $value` for the scalar values a widget instance holds.
fn string_of(value: Option<&Value>) -> Result<Vec<u8>, ThemeError> {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => Ok(Vec::new()),
        Some(Value::Bool(true)) => Ok(b"1".to_vec()),
        Some(Value::Int(n)) => Ok(n.to_string().into_bytes()),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(_) => unsupported("a non-scalar widget instance value in a widget form"),
    }
}

/// The ids and names `WP_Widget::get_field_id()` and `get_field_name()` give.
struct Fields<'a> {
    base: &'a str,
    number: i64,
}

impl Fields<'_> {
    fn id(&self, field: &str) -> String {
        format!("widget-{}-{}-{field}", self.base, self.number)
    }

    fn name(&self, field: &str) -> String {
        format!("widget-{}[{}][{field}]", self.base, self.number)
    }
}

/// `checked( $value )`: the string comparison with `true`.
fn checked(value: &[u8]) -> &'static str {
    if value == b"1" {
        " checked='checked'"
    } else {
        ""
    }
}

/// `selected( $value, $option )`.
fn selected(value: &[u8], option: &str) -> &'static str {
    if value == option.as_bytes() {
        " selected='selected'"
    } else {
        ""
    }
}

fn attr<C: ThemeContext>(ctx: &mut C, value: &[u8]) -> Result<String, ThemeError> {
    Ok(String::from_utf8_lossy(&super::general::esc_attr(ctx, value)?).into_owned())
}

/// `esc_textarea()`: `htmlspecialchars( ENT_QUOTES )`.
fn esc_textarea(value: &[u8]) -> String {
    let mut out = String::new();
    for c in String::from_utf8_lossy(value).chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#039;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
    out
}

/// The `Title:` paragraph every plain form starts with.
fn title_field<C: ThemeContext>(
    ctx: &mut C,
    fields: &Fields,
    title: &[u8],
) -> Result<String, ThemeError> {
    let id = fields.id("title");
    let name = fields.name("title");
    let value = attr(ctx, title)?;
    Ok(format!(
        "\t\t<p>\n\t\t\t<label for=\"{id}\">Title:</label>\n\t\t\t<input class=\"widefat\" id=\"{id}\" name=\"{name}\" type=\"text\" value=\"{value}\" />\n\t\t</p>\n"
    ))
}

/// `isset( $instance[ $name ] ) ? (bool) $instance[ $name ] : false`.
fn flag(instance: &PhpArray, name: &str) -> &'static [u8] {
    match instance.get(&key(name)) {
        Some(value) if value.to_bool() => b"1",
        _ => b"",
    }
}

/// `isset( $instance['number'] ) ? absint( $instance['number'] ) : 5`.
fn number_of(instance: &PhpArray) -> Result<String, ThemeError> {
    match instance.get(&key("number")) {
        None | Some(Value::Null) => Ok("5".into()),
        Some(value @ (Value::Int(_) | Value::String(_) | Value::Bool(_))) => {
            match wprs_php::functions::absint(value) {
                Value::Int(n) => Ok(n.to_string()),
                _ => unsupported("an out of range widget number"),
            }
        }
        Some(_) => unsupported("a non-scalar widget number"),
    }
}

/// PHP `trim()` with its default character list.
fn php_trim(value: &[u8]) -> &[u8] {
    let is_space = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
    let start = value
        .iter()
        .position(|b| !is_space(b))
        .unwrap_or(value.len());
    let end = value
        .iter()
        .rposition(|b| !is_space(b))
        .map_or(start, |i| i + 1);
    &value[start..end]
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// WP_Widget_Text::is_legacy_instance() for an instance with `text` set.
/// The DOMDocument inspection of markup is not ported: text with a `<`
/// that no earlier rule decided refuses.
fn text_is_legacy(instance: &PhpArray, text: &[u8]) -> Result<bool, ThemeError> {
    if let Some(visual) = instance
        .get(&key("visual"))
        .filter(|v| !matches!(v, Value::Null))
    {
        return Ok(!visual.to_bool());
    }
    if matches!(instance.get(&key("filter")), Some(Value::String(f)) if f == b"content") {
        return Ok(false);
    }
    if text.is_empty() || text == b"0" {
        return Ok(false);
    }
    let wpautop = flag(instance, "filter") == b"1";
    if !wpautop && php_trim(text).contains(&b'\n') {
        return Ok(true);
    }
    if contains(text, b"<!--") {
        return Ok(true);
    }
    if !text.contains(&b'<') {
        return Ok(false);
    }
    unsupported("DOM inspection of a text widget with markup")
}

/// WP_Widget_Text::form().
fn text_form<C: ThemeContext>(
    ctx: &mut C,
    fields: &Fields,
    instance: &PhpArray,
    title: &[u8],
    out: &mut String,
) -> Result<(), ThemeError> {
    let text = string_of(instance.get(&key("text")))?;
    let (id_t, name_t) = (fields.id("title"), fields.name("title"));
    let (id_x, name_x) = (fields.id("text"), fields.name("text"));
    let (id_f, name_f) = (fields.id("filter"), fields.name("filter"));
    let (id_v, name_v) = (fields.id("visual"), fields.name("visual"));
    let title_value = attr(ctx, title)?;
    out.push_str("\t\t");
    if !text_is_legacy(instance, &text)? {
        crate::comments::require_unhooked(
            ctx,
            &[
                "user_can_richedit",
                "the_editor_content",
                "format_for_editor",
            ],
        )?;
        let text = if ctx.theme_user_can_richedit()? {
            format_for_editor(&text)
        } else {
            text
        };
        // preg_replace( '#</textarea#i', '&lt;/textarea', $text ).
        let mut escaped = Vec::new();
        let mut i = 0;
        while i < text.len() {
            if text[i..].len() >= 10 && text[i..i + 10].eq_ignore_ascii_case(b"</textarea") {
                escaped.extend_from_slice(b"&lt;/textarea");
                i += 10;
            } else {
                escaped.push(text[i]);
                i += 1;
            }
        }
        let escaped = String::from_utf8_lossy(&escaped).into_owned();
        out.push_str(&format!(
            "\t\t\t\t\t<input id=\"{id_t}\" name=\"{name_t}\" class=\"title sync-input\" type=\"hidden\" value=\"{title_value}\">\n\t\t\t<textarea id=\"{id_x}\" name=\"{name_x}\" class=\"text sync-input\" hidden>{escaped}</textarea>\n\t\t\t<input id=\"{id_f}\" name=\"{name_f}\" class=\"filter sync-input\" type=\"hidden\" value=\"on\">\n\t\t\t<input id=\"{id_v}\" name=\"{name_v}\" class=\"visual sync-input\" type=\"hidden\" value=\"on\">\n\t\t"
        ));
        return Ok(());
    }
    crate::comments::require_unhooked(
        ctx,
        &[
            "wp_admin_notice",
            "wp_admin_notice_args",
            "wp_admin_notice_markup",
        ],
    )?;
    let message = if matches!(instance.get(&key("visual")), None | Some(Value::Null)) {
        "This widget may contain code that may work better in the &#8220;Custom HTML&#8221; widget. How about trying that widget instead?"
    } else {
        "This widget may have contained code that may work better in the &#8220;Custom HTML&#8221; widget. If you have not yet, how about trying that widget instead?"
    };
    let content = esc_textarea(&text);
    let check = checked(flag(instance, "filter"));
    out.push_str(&format!(
        "\t\t\t<input id=\"{id_v}\" name=\"{name_v}\" class=\"visual\" type=\"hidden\" value=\"\">\n\t\t\t<p>\n\t\t\t\t<label for=\"{id_t}\">Title:</label>\n\t\t\t\t<input class=\"widefat\" id=\"{id_t}\" name=\"{name_t}\" type=\"text\" value=\"{title_value}\" />\n\t\t\t</p>\n\t\t\t<div class=\"notice notice-info notice-alt inline\"><p>{message}</p></div>\t\t\t<p>\n\t\t\t\t<label for=\"{id_x}\">Content:</label>\n\t\t\t\t<textarea class=\"widefat\" rows=\"16\" cols=\"20\" id=\"{id_x}\" name=\"{name_x}\">{content}</textarea>\n\t\t\t</p>\n\t\t\t<p>\n\t\t\t\t<input id=\"{id_f}\" name=\"{name_f}\" type=\"checkbox\"{check} />&nbsp;<label for=\"{id_f}\">Automatically add paragraphs</label>\n\t\t\t</p>\n\t\t\t"
    ));
    Ok(())
}

/// format_for_editor() with no filters: `htmlspecialchars( ENT_NOQUOTES )`,
/// an empty string for invalid UTF-8.
fn format_for_editor(text: &[u8]) -> Vec<u8> {
    if text.is_empty() || text == b"0" {
        return text.to_vec();
    }
    let Ok(text) = std::str::from_utf8(text) else {
        return Vec::new();
    };
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .into_bytes()
}

/// The form of a ported core widget instance for `widget-<id_base>-<number>`.
pub(crate) fn form<C: ThemeContext>(
    ctx: &mut C,
    id_base: &str,
    number: i64,
    instance: &PhpArray,
) -> Result<Vec<u8>, ThemeError> {
    let fields = Fields {
        base: id_base,
        number,
    };
    let title = string_of(instance.get(&key("title")))?;
    let mut out = String::new();
    match id_base {
        "search" | "meta" | "calendar" => out.push_str(&title_field(ctx, &fields, &title)?),
        "archives" => {
            out.push_str(&title_field(ctx, &fields, &title)?);
            let dropdown = string_of(instance.get(&key("dropdown")))?;
            let count = string_of(instance.get(&key("count")))?;
            let (id_dd, name_dd) = (fields.id("dropdown"), fields.name("dropdown"));
            let (id_c, name_c) = (fields.id("count"), fields.name("count"));
            let (check_dd, check_c) = (checked(&dropdown), checked(&count));
            out.push_str(&format!(
                "\t\t<p>\n\t\t\t<input class=\"checkbox\" type=\"checkbox\"{check_dd} id=\"{id_dd}\" name=\"{name_dd}\" />\n\t\t\t<label for=\"{id_dd}\">Display as dropdown</label>\n\t\t\t<br />\n\t\t\t<input class=\"checkbox\" type=\"checkbox\"{check_c} id=\"{id_c}\" name=\"{name_c}\" />\n\t\t\t<label for=\"{id_c}\">Show post counts</label>\n\t\t</p>\n"
            ));
        }
        "categories" => {
            out.push_str(&title_field(ctx, &fields, &title)?);
            out.push('\n');
            let mut boxes = Vec::new();
            for (field, label) in [
                ("dropdown", "Display as dropdown"),
                ("count", "Show post counts"),
                ("hierarchical", "Show hierarchy"),
            ] {
                let id = fields.id(field);
                let name = fields.name(field);
                let check = checked(flag(instance, field));
                boxes.push(format!(
                    "\t\t\t<input type=\"checkbox\" class=\"checkbox\" id=\"{id}\" name=\"{name}\"{check} />\n\t\t\t<label for=\"{id}\">{label}</label>\n"
                ));
            }
            out.push_str(&format!(
                "\t\t<p>\n{}\t\t</p>\n",
                boxes.join("\t\t\t<br />\n\n")
            ));
        }
        "recent-posts" | "recent-comments" => {
            out.push_str(&title_field(ctx, &fields, &title)?);
            out.push('\n');
            let id = fields.id("number");
            let name = fields.name("number");
            let number = number_of(instance)?;
            let label = if id_base == "recent-posts" {
                "Number of posts to show:"
            } else {
                "Number of comments to show:"
            };
            out.push_str(&format!(
                "\t\t<p>\n\t\t\t<label for=\"{id}\">{label}</label>\n\t\t\t<input class=\"tiny-text\" id=\"{id}\" name=\"{name}\" type=\"number\" step=\"1\" min=\"1\" value=\"{number}\" size=\"3\" />\n\t\t</p>\n"
            ));
            if id_base == "recent-posts" {
                out.push('\n');
                let id = fields.id("show_date");
                let name = fields.name("show_date");
                let check = checked(flag(instance, "show_date"));
                out.push_str(&format!(
                    "\t\t<p>\n\t\t\t<input class=\"checkbox\" type=\"checkbox\"{check} id=\"{id}\" name=\"{name}\" />\n\t\t\t<label for=\"{id}\">Display post date?</label>\n\t\t</p>\n"
                ));
            }
        }
        "pages" => {
            // wp_parse_args( $instance, array( 'sortby' => 'post_title', ... ) ).
            let sortby = match instance.get(&key("sortby")) {
                None => b"post_title".to_vec(),
                value => string_of(value)?,
            };
            let exclude = attr(ctx, &string_of(instance.get(&key("exclude")))?)?;
            let title_id = fields.id("title");
            let title_name = fields.name("title");
            let title_value = attr(ctx, &title)?;
            let (sort_id, sort_name) = (fields.id("sortby"), fields.name("sortby"));
            let (ex_id, ex_name) = (fields.id("exclude"), fields.name("exclude"));
            let (s_title, s_order, s_id) = (
                selected(&sortby, "post_title"),
                selected(&sortby, "menu_order"),
                selected(&sortby, "ID"),
            );
            out.push_str(&format!(
                "\t\t<p>\n\t\t\t<label for=\"{title_id}\">Title:</label>\n\t\t\t<input class=\"widefat\" id=\"{title_id}\" name=\"{title_name}\" type=\"text\" value=\"{title_value}\" />\n\t\t</p>\n\n\t\t<p>\n\t\t\t<label for=\"{sort_id}\">Sort by:</label>\n\t\t\t<select name=\"{sort_name}\" id=\"{sort_id}\" class=\"widefat\">\n\t\t\t\t<option value=\"post_title\"{s_title}>Page title</option>\n\t\t\t\t<option value=\"menu_order\"{s_order}>Page order</option>\n\t\t\t\t<option value=\"ID\"{s_id}>Page ID</option>\n\t\t\t</select>\n\t\t</p>\n\n\t\t<p>\n\t\t\t<label for=\"{ex_id}\">Exclude:</label>\n\t\t\t<input type=\"text\" value=\"{exclude}\" name=\"{ex_name}\" id=\"{ex_id}\" class=\"widefat\" />\n\t\t\t<br />\n\t\t\t<small>Page IDs, separated by commas.</small>\n\t\t</p>\n"
            ));
        }
        "custom_html" => {
            // wp_parse_args( (array) $instance, $this->default_instance ).
            let content = string_of(instance.get(&key("content")))?;
            let (id_t, name_t) = (fields.id("title"), fields.name("title"));
            let (id_c, name_c) = (fields.id("content"), fields.name("content"));
            let title = attr(ctx, &title)?;
            let content = esc_textarea(&content);
            out.push_str(&format!(
                "\t\t<input id=\"{id_t}\" name=\"{name_t}\" class=\"title sync-input\" type=\"hidden\" value=\"{title}\" />\n\t\t<textarea id=\"{id_c}\" name=\"{name_c}\" class=\"content sync-input\" hidden>{content}</textarea>\n\t\t"
            ));
        }
        "tag_cloud" => {
            let title_id = fields.id("title");
            let title_name = fields.name("title");
            let title_value = attr(ctx, &title)?;
            let count = flag(instance, "count");
            // get_taxonomies( show_tagcloud ): the core taxonomies whose
            // show_ui is true (category, post_tag, link_category), then
            // _get_current_taxonomy().
            let current = match instance.get(&key("taxonomy")) {
                Some(Value::String(t))
                    if !t.is_empty() && wprs_model::registry::taxonomy(t).is_some() =>
                {
                    t.clone()
                }
                Some(Value::String(_)) | None | Some(Value::Null) => b"post_tag".to_vec(),
                Some(_) => return unsupported("a non-string tag cloud taxonomy"),
            };
            let tax_id = fields.id("taxonomy");
            let tax_name = fields.name("taxonomy");
            let mut options = String::new();
            for (taxonomy, label) in [
                ("category", "Categories"),
                ("post_tag", "Tags"),
                ("link_category", "Link Categories"),
            ] {
                let sel = selected(&current, taxonomy);
                options.push_str(&format!(
                    "\t\t\t\t\t\t<option value=\"{taxonomy}\" {sel}>\n\t\t\t\t\t\t\t{label}\t\t\t\t\t\t</option>\n\t\t\t\t\t"
                ));
            }
            let count_id = fields.id("count");
            let count_name = fields.name("count");
            let check = checked(count);
            out.push_str(&format!(
                "\t\t<p>\n\t\t\t<label for=\"{title_id}\">Title:</label>\n\t\t\t<input type=\"text\" class=\"widefat\" id=\"{title_id}\" name=\"{title_name}\" value=\"{title_value}\" />\n\t\t</p>\n\t\t\t\t\t\t<p>\n\t\t\t\t\t<label for=\"{tax_id}\">Taxonomy:</label>\n\t\t\t\t\t<select class=\"widefat\" id=\"{tax_id}\" name=\"{tax_name}\">\n\t\t\t\t\t{options}\t\t\t\t\t</select>\n\t\t\t\t</p>\n\t\t\t\t\t\t\t<p>\n\t\t\t\t<input type=\"checkbox\" class=\"checkbox\" id=\"{count_id}\" name=\"{count_name}\" {check} />\n\t\t\t\t<label for=\"{count_id}\">Show tag counts</label>\n\t\t\t</p>\n\t\t\t"
            ));
        }
        "nav_menu" => {
            let menus = super::nav_menu::wp_get_nav_menus(ctx)?;
            let hidden = " style=\"display:none\" ";
            let (empty_style, not_empty_style) = if menus.is_empty() {
                (hidden, "")
            } else {
                ("", hidden)
            };
            let nav_menu = string_of(instance.get(&key("nav_menu")))?;
            let url = super::post::admin_url(ctx, "nav-menus.php")?;
            let url = attr(ctx, &url)?;
            let title_id = fields.id("title");
            let title_name = fields.name("title");
            let title_value = attr(ctx, &title)?;
            let menu_id = fields.id("nav_menu");
            let menu_name = fields.name("nav_menu");
            let mut options = String::new();
            for (term_id, name) in &menus {
                let name =
                    String::from_utf8_lossy(&crate::comments::esc_html(ctx, name)?).into_owned();
                let sel = selected(&nav_menu, &term_id.to_string());
                options.push_str(&format!(
                    "\t\t\t\t\t\t<option value=\"{term_id}\" {sel}>\n\t\t\t\t\t\t\t{name}\t\t\t\t\t\t</option>\n\t\t\t\t\t"
                ));
            }
            out.push_str(&format!(
                "\t\t<p class=\"nav-menu-widget-no-menus-message\" {not_empty_style}>\n\t\t\tNo menus have been created yet. <a href=\"{url}\">Create some</a>.\t\t</p>\n\t\t<div class=\"nav-menu-widget-form-controls\" {empty_style}>\n\t\t\t<p>\n\t\t\t\t<label for=\"{title_id}\">Title:</label>\n\t\t\t\t<input type=\"text\" class=\"widefat\" id=\"{title_id}\" name=\"{title_name}\" value=\"{title_value}\" />\n\t\t\t</p>\n\t\t\t<p>\n\t\t\t\t<label for=\"{menu_id}\">Select Menu:</label>\n\t\t\t\t<select id=\"{menu_id}\" name=\"{menu_name}\">\n\t\t\t\t\t<option value=\"0\">&mdash; Select &mdash;</option>\n\t\t\t\t\t{options}\t\t\t\t</select>\n\t\t\t</p>\n\t\t\t\t\t</div>\n\t\t"
            ));
        }
        "text" => text_form(ctx, &fields, instance, &title, &mut out)?,
        base if super::media_widgets::is_media(base) => {
            return super::media_widgets::form(ctx, base, number, instance);
        }
        _ => return unsupported(format!("the {id_base} widget form")),
    }
    // The form templates end with `</p>` and the tabs before the closing `<?php`.
    if !out.ends_with("\t\t") {
        out.push_str("\t\t");
    }
    Ok(out.into_bytes())
}
