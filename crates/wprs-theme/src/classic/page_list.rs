//! post-template.php::wp_list_pages() with its arguments, walk_page_tree() and
//! Walker_Page (depth, show_date, link_before/after, item_spacing, title_li).

use super::{echo, take_hook_error};
use crate::{ThemeContext, ThemeError};
use wprs_feeds::content;
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;
use wprs_query::wp_query::post_id;

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn parent_of(page: &Row) -> i64 {
    Value::String(content::field(page, "post_parent")).to_int()
}

/// The arguments Walker_Page reads.
struct WalkArgs {
    preserve: bool,
    link_before: Vec<u8>,
    link_after: Vec<u8>,
    show_date: Vec<u8>,
    date_format: Vec<u8>,
    with_children: Vec<i64>,
    current_page: i64,
    current_parent: i64,
    ancestors: Vec<i64>,
    page_for_posts: i64,
}

/// `wp_list_pages( $args )`: the HTML, or `None` once it echoed.
pub fn wp_list_pages<C: ThemeContext>(
    ctx: &mut C,
    args: &Value,
) -> Result<Option<Vec<u8>>, ThemeError> {
    crate::comments::require_unhooked(ctx, &["page_css_class", "page_menu_link_attributes"])?;
    let date_format = wprs_options::get(ctx, "date_format", None)?;
    let mut defaults = PhpArray::new();
    for (name, value) in [
        ("depth", Value::Int(0)),
        ("show_date", Value::String(Vec::new())),
        ("date_format", date_format),
        ("child_of", Value::Int(0)),
        ("exclude", Value::String(Vec::new())),
        ("title_li", Value::String(b"Pages".to_vec())),
        ("echo", Value::Int(1)),
        ("authors", Value::String(Vec::new())),
        (
            "sort_column",
            Value::String(b"menu_order, post_title".to_vec()),
        ),
        ("link_before", Value::String(Vec::new())),
        ("link_after", Value::String(Vec::new())),
        ("item_spacing", Value::String(b"preserve".to_vec())),
        ("walker", Value::String(Vec::new())),
    ] {
        defaults.insert(key(name), value);
    }
    let mut parsed = wprs_formatting::query_arg::wp_parse_args(ctx, args, &Value::Array(defaults));
    let arg =
        |parsed: &PhpArray, name: &str| parsed.get(&key(name)).cloned().unwrap_or(Value::Null);
    if arg(&parsed, "walker").to_bool() {
        return Err(ThemeError::Unsupported(
            "wp_list_pages with a custom walker".into(),
        ));
    }
    let spacing = arg(&parsed, "item_spacing").to_string_bytes();
    if spacing != b"preserve" && spacing != b"discard" {
        parsed.insert(key("item_spacing"), Value::String(b"preserve".to_vec()));
    }
    // preg_replace( '/[^0-9,]/', '', $exclude ), then the wp_list_pages_excludes filter.
    let exclude: Vec<u8> = arg(&parsed, "exclude")
        .to_string_bytes()
        .into_iter()
        .filter(|c| c.is_ascii_digit() || *c == b',')
        .collect();
    let mut exclude_list = PhpArray::new();
    if !exclude.is_empty() && exclude != b"0" {
        for (i, part) in exclude.split(|c| *c == b',').enumerate() {
            exclude_list.insert(Key::Int(i as i64), Value::String(part.to_vec()));
        }
    }
    let filtered = apply_filters(
        ctx,
        "wp_list_pages_excludes",
        Value::Array(exclude_list),
        &[],
    );
    take_hook_error(ctx)?;
    let joined = match filtered {
        Value::Array(list) => list
            .iter()
            .map(|(_, v)| v.to_string_bytes())
            .collect::<Vec<_>>()
            .join(&b','),
        other => other.to_string_bytes(),
    };
    parsed.insert(key("exclude"), Value::String(joined));
    parsed.insert(key("hierarchical"), Value::Int(0));
    let pages = match wprs_query::post_functions::get_pages(ctx, &Value::Array(parsed.clone()))? {
        Value::Array(list) => {
            let mut rows = Vec::new();
            for (_, page) in list.iter() {
                let id = match page {
                    Value::Object { properties, .. } => {
                        properties.get(&key("ID")).map_or(0, Value::to_int)
                    }
                    other => other.to_int(),
                };
                if let Some(row) = wprs_query::cache::get_post(ctx, id)? {
                    rows.push(row);
                }
            }
            rows
        }
        _ => Vec::new(),
    };
    let mut output = Vec::new();
    let title_li = arg(&parsed, "title_li");
    if !pages.is_empty() {
        if title_li.to_bool() {
            output.extend(b"<li class=\"pagenav\">");
            output.extend(title_li.to_string_bytes());
            output.extend(b"<ul>");
        }
        let current_page = current_page(ctx)?;
        let depth = arg(&parsed, "depth").to_int();
        output.extend(walk_page_tree(ctx, &pages, depth, current_page, &parsed)?);
        if title_li.to_bool() {
            output.extend(b"</ul></li>");
        }
    }
    let mut page_list = PhpArray::new();
    for (i, page) in pages.iter().enumerate() {
        page_list.insert(
            Key::Int(i as i64),
            wprs_query::post_functions::wp_post_value(page),
        );
    }
    let html = apply_filters(
        ctx,
        "wp_list_pages",
        Value::String(output),
        &[Value::Array(parsed.clone()), Value::Array(page_list)],
    );
    take_hook_error(ctx)?;
    let html = html.to_string_bytes();
    if arg(&parsed, "echo").to_bool() {
        echo(ctx, html);
        return Ok(None);
    }
    Ok(Some(html))
}

