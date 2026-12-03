//! wp-admin/nav-menus.php for a classic theme: the Edit Menus screen
//! (wp-admin/includes/nav-menu.php's meta boxes, Walker_Nav_Menu_Checklist
//! and Walker_Nav_Menu_Edit), plus Manage Locations and action handling.
use super::page::{self, Admin, esc_attr, esc_html, esc_url, lossy, nonce, option_bytes};
use super::{Result, menu, require_unhooked, text, unsupported};
use crate::{Ctx, login};
use wprs_feeds::Response;
use wprs_model::meta::{self, MetaType};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::{QueryContext as _, Row};

fn field(row: &Row, name: &str) -> Vec<u8> {
    wprs_feeds::content::field(row, name)
}

fn int(bytes: &[u8]) -> i64 {
    Value::String(bytes.to_vec()).to_int()
}

/// htmlspecialchars( $value, ENT_QUOTES ).
fn specialchars(value: &[u8]) -> String {
    let mut out = String::new();
    for c in lossy(value).chars() {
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

/// The en_US labels of the core post types and taxonomies with
/// show_in_nav_menus.
struct Labels {
    singular: &'static str,
    search_items: &'static str,
    all_items: &'static str,
    most_used: &'static str,
}

fn post_type_labels(name: &str) -> Result<Labels> {
    Ok(match name {
        "post" => Labels {
            singular: "Post",
            search_items: "Search Posts",
            all_items: "All Posts",
            most_used: "",
        },
        "page" => Labels {
            singular: "Page",
            search_items: "Search Pages",
            all_items: "All Pages",
            most_used: "",
        },
        _ => return unsupported("nav menu boxes for other post types"),
    })
}

fn taxonomy_labels(name: &str) -> Result<Labels> {
    Ok(match name {
        "category" => Labels {
            singular: "Category",
            search_items: "Search Categories",
            all_items: "All Categories",
            most_used: "Most Used",
        },
        "post_tag" => Labels {
            singular: "Tag",
            search_items: "Search Tags",
            all_items: "All Tags",
            most_used: "Most Used",
        },
        "post_format" => Labels {
            singular: "Format",
            search_items: "Search Tags",
            all_items: "Formats",
            most_used: "Most Used",
        },
        _ => return unsupported("nav menu boxes for other taxonomies"),
    })
}

/// A wp_setup_nav_menu_item() result, for a nav_menu_item post, another
/// post, a term or the Home link placeholder.
#[derive(Clone, Default)]
struct Item {
    /// $menu_item->ID.
    id: i64,
    db_id: i64,
    menu_item_parent: i64,
    object_id: i64,
    object: Vec<u8>,
    kind: Vec<u8>,
    type_label: String,
    title: Vec<u8>,
    url: Vec<u8>,
    target: Vec<u8>,
    attr_title: Vec<u8>,
    description: Vec<u8>,
    classes: Vec<Vec<u8>>,
    xfn: Vec<u8>,
    menu_order: i64,
    post_status: Vec<u8>,
    post_excerpt: Vec<u8>,
    invalid: bool,
    /// The checklist walker's db_fields parent (post_parent or term parent).
    parent: i64,
    /// isset( $menu_item->post_type ): a post (or the Home link object).
    post_type: Option<Vec<u8>>,
    post_title: Vec<u8>,
    front_or_home: bool,
    /// get_post_meta( 0, '_menu_item_menu_item_parent' ) is '' for the Home
    /// link object.
    parent_empty: bool,
    /// The page row for _post_states() in the checklist.
    page: Option<Row>,
    /// Optional explicit label override ($menu_item->label, used by wp_ajax_add_menu_item).
    label: Option<Vec<u8>>,
}

/// get_post_states( $post ) without a request status filter.
fn post_states(ctx: &mut Ctx, post: &Row) -> Result<Vec<&'static str>> {
    let id = int(&field(post, "ID"));
    let status = field(post, "post_status");
    let mut states = Vec::new();
    if !field(post, "post_password").is_empty() {
        states.push("Password protected");
    }
    if status == b"private" {
        states.push("Private");
    }
    if status == b"draft" {
        let p = ctx.table_prefix();
        let changeset = ctx
            .query_column(&format!("SELECT meta_value FROM {p}postmeta WHERE post_id = {id} AND meta_key = '_customize_changeset_uuid' ORDER BY meta_id LIMIT 1"))
            .map_err(|e| e.to_string())?;
        if changeset.first().is_some_and(|v| !v.is_empty()) {
            return unsupported("customization drafts in post states");
        }
        states.push("Draft");
    }
    if status == b"pending" {
        states.push("Pending");
    }
    if field(post, "post_type") == b"post"
        && let Value::Array(stickies) = page::option(ctx, "sticky_posts")?
        && stickies.iter().any(|(_, v)| v.to_int() == id)
    {
        states.push("Sticky");
    }
    if status == b"future" {
        states.push("Scheduled");
    }
    if option_bytes(ctx, "show_on_front")? == b"page" {
        if int(&option_bytes(ctx, "page_on_front")?) == id {
            states.push("Front Page");
        }
        if int(&option_bytes(ctx, "page_for_posts")?) == id {
            states.push("Posts Page");
        }
    }
    if int(&option_bytes(ctx, "wp_page_for_privacy_policy")?) == id {
        states.push("Privacy Policy Page");
    }
    require_unhooked(ctx, "display_post_states")?;
    Ok(states)
}

fn get_post(ctx: &mut Ctx, id: i64) -> Result<Option<Row>> {
    wprs_query::cache::get_post(ctx, id).map_err(|e| e.to_string())
}

fn the_title(ctx: &mut Ctx, post: &Row) -> Result<Vec<u8>> {
    wprs_feeds::content::get_the_title(ctx, post).map_err(|e| format!("{e:?}"))
}

fn permalink(ctx: &mut Ctx, post: &Row) -> Result<Vec<u8>> {
    wprs_feeds::content::get_permalink(ctx, post).map_err(|e| format!("{e:?}"))
}

fn term(ctx: &mut Ctx, id: i64, taxonomy: &str) -> Result<Option<Row>> {
    wprs_feeds::permalinks::term_row(ctx, id, taxonomy).map_err(|e| format!("{e:?}"))
}

fn term_link(ctx: &mut Ctx, term: &Row) -> Result<Vec<u8>> {
    wprs_feeds::permalinks::get_term_link(ctx, term).map_err(|e| format!("{e:?}"))
}

fn post_meta(ctx: &mut Ctx, id: i64, key: &str) -> Result<Value> {
    let p = ctx.table_prefix();
    let rows = ctx
        .query_column(&format!(
            "SELECT meta_value FROM {p}postmeta WHERE post_id = {id} AND meta_key = '{key}' ORDER BY meta_id ASC LIMIT 1"
        ))
        .map_err(|e| e.to_string())?;
    Ok(rows.first().map_or(Value::String(Vec::new()), |v| {
        wprs_php::storage::decode_stored(v)
    }))
}

fn meta_bytes(ctx: &mut Ctx, id: i64, key: &str) -> Result<Vec<u8>> {
    match post_meta(ctx, id, key)? {
        Value::String(s) => Ok(s),
        Value::Int(n) => Ok(n.to_string().into_bytes()),
        _ => unsupported("non-string menu item meta"),
    }
}

fn filtered(ctx: &mut Ctx, hook: &str, value: Vec<u8>) -> Result<Vec<u8>> {
    match wprs_hooks::apply_filters(ctx, hook, Value::String(value), &[]) {
        Value::String(s) => Ok(s),
        _ => unsupported(&format!("non-string {hook} results")),
    }
}

/// wp_trim_words( $text, 200 ).
fn trim_words(ctx: &mut Ctx, value: &[u8]) -> Result<Vec<u8>> {
    wprs_formatting::chars::wp_trim_words(ctx, value, 200, None).map_err(|e| format!("{e:?}"))
}

/// wp_setup_nav_menu_item() for a nav_menu_item post (in the admin).
fn setup_menu_item(ctx: &mut Ctx, post: &Row) -> Result<Item> {
    let id = int(&field(post, "ID"));
    let mut item = Item {
        id,
        db_id: id,
        menu_item_parent: int(&meta_bytes(ctx, id, "_menu_item_menu_item_parent")?),
        object_id: int(&meta_bytes(ctx, id, "_menu_item_object_id")?),
        object: meta_bytes(ctx, id, "_menu_item_object")?,
        kind: meta_bytes(ctx, id, "_menu_item_type")?,
        menu_order: int(&field(post, "menu_order")),
        post_status: field(post, "post_status"),
        post_excerpt: field(post, "post_excerpt"),
        post_type: Some(b"nav_menu_item".to_vec()),
        post_title: field(post, "post_title"),
        ..Item::default()
    };
    let post_title = item.post_title.clone();
    match item.kind.as_slice() {
        b"post_type" => {
            let object = lossy(&item.object);
            match post_type_labels(&object) {
                Ok(labels) => {
                    item.type_label = labels.singular.into();
                    if let Some(menu_post) = get_post(ctx, item.object_id)? {
                        let states = post_states(ctx, &menu_post)?;
                        if !states.is_empty() {
                            item.type_label = states.join(", ");
                        }
                    }
                }
                Err(_) => return unsupported("menu items for other post types"),
            }
            let original = get_post(ctx, item.object_id)?;
            if original
                .as_ref()
                .is_some_and(|p| field(p, "post_status") == b"trash")
            {
                item.invalid = true;
            }
            let original_title = match &original {
                Some(original) => {
                    item.url = permalink(ctx, original)?;
                    the_title_filter(ctx, &field(original, "post_title"), item.object_id)?
                }
                None => {
                    item.invalid = true;
                    Vec::new()
                }
            };
            let original_title = if original_title.is_empty() {
                format!("#{} (no title)", item.object_id).into_bytes()
            } else {
                original_title
            };
            item.title = if post_title.is_empty() {
                original_title
            } else {
                post_title
            };
        }
        b"taxonomy" => {
            let taxonomy = lossy(&item.object);
            match taxonomy_labels(&taxonomy) {
                Ok(labels) => item.type_label = labels.singular.into(),
                Err(_) => return unsupported("menu items for other taxonomies"),
            }
            let original_title = match term(ctx, item.object_id, &taxonomy)? {
                Some(t) => {
                    item.url = term_link(ctx, &t)?;
                    term_name(ctx, &t, &taxonomy)?
                }
                None => {
                    item.invalid = true;
                    Vec::new()
                }
            };
            let original_title = if original_title.is_empty() {
                format!("#{} (no title)", item.object_id).into_bytes()
            } else {
                original_title
            };
            item.title = if post_title.is_empty() {
                original_title
            } else {
                post_title
            };
        }
        b"post_type_archive" => return unsupported("post type archive menu items"),
        _ => {
            item.type_label = "Custom Link".into();
            item.title = post_title;
            item.url = meta_bytes(ctx, id, "_menu_item_url")?;
        }
    }
    item.target = meta_bytes(ctx, id, "_menu_item_target")?;
    item.attr_title = filtered(ctx, "nav_menu_attr_title", field(post, "post_excerpt"))?;
    let trimmed = trim_words(ctx, &field(post, "post_content"))?;
    item.description = filtered(ctx, "nav_menu_description", trimmed)?;
    item.classes = match post_meta(ctx, id, "_menu_item_classes")? {
        Value::Array(list) => list
            .iter()
            .map(|(_, v)| match v {
                Value::String(s) => Ok(s.clone()),
                _ => unsupported("non-string menu item classes"),
            })
            .collect::<Result<Vec<_>>>()?,
        Value::String(s) => vec![s],
        _ => return unsupported("non-array menu item classes"),
    };
    item.xfn = meta_bytes(ctx, id, "_menu_item_xfn")?;
    Ok(item)
}

fn the_title_filter(ctx: &mut Ctx, title: &[u8], id: i64) -> Result<Vec<u8>> {
    match wprs_hooks::apply_filters(ctx, "the_title", text(title), &[Value::Int(id)]) {
        Value::String(s) => Ok(s),
        _ => unsupported("non-string the_title results"),
    }
}

/// A term's name as get_term() returns it (post formats are named by
/// get_post_format_string()).
fn term_name(ctx: &mut Ctx, term: &Row, taxonomy: &str) -> Result<Vec<u8>> {
    let _ = ctx;
    if taxonomy != "post_format" {
        return Ok(field(term, "name"));
    }
    let slug = field(term, "slug");
    let format = slug.strip_prefix(b"post-format-").unwrap_or(&slug);
    Ok(match format {
        b"aside" => b"Aside".to_vec(),
        b"chat" => b"Chat".to_vec(),
        b"gallery" => b"Gallery".to_vec(),
        b"link" => b"Link".to_vec(),
        b"image" => b"Image".to_vec(),
        b"quote" => b"Quote".to_vec(),
        b"status" => b"Status".to_vec(),
        b"video" => b"Video".to_vec(),
        b"audio" => b"Audio".to_vec(),
        b"standard" => b"Standard".to_vec(),
        _ => field(term, "name"),
    })
}

/// wp_setup_nav_menu_item() for a post of another type.
fn setup_post(ctx: &mut Ctx, post: &Row) -> Result<Item> {
    let id = int(&field(post, "ID"));
    let post_type = field(post, "post_type");
    let labels = post_type_labels(&lossy(&post_type))?;
    let mut post_title = field(post, "post_title");
    if post_title.is_empty() {
        post_title = format!("#{id} (no title)").into_bytes();
    }
    let attr_title = filtered(ctx, "nav_menu_attr_title", Vec::new())?;
    let description = filtered(ctx, "nav_menu_description", Vec::new())?;
    Ok(Item {
        id,
        object_id: id,
        object: post_type.clone(),
        kind: b"post_type".to_vec(),
        type_label: labels.singular.into(),
        title: post_title.clone(),
        url: permalink(ctx, post)?,
        attr_title,
        description,
        post_status: field(post, "post_status"),
        parent: int(&field(post, "post_parent")),
        post_type: Some(post_type.clone()),
        post_title,
        page: (post_type == b"page").then(|| post.clone()),
        ..Item::default()
    })
}

/// wp_setup_nav_menu_item() for a term.
fn setup_term(ctx: &mut Ctx, row: &Row, taxonomy: &str) -> Result<Item> {
    let labels = taxonomy_labels(taxonomy)?;
    let id = int(&field(row, "term_id"));
    require_unhooked(ctx, "term_description")?;
    Ok(Item {
        id,
        object_id: id,
        object: taxonomy.as_bytes().to_vec(),
        kind: b"taxonomy".to_vec(),
        type_label: labels.singular.into(),
        title: term_name(ctx, row, taxonomy)?,
        url: term_link(ctx, row)?,
        description: field(row, "description"),
        parent: int(&field(row, "parent")),
        ..Item::default()
    })
}

/// Walker::walk() with max_depth 0, by the walker's db_fields: Some((id,
/// parent)) per element for a hierarchical walk, None for a flat one.
/// Returns ( element, depth ) events with level changes.
enum Step {
    Start(usize, i64),
    End,
    StartLvl(i64),
    EndLvl(i64),
}

fn walk(keys: &[(i64, i64)], hierarchical: bool) -> Vec<Step> {
    let mut steps = Vec::new();
    if keys.is_empty() {
        return steps;
    }
    if !hierarchical {
        for i in 0..keys.len() {
            steps.push(Step::Start(i, 0));
            steps.push(Step::End);
        }
        return steps;
    }
    let mut top = Vec::new();
    let mut children: Vec<(i64, Vec<usize>)> = Vec::new();
    let push_child = |children: &mut Vec<(i64, Vec<usize>)>, parent: i64, i: usize| match children
        .iter_mut()
        .find(|(p, _)| *p == parent)
    {
        Some((_, list)) => list.push(i),
        None => children.push((parent, vec![i])),
    };
    for (i, (_, parent)) in keys.iter().enumerate() {
        if *parent == 0 {
            top.push(i);
        } else {
            push_child(&mut children, *parent, i);
        }
    }
    if top.is_empty() {
        let root_parent = keys[0].1;
        children.clear();
        for (i, (_, parent)) in keys.iter().enumerate() {
            if *parent == root_parent {
                top.push(i);
            } else {
                push_child(&mut children, *parent, i);
            }
        }
    }
    fn display(
        i: usize,
        depth: i64,
        keys: &[(i64, i64)],
        children: &mut Vec<(i64, Vec<usize>)>,
        nested: bool,
        steps: &mut Vec<Step>,
    ) {
        steps.push(Step::Start(i, depth));
        let id = keys[i].0;
        if nested && let Some(at) = children.iter().position(|(p, _)| *p == id) {
            let (_, list) = children.remove(at);
            let mut new_level = false;
            for child in list {
                if !new_level {
                    new_level = true;
                    steps.push(Step::StartLvl(depth));
                }
                display(child, depth + 1, keys, children, true, steps);
            }
            if new_level {
                steps.push(Step::EndLvl(depth));
            }
        }
        steps.push(Step::End);
    }
    for i in top {
        display(i, 0, keys, &mut children, true, &mut steps);
    }
    // Orphans: display_element( $op, array(), 1, 0, ... ).
    let orphans: Vec<usize> = children.into_iter().flat_map(|(_, list)| list).collect();
    let mut none = Vec::new();
    for i in orphans {
        display(i, 0, keys, &mut none, false, &mut steps);
    }
    steps
}

/// The request's globals the meta boxes share.
struct State {
    placeholder: i64,
    selected: i64,
    /// True during admin-ajax where $nav_menu_selected_id is unset (null):
    /// disabled() is empty AND tab URLs are empty.
    ajax: bool,
}

impl State {
    fn next_placeholder(&mut self) -> i64 {
        self.placeholder = if self.placeholder < 0 {
            self.placeholder - 1
        } else {
            -1
        };
        self.placeholder
    }
    /// wp_nav_menu_disabled_check( $nav_menu_selected_id ): disabled( $id, 0 ).
    fn disabled(&self) -> &'static str {
        if !self.ajax && self.selected == 0 {
            " disabled='disabled'"
        } else {
            ""
        }
    }
}