/// The current page for wp_list_pages(): the queried page (or attachment,
/// or posts page), a hierarchical singular object, or 0.
fn current_page<C: ThemeContext>(ctx: &mut C) -> Result<i64, ThemeError> {
    let main = super::conditional::main_query(ctx)?;
    let flags = main.flags;
    let (queried, queried_id) = wprs_query::wp_query::get_queried_object(ctx, &main)?;
    if flags.is_page || flags.is_attachment || flags.is_posts_page {
        return Ok(queried_id);
    }
    if flags.is_singular
        && let Some(wprs_query::wp_query::QueriedObject::Post(post)) = &queried
        && wprs_model::post_api::is_post_type_hierarchical(&Value::String(content::field(
            post,
            "post_type",
        )))
    {
        return Ok(post_id(post));
    }
    Ok(0)
}

/// `walk_page_tree( $pages, $depth, $current_page, $args )` with Walker_Page.
pub fn walk_page_tree<C: ThemeContext>(
    ctx: &mut C,
    pages: &[Row],
    depth: i64,
    current_page: i64,
    args: &PhpArray,
) -> Result<Vec<u8>, ThemeError> {
    let arg = |name: &str| args.get(&key(name)).cloned().unwrap_or(Value::Null);
    let text_or_empty = |v: Value| {
        if v.to_bool() {
            v.to_string_bytes()
        } else {
            Vec::new()
        }
    };
    let mut ancestors = Vec::new();
    let mut current_parent = 0;
    if current_page != 0
        && let Some(current) = wprs_query::cache::get_post(ctx, current_page)?
    {
        current_parent = parent_of(&current);
        ancestors = wprs_query::post_functions::post_ancestors(ctx, &current)?;
    }
    let mut walk = WalkArgs {
        preserve: arg("item_spacing").to_string_bytes() == b"preserve",
        link_before: text_or_empty(arg("link_before")),
        link_after: text_or_empty(arg("link_after")),
        show_date: text_or_empty(arg("show_date")),
        date_format: text_or_empty(arg("date_format")),
        with_children: pages.iter().map(parent_of).filter(|p| *p != 0).collect(),
        current_page,
        current_parent,
        ancestors,
        page_for_posts: wprs_options::get(ctx, "page_for_posts", None)?.to_int(),
    };
    let mut out = Vec::new();
    // Walker::walk( $elements, $max_depth ).
    if depth < -1 || pages.is_empty() {
        return Ok(out);
    }
    if depth == -1 {
        for page in pages {
            display(ctx, &mut walk, &mut out, page, &mut Vec::new(), 1, 0)?;
        }
        return Ok(out);
    }
    let mut top: Vec<&Row> = Vec::new();
    let mut children: Vec<(i64, Vec<&Row>)> = Vec::new();

    for page in pages {
        match parent_of(page) {
            0 => top.push(page),
            parent => push_child(&mut children, parent, page),
        }
    }
    if top.is_empty() {
        let root = parent_of(&pages[0]);
        children.clear();
        for page in pages {
            let parent = parent_of(page);
            if parent == root {
                top.push(page);
            } else {
                push_child(&mut children, parent, page);
            }
        }
    }
    for page in top {
        display(ctx, &mut walk, &mut out, page, &mut children, depth, 0)?;
    }
    if depth == 0 {
        let orphans: Vec<&Row> = std::mem::take(&mut children)
            .into_iter()
            .flat_map(|(_, kids)| kids)
            .collect();
        for orphan in orphans {
            display(ctx, &mut walk, &mut out, orphan, &mut Vec::new(), 1, 0)?;
        }
    }
    Ok(out)
}

fn push_child<'a>(children: &mut Vec<(i64, Vec<&'a Row>)>, parent: i64, page: &'a Row) {
    match children.iter_mut().find(|(id, _)| *id == parent) {
        Some((_, kids)) => kids.push(page),
        None => children.push((parent, vec![page])),
    }
}

/// Walker::display_element().
fn display<'a, C: ThemeContext>(
    ctx: &mut C,
    walk: &mut WalkArgs,
    out: &mut Vec<u8>,
    page: &'a Row,
    children: &mut Vec<(i64, Vec<&'a Row>)>,
    max_depth: i64,
    depth: i64,
) -> Result<(), ThemeError> {
    start_el(ctx, walk, out, page, depth)?;
    let (t, n) = if walk.preserve {
        ("\t", "\n")
    } else {
        ("", "")
    };
    let id = post_id(page);
    let mut new_level = false;
    if (max_depth == 0 || max_depth > depth + 1)
        && let Some(at) = children.iter().position(|(parent, _)| *parent == id)
    {
        let kids = children[at].1.clone();
        for child in kids {
            if !new_level {
                new_level = true;
                let indent = t.repeat(usize::try_from(depth).unwrap_or(0));
                out.extend(format!("{n}{indent}<ul class='children'>{n}").as_bytes());
            }
            display(ctx, walk, out, child, children, max_depth, depth + 1)?;
        }
        if let Some(at) = children.iter().position(|(parent, _)| *parent == id) {
            children.remove(at);
        }
    }
    if new_level {
        let indent = t.repeat(usize::try_from(depth).unwrap_or(0));
        out.extend(format!("{indent}</ul>{n}").as_bytes());
    }
    out.extend(format!("</li>{n}").as_bytes());
    Ok(())
}