/// walk_nav_menu_tree() with Walker_Nav_Menu_Checklist.
fn checklist(
    ctx: &mut Ctx,
    state: &mut State,
    items: &[Item],
    hierarchical: bool,
) -> Result<String> {
    let keys: Vec<(i64, i64)> = items.iter().map(|i| (i.id, i.parent)).collect();
    let mut out = String::new();
    for step in walk(&keys, hierarchical) {
        match step {
            Step::StartLvl(depth) => {
                out.push_str(&format!(
                    "\n{}<ul class='children'>\n",
                    "\t".repeat(depth as usize)
                ));
            }
            Step::EndLvl(depth) => {
                out.push_str(&format!("\n{}</ul>", "\t".repeat(depth as usize)));
            }
            Step::End => out.push_str("</li>\n"),
            Step::Start(i, depth) => {
                let item = &items[i];
                let placeholder = state.next_placeholder();
                let possible_object_id = if item.post_type.as_deref() == Some(b"nav_menu_item") {
                    item.object_id
                } else {
                    placeholder
                };
                let possible_db_id = if item.id != 0 && possible_object_id > 0 {
                    item.id
                } else {
                    0
                };
                out.push_str(&"\t".repeat(depth as usize));
                out.push_str("<li><label class=\"menu-item-title\"><input type=\"checkbox\"");
                out.push_str(state.disabled());
                out.push_str(" class=\"menu-item-checkbox");
                if item.front_or_home {
                    out.push_str(" add-to-top");
                }
                let object_id = esc_attr(ctx, item.object_id.to_string().as_bytes())?;
                out.push_str(&format!(
                    "\" name=\"menu-item[{possible_object_id}][menu-item-object-id]\" value=\"{object_id}\" /> "
                ));
                let title = if item.post_type.is_some() {
                    the_title_filter(ctx, &item.post_title, item.id)?
                } else {
                    item.title.clone()
                };
                out.push_str(&esc_html(ctx, &title)?);
                if let Some(page) = &item.page {
                    let states = post_states(ctx, page)?;
                    if !states.is_empty() {
                        out.push_str(" &mdash; ");
                        let n = states.len();
                        for (k, s) in states.iter().enumerate() {
                            let sep = if k + 1 < n { ", " } else { "" };
                            out.push_str(&format!("<span class='post-state'>{s}{sep}</span>"));
                        }
                    }
                }
                out.push_str("</label>");
                let p = possible_object_id;
                let object = esc_attr(ctx, &item.object)?;
                let parent = if item.parent_empty {
                    String::new()
                } else {
                    esc_attr(ctx, item.menu_item_parent.to_string().as_bytes())?
                };
                let kind = esc_attr(ctx, &item.kind)?;
                let url = esc_url(ctx, &item.url)?;
                let target = esc_attr(ctx, &item.target)?;
                let classes: Vec<u8> = item.classes.join(&b' ');
                out.push_str(&format!(
                    "<input type=\"hidden\" class=\"menu-item-db-id\" name=\"menu-item[{p}][menu-item-db-id]\" value=\"{possible_db_id}\" /><input type=\"hidden\" class=\"menu-item-object\" name=\"menu-item[{p}][menu-item-object]\" value=\"{object}\" /><input type=\"hidden\" class=\"menu-item-parent-id\" name=\"menu-item[{p}][menu-item-parent-id]\" value=\"{parent}\" /><input type=\"hidden\" class=\"menu-item-type\" name=\"menu-item[{p}][menu-item-type]\" value=\"{kind}\" /><input type=\"hidden\" class=\"menu-item-title\" name=\"menu-item[{p}][menu-item-title]\" value=\"{}\" /><input type=\"hidden\" class=\"menu-item-url\" name=\"menu-item[{p}][menu-item-url]\" value=\"{url}\" /><input type=\"hidden\" class=\"menu-item-target\" name=\"menu-item[{p}][menu-item-target]\" value=\"{target}\" /><input type=\"hidden\" class=\"menu-item-attr-title\" name=\"menu-item[{p}][menu-item-attr-title]\" value=\"{}\" /><input type=\"hidden\" class=\"menu-item-classes\" name=\"menu-item[{p}][menu-item-classes]\" value=\"{}\" /><input type=\"hidden\" class=\"menu-item-xfn\" name=\"menu-item[{p}][menu-item-xfn]\" value=\"{}\" />",
                    specialchars(&item.title),
                    specialchars(&item.attr_title),
                    specialchars(&classes),
                    specialchars(&item.xfn),
                ));
            }
        }
    }
    Ok(out)
}

fn query_posts(ctx: &mut Ctx, sql: &str) -> Result<Vec<Row>> {
    ctx.query_rows(sql).map_err(|e| e.to_string())
}

/// paginate_links() for a meta box's View All tab (current page 1).
fn page_links(ctx: &mut Ctx, base: &str, total: i64) -> Result<String> {
    if total < 2 {
        return Ok(String::new());
    }
    let current = 1;
    let (end_size, mid_size) = (1, 2);
    let mut links = Vec::new();
    let link = |ctx: &mut Ctx, n: i64| -> Result<String> {
        esc_url(ctx, base.replace("%#%", &n.to_string()).as_bytes())
    };
    let number = |n: i64| format!("<span class=\"screen-reader-text\">Page</span> {n}");
    let mut dots = false;
    for n in 1..=total {
        if n == current {
            links.push(format!(
                "<span aria-current=\"page\" class=\"page-numbers current\">{}</span>",
                number(n)
            ));
            dots = true;
        } else if n <= end_size
            || (n >= current - mid_size && n <= current + mid_size)
            || n > total - end_size
        {
            let href = link(ctx, n)?;
            links.push(format!(
                "<a class=\"page-numbers\" href=\"{href}\">{}</a>",
                number(n)
            ));
            dots = true;
        } else if dots {
            links.push("<span class=\"page-numbers dots\">&hellip;</span>".into());
            dots = false;
        }
    }
    let href = link(ctx, current + 1)?;
    links.push(format!(
        "<a class=\"next page-numbers\" href=\"{href}\"><span aria-label=\"Next page\">&raquo;</span></a>"
    ));
    Ok(links.join("\n"))
}

/// add_query_arg( $args ) on the request URI.
fn request_arg(ctx: &mut Ctx, args: &[(&str, &str)]) -> Result<String> {
    let uri = ctx.request_uri.clone();
    let values: Vec<(&str, Value)> = args.iter().map(|(k, v)| (*k, text(v.as_bytes()))).collect();
    Ok(lossy(&login::add_query_arg(ctx, &values, &uri)?))
}

fn form_referer(ctx: &mut Ctx) -> Result<String> {
    let uri = ctx.request_uri.clone();
    let url = login::add_query_arg(ctx, &[("_wp_http_referer", Value::Bool(false))], &uri)?;
    esc_url(ctx, &url)
}

/// The removed_args the box tab URLs drop (remove_query_arg()).
fn tab_url(ctx: &mut Ctx, state: &State, tab: &str, value: &str) -> Result<String> {
    if state.ajax || state.selected == 0 {
        return Ok(String::new());
    }
    let uri = ctx.request_uri.clone();
    let mut args: Vec<(&str, Value)> = [
        "action",
        "customlink-tab",
        "edit-menu-item",
        "menu-item",
        "page-tab",
        "_wpnonce",
    ]
    .iter()
    .map(|k| (*k, Value::Bool(false)))
    .collect();
    args.push((tab, text(value.as_bytes())));
    Ok(lossy(&login::add_query_arg(ctx, &args, &uri)?))
}

fn tabs_li(current: bool) -> &'static str {
    if current { " class=\"tabs\"" } else { "" }
}

fn panel_class(current: bool) -> &'static str {
    if current {
        "tabs-panel-active"
    } else {
        "tabs-panel-inactive"
    }
}

/// wp_nav_menu_item_post_type_meta_box() for the default (unpaged,
/// unsearched) request.
fn post_type_box(
    ctx: &mut Ctx,
    _admin: &mut Admin,
    state: &mut State,
    name: &str,
) -> Result<String> {
    post_type_box_inner(ctx, state, name)
}

fn post_type_box_inner(ctx: &mut Ctx, state: &mut State, name: &str) -> Result<String> {
    let labels = post_type_labels(name)?;
    let hierarchical = name == "page";
    let tab_name = format!("{name}-tab");
    let p = ctx.table_prefix();
    let mut important: Vec<Item> = Vec::new();
    let mut suppress: Vec<i64> = Vec::new();
    if name == "page" {
        let front = if option_bytes(ctx, "show_on_front")? == b"page" {
            int(&option_bytes(ctx, "page_on_front")?)
        } else {
            0
        };
        let front_obj = if front != 0 {
            get_post(ctx, front)?
        } else {
            None
        };
        match front_obj {
            Some(front_post) => {
                let mut item = setup_post(ctx, &front_post)?;
                item.front_or_home = true;
                suppress.push(item.id);
                important.push(item);
            }
            None => {
                let placeholder = state.next_placeholder();
                let home = lossy(
                    &wprs_feeds::links::home_url(ctx, b"/", Value::Null)
                        .map_err(|e| format!("{e:?}"))?,
                );
                let attr_title = filtered(ctx, "nav_menu_attr_title", Vec::new())?;
                let trimmed = trim_words(ctx, b"")?;
                let description = filtered(ctx, "nav_menu_description", trimmed)?;
                important.push(Item {
                    id: 0,
                    object_id: placeholder,
                    kind: b"custom".to_vec(),
                    type_label: "Custom Link".into(),
                    title: b"Home".to_vec(),
                    url: home.into_bytes(),
                    attr_title,
                    description,
                    classes: vec![Vec::new()],
                    post_type: Some(b"nav_menu_item".to_vec()),
                    post_title: b"Home".to_vec(),
                    front_or_home: true,
                    parent_empty: true,
                    ..Item::default()
                });
            }
        }
        if option_bytes(ctx, "show_on_front")? == b"page" {
            let posts_page = int(&option_bytes(ctx, "page_for_posts")?);
            if posts_page != 0
                && let Some(posts_post) = get_post(ctx, posts_page)?
            {
                let item = setup_post(ctx, &posts_post)?;
                suppress.push(item.id);
                important.push(item);
            }
        }
        let privacy = int(&option_bytes(ctx, "wp_page_for_privacy_policy")?);
        if privacy != 0
            && let Some(privacy_post) = get_post(ctx, privacy)?
            && field(&privacy_post, "post_status") == b"publish"
        {
            let item = setup_post(ctx, &privacy_post)?;
            suppress.push(item.id);
            important.push(item);
        }
    }
    // _wp_nav_menu_meta_box_object() (the default nav_menu_meta_box_object
    // filter): published posts only; pages by menu order, then title.
    let where_base =
        format!("1=1 AND {p}posts.post_type = '{name}' AND (({p}posts.post_status = 'publish'))");
    let order = if name == "page" {
        format!("{p}posts.menu_order ASC, {p}posts.post_title ASC")
    } else {
        format!("{p}posts.post_title ASC")
    };
    let not_in = if suppress.is_empty() {
        String::new()
    } else {
        format!(
            " AND {p}posts.ID NOT IN ({})",
            suppress
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(",")
        )
    };
    let count = |ctx: &mut Ctx, not_in: &str| -> Result<i64> {
        Ok(ctx
            .query_column(&format!(
                "SELECT COUNT(*) FROM {p}posts WHERE {where_base}{not_in}"
            ))
            .map_err(|e| e.to_string())?
            .first()
            .map_or(0, |v| int(v)))
    };
    let mut found = count(ctx, &not_in)?;
    let mut not_in_used = not_in.clone();
    let mut all_posts: Vec<Item> = Vec::new();
    if found == 0 {
        if !suppress.is_empty() {
            not_in_used = String::new();
            found = count(ctx, "")?;
        } else {
            return Ok("<p>No items.</p>".into());
        }
    }
    let rows = query_posts(
        ctx,
        &format!(
            "SELECT {p}posts.* FROM {p}posts WHERE {where_base}{not_in_used} ORDER BY {order} LIMIT 0, 50"
        ),
    )?;
    let used_important = not_in_used == not_in && !important.is_empty();
    let num_pages = (found + 49) / 50;
    let base = request_arg(
        ctx,
        &[
            (&tab_name, "all"),
            ("paged", "%#%"),
            ("item-type", "post_type"),
            ("item-object", name),
        ],
    )?;
    let page_links = page_links(ctx, &base, num_pages)?;
    let recent_rows = query_posts(
        ctx,
        &format!(
            "SELECT {p}posts.* FROM {p}posts WHERE {where_base}{not_in_used} ORDER BY {p}posts.post_date DESC LIMIT 0, 15"
        ),
    )?;
    for hook in [
        format!("nav_menu_items_{name}_recent"),
        format!("nav_menu_items_{name}"),
    ] {
        require_unhooked(ctx, &hook)?;
    }
    let most_recent_url = tab_url(ctx, state, &tab_name, "most-recent")?;
    let view_all_url = tab_url(ctx, state, &tab_name, "all")?;
    let search_url = tab_url(ctx, state, &tab_name, "search")?;
    let mut out = format!(
        "\t<div id=\"posttype-{name}\" class=\"posttypediv\">\n\t\t<ul id=\"posttype-{name}-tabs\" class=\"posttype-tabs add-menu-item-tabs\">\n\t\t\t<li {}>\n\t\t\t\t<a class=\"nav-tab-link\"\n\t\t\t\t\tdata-type=\"tabs-panel-posttype-{name}-most-recent\"\n\t\t\t\t\thref=\"{}\"\n\t\t\t\t>\n\t\t\t\t\tMost Recent\t\t\t\t</a>\n\t\t\t</li>\n\t\t\t<li {}>\n\t\t\t\t<a class=\"nav-tab-link\"\n\t\t\t\t\tdata-type=\"{name}-all\"\n\t\t\t\t\thref=\"{}\"\n\t\t\t\t>\n\t\t\t\t\tView All\t\t\t\t</a>\n\t\t\t</li>\n\t\t\t<li {}>\n\t\t\t\t<a class=\"nav-tab-link\"\n\t\t\t\t\tdata-type=\"tabs-panel-posttype-{name}-search\"\n\t\t\t\t\thref=\"{}\"\n\t\t\t\t>\n\t\t\t\t\tSearch\t\t\t\t</a>\n\t\t\t</li>\n\t\t</ul><!-- .posttype-tabs -->\n\n",
        tabs_li(true),
        esc_url(
            ctx,
            format!("{most_recent_url}#tabs-panel-posttype-{name}-most-recent").as_bytes()
        )?,
        tabs_li(false),
        esc_url(ctx, format!("{view_all_url}#{name}-all").as_bytes())?,
        tabs_li(false),
        esc_url(
            ctx,
            format!("{search_url}#tabs-panel-posttype-{name}-search").as_bytes()
        )?,
    );
    out.push_str(&format!(
        "\t\t<div id=\"tabs-panel-posttype-{name}-most-recent\"\n\t\t\tclass=\"tabs-panel {}\"\n\t\t\trole=\"region\" aria-label=\"Most Recent\" tabindex=\"0\"\n\t\t>\n\t\t\t<ul id=\"{name}checklist-most-recent\"\n\t\t\t\tclass=\"categorychecklist form-no-clear\"\n\t\t\t>\n\t\t\t\t",
        panel_class(true)
    ));
    let mut recent = Vec::new();
    for row in &recent_rows {
        recent.push(setup_post(ctx, row)?);
    }
    out.push_str(&checklist(ctx, state, &recent, hierarchical)?);
    out.push_str("\t\t\t</ul>\n\t\t</div><!-- /.tabs-panel -->\n\n");
    out.push_str(&format!(
        "\t\t<div id=\"tabs-panel-posttype-{name}-search\"\n\t\t\tclass=\"tabs-panel {}\"\n\t\t\trole=\"region\" aria-label=\"{}\" tabindex=\"0\"\n\t\t>\n\t\t\t\t\t\t<p class=\"quick-search-wrap\">\n\t\t\t\t<label for=\"quick-search-posttype-{name}\" class=\"screen-reader-text\">\n\t\t\t\t\tSearch\t\t\t\t</label>\n\t\t\t\t<input type=\"search\"{}\t\t\t\t\tclass=\"quick-search\" value=\"\"\n\t\t\t\t\tname=\"quick-search-posttype-{name}\"\n\t\t\t\t\tid=\"quick-search-posttype-{name}\"\n\t\t\t\t/>\n\t\t\t\t<span class=\"spinner\"></span>\n\t\t\t\t<input type=\"submit\" name=\"submit\" id=\"submit-quick-search-posttype-{name}\" class=\"button button-small quick-search-submit hide-if-js\" value=\"Search\"  />\t\t\t</p>\n\n\t\t\t<ul id=\"{name}-search-checklist\"\n\t\t\t\tdata-wp-lists=\"list:{name}\"\n\t\t\t\tclass=\"categorychecklist form-no-clear\"\n\t\t\t>\n\t\t\t\t\t\t</ul>\n\t\t</div><!-- /.tabs-panel -->\n\n",
        panel_class(false),
        esc_attr(ctx, labels.search_items.as_bytes())?,
        state.disabled(),
    ));
    out.push_str(&format!(
        "\t\t<div id=\"{name}-all\"\n\t\t\tclass=\"tabs-panel tabs-panel-view-all {}\"\n\t\t\trole=\"region\" aria-label=\"{}\" tabindex=\"0\"\n\t\t>\n\t\t\t",
        panel_class(false),
        esc_attr(ctx, labels.all_items.as_bytes())?,
    ));
    if !page_links.is_empty() {
        out.push_str(&format!(
            "<div class=\"add-menu-item-pagelinks\">\n\t\t\t\t\t{page_links}\t\t\t\t</div>\n\t\t\t"
        ));
    }
    out.push_str(&format!(
        "\n\t\t\t<ul id=\"{name}checklist\"\n\t\t\t\tdata-wp-lists=\"list:{name}\"\n\t\t\t\tclass=\"categorychecklist form-no-clear\"\n\t\t\t>\n\t\t\t\t"
    ));
    if used_important {
        all_posts.extend(important);
    }
    for row in &rows {
        all_posts.push(setup_post(ctx, row)?);
    }
    out.push_str(&checklist(ctx, state, &all_posts, hierarchical)?);
    out.push_str("\t\t\t</ul>\n\n\t\t\t");
    if !page_links.is_empty() {
        out.push_str(&format!(
            "<div class=\"add-menu-item-pagelinks\">\n\t\t\t\t\t{page_links}\t\t\t\t</div>\n\t\t\t"
        ));
    }
    out.push_str("\t\t</div><!-- /.tabs-panel -->\n\n");
    out.push_str(&button_controls(
        &format!("posttype-{name}"),
        &tab_name,
        state,
        "add-post-type-menu-item",
        &format!("submit-posttype-{name}"),
    ));
    out.push_str("\n\t</div><!-- /.posttypediv -->\n\t");
    Ok(out)
}