/// Walker_Page::start_el().
fn start_el<C: ThemeContext>(
    ctx: &mut C,
    walk: &WalkArgs,
    out: &mut Vec<u8>,
    page: &Row,
    depth: i64,
) -> Result<(), ThemeError> {
    let id = post_id(page);
    let indent = if walk.preserve {
        "\t".repeat(usize::try_from(depth).unwrap_or(0))
    } else {
        String::new()
    };
    let mut classes = vec!["page_item".to_string(), format!("page-item-{id}")];
    if walk.with_children.contains(&id) {
        classes.push("page_item_has_children".into());
    }
    if walk.current_page != 0 {
        if walk.ancestors.contains(&id) {
            classes.push("current_page_ancestor".into());
        }
        if id == walk.current_page {
            classes.push("current_page_item".into());
        } else if id == walk.current_parent {
            classes.push("current_page_parent".into());
        }
    } else if walk.page_for_posts == id {
        classes.push("current_page_parent".into());
    }
    let class = content::esc_attr(ctx, classes.join(" ").as_bytes())?;
    let mut title = content::field(page, "post_title");
    if title.is_empty() {
        title = format!("#{id} (no title)").into_bytes();
    }
    let href = super::post::get_permalink_of(ctx, page)?;
    let mut attributes = Vec::new();
    if !href.is_empty() {
        attributes.extend(b" href=\"");
        attributes.extend(content::esc_url(ctx, &href)?);
        attributes.extend(b"\"");
    }
    if id == walk.current_page {
        attributes.extend(b" aria-current=\"page\"");
    }
    let title = apply_filters(ctx, "the_title", Value::String(title), &[Value::Int(id)]);
    take_hook_error(ctx)?;
    out.extend(indent.as_bytes());
    out.extend(b"<li class=\"");
    out.extend(class);
    out.extend(b"\"><a");
    out.extend(attributes);
    out.extend(b">");
    out.extend(&walk.link_before);
    out.extend(title.to_string_bytes());
    out.extend(&walk.link_after);
    out.extend(b"</a>");
    if !walk.show_date.is_empty() {
        let column = if walk.show_date == b"modified" {
            "post_modified"
        } else {
            "post_date"
        };
        out.push(b' ');
        if !walk.date_format.is_empty() {
            let date = crate::date::post_datetime(ctx, &content::field(page, column))?;
            let text =
                crate::date::format(ctx, &date, &String::from_utf8_lossy(&walk.date_format))?;
            out.extend(text.as_bytes());
        }
    }
    Ok(())
}