fn button_controls(
    items_type: &str,
    tab_name: &str,
    state: &State,
    submit_name: &str,
    submit_id: &str,
) -> String {
    let disabled = state.disabled();
    format!(
        "\t\t<p class=\"button-controls\" data-items-type=\"{items_type}\">\n\t\t\t<span class=\"list-controls hide-if-no-js\">\n\t\t\t\t<input type=\"checkbox\"{disabled}\t\t\t\t\tid=\"{tab_name}\" class=\"select-all\"\n\t\t\t\t/>\n\t\t\t\t<label for=\"{tab_name}\">Select All</label>\n\t\t\t</span>\n\n\t\t\t<span class=\"add-to-menu\">\n\t\t\t\t<input type=\"submit\"{disabled}\t\t\t\t\tclass=\"button submit-add-to-menu right\" value=\"Add to Menu\"\n\t\t\t\t\tname=\"{submit_name}\" id=\"{submit_id}\"\n\t\t\t\t/>\n\t\t\t\t<span class=\"spinner\"></span>\n\t\t\t</span>\n\t\t</p>\n"
    )
}

/// get_terms( $taxonomy ) rows for a SQL tail (ordering and limits).
fn terms(ctx: &mut Ctx, taxonomy: &str, filter: &str, tail: &str) -> Result<Vec<Row>> {
    let p = ctx.table_prefix();
    ctx.query_rows(&format!(
        "SELECT t.*, tt.* FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE tt.taxonomy IN ('{taxonomy}'){filter} {tail}"
    ))
    .map_err(|e| e.to_string())
}

/// wp_nav_menu_item_taxonomy_meta_box() for the default request.
fn taxonomy_box(ctx: &mut Ctx, state: &mut State, name: &str) -> Result<String> {
    let labels = taxonomy_labels(name)?;
    for hook in [
        "get_terms",
        "get_terms_args",
        "terms_clauses",
        "get_terms_orderby",
        "list_terms_exclusions",
        "get_term",
        &format!("get_{name}"),
    ] {
        require_unhooked(ctx, hook)?;
    }
    let hierarchical = name == "category";
    let tab_name = format!("{name}-tab");
    let rows = terms(ctx, name, "", "ORDER BY t.name ASC LIMIT 50")?;
    if rows.is_empty() {
        return Ok("<p>No items.</p>".into());
    }
    let p = ctx.table_prefix();
    let total = ctx
        .query_column(&format!("SELECT COUNT(*) FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE tt.taxonomy IN ('{name}')"))
        .map_err(|e| e.to_string())?
        .first()
        .map_or(0, |v| int(v));
    let num_pages = (total + 49) / 50;
    let base = request_arg(
        ctx,
        &[
            (&tab_name, "all"),
            ("paged", "%#%"),
            ("item-type", "taxonomy"),
            ("item-object", name),
        ],
    )?;
    let page_links = page_links(ctx, &base, num_pages)?;
    let most_used_url = tab_url(ctx, state, &tab_name, "most-used")?;
    let view_all_url = tab_url(ctx, state, &tab_name, "all")?;
    let search_url = tab_url(ctx, state, &tab_name, "search")?;
    let mut out = format!(
        "\t<div id=\"taxonomy-{name}\" class=\"taxonomydiv\">\n\t\t<ul id=\"taxonomy-{name}-tabs\" class=\"taxonomy-tabs add-menu-item-tabs\">\n\t\t\t<li {}>\n\t\t\t\t<a class=\"nav-tab-link\"\n\t\t\t\t\tdata-type=\"tabs-panel-{name}-pop\"\n\t\t\t\t\thref=\"{}\"\n\t\t\t\t>\n\t\t\t\t\t{}\t\t\t\t</a>\n\t\t\t</li>\n\t\t\t<li {}>\n\t\t\t\t<a class=\"nav-tab-link\"\n\t\t\t\t\tdata-type=\"tabs-panel-{name}-all\"\n\t\t\t\t\thref=\"{}\"\n\t\t\t\t>\n\t\t\t\t\tView All\t\t\t\t</a>\n\t\t\t</li>\n\t\t\t<li {}>\n\t\t\t\t<a class=\"nav-tab-link\"\n\t\t\t\t\tdata-type=\"tabs-panel-search-taxonomy-{name}\"\n\t\t\t\t\thref=\"{}\"\n\t\t\t\t>\n\t\t\t\t\tSearch\t\t\t\t</a>\n\t\t\t</li>\n\t\t</ul><!-- .taxonomy-tabs -->\n\n",
        tabs_li(true),
        esc_url(
            ctx,
            format!("{most_used_url}#tabs-panel-{name}-pop").as_bytes()
        )?,
        esc_html(ctx, labels.most_used.as_bytes())?,
        tabs_li(false),
        esc_url(
            ctx,
            format!("{view_all_url}#tabs-panel-{name}-all").as_bytes()
        )?,
        tabs_li(false),
        esc_url(
            ctx,
            format!("{search_url}#tabs-panel-search-taxonomy-{name}").as_bytes()
        )?,
    );
    out.push_str(&format!(
        "\t\t<div id=\"tabs-panel-{name}-pop\"\n\t\t\tclass=\"tabs-panel {}\"\n\t\t\trole=\"region\" aria-label=\"{}\" tabindex=\"0\"\n\t\t>\n\t\t\t<ul id=\"{name}checklist-pop\"\n\t\t\t\tclass=\"categorychecklist form-no-clear\"\n\t\t\t>\n\t\t\t\t",
        panel_class(true),
        esc_attr(ctx, labels.most_used.as_bytes())?,
    ));
    // Most used: hide_empty, by count, ten, flat.
    let popular_rows = terms(
        ctx,
        name,
        " AND tt.count > 0",
        "ORDER BY tt.count DESC LIMIT 10",
    )?;
    let mut popular = Vec::new();
    for row in &popular_rows {
        popular.push(setup_term(ctx, row, name)?);
    }
    out.push_str(&checklist(ctx, state, &popular, hierarchical)?);
    out.push_str("\t\t\t</ul>\n\t\t</div><!-- /.tabs-panel -->\n\n");
    out.push_str(&format!(
        "\t\t<div id=\"tabs-panel-{name}-all\"\n\t\t\tclass=\"tabs-panel tabs-panel-view-all {}\"\n\t\t\trole=\"region\" aria-label=\"{}\" tabindex=\"0\"\n\t\t>\n\t\t\t",
        panel_class(false),
        esc_attr(ctx, labels.all_items.as_bytes())?,
    ));
    if !page_links.is_empty() {
        out.push_str(&format!(
            "<div class=\"add-menu-item-pagelinks\">\n\t\t\t\t\t{page_links}\t\t\t\t</div>\n\t\t\t"
        ));
    }
    out.push_str(&format!(
        "\n\t\t\t<ul id=\"{name}checklist\"\n\t\t\t\tdata-wp-lists=\"list:{name}\"\n\t\t\t\tclass=\"categorychecklist form-no-clear\"\n\t\t\t>\n\t\t\t\t"
    ));
    let mut all = Vec::new();
    for row in &rows {
        all.push(setup_term(ctx, row, name)?);
    }
    out.push_str(&checklist(ctx, state, &all, hierarchical)?);
    out.push_str("\t\t\t</ul>\n\n\t\t\t");
    if !page_links.is_empty() {
        out.push_str(&format!(
            "<div class=\"add-menu-item-pagelinks\">\n\t\t\t\t\t{page_links}\t\t\t\t</div>\n\t\t\t"
        ));
    }
    out.push_str("\t\t</div><!-- /.tabs-panel -->\n\n");
    out.push_str(&format!(
        "\t\t<div id=\"tabs-panel-search-taxonomy-{name}\"\n\t\t\tclass=\"tabs-panel {}\"\n\t\t\trole=\"region\" aria-label=\"{}\" tabindex=\"0\">\n\t\t\t\t\t\t<p class=\"quick-search-wrap\">\n\t\t\t\t<label for=\"quick-search-taxonomy-{name}\" class=\"screen-reader-text\">\n\t\t\t\t\tSearch\t\t\t\t</label>\n\t\t\t\t<input type=\"search\"\n\t\t\t\t\tclass=\"quick-search\" value=\"\"\n\t\t\t\t\tname=\"quick-search-taxonomy-{name}\"\n\t\t\t\t\tid=\"quick-search-taxonomy-{name}\"\n\t\t\t\t/>\n\t\t\t\t<span class=\"spinner\"></span>\n\t\t\t\t<input type=\"submit\" name=\"submit\" id=\"submit-quick-search-taxonomy-{name}\" class=\"button button-small quick-search-submit hide-if-js\" value=\"Search\"  />\t\t\t</p>\n\n\t\t\t<ul id=\"{name}-search-checklist\"\n\t\t\t\tdata-wp-lists=\"list:{name}\"\n\t\t\t\tclass=\"categorychecklist form-no-clear\"\n\t\t\t>\n\t\t\t\t\t\t</ul>\n\t\t</div><!-- /.tabs-panel -->\n\n",
        panel_class(false),
        esc_attr(ctx, labels.search_items.as_bytes())?,
    ));
    out.push_str(&button_controls(
        &format!("taxonomy-{name}"),
        &tab_name,
        state,
        "add-taxonomy-menu-item",
        &format!("submit-taxonomy-{name}"),
    ));
    out.push_str("\n\t</div><!-- /.taxonomydiv -->\n\t");
    Ok(out)
}

/// wp_nav_menu_item_link_meta_box().
fn link_box(state: &mut State) -> String {
    let p = state.next_placeholder();
    let d = state.disabled();
    format!(
        "<div class=\"customlinkdiv\" id=\"customlinkdiv\">\n<input type=\"hidden\" value=\"custom\" name=\"menu-item[{p}][menu-item-type]\" />\n<p id=\"menu-item-url-wrap\" class=\"wp-clearfix\">\n<label for=\"custom-menu-item-url\">URL</label>\n<input id=\"custom-menu-item-url\" name=\"menu-item[{p}][menu-item-url]\" type=\"text\"{d} class=\"code menu-item-textbox form-required\" placeholder=\"https://\" />\n<span id=\"custom-url-error\" class=\"error-message\" style=\"display: none;\">Please provide a valid link.</span>\n</p>\n<p id=\"menu-item-name-wrap\" class=\"wp-clearfix\">\n<label for=\"custom-menu-item-name\">Link Text</label>\n<input id=\"custom-menu-item-name\" name=\"menu-item[{p}][menu-item-title]\" type=\"text\"{d} class=\"regular-text menu-item-textbox\" />\n</p>\n<p class=\"button-controls button-controls-customlinkdiv\">\n<span class=\"add-to-menu\">\n<input id=\"submit-customlinkdiv\" name=\"add-custom-menu-item\" type=\"submit\"{d} class=\"button submit-add-to-menu right\" value=\"Add to Menu\" />\n<span class=\"spinner\"></span>\n</span>\n</p>\n</div><!-- /.customlinkdiv -->\n"
    )
}

/// The registered meta boxes in do_accordion_sections() order: ( id,
/// title ). Pages are 'core' priority, the rest 'default'.
const BOXES: [(&str, &str); 6] = [
    ("add-post-type-page", "Pages"),
    ("add-post-type-post", "Posts"),
    ("add-custom-links", "Custom Links"),
    ("add-category", "Categories"),
    ("add-post_tag", "Tags"),
    ("add-post_format", "Formats"),
];

fn string_list(value: &Value) -> Option<Vec<String>> {
    match value {
        Value::Array(list) => Some(
            list.iter()
                .filter_map(|(_, v)| match v {
                    Value::String(s) => Some(lossy(s)),
                    _ => None,
                })
                .collect(),
        ),
        _ => None,
    }
}

fn list_value(items: &[&str]) -> Value {
    let mut array = PhpArray::new();
    for (i, item) in items.iter().enumerate() {
        array.insert(Key::Int(i as i64), text(item.as_bytes()));
    }
    Value::Array(array)
}

fn require_user_meta_hooks(ctx: &mut Ctx, key: &str) -> Result<()> {
    for hook in [
        format!("sanitize_user_meta_{key}"),
        format!("sanitize_user_meta_{key}_for_user"),
        "update_user_metadata".into(),
        "add_user_metadata".into(),
        "update_user_meta".into(),
        "updated_user_meta".into(),
        "add_user_meta".into(),
        "added_user_meta".into(),
    ] {
        require_unhooked(ctx, &hook)?;
    }
    Ok(())
}

fn update_user_meta(ctx: &mut Ctx, user: u64, key: &str, value: Value) -> Result<()> {
    require_user_meta_hooks(ctx, key)?;
    meta::update(ctx, MetaType::User, user, key.as_bytes(), value).map_err(|e| e.to_string())?;
    Ok(())
}

/// wp_get_nav_menus(): the nav_menu terms by name.
fn nav_menus(ctx: &mut Ctx) -> Result<Vec<Row>> {
    for hook in [
        "wp_get_nav_menus",
        "get_terms",
        "get_terms_args",
        "terms_clauses",
    ] {
        require_unhooked(ctx, hook)?;
    }
    terms(ctx, "nav_menu", "", "ORDER BY t.name ASC")
}

/// wp_html_excerpt( $name, 40, '&hellip;' ) for names without markup.
fn excerpt40(name: &[u8]) -> Result<String> {
    if name.contains(&b'<') {
        return unsupported("menu names with markup");
    }
    let name = lossy(name);
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= 40 {
        return Ok(name);
    }
    let cut: String = chars[..40].iter().collect();
    if cut.contains('&') {
        return unsupported("menu names with entities at the cut");
    }
    Ok(format!("{}&hellip;", cut.trim()))
}

/// Nonce checks in nav-menus.php's action switch.
fn check_write_nonce(
    ctx: &mut Ctx,
    admin: &Admin,
    request: &super::options::Request,
) -> Result<Option<Response>> {
    let Some(Value::String(action)) = request.request_value("action") else {
        return Ok(None);
    };
    let id = |field| request.request_value(field).unwrap_or(Value::Null).to_int();
    let (nonce_action, field) = match action.as_slice() {
        b"add-menu-item" => ("add-menu_item".into(), "menu-settings-column-nonce"),
        b"move-down-menu-item" | b"move-up-menu-item" => ("move-menu_item".into(), "_wpnonce"),
        b"delete-menu-item" => (format!("delete-menu_item_{}", id("menu-item")), "_wpnonce"),
        b"delete" => (format!("delete-nav_menu-{}", id("menu")), "_wpnonce"),
        b"delete_menus" => ("nav_menus_bulk_actions".into(), "_wpnonce"),
        b"update" => ("update-nav_menu".into(), "update-nav-menu-nonce"),
        _ => return Ok(None),
    };
    super::terms::check_admin_referer(ctx, admin, request, &nonce_action, field)
}

/// wp_get_nav_menu_object() resolves an ID first, then a slug, then a name.
fn bulk_menu_id(ctx: &mut Ctx, value: &Value) -> Result<Option<i64>> {
    if !value.to_bool() {
        return Ok(None);
    }
    let id = value.to_int();
    require_unhooked(ctx, "wp_get_nav_menu_object")?;
    if id != 0 && term(ctx, id, "nav_menu")?.is_some() {
        return Ok(Some(id));
    }
    let Value::String(value) = value else {
        return Ok(None);
    };
    let slug = wprs_formatting::slug::sanitize_title::<_, String>(ctx, value, b"")
        .map_err(|e| e.to_string())?;
    let name = super::options::unslash(value);
    for (column, value) in [("slug", slug), ("name", name)] {
        let value = lossy(&wprs_db::esc_sql(&value));
        let rows = terms(
            ctx,
            "nav_menu",
            &format!(" AND t.{column} = '{value}'"),
            "LIMIT 1",
        )?;
        if let Some(row) = rows.first() {
            return Ok(Some(int(&field(row, "term_id"))));
        }
    }
    Ok(None)
}