/// `wp_page_menu( $args )`: the menu HTML, or `None` once it echoed.
pub fn wp_page_menu<C: ThemeContext>(
    ctx: &mut C,
    args: &Value,
) -> Result<Option<Vec<u8>>, ThemeError> {
    let mut defaults = PhpArray::new();
    for (name, value) in [
        (
            "sort_column",
            Value::String(b"menu_order, post_title".to_vec()),
        ),
        ("menu_id", Value::String(Vec::new())),
        ("menu_class", Value::String(b"menu".to_vec())),
        ("container", Value::String(b"div".to_vec())),
        ("echo", Value::Bool(true)),
        ("link_before", Value::String(Vec::new())),
        ("link_after", Value::String(Vec::new())),
        ("before", Value::String(b"<ul>".to_vec())),
        ("after", Value::String(b"</ul>".to_vec())),
        ("item_spacing", Value::String(b"discard".to_vec())),
        ("walker", Value::String(Vec::new())),
    ] {
        defaults.insert(key(name), value);
    }
    let mut parsed = wprs_formatting::query_arg::wp_parse_args(ctx, args, &Value::Array(defaults));
    let spacing = parsed.get(&key("item_spacing")).map(Value::to_string_bytes);
    if spacing.as_deref() != Some(b"preserve") && spacing.as_deref() != Some(b"discard") {
        parsed.insert(key("item_spacing"), Value::String(b"discard".to_vec()));
    }
    let n = if parsed
        .get(&key("item_spacing"))
        .map(Value::to_string_bytes)
        .as_deref()
        == Some(b"preserve")
    {
        "\n"
    } else {
        ""
    };
    let filtered = apply_filters(ctx, "wp_page_menu_args", Value::Array(parsed), &[]);
    take_hook_error(ctx)?;
    let Value::Array(mut args) = filtered else {
        return Err(ThemeError::Unsupported(
            "non-array wp_page_menu_args".into(),
        ));
    };
    let arg = |args: &PhpArray, name: &str| args.get(&key(name)).cloned().unwrap_or(Value::Null);
    let mut menu = Vec::new();
    let mut list_args = args.clone();
    let show_home = arg(&args, "show_home");
    if show_home.to_bool() {
        let text = match &show_home {
            Value::Bool(true) | Value::Int(1) => b"Home".to_vec(),
            Value::String(s) if s == b"1" => b"Home".to_vec(),
            other => other.to_string_bytes(),
        };
        let class: &[u8] =
            if super::conditional::is_front_page(ctx)? && !super::conditional::is_paged(ctx)? {
                b"class=\"current_page_item\""
            } else {
                b""
            };
        let home = super::general::home_url(ctx, "/")?;
        let home = content::esc_url(ctx, &home)?;
        menu.extend(b"<li ");
        menu.extend(class);
        menu.extend(b"><a href=\"");
        menu.extend(home);
        menu.extend(b"\">");
        menu.extend(arg(&args, "link_before").to_string_bytes());
        menu.extend(text);
        menu.extend(arg(&args, "link_after").to_string_bytes());
        menu.extend(b"</a></li>");
        if wprs_options::get(ctx, "show_on_front", None)?.to_string_bytes() == b"page" {
            let mut exclude = arg(&list_args, "exclude");
            let mut text = if exclude.to_bool() {
                let mut t = exclude.to_string_bytes();
                t.push(b',');
                t
            } else {
                Vec::new()
            };
            text.extend(wprs_options::get(ctx, "page_on_front", None)?.to_string_bytes());
            exclude = Value::String(text);
            list_args.insert(key("exclude"), exclude);
        }
    }
    list_args.insert(key("echo"), Value::Bool(false));
    list_args.insert(key("title_li"), Value::String(Vec::new()));
    menu.extend(wp_list_pages(ctx, &Value::Array(list_args))?.unwrap_or_default());
    // sanitize_text_field( $args['container'] ), 'div' when empty.
    let container = match wprs_formatting::text::sanitize_text_field(ctx, arg(&args, "container")) {
        Ok(v) => v.to_string_bytes(),
        Err(_) => return Err(ThemeError::Unsupported("sanitize_text_field".into())),
    };
    let container = if container.is_empty() || container == b"0" {
        b"div".to_vec()
    } else {
        container
    };
    if !menu.is_empty() {
        if arg(&args, "fallback_cb").to_string_bytes() == b"wp_page_menu" && container != b"ul" {
            args.insert(
                key("before"),
                Value::String(format!("<ul>{n}").into_bytes()),
            );
            args.insert(key("after"), Value::String(b"</ul>".to_vec()));
        }
        menu = [
            arg(&args, "before").to_string_bytes(),
            menu,
            arg(&args, "after").to_string_bytes(),
        ]
        .concat();
    }
    let mut attrs = Vec::new();
    let menu_id = arg(&args, "menu_id");
    if menu_id.to_bool() {
        attrs.extend(b" id=\"");
        attrs.extend(content::esc_attr(ctx, &menu_id.to_string_bytes())?);
        attrs.extend(b"\"");
    }
    let menu_class = arg(&args, "menu_class");
    if menu_class.to_bool() {
        attrs.extend(b" class=\"");
        attrs.extend(content::esc_attr(ctx, &menu_class.to_string_bytes())?);
        attrs.extend(b"\"");
    }
    let menu = [
        b"<".as_slice(),
        &container,
        &attrs,
        b">",
        &menu,
        b"</",
        &container,
        b">",
        n.as_bytes(),
    ]
    .concat();
    let menu = apply_filters(
        ctx,
        "wp_page_menu",
        Value::String(menu),
        &[Value::Array(args.clone())],
    );
    take_hook_error(ctx)?;
    let menu = menu.to_string_bytes();
    if arg(&args, "echo").to_bool() {
        echo(ctx, menu);
        return Ok(None);
    }
    Ok(Some(menu))
}