fn delete_menus(ctx: &mut Ctx, request: &super::options::Request) -> Result<String> {
    require_unhooked(ctx, "wp_admin_notice_args")?;
    require_unhooked(ctx, "wp_admin_notice_markup")?;
    if let Some(Value::Array(menus)) = request.request_value_slashed("delete_menus") {
        for (_, value) in menus.iter() {
            if let Some(id) = bulk_menu_id(ctx, value)? {
                wprs_rest::wp_delete_nav_menu(ctx, id).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(update_notice(
        "Selected menus have been successfully deleted.",
        "updated",
        true,
    ))
}

fn form_fields(fields: impl IntoIterator<Item = (Vec<u8>, Vec<u8>)>) -> PhpArray {
    let mut encoded = Vec::new();
    for (name, value) in fields {
        encoded.extend(wprs_formatting::query_arg::rawurlencode(&name));
        encoded.push(b'=');
        encoded.extend(wprs_formatting::query_arg::rawurlencode(&value));
        encoded.push(b'&');
    }
    login::add_magic_quotes(wprs_php::functions::parse_str_arrays(&encoded))
}

fn post_value<'a>(post: &'a PhpArray, field: &str) -> Option<&'a Value> {
    post.get_bytes(field.as_bytes())
}

fn replace_fields(post: &mut PhpArray, extra: PhpArray) {
    for (key, value) in extra.iter() {
        if let (Value::Array(extra), Some(Value::Array(existing))) = (value, post.get_mut(key)) {
            replace_fields(existing, extra.clone());
        } else {
            post.insert(key.clone(), value.clone());
        }
    }
}

fn expand_menu_post(post: &mut PhpArray) {
    // nav-menu.js includes all successful form controls in this JSON field,
    // including item fields beyond PHP's normal max_input_vars limit.
    #[derive(serde::Deserialize)]
    struct Input {
        name: String,
        value: String,
    }
    if let Some(Value::String(data)) = post_value(post, "nav-menu-data")
        && let Ok(inputs) = serde_json::from_slice::<Vec<Input>>(&super::options::unslash(data))
    {
        replace_fields(
            post,
            form_fields(
                inputs
                    .into_iter()
                    .map(|input| (input.name.into_bytes(), input.value.into_bytes())),
            ),
        );
    }
}

fn update_notice(message: &str, class: &str, dismissible: bool) -> String {
    let dismiss = if dismissible { " is-dismissible" } else { "" };
    format!("<div id=\"message\" class=\"notice{dismiss} {class}\"><p>{message}</p></div>")
}

const MENU_ITEM_FIELDS: &[&str] = &[
    "menu-item-object-id",
    "menu-item-object",
    "menu-item-parent-id",
    "menu-item-position",
    "menu-item-type",
    "menu-item-title",
    "menu-item-url",
    "menu-item-description",
    "menu-item-attr-title",
    "menu-item-target",
    "menu-item-classes",
    "menu-item-xfn",
];

/// wp_save_nav_menu_items(): save the selected meta-box items without removing
/// items already in the menu.
fn add_menu_items(ctx: &mut Ctx, request: &super::options::Request, menu_id: i64) -> Result<()> {
    if request.request_value("nav-menu-locations").is_some() {
        let Some(Value::Array(locations)) = request.request_value("menu-locations") else {
            return unsupported("non-array menu-locations");
        };
        let mut assigned = PhpArray::new();
        for (key, value) in locations.iter() {
            assigned.insert(key.clone(), wprs_php::functions::absint(value));
        }
        return super::theme_switch::set_theme_mod(
            ctx,
            "nav_menu_locations",
            Value::Array(assigned),
        );
    }
    let Some(Value::Array(items)) = request.request_value_slashed("menu-item") else {
        return Ok(());
    };
    if menu_id != 0 {
        require_unhooked(ctx, "wp_get_nav_menu_object")?;
        if term(ctx, menu_id, "nav_menu")?.is_none() {
            return Ok(());
        }
    }
    for (key, item) in items.iter() {
        let Value::Array(item) = item else { continue };
        let value = |field: &str| item.get_bytes(field.as_bytes());
        let db_id = value("menu-item-db-id");
        // Unchecked candidates have an empty object ID. A new custom link
        // can still be submitted through its URL field.
        if !value("menu-item-object-id").is_some_and(Value::to_bool)
            && (db_id.is_some()
                || !matches!(value("menu-item-type"), Some(Value::String(kind)) if kind == b"custom")
                || matches!(value("menu-item-url"), Some(Value::String(url))
                    if matches!(url.as_slice(), b"https://" | b"http://" | b"")))
        {
            continue;
        }
        let id = match key {
            Key::Int(id) if *id > 0 && db_id.is_some_and(|value| value.to_int() == *id) => *id,
            _ => 0,
        };
        let mut args = PhpArray::new();
        for &name in MENU_ITEM_FIELDS {
            if let Some(Value::String(bytes)) = value(name) {
                args.insert(
                    Key::from_bytes(name.as_bytes().to_vec()),
                    Value::String(super::options::unslash(bytes)),
                );
            }
        }
        // The screen discards individual WP_Error results and continues.
        let _ = wprs_rest::wp_update_nav_menu_item(ctx, menu_id, id, &args)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn menu_item_posts(ctx: &mut Ctx, menu: &Row, published_only: bool) -> Result<Vec<Row>> {
    let tt_id = int(&field(menu, "term_taxonomy_id"));
    let p = ctx.table_prefix();
    let status = if published_only {
        "= 'publish'"
    } else {
        "NOT IN ('trash', 'auto-draft')"
    };
    query_posts(
        ctx,
        &format!(
            "SELECT p.* FROM {p}posts p INNER JOIN {p}term_relationships tr ON p.ID = tr.object_id WHERE tr.term_taxonomy_id = {tt_id} AND p.post_type = 'nav_menu_item' AND p.post_status {status} GROUP BY p.ID ORDER BY p.menu_order ASC"
        ),
    )
}

fn move_menu_item(ctx: &mut Ctx, request: &super::options::Request, up: bool) -> Result<()> {
    let id = request
        .request_value("menu-item")
        .unwrap_or(Value::Null)
        .to_int();
    let Some(post) = get_post(ctx, id)?.filter(|post| field(post, "post_type") == b"nav_menu_item")
    else {
        return Ok(());
    };
    let menu_id = match request.request_value("menu") {
        Some(menu) => menu.to_int(),
        None => {
            for hook in [
                "wp_get_object_terms_args",
                "get_object_terms",
                "wp_get_object_terms",
            ] {
                require_unhooked(ctx, hook)?;
            }
            wprs_rest::nav_menu_item_menu(ctx, id)
                .map_err(|e| e.to_string())?
                .unwrap_or(0)
        }
    };
    if menu_id == 0 {
        return Ok(());
    }
    require_unhooked(ctx, "wp_get_nav_menu_object")?;
    let Some(menu) = term(ctx, menu_id, "nav_menu")? else {
        return Ok(());
    };
    for hook in [
        "pre_wp_setup_nav_menu_item",
        "wp_setup_nav_menu_item",
        "wp_get_nav_menu_items",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let ordered = if int(&field(&menu, "count")) > 0 {
        menu_item_posts(ctx, &menu, true)?
    } else {
        Vec::new()
    };
    let ids: Vec<_> = ordered.iter().map(|row| int(&field(row, "ID"))).collect();
    let position = ids.iter().position(|&item| item == id);
    let order = int(&field(&post, "menu_order"));
    let parent_of = |ctx: &mut Ctx, item| {
        Ok::<_, String>(int(&meta_bytes(ctx, item, "_menu_item_menu_item_parent")?))
    };
    let parent = parent_of(ctx, id)?;
    let mut updates = Vec::new();
    let new_parent = if up {
        let Some(previous) = position.and_then(|i| i.checked_sub(1)) else {
            return Ok(());
        };
        let previous_id = ids[previous];
        if parent == previous_id {
            updates.push((&post, order - 1));
            updates.push((
                &ordered[previous],
                int(&field(&ordered[previous], "menu_order")) + 1,
            ));
            if previous == 0 {
                0
            } else {
                let grandparent = parent_of(ctx, parent)?;
                if grandparent != 0 {
                    grandparent
                } else {
                    let candidate = parent_of(ctx, ids[previous - 1])?;
                    if ids.contains(&candidate) {
                        candidate
                    } else {
                        0
                    }
                }
            }
        } else {
            updates.push((&post, order));
            previous_id
        }
    } else {
        // PHP uses the first published item when the requested item has no
        // entry in the menu's numbered order, including a draft item.
        let next = position.map_or(0, |i| i + 1);
        if let Some(&next_id) = ids.get(next)
            && (parent == 0 || parent == parent_of(ctx, next_id)?)
        {
            updates.push((&post, order + 1));
            updates.push((
                &ordered[next],
                int(&field(&ordered[next], "menu_order")) - 1,
            ));
            next_id
        } else if ids.contains(&parent) {
            parent_of(ctx, parent)?
        } else {
            return Ok(());
        }
    };
    // Downward moves call _wp_reset_invalid_menu_item_parent(), including
    // when a malformed hierarchy points back to the item being moved.
    let new_parent = if !up && new_parent == id {
        0
    } else {
        new_parent
    };
    wprs_rest::save_nav_menu_item_move(ctx, id, new_parent, &updates).map_err(|e| e.to_string())
}

fn save_menu_items(
    ctx: &mut Ctx,
    post: &PhpArray,
    menu_id: i64,
    taxonomy_id: i64,
    messages: &mut Vec<String>,
) -> Result<()> {
    require_unhooked(ctx, "wp_get_nav_menu_items")?;
    require_unhooked(ctx, "pre_wp_setup_nav_menu_item")?;
    require_unhooked(ctx, "wp_setup_nav_menu_item")?;
    let p = ctx.table_prefix();
    let mut remaining = query_posts(
        ctx,
        &format!(
            "SELECT p.ID FROM {p}posts p JOIN {p}term_relationships tr ON p.ID = tr.object_id WHERE tr.term_taxonomy_id = {taxonomy_id} AND p.post_type = 'nav_menu_item' AND p.post_status IN ('draft', 'publish') ORDER BY p.ID"
        ),
    )?
    .iter()
    .map(|post| int(&field(post, "ID")))
    .collect::<std::collections::BTreeSet<_>>();
    if let Some(Value::Array(items)) = post_value(post, "menu-item-db-id") {
        for (key, value) in items.iter() {
            let indexed = |field| match post_value(post, field) {
                Some(Value::Array(values)) => values.get(key),
                _ => None,
            };
            if !matches!(indexed("menu-item-title"), Some(Value::String(title)) if !title.is_empty())
            {
                continue;
            }
            let id = match key {
                Key::Int(id) if value.to_int() == *id => *id,
                _ => 0,
            };
            let mut args = PhpArray::new();
            for &name in MENU_ITEM_FIELDS {
                if let Some(Value::String(bytes)) = indexed(name) {
                    args.insert(
                        Key::from_bytes(name.as_bytes().to_vec()),
                        Value::String(super::options::unslash(bytes)),
                    );
                }
            }
            match wprs_rest::wp_update_nav_menu_item(ctx, menu_id, id, &args)
                .map_err(|e| e.to_string())?
            {
                Ok(id) => {
                    remaining.remove(&id);
                }
                Err(message) => messages.push(update_notice(&message, "error", false)),
            }
        }
    }
    for id in remaining {
        wprs_rest::delete_menu_item_post(ctx, id).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn save_auto_add(ctx: &mut Ctx, menus: &[Row], menu_id: i64, enabled: bool) -> Result<()> {
    let mut options =
        match wprs_options::get(ctx, "nav_menu_options", None).map_err(|e| e.to_string())? {
            Value::Array(options) => options,
            Value::Null => PhpArray::new(),
            Value::Object { .. } => return unsupported("object nav_menu_options"),
            value => {
                // A missing option returns false, and PHP casts a scalar to [0 => value].
                let mut options = PhpArray::new();
                options.insert(Key::Int(0), value);
                options
            }
        };
    let key = Key::from_bytes(b"auto_add".to_vec());
    let mut ids = match options.get(&key) {
        Some(Value::Array(ids)) => ids.clone(),
        None | Some(Value::Null) => PhpArray::new(),
        _ => return unsupported("non-array auto_add menus"),
    };
    let selected = Value::Int(menu_id);
    let found = ids
        .iter()
        .find(|(_, id)| **id == selected)
        .map(|(key, _)| key.clone());
    if enabled && found.is_none() {
        let next = ids
            .iter()
            .filter_map(|(key, _)| match key {
                Key::Int(n) => Some(*n),
                Key::String(_) => None,
            })
            .max()
            .unwrap_or(-1)
            .saturating_add(1)
            .max(0);
        ids.insert(Key::Int(next), selected);
    } else if !enabled && let Some(found) = found {
        ids.remove(&found);
    }
    let mut existing = PhpArray::new();
    for (key, id) in ids.iter() {
        if menus.iter().any(|menu| {
            let term_id = int(&field(menu, "term_id"));
            match id {
                Value::Int(id) => term_id == *id,
                Value::String(id) => term_id.to_string().as_bytes() == id,
                _ => false,
            }
        }) {
            existing.insert(key.clone(), id.clone());
        }
    }
    options.insert(key, Value::Array(existing));
    wprs_options::update(
        ctx,
        "nav_menu_options",
        Value::Array(options),
        &Value::Bool(false),
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn posted_menu_name(ctx: &mut Ctx, post: &PhpArray) -> Result<Option<Vec<u8>>> {
    let name = match post_value(post, "menu-name") {
        Some(Value::String(name)) => esc_html(ctx, name)?,
        _ => String::new(),
    };
    let name = super::options::trim(name.as_bytes());
    Ok((!name.is_empty() && name != b"0").then(|| super::options::unslash(name)))
}

fn create_menu(
    ctx: &mut Ctx,
    request: &super::options::Request,
    messages: &mut Vec<String>,
) -> Result<Option<i64>> {
    require_unhooked(ctx, "wp_admin_notice_args")?;
    require_unhooked(ctx, "wp_admin_notice_markup")?;
    let Some(name) = posted_menu_name(ctx, &request.post)? else {
        messages.push(update_notice(
            "Please enter a valid menu name.",
            "error",
            true,
        ));
        return Ok(None);
    };
    let posted_locations = match post_value(&request.post, "menu-locations") {
        Some(Value::Array(locations)) => locations,
        None => &PhpArray::new(),
        _ => return unsupported("non-array menu-locations"),
    };
    let menu_id =
        match wprs_rest::wp_update_nav_menu_name(ctx, 0, &name).map_err(|e| e.to_string())? {
            Ok(id) => id,
            Err(error) => {
                messages.push(update_notice(&error.message, "error", true));
                return Ok(None);
            }
        };
    let starter = request.request_value("zero-menu-state").is_some();
    let auto_add = post_value(&request.post, "auto-add-pages").is_some_and(Value::to_bool);
    // The create branch passes absint(menu-item) to wp_save_nav_menu_items.
    // Its scalar entries are skipped. Edited items come from the flat POST fields.
    if starter || auto_add {
        let menus = nav_menus(ctx)?;
        let menu = menus
            .iter()
            .find(|menu| int(&field(menu, "term_id")) == menu_id)
            .ok_or("Created navigation menu is missing")?;
        save_menu_items(
            ctx,
            &request.post,
            menu_id,
            int(&field(menu, "term_taxonomy_id")),
            messages,
        )?;
        save_auto_add(ctx, &menus, menu_id, auto_add)?;
    }
    if starter || posted_locations.iter().next().is_some() {
        let mut locations =
            wprs_theme::classic::menus::get_nav_menu_locations(ctx).map_err(|e| e.to_string())?;
        if starter {
            let first = locations.iter().next().map(|(key, _)| key.clone());
            if let Some(first) = first {
                locations.insert(first, Value::Int(menu_id));
            }
        } else {
            for (key, _) in posted_locations.iter() {
                locations.insert(key.clone(), Value::Int(menu_id));
            }
        }
        super::theme_switch::set_theme_mod(ctx, "nav_menu_locations", Value::Array(locations))?;
    }
    if let Some(Value::String(location)) = request.request_value("use-location") {
        let mut locations =
            wprs_theme::classic::menus::get_nav_menu_locations(ctx).map_err(|e| e.to_string())?;
        if wprs_theme::ThemeContext::theme_state(ctx)
            .classic
            .nav_menus
            .iter()
            .any(|(key, _)| key.as_bytes() == location)
        {
            locations.insert(Key::from_bytes(location), Value::Int(menu_id));
        }
        super::theme_switch::set_theme_mod(ctx, "nav_menu_locations", Value::Array(locations))?;
    }
    Ok(Some(menu_id))
}

fn save_existing_menu(
    ctx: &mut Ctx,
    post: &PhpArray,
    menu_id: i64,
    messages: &mut Vec<String>,
) -> Result<()> {
    let menus = nav_menus(ctx)?;
    let Some(menu) = menus
        .iter()
        .find(|menu| int(&field(menu, "term_id")) == menu_id)
    else {
        return unsupported("updating a menu that does not exist");
    };
    for hook in [
        "wp_admin_notice_args",
        "wp_admin_notice_markup",
        "wp_update_nav_menu",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let posted = match post_value(post, "menu-locations") {
        Some(Value::Array(posted)) => posted.clone(),
        None => PhpArray::new(),
        _ => return unsupported("non-array menu-locations"),
    };
    let mut assigned =
        wprs_theme::classic::menus::get_nav_menu_locations(ctx).map_err(|e| e.to_string())?;
    for (location, value) in posted.iter() {
        assigned.insert(
            location.clone(),
            Value::Int(value.to_int().saturating_abs()),
        );
    }
    for (location, _) in &wprs_theme::ThemeContext::theme_state(ctx).classic.nav_menus {
        let key = Key::from_bytes(location.as_bytes().to_vec());
        if posted.get(&key).is_none_or(|value| !value.to_bool())
            && assigned.get(&key) == Some(&Value::Int(menu_id))
        {
            assigned.remove(&key);
        }
    }
    super::theme_switch::set_theme_mod(ctx, "nav_menu_locations", Value::Array(assigned))?;

    let name = if let Some(name) = posted_menu_name(ctx, post)? {
        name
    } else {
        messages.push(update_notice(
            "Please enter a valid menu name.",
            "error",
            true,
        ));
        field(menu, "name")
    };
    match wprs_rest::wp_update_nav_menu_name(ctx, menu_id, &name).map_err(|e| e.to_string())? {
        Ok(_) => {}
        Err(error) => {
            messages.push(update_notice(&error.message, "error", true));
            return Ok(());
        }
    }
    let title = term(ctx, menu_id, "nav_menu")?.map_or(name, |term| field(&term, "name"));
    save_menu_items(
        ctx,
        post,
        menu_id,
        int(&field(menu, "term_taxonomy_id")),
        messages,
    )?;
    save_auto_add(
        ctx,
        &menus,
        menu_id,
        post_value(post, "auto-add-pages").is_some_and(Value::to_bool),
    )?;
    messages.push(update_notice(
        &format!("<strong>{}</strong> has been updated.", lossy(&title)),
        "updated",
        true,
    ));
    Ok(())
}

/// nav-menus.php's default Edit Menus screen.
pub(crate) fn serve(
    ctx: &mut Ctx,
    mut admin: Admin,
    query: &str,
    supports_menus: bool,
) -> Result<Response> {
    // $_GET and $_POST; the locations form posts menu-locations[...].
    let get = wprs_php::functions::parse_str_arrays(query.as_bytes());
    let post = if ctx.method == "POST" {
        let (body, content_type) = &ctx.rest_body;
        let content_type = content_type.as_deref().unwrap_or_default();
        let mime = content_type
            .split(|b| *b == b';')
            .next()
            .unwrap_or_default()
            .trim_ascii();
        if mime.eq_ignore_ascii_case(b"multipart/form-data") {
            form_fields(
                wprs_rest::media_writes::parse_multipart_fields(body, content_type)
                    .map_err(|e| e.to_string())?,
            )
        } else if mime.eq_ignore_ascii_case(b"application/x-www-form-urlencoded") {
            login::add_magic_quotes(wprs_php::functions::parse_str_arrays(body))
        } else {
            return unsupported("non-form nav-menus.php requests");
        }
    } else {
        PhpArray::new()
    };
    let mut request = super::options::Request { get, post };
    if let Some(response) = check_write_nonce(ctx, &admin, &request)? {
        return Ok(response);
    }
    let add_item = matches!(
        request.request_value("action"),
        Some(Value::String(action)) if action == b"add-menu-item"
    );
    let move_up = match request.request_value("action") {
        Some(Value::String(action)) if action == b"move-up-menu-item" => Some(true),
        Some(Value::String(action)) if action == b"move-down-menu-item" => Some(false),
        _ => None,
    };
    let delete_item = matches!(
        request.request_value("action"),
        Some(Value::String(action)) if action == b"delete-menu-item"
    );
    let delete_menu = matches!(
        request.request_value("action"),
        Some(Value::String(action)) if action == b"delete"
    );
    let bulk_delete = matches!(
        request.request_value("action"),
        Some(Value::String(action)) if action == b"delete_menus"
    );
    let update = matches!(
        request.request_value("action"),
        Some(Value::String(action)) if action == b"update"
    );
    let mut delete_query = false;
    let mut requested_menu = None;
    let mut add_new_screen = false;
    let mut use_location = None;
    let mut locations_screen = false;
    for (key, value) in request.get.iter() {
        if bulk_delete && matches!(key, Key::String(key) if key == b"delete_menus") {
            continue;
        }
        if add_item
            && matches!(key, Key::String(key) if matches!(
                key.as_slice(),
                b"menu-item" | b"menu-locations" | b"nav-menu-locations"
                    | b"menu-settings-column-nonce" | b"_wp_http_referer"
            ))
        {
            continue;
        }
        let (Key::String(key), Value::String(value)) = (key, value) else {
            return unsupported("nav-menus.php with array arguments");
        };
        match (key.as_slice(), value.as_slice()) {
            (b"menu", v) if !v.is_empty() && v.iter().all(u8::is_ascii_digit) => {
                let id = int(v);
                requested_menu = (id != 0).then_some(id);
                add_new_screen = id == 0;
            }
            (b"menu", v)
                if add_item || move_up.is_some() || delete_menu || bulk_delete || update =>
            {
                add_new_screen = int(v) == 0;
            }
            (b"use-location", value) => use_location = Some(value),
            (b"action", b"update") if update => {}
            (b"action", b"edit") => {}
            (b"action", b"delete") => delete_query = true,
            (b"_wpnonce", _) if delete_menu || bulk_delete => {}
            (b"action", b"delete_menus") if bulk_delete => {}
            (b"action", b"add-menu-item") if add_item => {}
            (b"action", b"locations") => locations_screen = true,
            (b"action", b"move-up-menu-item" | b"move-down-menu-item")
            | (b"menu-item" | b"_wpnonce", _)
                if move_up.is_some() => {}
            (b"action", b"delete-menu-item") | (b"menu-item" | b"_wpnonce", _) if delete_item => {}
            _ => {
                return unsupported(&format!("nav-menus.php with the {} argument", lossy(key)));
            }
        }
    }
    let mut saved_locations = None;
    if add_item || move_up.is_some() || delete_item || delete_menu || bulk_delete || update {
        if let Some(menu) = request.request_value("menu") {
            requested_menu = Some(menu.to_int()).filter(|id| *id != 0);
        }
    } else if !request.post.is_empty() {
        if !locations_screen {
            return unsupported("nav-menus.php write actions");
        }
        for (key, _) in request.post.iter() {
            let Key::String(key) = key else {
                return unsupported("numeric nav-menus.php fields");
            };
            if !matches!(
                key.as_slice(),
                b"menu-locations"
                    | b"_wpnonce"
                    | b"_wp_http_referer"
                    | b"menu"
                    | b"nav-menu-locations"
            ) {
                return unsupported(&format!("the nav-menus.php field {}", lossy(key)));
            }
        }
        // $_REQUEST['menu']: POST overrides GET.
        if let Some(menu) = request.post.get(&Key::from_bytes(b"menu".to_vec())) {
            let Value::String(menu) = menu else {
                return unsupported("non-string menu fields");
            };
            let id = int(menu);
            requested_menu = (id != 0).then_some(id);
        }
        match request
            .post
            .get(&Key::from_bytes(b"menu-locations".to_vec()))
        {
            Some(Value::Array(posted)) => saved_locations = Some(posted.clone()),
            Some(_) => return unsupported("non-array menu-locations"),
            None => {}
        }
    }
    for hook in [
        "nav_menu_meta_box_object",
        "wp_nav_locations_listed_per_menu",
        "manage_nav-menus_columns",
        "wp_edit_nav_menu_walker",
        "wp_nav_menu_item_custom_fields",
        "default_hidden_meta_boxes",
        "hidden_meta_boxes",
        "default_hidden_columns",
        "hidden_columns",
        "postbox_classes_nav-menus_add-post-type-page",
    ] {
        require_unhooked(ctx, hook)?;
    }
    admin.title = "Menus".into();
    admin.parent_file = "themes.php".into();
    admin.enqueue_script("nav-menu")?;
    if wprs_theme::ThemeContext::theme_state(ctx).mobile {
        admin.enqueue_script("jquery-touch-punch")?;
    }
    let user = admin.user_id;
    let mut messages = Vec::new();
    if add_item {
        add_menu_items(ctx, &request, requested_menu.unwrap_or(0))?;
    }
    if let Some(up) = move_up {
        move_menu_item(ctx, &request, up)?;
    }
    if delete_item {
        let id = request
            .request_value("menu-item")
            .unwrap_or(Value::Null)
            .to_int();
        if id > 0
            && get_post(ctx, id)?.is_some_and(|post| field(&post, "post_type") == b"nav_menu_item")
        {
            require_unhooked(ctx, "wp_admin_notice_args")?;
            require_unhooked(ctx, "wp_admin_notice_markup")?;
            wprs_rest::delete_menu_item_post(ctx, id).map_err(|e| e.to_string())?;
            messages.push("<div id=\"message\" class=\"notice is-dismissible updated\"><p>The menu item has been successfully deleted.</p></div>".to_string());
        }
    }
    if delete_menu {
        require_unhooked(ctx, "wp_admin_notice_args")?;
        require_unhooked(ctx, "wp_admin_notice_markup")?;
        let result = wprs_rest::wp_delete_nav_menu(ctx, requested_menu.unwrap_or(0))
            .map_err(|e| e.to_string())?;
        if result == wprs_rest::Deleted::Missing {
            requested_menu = None;
        } else {
            messages.push("<div id=\"message\" class=\"notice is-dismissible updated\"><p>The menu has been successfully deleted.</p></div>".to_string());
        }
    }
    if bulk_delete {
        messages.push(delete_menus(ctx, &request)?);
    }
    if update {
        expand_menu_post(&mut request.post);
        if let Some(menu_id) = requested_menu {
            save_existing_menu(ctx, &request.post, menu_id, &mut messages)?;
        } else if let Some(menu_id) = create_menu(ctx, &request, &mut messages)? {
            let location =
                login::admin_url(ctx, &format!("nav-menus.php?menu={menu_id}"), "admin")?;
            let headers = page::response_headers(ctx, &admin)?;
            return login::redirect(ctx, headers, location, 302);
        }
    }
    if let Some(posted) = saved_locations {
        // check_admin_referer( 'save-menu-locations' ).
        require_unhooked(ctx, "check_admin_referer")?;
        if !super::options::verify_nonce(ctx, &request, "save-menu-locations")? {
            let referer = super::options::nonce_ays_referer(ctx, &request);
            return super::options::nonce_ays(ctx, &admin, referer.as_deref());
        }
        if wprs_theme::ThemeContext::theme_state(ctx)
            .classic
            .nav_menus
            .is_empty()
        {
            return unsupported("saving locations without registered locations");
        }
        // array_merge( $menu_locations, array_map( 'absint', $posted ) ).
        let mut merged =
            wprs_theme::classic::menus::get_nav_menu_locations(ctx).map_err(|e| e.to_string())?;
        for (key, value) in posted.iter() {
            let Key::String(_) = key else {
                return unsupported("numeric menu location keys");
            };
            let id = match value {
                Value::String(v) => int(v).abs(),
                _ => return unsupported("non-string menu location values"),
            };
            merged.insert(key.clone(), Value::Int(id));
        }
        super::theme_switch::set_theme_mod(ctx, "nav_menu_locations", Value::Array(merged))?;
        messages.push("<div id=\"message\" class=\"notice is-dismissible updated\"><p>Menu locations updated.</p></div>".to_string());
    }
    let locations = wprs_theme::ThemeContext::theme_state(ctx)
        .classic
        .nav_menus
        .clone();
    let menu_locations: Vec<(String, i64)> =
        wprs_theme::classic::menus::get_nav_menu_locations(ctx)
            .map_err(|e| e.to_string())?
            .iter()
            .filter_map(|(k, v)| match k {
                Key::String(k) => Some((lossy(k), v.to_int())),
                Key::Int(_) => None,
            })
            .collect();
    let menus = nav_menus(ctx)?;
    let is_menu = |id: i64| menus.iter().any(|m| int(&field(m, "term_id")) == id);
    // $one_theme_location_no_menus.
    let starter = menus.is_empty()
        && !add_new_screen
        && locations.len() == 1
        && super::dashboard::count_published(ctx, "page")? > 0;
    let redirect_to_new = menus.is_empty() && !add_new_screen && !starter;
    let l10n = [
        ("moveUp", "Move up one"),
        ("moveDown", "Move down one"),
        ("moveToTop", "Move to the top"),
        ("moveUnder", "Move under %s"),
        ("moveOutFrom", "Move out from under %s"),
        ("under", "Under %s"),
        ("outFrom", "Out from under %s"),
        ("menuFocus", "Edit %1$s (%2$s, %3$d of %4$d)"),
        (
            "subMenuFocus",
            "Edit %1$s (%2$s, sub-item %3$d of %4$d under %5$s)",
        ),
        (
            "subMenuMoreDepthFocus",
            "Edit %1$s (%2$s, sub-item %3$d of %4$d under %5$s, level %6$d)",
        ),
        ("menuItemDeletion", "item %s"),
        ("itemsDeleted", "Deleted menu item: %s."),
        ("itemAdded", "Menu item added"),
        ("itemRemoved", "Menu item removed"),
        ("movedUp", "Menu item moved up"),
        ("movedDown", "Menu item moved down"),
        ("movedTop", "Menu item moved to the top"),
        ("movedLeft", "Menu item moved out of submenu"),
        ("movedRight", "Menu item is now a sub-item"),
        ("parentUpdated", "Menu parent updated"),
        ("orderUpdated", "Menu order updated"),
    ];
    let mut localized = vec![(
        "oneThemeLocationNoMenus".to_string(),
        wprs_scripts::L10n::Text(if starter { "1" } else { "" }.into()),
    )];
    localized.extend(
        l10n.iter()
            .map(|(k, v)| ((*k).to_string(), wprs_scripts::L10n::Text((*v).to_string()))),
    );
    admin
        .scripts
        .localize("nav-menu", "menus", localized)
        .map_err(|e| e.to_string())?;
    // The recently edited menu, or the requested one, or the first.
    let recently = page::user_option(ctx, user, "nav_menu_recently_edited")?.to_int();
    let mut selected = requested_menu.unwrap_or(0);
    let recently = if recently == 0 && is_menu(selected) {
        selected
    } else {
        recently
    };
    if selected == 0
        && request
            .get
            .get(&Key::from_bytes(b"menu".to_vec()))
            .is_none()
        && is_menu(recently)
    {
        selected = recently;
    }
    if starter {
        selected = 0;
    } else if !add_new_screen
        && (delete_query || selected == 0)
        && let Some(first) = menus.first()
    {
        selected = int(&field(first, "term_id"));
    }
    if requested_menu.is_some()
        && !is_menu(selected)
        && !add_item
        && move_up.is_none()
        && !delete_menu
        && !bulk_delete
    {
        return unsupported("nav-menus.php for a menu that does not exist");
    }
    if selected != recently && is_menu(selected) {
        update_user_meta(ctx, user, "nav_menu_recently_edited", Value::Int(selected))?;
    }
    let selected_menu = menus.iter().find(|m| int(&field(m, "term_id")) == selected);
    let selected_title = selected_menu.map_or_else(Vec::new, |m| field(m, "name"));
    // The menu's items (any status), as wp_get_nav_menu_to_edit() walks them.
    for hook in [
        "pre_wp_setup_nav_menu_item",
        "wp_setup_nav_menu_item",
        "wp_get_nav_menu_items",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let mut items = Vec::new();
    if let Some(selected_menu) = selected_menu {
        for post in menu_item_posts(ctx, selected_menu, false)? {
            items.push(setup_menu_item(ctx, &post)?);
        }
    }
    // wp_list_sort( menu_order ), then renumbered from 1.
    items.sort_by_key(|i| i.menu_order);
    for (i, item) in items.iter_mut().enumerate() {
        item.menu_order = i as i64 + 1;
    }
    // wp_nav_menu_setup(): first-visit column defaults.
    if page::user_option(ctx, user, "managenav-menuscolumnshidden")? == Value::Bool(false) {
        update_user_meta(
            ctx,
            user,
            "managenav-menuscolumnshidden",
            list_value(&[
                "link-target",
                "css-classes",
                "xfn",
                "description",
                "title-attribute",
            ]),
        )?;
    }
    // wp_initial_nav_menu_meta_boxes().
    if page::user_option(ctx, user, "metaboxhidden_nav-menus")? == Value::Bool(false) {
        update_user_meta(
            ctx,
            user,
            "metaboxhidden_nav-menus",
            list_value(&["add-post_tag", "add-post_format"]),
        )?;
    }
    let hidden =
        string_list(&page::user_option(ctx, user, "metaboxhidden_nav-menus")?).unwrap_or_default();
    let hidden_columns = string_list(&page::user_option(
        ctx,
        user,
        "managenav-menuscolumnshidden",
    )?)
    .unwrap_or_default();
    let closed = string_list(&page::user_option(ctx, user, "closedpostboxes_nav-menus")?)
        .unwrap_or_default();
    // The edit markup (Walker_Nav_Menu_Edit) and $_wp_nav_menu_max_depth.
    let mut max_depth = 0;
    let edit_markup = if selected_menu.is_some() {
        menu_to_edit(ctx, &items, &mut max_depth)?
    } else {
        r#"<ul class="menu" id="menu-to-edit"></ul>"#.into()
    };
    admin
        .admin_body_class
        .push_str(&format!(" menu-max-depth-{max_depth}"));
    if !supports_menus && locations.is_empty() {
        let widgets_url = lossy(&login::admin_url(ctx, "widgets.php", "admin")?);
        messages.push(update_notice(
            &format!("Your theme does not natively support menus, but you can use them in sidebars by adding a &#8220;Navigation Menu&#8221; widget on the <a href=\"{widgets_url}\">Widgets</a> screen."),
            "updated",
            true,
        ));
    }
    if locations_screen {
        if locations.is_empty() {
            return unsupported("the locations tab without registered locations");
        }
        // add_filter( 'screen_options_show_screen', '__return_false' ).
        admin.screen.add_help(("locations-overview".into(), "Overview".into(), "<p>This screen is used for globally assigning menus to locations defined by your theme.</p><ul><li>To assign menus to one or more theme menu locations, <strong>select a menu from each location&#8217;s dropdown</strong>. When you are finished, <strong>click Save Changes</strong></li><li>To edit a menu currently assigned to a theme menu location, <strong>click the adjacent &#8217;Edit&#8217; link</strong></li><li>To add a new menu instead of assigning an existing one, <strong>click the &#8217;Use new menu&#8217; link</strong>. Your new menu will be automatically assigned to that location in the theme.</li></ul>".into()));
        admin.screen.set_help_sidebar("<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/appearance-menus-screen/\">Documentation on Menus</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>".into());
        let body = locations_body(
            ctx,
            &mut admin,
            &menus,
            &locations,
            &menu_locations,
            selected,
            &messages,
        )?;
        let menu_html = menu::output(ctx, &mut admin)?;
        let mut out = page::header(ctx, &mut admin, &menu_html)?;
        out.extend(body.into_bytes());
        out.extend(page::footer(ctx, &mut admin)?);
        return menu_page_response(ctx, &admin, out, redirect_to_new);
    }
    // Help tabs and sidebar.
    let widgets = lossy(&login::admin_url(ctx, "widgets.php", "admin")?);
    admin.screen.add_help(("overview".into(), "Overview".into(), format!("<p>This screen is used for managing your navigation menus.</p><p>Menus can be displayed in locations defined by your theme, even used in sidebars by adding a &#8220;Navigation Menu&#8221; widget on the <a href=\"{widgets}\">Widgets</a> screen. If your theme does not support the navigation menus feature (the default themes, Twenty Twenty and Twenty Twenty-One, do), you can learn about adding this support by following the documentation link to the side.</p><p>From this screen you can:</p><ul><li>Create, edit, and delete menus</li><li>Add, organize, and modify individual menu items</li></ul>")));
    admin.screen.add_help(("menu-management".into(), "Menu Management".into(), "<p>The menu management box at the top of the screen is used to control which menu is opened in the editor below.</p><ul><li>To edit an existing menu, <strong>choose a menu from the dropdown and click Select</strong></li><li>If you have not yet created any menus, <strong>click the &#8217;create a new menu&#8217; link</strong> to get started</li></ul><p>You can assign individual menus to the theme&#8217;s menu locations by <strong>selecting the desired settings</strong> at the bottom of the menu editor. To assign menus to all theme menu locations at once, <strong>visit the Manage Locations tab</strong> at the top of the screen.</p>".into()));
    admin.screen.add_help(("editing-menus".into(), "Editing Menus".into(), "<p>Each navigation menu may contain a mix of links to pages, categories, custom URLs or other content types. Menu links are added by selecting items from the expanding boxes in the left-hand column below.</p><p><strong>Clicking the arrow to the right of any menu item</strong> in the editor will reveal a standard group of settings. Additional settings such as link target, CSS classes, link relationships, and link descriptions can be enabled and disabled via the Screen Options tab.</p><ul><li>Add one or several items at once by <strong>selecting the checkbox next to each item and clicking Add to Menu</strong></li><li>To add a custom link, <strong>expand the Custom Links section, enter a URL and link text, and click Add to Menu</strong></li><li>To reorganize menu items, <strong>drag and drop items with your mouse or use your keyboard</strong>. Drag or move a menu item a little to the right to make it a submenu</li><li>Delete a menu item by <strong>expanding it and clicking the Remove link</strong></li></ul>".into()));
    admin.screen.set_help_sidebar("<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/appearance-menus-screen/\">Documentation on Menus</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>".into());
    // Screen options: the meta boxes and the advanced menu properties.
    let mut prefs = String::from(
        "\t\t<fieldset class=\"metabox-prefs\">\n\t\t<legend>Screen elements</legend>\n\t\t<p>\n\t\t\tSome screen elements can be shown or hidden by using the checkboxes.\t\t\tExpand or collapse the elements by clicking on their headings, and arrange them by dragging their headings or by clicking on the up and down arrows.\t\t</p>\n\t\t<div class=\"metabox-prefs-container\">\n\t\t",
    );
    for (id, title) in BOXES {
        let checked = if hidden.iter().any(|h| h == id) {
            ""
        } else {
            " checked='checked'"
        };
        prefs.push_str(&format!("<label for=\"{id}-hide\"><input class=\"hide-postbox-tog\" name=\"{id}-hide\" type=\"checkbox\" id=\"{id}-hide\" value=\"{id}\" {checked} />{title}</label>"));
    }
    prefs.push_str("\t\t</div>\n\t\t</fieldset>\n\t\t\t\t<fieldset class=\"metabox-prefs\">\n\t\t<legend>Show advanced menu properties</legend>\n\t\t");
    for (id, title) in [
        ("link-target", "Link Target"),
        ("title-attribute", "Title Attribute"),
        ("css-classes", "CSS Classes"),
        ("xfn", "Link Relationship (XFN)"),
        ("description", "Description"),
    ] {
        let checked = if hidden_columns.iter().any(|h| h == id) {
            ""
        } else {
            " checked='checked'"
        };
        prefs.push_str(&format!("<label><input class=\"hide-column-tog\" name=\"{id}-hide\" type=\"checkbox\" id=\"{id}-hide\" value=\"{id}\"{checked} />{title}</label>\n"));
    }
    prefs.push_str("\t\t</fieldset>\n\t\t");
    admin.screen.options = Some(prefs);
    // Accordion boxes; their callbacks share the placeholder counter.
    let mut state = State {
        placeholder: 0,
        selected,
        ajax: false,
    };
    let mut sections = String::from(
        "\t<div id=\"side-sortables\" class=\"accordion-container\">\n\t\t<ul class=\"outer-border\">\n\t",
    );
    let mut first_open = false;
    for (id, title) in BOXES {
        let hidden_class = if hidden.iter().any(|h| h == id) {
            "hide-if-js"
        } else {
            ""
        };
        let (open_class, expanded) = if !first_open && hidden_class.is_empty() {
            first_open = true;
            ("open", "true")
        } else {
            ("", "false")
        };
        let closed_class = if closed.iter().any(|c| c == id) {
            " closed"
        } else {
            ""
        };
        let content = match id {
            "add-post-type-page" => post_type_box(ctx, &mut admin, &mut state, "page")?,
            "add-post-type-post" => post_type_box(ctx, &mut admin, &mut state, "post")?,
            "add-custom-links" => link_box(&mut state),
            "add-category" => taxonomy_box(ctx, &mut state, "category")?,
            "add-post_tag" => taxonomy_box(ctx, &mut state, "post_tag")?,
            _ => taxonomy_box(ctx, &mut state, "post_format")?,
        };
        sections.push_str(&format!("\t\t\t\t\t<li class=\"control-section accordion-section {hidden_class} {open_class} {id}\" id=\"{id}\">\n\t\t\t\t\t\t<h3 class=\"accordion-section-title hndle\">\n\t\t\t\t\t\t\t<button type=\"button\" class=\"accordion-trigger\" aria-expanded=\"{expanded}\" aria-controls=\"{id}-content\">\n\t\t\t\t\t\t\t\t<span class=\"accordion-title\">\n\t\t\t\t\t\t\t\t\t{title}\t\t\t\t\t\t\t\t\t<span class=\"dashicons dashicons-arrow-down\" aria-hidden=\"true\"></span>\n\t\t\t\t\t\t\t\t</span>\n\t\t\t\t\t\t\t</button>\n\t\t\t\t\t\t</h3>\n\t\t\t\t\t\t<div class=\"accordion-section-content {closed_class}\" id=\"{id}-content\">\n\t\t\t\t\t\t\t<div class=\"inside\">\n\t\t\t\t\t\t\t\t{content}\t\t\t\t\t\t\t</div><!-- .inside -->\n\t\t\t\t\t\t</div><!-- .accordion-section-content -->\n\t\t\t\t\t</li><!-- .accordion-section -->\n\t\t\t\t\t"));
    }
    sections.push_str("\t\t</ul><!-- .outer-border -->\n\t</div><!-- .accordion-container -->\n\t");
    let body = page_body(
        ctx,
        &mut admin,
        &menus,
        &locations,
        &menu_locations,
        selected,
        &selected_title,
        add_new_screen,
        starter,
        use_location,
        supports_menus,
        selected_menu.is_some() && items.is_empty(),
        &edit_markup,
        &sections,
        &messages,
    )?;
    let menu_html = menu::output(ctx, &mut admin)?;
    let mut out = page::header(ctx, &mut admin, &menu_html)?;
    // do_accordion_sections() enqueues the accordion script while the page
    // body prints, after the header.
    admin.enqueue_script("accordion")?;
    out.extend(body.into_bytes());
    out.extend(page::footer(ctx, &mut admin)?);
    menu_page_response(ctx, &admin, out, redirect_to_new)
}

fn menu_page_response(
    ctx: &mut Ctx,
    admin: &Admin,
    body: Vec<u8>,
    redirect_to_new: bool,
) -> Result<Response> {
    let headers = page::response_headers(ctx, admin)?;
    if redirect_to_new {
        // The reference keeps rendering the screen after sending this redirect.
        let location = login::admin_url(ctx, "nav-menus.php?action=edit&menu=0", "admin")?;
        let mut response = login::redirect(ctx, headers, location, 302)?;
        response.body = body;
        return Ok(response);
    }
    Ok(Response {
        status: 200,
        headers,
        body,
    })
}

/// wp_get_nav_menu_to_edit() for a menu with these items.
fn menu_to_edit(ctx: &mut Ctx, items: &[Item], max_depth: &mut i64) -> Result<String> {
    let mut result = String::from("<div id=\"menu-instructions\" class=\"post-body-plain");
    result.push_str(if items.is_empty() {
        "\">"
    } else {
        " menu-instructions-inactive\">"
    });
    result.push_str("<p>Add menu items from the column on the left.</p></div>");
    if items.is_empty() {
        return Ok(result + " <ul class=\"menu\" id=\"menu-to-edit\"> </ul>");
    }
    if items.iter().any(|i| i.post_status == b"draft") {
        result.push_str("<div class=\"notice notice-info notice-alt inline\"><p>Click Save Menu to make pending menu items public.</p></div>");
    }
    if items.iter().any(|i| i.invalid) {
        result.push_str("<div class=\"notice notice-error notice-alt inline\"><p>There are some invalid menu items. Please check or delete them.</p></div>");
    }
    result.push_str("<ul class=\"menu\" id=\"menu-to-edit\"> ");
    let keys: Vec<(i64, i64)> = items
        .iter()
        .map(|i| (i.db_id, i.menu_item_parent))
        .collect();
    let admin_url = lossy(&login::admin_url(ctx, "nav-menus.php", "admin")?);
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    for step in walk(&keys, true) {
        match step {
            Step::StartLvl(_) | Step::EndLvl(_) => {}
            Step::End => result.push_str("</li>\n"),
            Step::Start(i, depth) => {
                let item = &items[i];
                if depth > *max_depth {
                    *max_depth = depth;
                }
                result.push_str(&edit_item(ctx, item, depth, &admin_url, now)?);
            }
        }
    }
    result.push_str(" </ul> ");
    Ok(result)
}

/// Walker_Nav_Menu_Edit::start_el().
fn edit_item(ctx: &mut Ctx, item: &Item, depth: i64, admin_url: &str, now: i64) -> Result<String> {
    let id = item.id;
    let original_title = match item.kind.as_slice() {
        b"taxonomy" => {
            let taxonomy = lossy(&item.object);
            match term(ctx, item.object_id, &taxonomy)? {
                Some(t) => Some(term_name(ctx, &t, &taxonomy)?),
                None => None,
            }
        }
        b"post_type" => match get_post(ctx, item.object_id)? {
            Some(original) => Some(the_title(ctx, &original)?),
            None => None,
        },
        _ => None,
    };
    let object = esc_attr(ctx, &item.object)?;
    let mut classes = vec![
        format!("menu-item menu-item-depth-{depth}"),
        format!("menu-item-{object}"),
        "menu-item-edit-inactive".to_string(),
    ];
    let mut title = lossy(&item.title);
    if item.invalid {
        classes.push("menu-item-invalid".into());
        title = format!("{title} (Invalid)");
    } else if item.post_status == b"draft" {
        classes.push("pending".into());
        title = format!("{title} (Pending)");
    }
    if let Some(label) = &item.label
        && !label.is_empty()
    {
        title = lossy(label);
    }
    let submenu = if depth == 0 {
        "style=\"display: none;\""
    } else {
        ""
    };
    let move_nonce = nonce(ctx, "move-menu_item")?;
    let up = format!(
        "{admin_url}?action=move-up-menu-item&amp;menu-item={id}&amp;_wpnonce={move_nonce}"
    );
    let down = format!(
        "{admin_url}?action=move-down-menu-item&amp;menu-item={id}&amp;_wpnonce={move_nonce}"
    );
    let edit_url = esc_url(
        ctx,
        format!("{admin_url}?edit-menu-item={id}#menu-item-settings-{id}").as_bytes(),
    )?;
    let delete_nonce = nonce(ctx, &format!("delete-menu_item_{id}"))?;
    let delete = format!(
        "{admin_url}?action=delete-menu-item&amp;menu-item={id}&amp;_wpnonce={delete_nonce}"
    );
    let cancel = esc_url(
        ctx,
        format!("{admin_url}?edit-menu-item={id}&cancel={now}").as_bytes(),
    )?;
    let mut out = format!(
        "\t\t<li id=\"menu-item-{id}\" class=\"{}\">\n\t\t\t<div class=\"menu-item-bar\">\n\t\t\t\t<div class=\"menu-item-handle\">\n\t\t\t\t\t<label class=\"item-title\" for=\"menu-item-checkbox-{id}\">\n\t\t\t\t\t\t<input id=\"menu-item-checkbox-{id}\" type=\"checkbox\" class=\"menu-item-checkbox\" data-menu-item-id=\"{id}\" disabled=\"disabled\" />\n\t\t\t\t\t\t<span class=\"menu-item-title\">{}</span>\n\t\t\t\t\t\t<span class=\"is-submenu\" {submenu}>sub item</span>\n\t\t\t\t\t</label>\n\t\t\t\t\t<span class=\"item-controls\">\n\t\t\t\t\t\t<span class=\"item-type\">{}</span>\n\t\t\t\t\t\t<span class=\"item-order hide-if-js\">\n\t\t\t\t\t\t\t<a href=\"{up}\" class=\"item-move-up\" aria-label=\"Move up\">&#8593;</a>\t\t\t\t\t\t\t|\n\t\t\t\t\t\t\t<a href=\"{down}\" class=\"item-move-down\" aria-label=\"Move down\">&#8595;</a>\t\t\t\t\t\t</span>\n\t\t\t\t\t\t<a class=\"item-edit\" id=\"edit-{id}\" href=\"{edit_url}\" aria-label=\"Edit menu item\"><span class=\"screen-reader-text\">Edit</span></a>\t\t\t\t\t</span>\n\t\t\t\t</div>\n\t\t\t</div>\n\n\t\t\t<div class=\"menu-item-settings wp-clearfix\" id=\"menu-item-settings-{id}\">\n",
        classes.join(" "),
        esc_html(ctx, title.as_bytes())?,
        esc_html(ctx, item.type_label.as_bytes())?,
    );
    if item.kind == b"custom" {
        let url = esc_url(ctx, &item.url)?;
        out.push_str(&format!("\t\t\t\t\t\t\t\t\t<p class=\"field-url description description-wide\">\n\t\t\t\t\t\t<label for=\"edit-menu-item-url-{id}\">\n\t\t\t\t\t\t\tURL<br />\n\t\t\t\t\t\t\t<input type=\"text\" id=\"edit-menu-item-url-{id}\" class=\"widefat code edit-menu-item-url\" name=\"menu-item-url[{id}]\" value=\"{url}\" />\n\t\t\t\t\t\t</label>\n\t\t\t\t\t</p>\n\t\t\t\t"));
    }
    let checked = if item.target == b"_blank" {
        " checked='checked'"
    } else {
        ""
    };
    let classes_value: Vec<u8> = item.classes.join(&b' ');
    let description = esc_textarea(&item.description);
    out.push_str(&format!(
        "\t\t\t\t<p class=\"description description-wide\">\n\t\t\t\t\t<label for=\"edit-menu-item-title-{id}\">\n\t\t\t\t\t\tNavigation Label<br />\n\t\t\t\t\t\t<input type=\"text\" id=\"edit-menu-item-title-{id}\" class=\"widefat edit-menu-item-title\" name=\"menu-item-title[{id}]\" value=\"{}\" />\n\t\t\t\t\t</label>\n\t\t\t\t</p>\n\t\t\t\t<p class=\"field-title-attribute field-attr-title description description-wide\">\n\t\t\t\t\t<label for=\"edit-menu-item-attr-title-{id}\">\n\t\t\t\t\t\tTitle Attribute<br />\n\t\t\t\t\t\t<input type=\"text\" id=\"edit-menu-item-attr-title-{id}\" class=\"widefat edit-menu-item-attr-title\" name=\"menu-item-attr-title[{id}]\" value=\"{}\" />\n\t\t\t\t\t</label>\n\t\t\t\t</p>\n\t\t\t\t<p class=\"field-link-target description\">\n\t\t\t\t\t<label for=\"edit-menu-item-target-{id}\">\n\t\t\t\t\t\t<input type=\"checkbox\" id=\"edit-menu-item-target-{id}\" value=\"_blank\" name=\"menu-item-target[{id}]\"{checked} />\n\t\t\t\t\t\tOpen link in a new tab\t\t\t\t\t</label>\n\t\t\t\t</p>\n\t\t\t\t<div class=\"description-group\">\n\t\t\t\t\t<p class=\"field-css-classes description description-thin\">\n\t\t\t\t\t\t<label for=\"edit-menu-item-classes-{id}\">\n\t\t\t\t\t\t\tCSS Classes (optional)<br />\n\t\t\t\t\t\t\t<input type=\"text\" id=\"edit-menu-item-classes-{id}\" class=\"widefat code edit-menu-item-classes\" name=\"menu-item-classes[{id}]\" value=\"{}\" />\n\t\t\t\t\t\t</label>\n\t\t\t\t\t</p>\n\t\t\t\t\t<p class=\"field-xfn description description-thin\">\n\t\t\t\t\t\t<label for=\"edit-menu-item-xfn-{id}\">\n\t\t\t\t\t\t\tLink Relationship (XFN)<br />\n\t\t\t\t\t\t\t<input type=\"text\" id=\"edit-menu-item-xfn-{id}\" class=\"widefat code edit-menu-item-xfn\" name=\"menu-item-xfn[{id}]\" value=\"{}\" />\n\t\t\t\t\t\t</label>\n\t\t\t\t\t</p>\n\t\t\t\t</div>\n\t\t\t\t<p class=\"field-description description description-wide\">\n\t\t\t\t\t<label for=\"edit-menu-item-description-{id}\">\n\t\t\t\t\t\tDescription<br />\n\t\t\t\t\t\t<textarea id=\"edit-menu-item-description-{id}\" class=\"widefat edit-menu-item-description\" rows=\"3\" cols=\"20\" name=\"menu-item-description[{id}]\">{description}</textarea>\n\t\t\t\t\t\t<span class=\"description\">The description will be displayed in the menu if the active theme supports it.</span>\n\t\t\t\t\t</label>\n\t\t\t\t</p>\n\n\t\t\t\t\t\n\t\t\t\t<div class=\"field-move-combo description-group\">\n\t\t\t\t\t<p class=\"description description-wide\">\n\t\t\t\t\t\t<label for=\"edit-menu-item-parent-{id}\">\n\t\t\t\t\t\t\tMenu Parent\t\t\t\t\t\t</label>\n\t\t\t\t\t\t<select class=\"edit-menu-item-parent widefat\" id=\"edit-menu-item-parent-{id}\" name=\"menu-item-parent[{id}]\">\n\t\t\t\t\t\t</select>\n\t\t\t\t\t</p>\n\t\t\t\t\t<p class=\"description description-wide\">\n\t\t\t\t\t\t<label for=\"edit-menu-item-order-{id}\">\n\t\t\t\t\t\t\tMenu Order\t\t\t\t\t\t</label>\n\t\t\t\t\t\t<select class=\"edit-menu-item-order widefat\" id=\"edit-menu-item-order-{id}\" name=\"menu-item-order[{id}]\">\n\t\t\t\t\t\t</select>\n\t\t\t\t\t</p>\n\t\t\t\t</div>\n\n\t\t\t\t\n\t\t\t\t<fieldset class=\"field-move hide-if-no-js description description-wide\">\n\t\t\t\t\t<span class=\"field-move-visual-label\" aria-hidden=\"true\">Move</span>\n\t\t\t\t\t<button type=\"button\" class=\"button-link menus-move menus-move-up\" data-dir=\"up\">Up one</button>\n\t\t\t\t\t<button type=\"button\" class=\"button-link menus-move menus-move-down\" data-dir=\"down\">Down one</button>\n\t\t\t\t\t<button type=\"button\" class=\"button-link menus-move menus-move-left\" data-dir=\"left\"></button>\n\t\t\t\t\t<button type=\"button\" class=\"button-link menus-move menus-move-right\" data-dir=\"right\"></button>\n\t\t\t\t\t<button type=\"button\" class=\"button-link menus-move menus-move-top\" data-dir=\"top\">To the top</button>\n\t\t\t\t</fieldset>\n\n\t\t\t\t<div class=\"menu-item-actions description-wide submitbox\">\n",
        specialchars(&item.title),
        specialchars(&item.post_excerpt),
        specialchars(&classes_value),
        specialchars(&item.xfn),
    ));
    if item.kind != b"custom"
        && let Some(original_title) = &original_title
    {
        let url = esc_url(ctx, &item.url)?;
        let original = esc_html(ctx, original_title)?;
        out.push_str(&format!("\t\t\t\t\t\t\t\t\t\t<p class=\"link-to-original\">\n\t\t\t\t\t\t\tOriginal: <a href=\"{url}\">{original}</a>\t\t\t\t\t\t</p>\n\t\t\t\t\t\n\t\t\t\t\t"));
    }
    let object_id = esc_attr(ctx, item.object_id.to_string().as_bytes())?;
    let parent = esc_attr(ctx, item.menu_item_parent.to_string().as_bytes())?;
    let position = esc_attr(ctx, item.menu_order.to_string().as_bytes())?;
    let kind = esc_attr(ctx, &item.kind)?;
    out.push_str(&format!(
        "<a class=\"item-delete submitdelete deletion\" id=\"delete-{id}\" href=\"{delete}\">Remove</a>\t\t\t\t\t<span class=\"meta-sep hide-if-no-js\"> | </span>\n\t\t\t\t\t<a class=\"item-cancel submitcancel hide-if-no-js\" id=\"cancel-{id}\" href=\"{cancel}#menu-item-settings-{id}\">Cancel</a>\t\t\t\t</div>\n\n\t\t\t\t<input class=\"menu-item-data-db-id\" type=\"hidden\" name=\"menu-item-db-id[{id}]\" value=\"{id}\" />\n\t\t\t\t<input class=\"menu-item-data-object-id\" type=\"hidden\" name=\"menu-item-object-id[{id}]\" value=\"{object_id}\" />\n\t\t\t\t<input class=\"menu-item-data-object\" type=\"hidden\" name=\"menu-item-object[{id}]\" value=\"{object}\" />\n\t\t\t\t<input class=\"menu-item-data-parent-id\" type=\"hidden\" name=\"menu-item-parent-id[{id}]\" value=\"{parent}\" />\n\t\t\t\t<input class=\"menu-item-data-position\" type=\"hidden\" name=\"menu-item-position[{id}]\" value=\"{position}\" />\n\t\t\t\t<input class=\"menu-item-data-type\" type=\"hidden\" name=\"menu-item-type[{id}]\" value=\"{kind}\" />\n\t\t\t</div><!-- .menu-item-settings-->\n\t\t\t<ul class=\"menu-item-transport\"></ul>\n\t\t"
    ));
    Ok(out)
}

/// esc_textarea(): htmlspecialchars( $text, ENT_QUOTES ).
fn esc_textarea(value: &[u8]) -> String {
    specialchars(value)
}

/// The heading, Live Preview link and tabs both views share.
fn heading(ctx: &mut Ctx, admin: &mut Admin, locations_screen: bool, tabs: bool) -> Result<String> {
    let admin_url = lossy(&login::admin_url(ctx, "nav-menus.php", "admin")?);
    let mut out =
        String::from("<div class=\"wrap\">\n\t<h1 class=\"wp-heading-inline\">Menus</h1>\n\t");
    if admin.can(ctx, "customize")? {
        require_unhooked(ctx, "removable_query_args")?;
        let uri = lossy(&ctx.request_uri.clone());
        // remove_query_arg( wp_removable_query_args(), REQUEST_URI ).
        let uri = if uri.contains('?') {
            let removable: Vec<(Vec<u8>, Value)> = page::REMOVABLE_QUERY_ARGS
                .iter()
                .map(|k| (k.as_bytes().to_vec(), Value::Bool(false)))
                .collect();
            lossy(
                &wprs_formatting::query_arg::add_query_arg(ctx, &removable, uri.as_bytes())
                    .map_err(|e| e.to_string())?,
            )
        } else {
            uri
        };
        let return_arg = lossy(&wprs_formatting::query_arg::urlencode(uri.as_bytes()));
        let customize = lossy(&login::admin_url(ctx, "customize.php", "admin")?);
        let focus = if locations_screen {
            "autofocus%5Bsection%5D=menu_locations"
        } else {
            "autofocus%5Bpanel%5D=nav_menus"
        };
        let href = esc_url(
            ctx,
            format!("{customize}?{focus}&return={return_arg}").as_bytes(),
        )?;
        out.push_str(&format!(
            " <a class=\"page-title-action hide-if-no-customize\" href=\"{href}\">Manage with Live Preview</a>"
        ));
    }
    let edit_href = esc_url(ctx, admin_url.as_bytes())?;
    let (edit_class, edit_current) = if locations_screen {
        ("", "")
    } else {
        (" nav-tab-active", " aria-current=\"page\"")
    };
    out.push_str(&format!("\n\t<hr class=\"wp-header-end\">\n\n\t<nav class=\"nav-tab-wrapper wp-clearfix\" aria-label=\"Secondary menu\">\n\t\t<a href=\"{edit_href}\" class=\"nav-tab{edit_class}\"{edit_current}>Edit Menus</a>\n\t\t"));
    if tabs {
        let href = esc_url(ctx, format!("{admin_url}?action=locations").as_bytes())?;
        let (class, current) = if locations_screen {
            (" nav-tab-active", " aria-current=\"page\"")
        } else {
            ("", "")
        };
        out.push_str(&format!(
            "\t\t\t<a href=\"{href}\" class=\"nav-tab{class}\"{current}>Manage Locations</a>\n\t\t\t"
        ));
    }
    out.push_str("\t</nav>\n\t");
    Ok(out)
}

/// The Manage Locations tab.
fn locations_body(
    ctx: &mut Ctx,
    admin: &mut Admin,
    menus: &[Row],
    locations: &[(String, String)],
    menu_locations: &[(String, i64)],
    selected: i64,
    messages: &[String],
) -> Result<String> {
    require_unhooked(ctx, "after_menu_locations_table")?;
    let admin_url = lossy(&login::admin_url(ctx, "nav-menus.php", "admin")?);
    let mut out = heading(ctx, admin, true, !menus.is_empty())?;
    for message in messages {
        out.push_str(message);
        out.push('\n');
    }
    if locations.len() == 1 {
        out.push_str(
            "\t<p>Your theme supports one menu. Select which menu you would like to use.</p>",
        );
    } else {
        out.push_str(&format!(
            "\t<p>Your theme supports {} menus. Select which menu appears in each location.</p>",
            locations.len()
        ));
    }
    let action = esc_url(ctx, format!("{admin_url}?action=locations").as_bytes())?;
    out.push_str(&format!("\t<div id=\"menu-locations-wrap\">\n\t\t<form method=\"post\" action=\"{action}\">\n\t\t\t<table class=\"widefat fixed\" id=\"menu-locations-table\">\n\t\t\t\t<thead>\n\t\t\t\t<tr>\n\t\t\t\t\t<th scope=\"col\" class=\"manage-column column-locations\">Menu Location</th>\n\t\t\t\t\t<th scope=\"col\" class=\"manage-column column-menus\">Assigned Menu</th>\n\t\t\t\t</tr>\n\t\t\t\t</thead>\n\t\t\t\t<tbody class=\"menu-locations\">\n\t\t\t\t"));
    for (location, name) in locations {
        let current = menu_locations
            .iter()
            .find(|(l, _)| l == location)
            .map(|(_, m)| *m);
        out.push_str(&format!("\t\t\t\t\t<tr class=\"menu-locations-row\">\n\t\t\t\t\t\t<td class=\"menu-location-title\"><label for=\"locations-{location}\">{name}</label></td>\n\t\t\t\t\t\t<td class=\"menu-location-menus\">\n\t\t\t\t\t\t\t<select name=\"menu-locations[{location}]\" id=\"locations-{location}\">\n\t\t\t\t\t\t\t\t<option value=\"0\">&mdash; Select a Menu &mdash;</option>\n\t\t\t\t\t\t\t\t"));
        for m in menus {
            let id = int(&field(m, "term_id"));
            let (orig, sel) = if current == Some(id) {
                ("data-orig=\"true\"", " selected='selected'")
            } else {
                ("", "")
            };
            let label = excerpt40(&field(m, "name"))?;
            out.push_str(&format!("\t\t\t\t\t\t\t\t\t<option {orig} {sel} value=\"{id}\">\n\t\t\t\t\t\t\t\t\t\t{label}\t\t\t\t\t\t\t\t\t</option>\n\t\t\t\t\t\t\t\t"));
        }
        out.push_str("\t\t\t\t\t\t\t</select>\n\t\t\t\t\t\t\t<div class=\"locations-row-links\">\n\t\t\t\t\t\t\t\t");
        if let Some(menu_id) = current.filter(|m| *m != 0) {
            let href = esc_url(
                ctx,
                format!("{admin_url}?action=edit&menu={menu_id}").as_bytes(),
            )?;
            out.push_str(&format!("<span class=\"locations-edit-menu-link\">\n\t\t\t\t\t\t\t\t\t<a href=\"{href}\">\n\t\t\t\t\t\t\t\t\t\t\t<span aria-hidden=\"true\">Edit</span>\n\t\t\t\t\t\t\t\t\t\t\t<span class=\"screen-reader-text\">Edit selected menu</span>\n\t\t\t\t\t\t\t\t\t\t</a>\t\t\t\t\t\t\t\t</span>\n\t\t\t\t\t\t\t\t"));
        }
        let href = esc_url(
            ctx,
            format!("{admin_url}?action=edit&menu=0&use-location={location}").as_bytes(),
        )?;
        out.push_str(&format!("\t\t\t\t\t\t\t\t<span class=\"locations-add-menu-link\">\n\t\t\t\t\t\t\t\t\t<a href=\"{href}\">Use new menu</a>\t\t\t\t\t\t\t\t</span>\n\t\t\t\t\t\t\t</div><!-- .locations-row-links -->\n\t\t\t\t\t\t</td><!-- .menu-location-menus -->\n\t\t\t\t\t</tr><!-- .menu-locations-row -->\n\t\t\t\t"));
    }
    let save_nonce = nonce(ctx, "save-menu-locations")?;
    let referer = form_referer(ctx)?;
    out.push_str(&format!("\t\t\t\t</tbody>\n\t\t\t</table>\n\t\t\t<p class=\"button-controls wp-clearfix\"><input type=\"submit\" name=\"nav-menu-locations\" id=\"nav-menu-locations\" class=\"button button-primary left\" value=\"Save Changes\"  /></p>\n\t\t\t<input type=\"hidden\" id=\"_wpnonce\" name=\"_wpnonce\" value=\"{save_nonce}\" /><input type=\"hidden\" name=\"_wp_http_referer\" value=\"{referer}\" />\t\t\t<input type=\"hidden\" name=\"menu\" id=\"nav-menu-meta-object-id\" value=\"{selected}\" />\n\t\t</form>\n\t</div><!-- #menu-locations-wrap -->\n\t\t\t</div><!-- /.wrap-->\n"));
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn page_body(
    ctx: &mut Ctx,
    admin: &mut Admin,
    menus: &[Row],
    locations: &[(String, String)],
    menu_locations: &[(String, i64)],
    selected: i64,
    selected_title: &[u8],
    add_new_screen: bool,
    starter: bool,
    use_location: Option<&[u8]>,
    supports_menus: bool,
    hide_item_controls: bool,
    edit_markup: &str,
    sections: &str,
    messages: &[String],
) -> Result<String> {
    let admin_url = lossy(&login::admin_url(ctx, "nav-menus.php", "admin")?);
    let edit_href = esc_url(ctx, admin_url.as_bytes())?;
    let mut out = heading(
        ctx,
        admin,
        false,
        !locations.is_empty() && !menus.is_empty(),
    )?;
    for message in messages {
        out.push_str(message);
        out.push('\n');
    }
    out.push_str("\t\t<div class=\"manage-menus\">\n\t\t");
    let new_menu = esc_url(ctx, format!("{admin_url}?action=edit&menu=0").as_bytes())?;
    if menus.is_empty() {
        out.push_str(
            r#"<span class="first-menu-message">
            Create your first menu below.
            <span class="screen-reader-text">
                Fill in the Menu Name and click the Create Menu button to create your first menu.
            </span>
        </span><!-- /first-menu-message -->"#,
        );
    } else if menus.len() == 1 {
        out.push_str(&format!("\t\t<span class=\"add-edit-menu-action\">\n\t\t\tEdit your menu below, or <a href=\"{new_menu}\">create a new menu</a>. Do not forget to save your changes!\t\t\t<span class=\"screen-reader-text\">\n\t\t\t\tClick the Save Menu button to save your changes.\t\t\t</span>\n\t\t</span><!-- /add-edit-menu-action -->\n\t\t"));
    } else {
        out.push_str(&format!("\t\t\t<form method=\"get\" action=\"{edit_href}\">\n\t\t\t<input type=\"hidden\" name=\"action\" value=\"edit\" />\n\t\t\t<label for=\"select-menu-to-edit\" class=\"selected-menu\">Select a menu to edit:</label>\n\t\t\t<select name=\"menu\" id=\"select-menu-to-edit\">\n\t\t\t\t\t\t\t\t"));
        if add_new_screen {
            out.push_str(
                r#"<option value="0" selected="selected">&mdash; Select &mdash;</option>"#,
            );
        }
        for m in menus {
            let id = int(&field(m, "term_id"));
            let sel = if id == selected {
                " selected='selected'"
            } else {
                ""
            };
            let name = esc_html(ctx, excerpt40(&field(m, "name"))?.as_bytes())?;
            let mut assigned = Vec::new();
            for (location, menu_id) in menu_locations {
                if *menu_id == id
                    && let Some((_, description)) = locations.iter().find(|(l, _)| l == location)
                {
                    assigned.push(description.clone());
                }
            }
            let suffix = if assigned.is_empty() {
                String::new()
            } else {
                let more = if assigned.len() > 3 { " &hellip;" } else { "" };
                assigned.truncate(3);
                format!(" ({}{more})", assigned.join(", "))
            };
            out.push_str(&format!("\t\t\t\t\t<option value=\"{id}\"{sel}>\n\t\t\t\t\t\t{name}{suffix}\t\t\t\t\t</option>\n\t\t\t\t"));
        }
        out.push_str(&format!("\t\t\t</select>\n\t\t\t<span class=\"submit-btn\"><input type=\"submit\" class=\"button\" value=\"Select\"></span>\n\t\t\t<span class=\"add-new-menu-action\">\n\t\t\t\tor <a href=\"{new_menu}\">create a new menu</a>. Do not forget to save your changes!\t\t\t\t<span class=\"screen-reader-text\">\n\t\t\t\t\tClick the Save Menu button to save your changes.\t\t\t\t</span>\n\t\t\t</span><!-- /add-new-menu-action -->\n\t\t</form>\n\t\t\t"));
    }
    let referer = form_referer(ctx)?;
    let add_nonce = nonce(ctx, "add-menu_item")?;
    let disabled = if add_new_screen {
        " metabox-holder-disabled"
    } else {
        ""
    };
    out.push_str(&format!("\t</div><!-- /manage-menus -->\n\t<div id=\"nav-menus-frame\" class=\"wp-clearfix\">\n\t<div id=\"menu-settings-column\" class=\"metabox-holder{disabled}\">\n\n\t\t<div class=\"clear\"></div>\n\n\t\t<form id=\"nav-menu-meta\" class=\"nav-menu-meta\" method=\"post\" enctype=\"multipart/form-data\">\n\t\t\t<input type=\"hidden\" name=\"menu\" id=\"nav-menu-meta-object-id\" value=\"{selected}\" />\n\t\t\t<input type=\"hidden\" name=\"action\" value=\"add-menu-item\" />\n\t\t\t<input type=\"hidden\" id=\"menu-settings-column-nonce\" name=\"menu-settings-column-nonce\" value=\"{add_nonce}\" /><input type=\"hidden\" name=\"_wp_http_referer\" value=\"{referer}\" />\t\t\t<h2>Add menu items</h2>\n\t\t\t{sections}\t\t</form>\n\n\t</div><!-- /#menu-settings-column -->\n"));
    let closed_nonce = nonce(ctx, "closedpostboxes")?;
    let order_nonce = nonce(ctx, "meta-box-order")?;
    let update_nonce = nonce(ctx, "update-nav_menu")?;
    let title_value = esc_attr(ctx, if starter { b"Menu 1" } else { selected_title })?;
    let zero_menu = if starter {
        r#"<input type="hidden" name="zero-menu-state" value="true" />"#
    } else {
        ""
    };
    let name_description = if add_new_screen {
        r#" aria-describedby="menu-name-desc""#
    } else {
        ""
    };
    let save_label = if selected == 0 {
        "Create Menu"
    } else {
        "Save Menu"
    };
    out.push_str(&format!("\t<div id=\"menu-management-liquid\">\n\t\t<div id=\"menu-management\">\n\t\t\t<form id=\"update-nav-menu\" method=\"post\" enctype=\"multipart/form-data\">\n\t\t\t\t<h2>Menu structure</h2>\n\t\t\t\t<div class=\"menu-edit\">\n\t\t\t\t\t<input type=\"hidden\" name=\"nav-menu-data\">\n\t\t\t\t\t<input type=\"hidden\" id=\"closedpostboxesnonce\" name=\"closedpostboxesnonce\" value=\"{closed_nonce}\" /><input type=\"hidden\" id=\"meta-box-order-nonce\" name=\"meta-box-order-nonce\" value=\"{order_nonce}\" /><input type=\"hidden\" id=\"update-nav-menu-nonce\" name=\"update-nav-menu-nonce\" value=\"{update_nonce}\" /><input type=\"hidden\" name=\"_wp_http_referer\" value=\"{referer}\" />{zero_menu}\t\t\t\t\t<input type=\"hidden\" name=\"action\" value=\"update\" />\n\t\t\t\t\t<input type=\"hidden\" name=\"menu\" id=\"menu\" value=\"{selected}\" />\n\t\t\t\t\t<div id=\"nav-menu-header\">\n\t\t\t\t\t\t<div class=\"major-publishing-actions wp-clearfix\">\n\t\t\t\t\t\t\t<label class=\"menu-name-label\" for=\"menu-name\">Menu Name</label>\n\t\t\t\t\t\t\t<input name=\"menu-name\" id=\"menu-name\" type=\"text\" class=\"menu-name regular-text menu-item-textbox form-required\" required=\"required\" value=\"{title_value}\"{name_description} />\n\t\t\t\t\t\t\t<div class=\"publishing-action\">\n\t\t\t\t\t\t\t\t<input type=\"submit\" name=\"save_menu\" id=\"save_menu_header\" class=\"button button-primary button-large menu-save\" value=\"{save_label}\"  />\t\t\t\t\t\t\t</div><!-- END .publishing-action -->\n\t\t\t\t\t\t</div><!-- END .major-publishing-actions -->\n\t\t\t\t\t</div><!-- END .nav-menu-header -->\n\t\t\t\t\t<div id=\"post-body\">\n\t\t\t\t\t\t<div id=\"post-body-content\" class=\"wp-clearfix\">\n\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t"));
    let hide = if hide_item_controls {
        "style=\"display: none;\""
    } else {
        ""
    };
    if add_new_screen {
        out.push_str(r#"<p class="post-body-plain" id="menu-name-desc">Give your menu a name, then click Create Menu.</p>"#);
        if let Some(location) = use_location {
            let location = esc_attr(ctx, location)?;
            out.push_str(&format!(
                r#"<input type="hidden" name="use-location" value="{location}" />"#
            ));
        }
    } else {
        let instructions = if starter {
            "Edit your default menu by adding or removing items. Drag the items into the order you prefer. Click Create Menu to save your changes."
        } else {
            "Drag the items into the order you prefer. Click the arrow on the right of the item to reveal additional configuration options."
        };
        out.push_str(&format!("<div class=\"drag-instructions post-body-plain\" {hide}>\n\t\t\t\t\t\t\t\t\t<p>{instructions}</p>\n\t\t\t\t\t\t\t\t</div>\n\n\t\t\t\t\t\t\t\t<div id=\"nav-menu-bulk-actions-top\" class=\"bulk-actions\" {hide}>\n\t\t\t\t\t\t\t\t\t<label class=\"bulk-select-button\" for=\"bulk-select-switcher-top\">\n\t\t\t\t\t\t\t\t\t\t<input type=\"checkbox\" id=\"bulk-select-switcher-top\" name=\"bulk-select-switcher-top\" class=\"bulk-select-switcher\">\n\t\t\t\t\t\t\t\t\t\t<span class=\"bulk-select-button-label\">Bulk Select</span>\n\t\t\t\t\t\t\t\t\t</label>\n\t\t\t\t\t\t\t\t</div>\n\n\t\t\t\t\t\t\t\t{edit_markup}\n\t\t\t\t\t\t\t\n\t\t\t\t\t\t\t\n\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t<div id=\"nav-menu-bulk-actions-bottom\" class=\"bulk-actions\" {hide}>\n\t\t\t\t\t\t\t\t\t<label class=\"bulk-select-button\" for=\"bulk-select-switcher-bottom\">\n\t\t\t\t\t\t\t\t\t\t<input type=\"checkbox\" id=\"bulk-select-switcher-bottom\" name=\"bulk-select-switcher-top\" class=\"bulk-select-switcher\">\n\t\t\t\t\t\t\t\t\t\t<span class=\"bulk-select-button-label\">Bulk Select</span>\n\t\t\t\t\t\t\t\t\t</label>\n\t\t\t\t\t\t\t\t\t<input type=\"button\" class=\"deletion menu-items-delete disabled\" value=\"Remove Selected Items\">\n\t\t\t\t\t\t\t\t\t<div id=\"pending-menu-items-to-delete\">\n\t\t\t\t\t\t\t\t\t\t<p>List of menu items selected for deletion:</p>\n\t\t\t\t\t\t\t\t\t\t<ul></ul>\n\t\t\t\t\t\t\t\t\t</div>\n\t\t\t\t\t\t\t\t</div>\n\t\t\t\t\t\t\t\n\t\t\t\t\t\t\t"));
    }
    let hide_settings = if starter {
        r#"style="display: none;""#
    } else {
        ""
    };
    out.push_str(&format!("<div class=\"menu-settings\" {hide_settings}>\n\t\t\t\t\t\t\t\t<h3>Menu Settings</h3>\n\t\t\t\t\t\t\t\t\n"));
    // Auto add pages.
    let options = wprs_options::get(ctx, "nav_menu_options", None).map_err(|e| e.to_string())?;
    let auto_add = match &options {
        Value::Array(a) => match a.get(&Key::from_bytes(b"auto_add".to_vec())) {
            Some(Value::Array(list)) => list
                .iter()
                .any(|(_, v)| matches!(v, Value::Int(n) if *n == selected)),
            Some(_) => return unsupported("non-array auto_add menus"),
            None => false,
        },
        _ => false,
    };
    let checked = if auto_add { " checked='checked'" } else { "" };
    out.push_str(&format!("\t\t\t\t\t\t\t\t<fieldset class=\"menu-settings-group auto-add-pages\">\n\t\t\t\t\t\t\t\t\t<legend class=\"menu-settings-group-name howto\">Auto add pages</legend>\n\t\t\t\t\t\t\t\t\t<div class=\"menu-settings-input checkbox-input\">\n\t\t\t\t\t\t\t\t\t\t<input type=\"checkbox\"{checked} name=\"auto-add-pages\" id=\"auto-add-pages\" value=\"1\" /> <label for=\"auto-add-pages\">Automatically add new top-level pages to this menu</label>\n\t\t\t\t\t\t\t\t\t</div>\n\t\t\t\t\t\t\t\t</fieldset>\n\n\t\t\t\t\t\t\t\t\n\t\t\t\t\t\t\t\t\t"));
    if supports_menus {
        out.push_str(" <fieldset class=\"menu-settings-group menu-theme-locations\">\n\t\t\t\t\t\t\t\t\t\t<legend class=\"menu-settings-group-name howto\">Menu location</legend>\n\t\t\t\t\t\t\t\t\t\t");
        for (location, description) in locations {
            let current = menu_locations
                .iter()
                .find(|(l, _)| l == location)
                .map(|(_, m)| *m);
            let checked = if current == Some(selected) && selected != 0 {
                " checked='checked'"
            } else {
                ""
            };
            let set_id = match current {
                Some(m) if m != 0 && m != selected => format!("theme-location-set-{location}"),
                _ => String::new(),
            };
            let loc = esc_attr(ctx, location.as_bytes())?;
            let described = if set_id.is_empty() {
                String::new()
            } else {
                format!(
                    "\n\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t\taria-describedby=\"{}\"\n\t\t\t\t\t\t\t\t\t\t\t\t\t",
                    esc_attr(ctx, set_id.as_bytes())?
                )
            };
            let desc = esc_html(ctx, description.as_bytes())?;
            out.push_str(&format!("\t\t\t\t\t\t\t\t\t\t\t<div class=\"menu-settings-input checkbox-input\">\n\t\t\t\t\t\t\t\t\t\t\t\t<input type=\"checkbox\"{checked}\n\t\t\t\t\t\t\t\t\t\t\t\t\tname=\"menu-locations[{loc}]\"\n\t\t\t\t\t\t\t\t\t\t\t\t\tid=\"locations-{loc}\"\n\t\t\t\t\t\t\t\t\t\t\t\t\tvalue=\"{selected}\"\n\t\t\t\t\t\t\t\t\t\t\t\t\t{described}\t\t\t\t\t\t\t\t\t\t\t\t/>\n\t\t\t\t\t\t\t\t\t\t\t\t<label for=\"locations-{loc}\">\n\t\t\t\t\t\t\t\t\t\t\t\t\t{desc}\t\t\t\t\t\t\t\t\t\t\t\t</label>\n\t\t\t\t\t\t\t\t\t\t\t\t"));
            if !set_id.is_empty() {
                let other = current.unwrap_or(0);
                let name = match menus.iter().find(|m| int(&field(m, "term_id")) == other) {
                    Some(m) => esc_html(ctx, &field(m, "name"))?,
                    None => "an unknown menu".into(),
                };
                out.push_str(&format!("\t\t\t\t\t\t\t\t\t\t\t\t\t<span class=\"theme-location-set\" id=\"{set_id}\">\n\t\t\t\t\t\t\t\t\t\t\t\t\t\t(Currently set to: {name})\t\t\t\t\t\t\t\t\t\t\t\t\t</span>\n\t\t\t\t\t\t\t\t\t\t\t\t"));
            }
            out.push_str("\t\t\t\t\t\t\t\t\t\t\t</div>\n\t\t\t\t\t\t\t\t\t\t");
        }
        out.push_str("</fieldset>");
    }
    let delete_action = if menus.is_empty() {
        String::new()
    } else if add_new_screen {
        format!(
            r#"<span class="cancel-action"><a class="submitcancel cancellation menu-cancel" href="{edit_href}">Cancel</a></span><!-- END .cancel-action -->"#
        )
    } else {
        let delete_nonce = nonce(ctx, &format!("delete-nav_menu-{selected}"))?;
        let delete =
            format!("{admin_url}?action=delete&amp;menu={selected}&amp;_wpnonce={delete_nonce}");
        format!(
            "<span class=\"delete-action\">\n\t\t\t\t\t\t\t\t\t<a class=\"submitdelete deletion menu-delete\" href=\"{delete}\">Delete Menu</a>\t\t\t\t\t\t\t\t</span><!-- END .delete-action -->"
        )
    };
    out.push_str(&format!("\t\t\t\t\t\t\t\t\t</fieldset>\n\n\t\t\t\t\t\t\t\t\n\t\t\t\t\t\t\t</div>\n\t\t\t\t\t\t</div><!-- /#post-body-content -->\n\t\t\t\t\t</div><!-- /#post-body -->\n\t\t\t\t\t<div id=\"nav-menu-footer\">\n\t\t\t\t\t\t<div class=\"major-publishing-actions\">\n\t\t\t\t\t\t\t<div class=\"publishing-action\">\n\t\t\t\t\t\t\t\t<input type=\"submit\" name=\"save_menu\" id=\"save_menu_footer\" class=\"button button-primary button-large menu-save\" value=\"{save_label}\"  />\t\t\t\t\t\t\t</div><!-- END .publishing-action -->\n\t\t\t\t\t\t\t\n\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t{delete_action}\n\t\t\t\t\t\t\t\t\n\t\t\t\t\t\t\t\t\t\t\t\t</div><!-- END .major-publishing-actions -->\n\t\t\t\t\t</div><!-- /#nav-menu-footer -->\n\t\t\t\t</div><!-- /.menu-edit -->\n\t\t\t</form><!-- /#update-nav-menu -->\n\t\t</div><!-- /#menu-management -->\n\t</div><!-- /#menu-management-liquid -->\n\t</div><!-- /#nav-menus-frame -->\n\t</div><!-- /.wrap-->\n"));
    Ok(out)
}

/// wp_nav_menu_item_post_type_meta_box() for wp_ajax_menu_get_metabox().
pub(crate) fn ajax_post_type_box(ctx: &mut Ctx, name: &str) -> Result<String> {
    let mut state = State {
        placeholder: 0,
        selected: 0,
        ajax: true,
    };
    post_type_box_inner(ctx, &mut state, name)
}

/// wp_nav_menu_item_taxonomy_meta_box() for wp_ajax_menu_get_metabox().
pub(crate) fn ajax_taxonomy_box(ctx: &mut Ctx, name: &str) -> Result<String> {
    let mut state = State {
        placeholder: 0,
        selected: 0,
        ajax: true,
    };
    taxonomy_box(ctx, &mut state, name)
}

/// Checklist markup for a single post in _wp_ajax_menu_quick_search().
pub(crate) fn ajax_checklist_post(
    ctx: &mut Ctx,
    placeholder: &mut i64,
    post: &Row,
) -> Result<String> {
    let item = setup_post(ctx, post)?;
    let mut state = State {
        placeholder: *placeholder,
        selected: 0,
        ajax: true,
    };
    let out = checklist(ctx, &mut state, &[item], false)?;
    *placeholder = state.placeholder;
    Ok(out)
}

/// Checklist markup for a single term in _wp_ajax_menu_quick_search().
pub(crate) fn ajax_checklist_term(
    ctx: &mut Ctx,
    placeholder: &mut i64,
    row: &Row,
    taxonomy: &str,
) -> Result<String> {
    let item = setup_term(ctx, row, taxonomy)?;
    let mut state = State {
        placeholder: *placeholder,
        selected: 0,
        ajax: true,
    };
    let out = checklist(ctx, &mut state, &[item], false)?;
    *placeholder = state.placeholder;
    Ok(out)
}

/// Description restored by wp_ajax_add_menu_item() from wp_setup_nav_menu_item( $post ).
pub(crate) fn ajax_setup_post_description(ctx: &mut Ctx, post: &Row) -> Result<Vec<u8>> {
    Ok(setup_post(ctx, post)?.description)
}

/// Description restored by wp_ajax_add_menu_item() from wp_setup_nav_menu_item( $term ).
pub(crate) fn ajax_setup_term_description(
    ctx: &mut Ctx,
    row: &Row,
    taxonomy: &str,
) -> Result<Vec<u8>> {
    Ok(setup_term(ctx, row, taxonomy)?.description)
}

/// Walker_Nav_Menu_Edit markup for a single item in wp_ajax_add_menu_item().
pub(crate) fn ajax_edit_item(
    ctx: &mut Ctx,
    post: &Row,
    admin_url: &str,
    now: i64,
) -> Result<String> {
    let mut item = setup_menu_item(ctx, post)?;
    if item.title.is_empty() {
        item.title = b"Menu Item".to_vec();
    }
    item.label = Some(item.title.clone());
    let mut out = edit_item(ctx, &item, 0, admin_url, now)?;
    out.push_str("</li>\n");
    Ok(out)
}