/// Walker::walk()'s display order: each page with its depth.
fn walk_order(pages: &[Row], max_depth: i64) -> Vec<(usize, i64)> {
    let mut order = Vec::new();
    if max_depth < -1 || pages.is_empty() {
        return order;
    }
    if max_depth == -1 {
        return (0..pages.len()).map(|i| (i, 0)).collect();
    }
    let mut top = Vec::new();
    let mut children: Vec<(i64, Vec<usize>)> = Vec::new();
    let add = |children: &mut Vec<(i64, Vec<usize>)>, parent: i64, i: usize| match children
        .iter_mut()
        .find(|(p, _)| *p == parent)
    {
        Some((_, kids)) => kids.push(i),
        None => children.push((parent, vec![i])),
    };
    for (i, page) in pages.iter().enumerate() {
        match parent_of(page) {
            0 => top.push(i),
            parent => add(&mut children, parent, i),
        }
    }
    if top.is_empty() {
        let root = parent_of(&pages[0]);
        children.clear();
        for (i, page) in pages.iter().enumerate() {
            let parent = parent_of(page);
            if parent == root {
                top.push(i);
            } else {
                add(&mut children, parent, i);
            }
        }
    }
    fn visit(
        pages: &[Row],
        i: usize,
        children: &mut Vec<(i64, Vec<usize>)>,
        max_depth: i64,
        depth: i64,
        order: &mut Vec<(usize, i64)>,
    ) {
        order.push((i, depth));
        let id = post_id(&pages[i]);
        if (max_depth == 0 || max_depth > depth + 1)
            && let Some(at) = children.iter().position(|(p, _)| *p == id)
        {
            let kids = children[at].1.clone();
            for kid in kids {
                visit(pages, kid, children, max_depth, depth + 1, order);
            }
            if let Some(at) = children.iter().position(|(p, _)| *p == id) {
                children.remove(at);
            }
        }
    }
    for i in top {
        visit(pages, i, &mut children, max_depth, 0, &mut order);
    }
    if max_depth == 0 {
        let orphans: Vec<usize> = std::mem::take(&mut children)
            .into_iter()
            .flat_map(|(_, kids)| kids)
            .collect();
        for i in orphans {
            order.push((i, 0));
        }
    }
    order
}

/// `walk_page_dropdown_tree( $pages, $depth, $args )` with Walker_PageDropdown.
pub fn walk_page_dropdown_tree<C: ThemeContext>(
    ctx: &mut C,
    pages: &[Row],
    depth: i64,
    args: &PhpArray,
) -> Result<Vec<u8>, ThemeError> {
    let value_field = args
        .get(&key("value_field"))
        .map(Value::to_string_bytes)
        .unwrap_or_else(|| b"ID".to_vec());
    let selected = args.get(&key("selected")).map_or(0, Value::to_int);
    let mut out = Vec::new();
    for (i, level) in walk_order(pages, depth) {
        let page = &pages[i];
        let id = post_id(page);
        let field = String::from_utf8_lossy(&value_field).into_owned();
        let value = if field == "ID" {
            id.to_string().into_bytes()
        } else {
            match wprs_query::wp_query::post_field(page, &field) {
                Some(v) => v.to_vec(),
                None => id.to_string().into_bytes(),
            }
        };
        out.extend(format!("\t<option class=\"level-{level}\" value=\"").as_bytes());
        out.extend(content::esc_attr(ctx, &value)?);
        out.push(b'"');
        if id == selected {
            out.extend(b" selected=\"selected\"");
        }
        out.push(b'>');
        let mut title = content::field(page, "post_title");
        if title.is_empty() {
            title = format!("#{id} (no title)").into_bytes();
        }
        let title = apply_filters(
            ctx,
            "list_pages",
            Value::String(title),
            &[wprs_query::post_functions::wp_post_value(page)],
        );
        take_hook_error(ctx)?;
        out.extend(
            "&nbsp;"
                .repeat(usize::try_from(level * 3).unwrap_or(0))
                .as_bytes(),
        );
        out.extend(super::general::esc_html(ctx, &title.to_string_bytes())?);
        out.extend(b"</option>\n");
    }
    Ok(out)
}

/// `wp_dropdown_pages( $args )`: echoed when `echo` is set, and returned.
pub fn wp_dropdown_pages<C: ThemeContext>(
    ctx: &mut C,
    args: &Value,
) -> Result<Vec<u8>, ThemeError> {
    let mut defaults = PhpArray::new();
    for (name, value) in [
        ("depth", Value::Int(0)),
        ("child_of", Value::Int(0)),
        ("selected", Value::Int(0)),
        ("echo", Value::Int(1)),
        ("name", Value::String(b"page_id".to_vec())),
        ("id", Value::String(Vec::new())),
        ("class", Value::String(Vec::new())),
        ("show_option_none", Value::String(Vec::new())),
        ("show_option_no_change", Value::String(Vec::new())),
        ("option_none_value", Value::String(Vec::new())),
        ("value_field", Value::String(b"ID".to_vec())),
    ] {
        defaults.insert(key(name), value);
    }
    let mut parsed = wprs_formatting::query_arg::wp_parse_args(ctx, args, &Value::Array(defaults));
    if parsed.get(&key("walker")).is_some_and(Value::to_bool) {
        return Err(ThemeError::Unsupported(
            "wp_dropdown_pages with a custom walker".into(),
        ));
    }
    let pages = match wprs_query::post_functions::get_pages(ctx, &Value::Array(parsed.clone()))? {
        Value::Array(list) => {
            let mut rows = Vec::new();
            for (_, page) in list.iter() {
                let id = match page {
                    Value::Object { properties, .. } => {
                        properties.get(&key("ID")).map_or(0, Value::to_int)
                    }
                    other => other.to_int(),
                };
                if let Some(row) = wprs_query::cache::get_post(ctx, id)? {
                    rows.push(row);
                }
            }
            rows
        }
        _ => Vec::new(),
    };
    let arg =
        |parsed: &PhpArray, name: &str| parsed.get(&key(name)).cloned().unwrap_or(Value::Null);
    if !arg(&parsed, "id").to_bool() {
        let name = arg(&parsed, "name");
        parsed.insert(key("id"), name);
    }
    let mut output = Vec::new();
    if !pages.is_empty() {
        let class = arg(&parsed, "class");
        output.extend(b"<select name='");
        output.extend(content::esc_attr(
            ctx,
            &arg(&parsed, "name").to_string_bytes(),
        )?);
        output.push(b'\'');
        if class.to_bool() {
            output.extend(b" class='");
            output.extend(content::esc_attr(ctx, &class.to_string_bytes())?);
            output.push(b'\'');
        }
        output.extend(b" id='");
        output.extend(content::esc_attr(
            ctx,
            &arg(&parsed, "id").to_string_bytes(),
        )?);
        output.extend(b"'>\n");
        let no_change = arg(&parsed, "show_option_no_change");
        if no_change.to_bool() {
            output.extend(b"\t<option value=\"-1\">");
            output.extend(no_change.to_string_bytes());
            output.extend(b"</option>\n");
        }
        let none = arg(&parsed, "show_option_none");
        if none.to_bool() {
            output.extend(b"\t<option value=\"");
            output.extend(content::esc_attr(
                ctx,
                &arg(&parsed, "option_none_value").to_string_bytes(),
            )?);
            output.extend(b"\">");
            output.extend(none.to_string_bytes());
            output.extend(b"</option>\n");
        }
        let depth = arg(&parsed, "depth").to_int();
        output.extend(walk_page_dropdown_tree(ctx, &pages, depth, &parsed)?);
        output.extend(b"</select>\n");
    }
    let mut page_list = PhpArray::new();
    for (i, page) in pages.iter().enumerate() {
        page_list.insert(
            Key::Int(i as i64),
            wprs_query::post_functions::wp_post_value(page),
        );
    }
    let html = apply_filters(
        ctx,
        "wp_dropdown_pages",
        Value::String(output),
        &[Value::Array(parsed.clone()), Value::Array(page_list)],
    );
    take_hook_error(ctx)?;
    let html = html.to_string_bytes();
    if arg(&parsed, "echo").to_bool() {
        echo(ctx, &html);
    }
    Ok(html)
}
