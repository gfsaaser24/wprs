//! nav-menu-template.php's wp_nav_menu() with nav-menu.php's
//! wp_get_nav_menu_object(), wp_get_nav_menu_items() and
//! wp_setup_nav_menu_item(), _wp_menu_item_classes_by_context(), and
//! Walker::walk() / Walker_Nav_Menu. Menu item filters that change an item
//! object (pre_wp_setup_nav_menu_item, wp_setup_nav_menu_item,
//! wp_get_nav_menu_items, wp_nav_menu_objects) refuse; the string and
//! attribute filters of the walker run.
use super::{echo, take_hook_error};
use crate::{ThemeContext, ThemeError};
use wprs_feeds::content;
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(value: &[u8]) -> Value {
    Value::String(value.to_vec())
}

fn int(bytes: &[u8]) -> i64 {
    Value::String(bytes.to_vec()).to_int()
}

fn field(row: &Row, name: &str) -> Vec<u8> {
    content::field(row, name)
}

fn string(value: Value, what: &str) -> Result<Vec<u8>, ThemeError> {
    match value {
        Value::String(s) => Ok(s),
        Value::Null | Value::Bool(false) => Ok(Vec::new()),
        Value::Int(n) => Ok(n.to_string().into_bytes()),
        _ => unsupported(format!("non-string {what} results")),
    }
}

fn filter<C: ThemeContext>(
    ctx: &mut C,
    hook: &str,
    value: Value,
    args: &[Value],
) -> Result<Value, ThemeError> {
    let value = apply_filters(ctx, hook, value, args);
    take_hook_error(ctx)?;
    Ok(value)
}

/// One set-up nav menu item (a WP_Post with the menu item properties).
#[derive(Debug, Clone)]
pub struct MenuItem {
    pub post: Row,
    pub id: i64,
    pub db_id: i64,
    pub menu_item_parent: i64,
    pub object_id: i64,
    pub object: Vec<u8>,
    pub kind: Vec<u8>,
    pub title: Vec<u8>,
    pub url: Vec<u8>,
    pub target: Vec<u8>,
    pub attr_title: Vec<u8>,
    pub description: Vec<u8>,
    pub classes: Vec<Vec<u8>>,
    pub xfn: Vec<u8>,
    pub menu_order: i64,
    pub post_parent: i64,
    pub current: bool,
    pub current_item_ancestor: bool,
    pub current_item_parent: bool,
    /// `$menu_item->type_label`.
    pub type_label: Vec<u8>,
    pub invalid: bool,
}

impl MenuItem {
    /// The item as the WP_Post object filters receive.
    pub fn value(&self) -> Value {
        let Value::Object { mut properties, .. } = content::post_value(&self.post) else {
            unreachable!("post_value is an object");
        };
        let set = |p: &mut PhpArray, name: &str, v: Value| {
            p.insert(key(name), v);
        };
        set(&mut properties, "db_id", Value::Int(self.db_id));
        set(
            &mut properties,
            "menu_item_parent",
            text(self.menu_item_parent.to_string().as_bytes()),
        );
        set(
            &mut properties,
            "object_id",
            text(self.object_id.to_string().as_bytes()),
        );
        set(&mut properties, "object", text(&self.object));
        set(&mut properties, "type", text(&self.kind));
        set(&mut properties, "title", text(&self.title));
        set(&mut properties, "url", text(&self.url));
        set(&mut properties, "target", text(&self.target));
        set(&mut properties, "attr_title", text(&self.attr_title));
        set(&mut properties, "description", text(&self.description));
        let mut classes = PhpArray::new();
        for (i, class) in self.classes.iter().enumerate() {
            classes.insert(Key::Int(i as i64), text(class));
        }
        set(&mut properties, "classes", Value::Array(classes));
        set(&mut properties, "xfn", text(&self.xfn));
        set(&mut properties, "menu_order", Value::Int(self.menu_order));
        set(&mut properties, "current", Value::Bool(self.current));
        set(
            &mut properties,
            "current_item_ancestor",
            Value::Bool(self.current_item_ancestor),
        );
        set(
            &mut properties,
            "current_item_parent",
            Value::Bool(self.current_item_parent),
        );
        Value::Object {
            class: "WP_Post".into(),
            properties,
        }
    }
}

fn post_meta<C: ThemeContext>(ctx: &mut C, id: i64, name: &str) -> Result<Value, ThemeError> {
    let p = ctx.table_prefix();
    let rows = ctx.query_column(&format!(
        "SELECT meta_value FROM {p}postmeta WHERE post_id = {id} AND meta_key = '{name}' ORDER BY meta_id ASC LIMIT 1"
    ))?;
    Ok(match rows.into_iter().next() {
        Some(value) => wprs_php::storage::decode_stored(&value),
        None => Value::String(Vec::new()),
    })
}

fn meta_bytes<C: ThemeContext>(ctx: &mut C, id: i64, name: &str) -> Result<Vec<u8>, ThemeError> {
    string(post_meta(ctx, id, name)?, "post meta")
}

/// wp_get_nav_menu_object( $menu ) for a term ID: the nav_menu term.
pub fn wp_get_nav_menu_object<C: ThemeContext>(
    ctx: &mut C,
    menu: i64,
) -> Result<Option<Row>, ThemeError> {
    crate::comments::require_unhooked(
        ctx,
        &["wp_get_nav_menu_object", "get_term", "get_nav_menu"],
    )?;
    if menu == 0 {
        return Ok(None);
    }
    Ok(wprs_feeds::permalinks::term_row(ctx, menu, "nav_menu")?)
}

/// wp_get_nav_menus(): the nav_menu terms, `(term_id, name)` by name.
pub fn wp_get_nav_menus<C: ThemeContext>(ctx: &mut C) -> Result<Vec<(i64, Vec<u8>)>, ThemeError> {
    crate::comments::require_unhooked(
        ctx,
        &[
            "wp_get_nav_menus",
            "get_terms_args",
            "terms_clauses",
            "get_terms",
            "get_term",
            "get_nav_menu",
        ],
    )?;
    let p = ctx.table_prefix();
    let rows = ctx.query_rows(&format!(
        "SELECT t.term_id, t.name FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE tt.taxonomy IN ('nav_menu') ORDER BY t.name ASC"
    ))?;
    Ok(rows
        .iter()
        .map(|r| (int(&field(r, "term_id")), field(r, "name")))
        .collect())
}

/// wp_setup_nav_menu_item( $menu_item ) for a nav_menu_item post.
pub fn setup<C: ThemeContext>(ctx: &mut C, post: Row) -> Result<MenuItem, ThemeError> {
    let id = int(&field(&post, "ID"));
    let menu_item_parent = int(&meta_bytes(ctx, id, "_menu_item_menu_item_parent")?);
    let object_id = int(&meta_bytes(ctx, id, "_menu_item_object_id")?);
    let object = meta_bytes(ctx, id, "_menu_item_object")?;
    let kind = meta_bytes(ctx, id, "_menu_item_type")?;
    let post_title = field(&post, "post_title");
    let mut invalid = false;
    let mut type_label = "Custom Link";
    let (title, url) = match kind.as_slice() {
        b"post_type" => {
            // get_post_type_object()->labels->singular_name.
            type_label = match object.as_slice() {
                b"post" => "Post",
                b"page" => "Page",
                b"attachment" => "Media",
                _ => return unsupported("menu items for other post types"),
            };
            let original = crate::comments::get_post(ctx, object_id)?;
            if original
                .as_ref()
                .is_some_and(|p| field(p, "post_status") == b"trash")
            {
                invalid = true;
            }
            let (url, original_title) = match &original {
                Some(original) => {
                    let url = content::get_permalink(ctx, original)?;
                    let title = filter(
                        ctx,
                        "the_title",
                        text(&field(original, "post_title")),
                        &[Value::Int(object_id)],
                    )?;
                    (url, string(title, "the_title")?)
                }
                None => {
                    invalid = true;
                    (Vec::new(), Vec::new())
                }
            };
            let original_title = if original_title.is_empty() {
                format!("#{object_id} (no title)").into_bytes()
            } else {
                original_title
            };
            let title = if post_title.is_empty() {
                original_title
            } else {
                post_title.clone()
            };
            (title, url)
        }
        b"taxonomy" => {
            let taxonomy = String::from_utf8_lossy(&object).into_owned();
            type_label = match taxonomy.as_str() {
                "category" => "Category",
                "post_tag" => "Tag",
                "post_format" => "Format",
                _ => return unsupported("menu items for other taxonomies"),
            };
            let term = wprs_feeds::permalinks::term_row(ctx, object_id, &taxonomy)?;
            let (url, original_title) = match &term {
                Some(term) => (
                    wprs_feeds::permalinks::get_term_link(ctx, term)?,
                    field(term, "name"),
                ),
                None => {
                    invalid = true;
                    (Vec::new(), Vec::new())
                }
            };
            let original_title = if original_title.is_empty() {
                format!("#{object_id} (no title)").into_bytes()
            } else {
                original_title
            };
            let title = if post_title.is_empty() {
                original_title
            } else {
                post_title.clone()
            };
            (title, url)
        }
        b"post_type_archive" => return unsupported("post type archive menu items"),
        _ => (post_title.clone(), meta_bytes(ctx, id, "_menu_item_url")?),
    };
    let target = meta_bytes(ctx, id, "_menu_item_target")?;
    let attr_title = string(
        filter(
            ctx,
            "nav_menu_attr_title",
            text(&field(&post, "post_excerpt")),
            &[],
        )?,
        "nav_menu_attr_title",
    )?;
    let trimmed =
        wprs_formatting::chars::wp_trim_words(ctx, &field(&post, "post_content"), 200, None)
            .map_err(|e| ThemeError::Unsupported(format!("wp_trim_words: {e:?}")))?;
    let description = string(
        filter(ctx, "nav_menu_description", text(&trimmed), &[])?,
        "nav_menu_description",
    )?;
    // (array) get_post_meta( $id, '_menu_item_classes', true ).
    let classes = match post_meta(ctx, id, "_menu_item_classes")? {
        Value::Array(list) => list
            .iter()
            .map(|(_, v)| string(v.clone(), "menu item classes"))
            .collect::<Result<Vec<_>, _>>()?,
        Value::String(s) => vec![s],
        _ => return unsupported("non-array menu item classes"),
    };
    let xfn = meta_bytes(ctx, id, "_menu_item_xfn")?;
    Ok(MenuItem {
        menu_order: int(&field(&post, "menu_order")),
        post_parent: int(&field(&post, "post_parent")),
        post,
        id,
        db_id: id,
        menu_item_parent,
        object_id,
        object,
        kind,
        title,
        url,
        target,
        attr_title,
        description,
        classes,
        xfn,
        current: false,
        current_item_ancestor: false,
        current_item_parent: false,
        type_label: type_label.into(),
        invalid,
    })
}

/// wp_get_nav_menu_items( $menu ) on the front end.
pub fn wp_get_nav_menu_items<C: ThemeContext>(
    ctx: &mut C,
    menu: &Row,
) -> Result<Vec<MenuItem>, ThemeError> {
    crate::comments::require_unhooked(
        ctx,
        &[
            "pre_wp_setup_nav_menu_item",
            "wp_setup_nav_menu_item",
            "wp_get_nav_menu_items",
        ],
    )?;
    if int(&field(menu, "count")) <= 0 {
        return Ok(Vec::new());
    }
    let tt_id = int(&field(menu, "term_taxonomy_id"));
    let p = ctx.table_prefix();
    // get_posts(): published nav_menu_item posts in the menu, by menu_order.
    let posts = ctx.query_rows(&format!(
        "SELECT p.* FROM {p}posts p INNER JOIN {p}term_relationships tr ON p.ID = tr.object_id WHERE tr.term_taxonomy_id = {tt_id} AND p.post_type = 'nav_menu_item' AND p.post_status = 'publish' GROUP BY p.ID ORDER BY p.menu_order ASC"
    ))?;
    let mut items = Vec::new();
    for post in posts {
        let item = setup(ctx, post)?;
        // _is_valid_nav_menu_item(), front end only.
        if !item.invalid {
            items.push(item);
        }
    }
    // wp_list_sort( $items, array( 'menu_order' => 'ASC' ) ), then renumbered.
    items.sort_by_key(|item| item.menu_order);
    for (i, item) in items.iter_mut().enumerate() {
        item.menu_order = i as i64 + 1;
    }
    Ok(items)
}

/// _get_term_hierarchy( 'category' ): child => parent.
fn term_parents<C: ThemeContext>(
    ctx: &mut C,
    taxonomy: &str,
) -> Result<Vec<(i64, i64)>, ThemeError> {
    let p = ctx.table_prefix();
    let rows = ctx.query_rows(&format!(
        "SELECT term_id, parent FROM {p}term_taxonomy WHERE taxonomy = '{taxonomy}' AND parent > 0"
    ))?;
    Ok(rows
        .iter()
        .map(|r| (int(&field(r, "term_id")), int(&field(r, "parent"))))
        .collect())
}

fn ancestors_of(start: i64, parents: &[(i64, i64)]) -> Vec<i64> {
    let mut map: Vec<(i64, i64)> = parents.to_vec();
    let mut out = Vec::new();
    let mut desc = start;
    loop {
        out.push(desc);
        match map.iter().position(|(child, _)| *child == desc) {
            Some(at) => {
                desc = map[at].1;
                map.remove(at);
            }
            None => break,
        }
        if desc == 0 {
            break;
        }
    }
    out
}

/// wp_get_nav_menu_items( $menu ) and _wp_menu_item_classes_by_context()
/// outside a front-end page: the global WP_Query ran no query (a REST
/// request), so no item is current.
pub fn wp_get_nav_menu_items_without_query<C: ThemeContext>(
    ctx: &mut C,
    menu: &Row,
) -> Result<Vec<MenuItem>, ThemeError> {
    let mut items = wp_get_nav_menu_items(ctx, menu)?;
    classes_by_context_for(ctx, &wprs_query::wp_query::WpQuery::default(), &mut items)?;
    Ok(items)
}

/// _wp_menu_item_classes_by_context( $menu_items ).
fn classes_by_context<C: ThemeContext>(
    ctx: &mut C,
    items: &mut [MenuItem],
) -> Result<(), ThemeError> {
    let main = super::conditional::main_query(ctx)?;
    classes_by_context_for(ctx, &main, items)
}

fn classes_by_context_for<C: ThemeContext>(
    ctx: &mut C,
    main: &wprs_query::wp_query::WpQuery,
    items: &mut [MenuItem],
) -> Result<(), ThemeError> {
    let (queried, queried_id) = wprs_query::wp_query::get_queried_object(ctx, main)?;
    let f = main.flags;
    let option_int = |ctx: &mut C, name: &str| -> Result<i64, ThemeError> {
        Ok(wprs_options::get(ctx, name, None)?.to_int())
    };
    let home_page_id = option_int(ctx, "page_for_posts")?;
    let mut possible_object_parents: Vec<i64> = Vec::new();
    let mut possible_taxonomy_ancestors: Vec<(Vec<u8>, Vec<i64>)> = Vec::new();
    let queried_post = match &queried {
        Some(wprs_query::wp_query::QueriedObject::Post(post)) => Some(post.clone()),
        _ => None,
    };
    let queried_term = match &queried {
        Some(wprs_query::wp_query::QueriedObject::Term(term)) => Some(term.clone()),
        _ => None,
    };
    if f.is_singular
        && let Some(post) = &queried_post
        && field(post, "post_type") == b"post"
    {
        // The post's hierarchical taxonomies: category.
        let parents = term_parents(ctx, "category")?;
        let terms = wprs_feeds::terms::get_the_terms(ctx, queried_id, "category")?;
        let mut ancestors = Vec::new();
        for term in &terms {
            let id = int(&field(term, "term_id"));
            possible_object_parents.push(id);
            ancestors.extend(ancestors_of(id, &parents));
        }
        possible_taxonomy_ancestors.push((b"category".to_vec(), ancestors));
    } else if f.is_singular
        && let Some(post) = &queried_post
        && field(post, "post_type") != b"page"
    {
        return unsupported("menu item context for other post types");
    } else if let Some(term) = &queried_term
        && field(term, "taxonomy") == b"category"
    {
        let parents = term_parents(ctx, "category")?;
        let ancestors = ancestors_of(int(&field(term, "term_id")), &parents);
        possible_taxonomy_ancestors.push((b"category".to_vec(), ancestors));
    }
    possible_object_parents.retain(|id| *id != 0);
    let front_page_id = option_int(ctx, "page_on_front")?;
    let privacy_id = option_int(ctx, "wp_page_for_privacy_policy")?;
    let mut active_object: Vec<u8> = Vec::new();
    let mut active_ancestor_item_ids: Vec<i64> = Vec::new();
    let mut active_parent_item_ids: Vec<i64> = Vec::new();
    let mut active_parent_object_ids: Vec<i64> = Vec::new();
    let queried_taxonomy = queried_term.as_ref().map(|t| field(t, "taxonomy"));
    for item in items.iter_mut() {
        item.current = false;
        let mut classes = item.classes.clone();
        classes.push(b"menu-item".to_vec());
        classes.push([b"menu-item-type-".as_slice(), &item.kind].concat());
        classes.push([b"menu-item-object-".as_slice(), &item.object].concat());
        if item.kind == b"post_type" && front_page_id == item.object_id {
            classes.push(b"menu-item-home".to_vec());
        }
        if item.kind == b"post_type" && privacy_id == item.object_id {
            classes.push(b"menu-item-privacy-policy".to_vec());
        }
        let mut make_current = |ctx: &mut C,
                                item: &mut MenuItem,
                                classes: &mut Vec<Vec<u8>>|
         -> Result<(), ThemeError> {
            classes.push(b"current-menu-item".to_vec());
            item.current = true;
            let mut ancestor = item.db_id;
            loop {
                ancestor = int(&meta_bytes(ctx, ancestor, "_menu_item_menu_item_parent")?);
                if ancestor == 0 || active_ancestor_item_ids.contains(&ancestor) {
                    break;
                }
                active_ancestor_item_ids.push(ancestor);
            }
            Ok(())
        };
        if f.is_singular
            && item.kind == b"taxonomy"
            && possible_object_parents.contains(&item.object_id)
        {
            active_parent_object_ids.push(item.object_id);
            active_parent_item_ids.push(item.db_id);
            active_object = queried_post
                .as_ref()
                .map(|p| field(p, "post_type"))
                .unwrap_or_default();
        } else if item.object_id == queried_id
            && ((home_page_id != 0
                && item.kind == b"post_type"
                && f.is_home
                && home_page_id == item.object_id)
                || (item.kind == b"post_type" && f.is_singular)
                || (item.kind == b"taxonomy"
                    && (f.is_category || f.is_tag || f.is_tax)
                    && queried_taxonomy.as_deref() == Some(item.object.as_slice())))
        {
            make_current(ctx, item, &mut classes)?;
            if item.kind == b"post_type" && item.object == b"page" {
                classes.push(b"page_item".to_vec());
                classes.push(format!("page-item-{}", item.object_id).into_bytes());
                classes.push(b"current_page_item".to_vec());
            }
            active_parent_item_ids.push(item.menu_item_parent);
            active_parent_object_ids.push(item.post_parent);
            active_object = item.object.clone();
        } else if item.kind == b"post_type_archive" {
            return unsupported("post type archive menu items");
        } else if item.object == b"custom" {
            // The request URL forms the custom link is compared with.
            let uri = ctx.request_uri();
            let root_relative = untrailingslashit(&uri);
            let host = ctx.request_host();
            let current_url = [b"http://".as_slice(), &host, &root_relative].concat();
            let raw_item_url = match item.url.iter().position(|c| *c == b'#') {
                Some(at) if at > 0 => item.url[..at].to_vec(),
                _ => item.url.clone(),
            };
            let item_url = untrailingslashit(&raw_item_url);
            let rw = wprs_feeds::permalinks::rewrite(ctx)?;
            let index = rw.index.as_bytes().to_vec();
            let indexless = untrailingslashit(
                current_url
                    .strip_suffix(index.as_slice())
                    .unwrap_or(&current_url),
            );
            let decode = |u: &[u8]| wprs_php::functions::urldecode(u);
            let matches = [
                current_url.clone(),
                decode(&current_url),
                indexless.clone(),
                decode(&indexless),
                root_relative.clone(),
                decode(&root_relative),
            ];
            let home = content::home_url(ctx, b"")?;
            if !raw_item_url.is_empty() && matches.contains(&item_url) {
                make_current(ctx, item, &mut classes)?;
                if home == untrailingslashit(&current_url) || home == untrailingslashit(&indexless)
                {
                    classes.push(b"current_page_item".to_vec());
                }
                active_parent_item_ids.push(item.menu_item_parent);
                active_parent_object_ids.push(item.post_parent);
                active_object = item.object.clone();
            } else if item_url == home && crate::page::is_front_page(ctx, main, &queried)? {
                classes.push(b"current-menu-item".to_vec());
            }
            if untrailingslashit(&item_url) == home {
                classes.push(b"menu-item-home".to_vec());
            }
        }
        if home_page_id != 0
            && item.kind == b"post_type"
            && !f.is_page
            && home_page_id == item.object_id
        {
            classes.push(b"current_page_parent".to_vec());
        }
        item.classes = unique(classes);
    }
    let filtered = |ids: Vec<i64>| -> Vec<i64> {
        let mut out = Vec::new();
        for id in ids {
            if id != 0 && !out.contains(&id) {
                out.push(id);
            }
        }
        out
    };
    let active_ancestor_item_ids = filtered(active_ancestor_item_ids);
    let active_parent_item_ids = filtered(active_parent_item_ids);
    let active_parent_object_ids = filtered(active_parent_object_ids);
    let queried_ancestors: Vec<i64> = match &queried_post {
        Some(post) if field(post, "post_type") == b"page" => {
            crate::comments::require_unhooked(ctx, &["get_post_ancestors"])?;
            let mut out = Vec::new();
            let mut parent = int(&field(post, "post_parent"));
            while parent != 0 && !out.contains(&parent) && parent != queried_id {
                out.push(parent);
                parent = crate::comments::get_post(ctx, parent)?
                    .map_or(0, |p| int(&field(&p, "post_parent")));
            }
            out
        }
        _ => Vec::new(),
    };
    for item in items.iter_mut() {
        let mut classes = item.classes.clone();
        item.current_item_ancestor = false;
        item.current_item_parent = false;
        let post_ancestor = item.kind == b"post_type"
            && queried_post
                .as_ref()
                .is_some_and(|p| field(p, "post_type") == b"page")
            && queried_ancestors.contains(&item.object_id)
            && item.object_id != queried_id;
        let taxonomy_ancestor = item.kind == b"taxonomy"
            && possible_taxonomy_ancestors
                .iter()
                .any(|(tax, ids)| *tax == item.object && ids.contains(&item.object_id))
            && (queried_term.is_none() || item.object_id != queried_id);
        if post_ancestor || taxonomy_ancestor {
            let label = match (&queried_term, &queried_post) {
                (Some(term), _) => field(term, "taxonomy"),
                (None, Some(post)) => field(post, "post_type"),
                _ => Vec::new(),
            };
            classes.push([b"current-".as_slice(), &label, b"-ancestor"].concat());
        }
        if active_ancestor_item_ids.contains(&item.db_id) {
            classes.push(b"current-menu-ancestor".to_vec());
            item.current_item_ancestor = true;
        }
        if active_parent_item_ids.contains(&item.db_id) {
            classes.push(b"current-menu-parent".to_vec());
            item.current_item_parent = true;
        }
        if active_parent_object_ids.contains(&item.object_id) {
            classes.push([b"current-".as_slice(), &active_object, b"-parent"].concat());
        }
        if item.kind == b"post_type" && item.object == b"page" {
            if classes.iter().any(|c| c == b"current-menu-parent") {
                classes.push(b"current_page_parent".to_vec());
            }
            if classes.iter().any(|c| c == b"current-menu-ancestor") {
                classes.push(b"current_page_ancestor".to_vec());
            }
        }
        item.classes = unique(classes);
    }
    Ok(())
}

fn untrailingslashit(value: &[u8]) -> Vec<u8> {
    let mut end = value.len();
    while end > 0 && matches!(value[end - 1], b'/' | b'\\') {
        end -= 1;
    }
    value[..end].to_vec()
}

fn unique(classes: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    for class in classes {
        if !out.contains(&class) {
            out.push(class);
        }
    }
    out
}

/// wp_nav_menu() arguments (the `$args` object).
#[derive(Debug, Clone)]
pub struct NavMenuArgs {
    /// The `menu` argument as a menu term ID.
    pub menu: Option<i64>,
    pub theme_location: Vec<u8>,
    pub menu_class: Vec<u8>,
    pub menu_id: Vec<u8>,
    pub container: Option<Vec<u8>>,
    pub container_class: Vec<u8>,
    pub container_id: Vec<u8>,
    pub container_aria_label: Vec<u8>,
    pub before: Vec<u8>,
    pub after: Vec<u8>,
    pub link_before: Vec<u8>,
    pub link_after: Vec<u8>,
    pub items_wrap: Vec<u8>,
    pub depth: i64,
    pub fallback: bool,
}

impl Default for NavMenuArgs {
    fn default() -> Self {
        Self {
            menu: None,
            theme_location: Vec::new(),
            menu_class: b"menu".to_vec(),
            menu_id: Vec::new(),
            container: Some(b"div".to_vec()),
            container_class: Vec::new(),
            container_id: Vec::new(),
            container_aria_label: Vec::new(),
            before: Vec::new(),
            after: Vec::new(),
            link_before: Vec::new(),
            link_after: Vec::new(),
            items_wrap: b"<ul id=\"%1$s\" class=\"%2$s\">%3$s</ul>".to_vec(),
            depth: 0,
            fallback: true,
        }
    }
}

impl NavMenuArgs {
    fn value(&self) -> Value {
        let mut p = PhpArray::new();
        for (name, v) in [
            ("menu_class", &self.menu_class),
            ("menu_id", &self.menu_id),
            ("container_class", &self.container_class),
            ("container_id", &self.container_id),
            ("container_aria_label", &self.container_aria_label),
            ("before", &self.before),
            ("after", &self.after),
            ("link_before", &self.link_before),
            ("link_after", &self.link_after),
            ("items_wrap", &self.items_wrap),
            ("theme_location", &self.theme_location),
        ] {
            p.insert(key(name), text(v));
        }
        p.insert(
            key("container"),
            self.container
                .as_ref()
                .map_or(Value::Bool(false), |c| text(c)),
        );
        p.insert(key("depth"), Value::Int(self.depth));
        p.insert(key("item_spacing"), text(b"preserve"));
        p.insert(key("echo"), Value::Bool(true));
        p.insert(key("walker"), text(b""));
        Value::Object {
            class: "stdClass".into(),
            properties: p,
        }
    }

    fn update_from(&mut self, value: &Value) -> Result<(), ThemeError> {
        let Value::Object { properties, .. } = value else {
            return unsupported("non-object nav menu arguments");
        };
        let get = |name: &str| properties.get(&key(name)).cloned().unwrap_or(Value::Null);
        self.before = string(get("before"), "nav menu before")?;
        self.after = string(get("after"), "nav menu after")?;
        self.link_before = string(get("link_before"), "nav menu link_before")?;
        self.link_after = string(get("link_after"), "nav menu link_after")?;
        Ok(())
    }
}

/// Walker::build_atts().
fn build_atts<C: ThemeContext>(ctx: &mut C, atts: &PhpArray) -> Result<Vec<u8>, ThemeError> {
    let mut out = Vec::new();
    for (name, value) in atts.iter() {
        let value = match value {
            Value::String(s) if !s.is_empty() => s.clone(),
            Value::Int(n) => n.to_string().into_bytes(),
            Value::Bool(true) => b"1".to_vec(),
            Value::Float(_) => return unsupported("float menu attributes"),
            _ => continue,
        };
        let name = match name {
            Key::String(s) => s.clone(),
            Key::Int(n) => n.to_string().into_bytes(),
        };
        let value = if name == b"href" {
            content::esc_url(ctx, &value)?
        } else {
            content::esc_attr(ctx, &value)?
        };
        out.extend(b" ");
        out.extend(name);
        out.extend(b"=\"");
        out.extend(value);
        out.extend(b"\"");
    }
    Ok(out)
}

struct Walk<'a> {
    args: NavMenuArgs,
    privacy_policy_url: Vec<u8>,
    out: Vec<u8>,
    children: Vec<(i64, Vec<&'a MenuItem>)>,
}

impl<'a> Walk<'a> {
    fn start_lvl<C: ThemeContext>(&mut self, ctx: &mut C, depth: i64) -> Result<(), ThemeError> {
        let indent = "\t".repeat(depth as usize);
        let classes = filter(
            ctx,
            "nav_menu_submenu_css_class",
            Value::Array({
                let mut a = PhpArray::new();
                a.insert(Key::Int(0), text(b"sub-menu"));
                a
            }),
            &[self.args.value(), Value::Int(depth)],
        )?;
        let class_names = join_classes(&classes)?;
        let mut atts = PhpArray::new();
        atts.insert(key("class"), text(&class_names));
        let atts = match filter(
            ctx,
            "nav_menu_submenu_attributes",
            Value::Array(atts),
            &[self.args.value(), Value::Int(depth)],
        )? {
            Value::Array(a) => a,
            _ => return unsupported("non-array nav_menu_submenu_attributes results"),
        };
        let attributes = build_atts(ctx, &atts)?;
        self.out.extend(format!("\n{indent}<ul").as_bytes());
        self.out.extend(attributes);
        self.out.extend(b">\n");
        Ok(())
    }

    fn end_lvl(&mut self, depth: i64) {
        let indent = "\t".repeat(depth as usize);
        self.out.extend(format!("{indent}</ul>\n").as_bytes());
    }

    fn start_el<C: ThemeContext>(
        &mut self,
        ctx: &mut C,
        item: &MenuItem,
        depth: i64,
    ) -> Result<(), ThemeError> {
        let indent = "\t".repeat(depth as usize);
        let mut classes = item.classes.clone();
        classes.push(format!("menu-item-{}", item.id).into_bytes());
        let item_value = item.value();
        let args = filter(
            ctx,
            "nav_menu_item_args",
            self.args.value(),
            &[item_value.clone(), Value::Int(depth)],
        )?;
        // $args is an object: changes persist for later items.
        self.args.update_from(&args)?;
        // array_filter( $classes ): falsy entries go, keys are kept.
        let mut list = PhpArray::new();
        for (i, class) in classes.into_iter().enumerate() {
            if !class.is_empty() && class != b"0" {
                list.insert(Key::Int(i as i64), text(&class));
            }
        }
        let class_names = filter(
            ctx,
            "nav_menu_css_class",
            Value::Array(list),
            &[item_value.clone(), args.clone(), Value::Int(depth)],
        )?;
        let class_names = join_classes(&class_names)?;
        let id = string(
            filter(
                ctx,
                "nav_menu_item_id",
                text(format!("menu-item-{}", item.id).as_bytes()),
                &[item_value.clone(), args.clone(), Value::Int(depth)],
            )?,
            "nav_menu_item_id",
        )?;
        let mut li = PhpArray::new();
        li.insert(key("id"), text(&id));
        li.insert(key("class"), text(&class_names));
        let li = match filter(
            ctx,
            "nav_menu_item_attributes",
            Value::Array(li),
            &[item_value.clone(), args.clone(), Value::Int(depth)],
        )? {
            Value::Array(a) => a,
            _ => return unsupported("non-array nav_menu_item_attributes results"),
        };
        let li = build_atts(ctx, &li)?;
        self.out.extend(indent.as_bytes());
        self.out.extend(b"<li");
        self.out.extend(li);
        self.out.extend(b">");
        let title = string(
            filter(ctx, "the_title", text(&item.title), &[Value::Int(item.id)])?,
            "the_title",
        )?;
        let the_title_filtered = title.clone();
        let title = string(
            filter(
                ctx,
                "nav_menu_item_title",
                text(&title),
                &[item_value.clone(), args.clone(), Value::Int(depth)],
            )?,
            "nav_menu_item_title",
        )?;
        let mut atts = PhpArray::new();
        atts.insert(key("target"), text(&item.target));
        let mut rel = item.xfn.clone();
        let href = if !item.url.is_empty() && item.url != b"0" {
            if self.privacy_policy_url == item.url {
                rel = if rel.is_empty() || rel == b"0" {
                    b"privacy-policy".to_vec()
                } else {
                    [rel.as_slice(), b" privacy-policy"].concat()
                };
            }
            item.url.clone()
        } else {
            Vec::new()
        };
        atts.insert(key("rel"), text(&rel));
        atts.insert(key("href"), text(&href));
        atts.insert(
            key("aria-current"),
            text(if item.current { b"page" } else { b"" }),
        );
        let norm = |s: &[u8]| String::from_utf8_lossy(s).to_lowercase().trim().to_owned();
        let attr_title = norm(&item.attr_title);
        let title_attr = if !item.attr_title.is_empty()
            && item.attr_title != b"0"
            && attr_title != norm(&item.title)
            && attr_title != norm(&the_title_filtered)
            && attr_title != norm(&title)
        {
            item.attr_title.clone()
        } else {
            Vec::new()
        };
        atts.insert(key("title"), text(&title_attr));
        let atts = match filter(
            ctx,
            "nav_menu_link_attributes",
            Value::Array(atts),
            &[item_value.clone(), args.clone(), Value::Int(depth)],
        )? {
            Value::Array(a) => a,
            _ => return unsupported("non-array nav_menu_link_attributes results"),
        };
        let attributes = build_atts(ctx, &atts)?;
        let item_output = [
            self.args.before.as_slice(),
            b"<a",
            &attributes,
            b">",
            &self.args.link_before,
            &title,
            &self.args.link_after,
            b"</a>",
            &self.args.after,
        ]
        .concat();
        let item_output = string(
            filter(
                ctx,
                "walker_nav_menu_start_el",
                text(&item_output),
                &[item_value, Value::Int(depth), args],
            )?,
            "walker_nav_menu_start_el",
        )?;
        self.out.extend(item_output);
        Ok(())
    }

    fn end_el(&mut self) {
        self.out.extend(b"</li>\n");
    }

    fn display<C: ThemeContext>(
        &mut self,
        ctx: &mut C,
        item: &'a MenuItem,
        max_depth: i64,
        depth: i64,
    ) -> Result<(), ThemeError> {
        self.start_el(ctx, item, depth)?;
        let mut new_level = false;
        if (max_depth == 0 || max_depth > depth + 1)
            && let Some(at) = self.children.iter().position(|(id, _)| *id == item.db_id)
        {
            let (_, kids) = self.children.remove(at);
            for child in kids {
                if !new_level {
                    new_level = true;
                    self.start_lvl(ctx, depth)?;
                }
                self.display(ctx, child, max_depth, depth + 1)?;
            }
        }
        if new_level {
            self.end_lvl(depth);
        }
        self.end_el();
        Ok(())
    }
}

fn join_classes(value: &Value) -> Result<Vec<u8>, ThemeError> {
    let Value::Array(list) = value else {
        return unsupported("non-array menu class lists");
    };
    let mut parts = Vec::new();
    for (_, v) in list.iter() {
        parts.push(string(v.clone(), "menu classes")?);
    }
    Ok(parts.join(&b' '))
}

/// The `$menu_id_slugs` of wp_nav_menu() for this request.
#[derive(Debug, Default)]
pub struct MenuIdSlugs(pub Vec<Vec<u8>>);

/// wp_nav_menu( $args ) for a theme location; echoes the menu. Returns
/// whether anything was printed. No fallback callback is ported: a location
/// without a menu with a fallback refuses.
pub fn wp_nav_menu<C: ThemeContext>(ctx: &mut C, args: NavMenuArgs) -> Result<bool, ThemeError> {
    crate::comments::require_unhooked(
        ctx,
        &[
            "wp_nav_menu_args",
            "pre_wp_nav_menu",
            "wp_nav_menu_container_allowedtags",
            "wp_nav_menu_objects",
            "wp_nav_menu_items",
            "wp_nav_menu",
        ],
    )?;
    // The nav menu for the requested menu, then for the theme location.
    let mut menu = match args.menu {
        Some(id) => wp_get_nav_menu_object(ctx, id)?,
        None => None,
    };
    if menu.is_none() && !args.theme_location.is_empty() {
        let locations = super::menus::get_nav_menu_locations(ctx)?;
        if let Some(menu_id) = locations.get(&Key::from_bytes(args.theme_location.clone())) {
            let menu_id = menu_id.to_int();
            menu = wp_get_nav_menu_object(ctx, menu_id)?;
        }
    }
    if menu.is_none() && args.theme_location.is_empty() {
        return unsupported("wp_nav_menu() falling back to the first menu with items");
    }
    let Some(menu) = menu else {
        if args.fallback {
            return unsupported("wp_nav_menu() fallback callbacks");
        }
        return Ok(false);
    };
    let mut items = wp_get_nav_menu_items(ctx, &menu)?;
    if items.is_empty() && args.theme_location.is_empty() && args.fallback {
        return unsupported("wp_nav_menu() fallback callbacks");
    }
    let slug = field(&menu, "slug");
    let mut nav_menu = Vec::new();
    let mut show_container = false;
    if let Some(container) = args
        .container
        .clone()
        .filter(|c| !c.is_empty() && c != b"0")
        && matches!(container.as_slice(), b"div" | b"nav")
    {
        show_container = true;
        let class = if args.container_class.is_empty() {
            [b" class=\"menu-".as_slice(), &slug, b"-container\""].concat()
        } else {
            [
                b" class=\"".as_slice(),
                &content::esc_attr(ctx, &args.container_class)?,
                b"\"",
            ]
            .concat()
        };
        let id = if args.container_id.is_empty() {
            Vec::new()
        } else {
            [
                b" id=\"".as_slice(),
                &content::esc_attr(ctx, &args.container_id)?,
                b"\"",
            ]
            .concat()
        };
        let aria = if container == b"nav" && !args.container_aria_label.is_empty() {
            [
                b" aria-label=\"".as_slice(),
                &content::esc_attr(ctx, &args.container_aria_label)?,
                b"\"",
            ]
            .concat()
        } else {
            Vec::new()
        };
        nav_menu.extend([b"<".as_slice(), &container, &id, &class, &aria, b">"].concat());
    }
    classes_by_context(ctx, &mut items)?;
    // $sorted_menu_items keyed by menu_order; parents get menu-item-has-children.
    for item in items.iter_mut() {
        if item.id == item.menu_item_parent {
            item.menu_item_parent = 0;
        }
    }
    let parents: Vec<i64> = items
        .iter()
        .filter(|i| i.menu_item_parent != 0)
        .map(|i| i.menu_item_parent)
        .collect();
    for item in items.iter_mut() {
        if parents.contains(&item.id) {
            item.classes.push(b"menu-item-has-children".to_vec());
        }
    }
    // walk_nav_menu_tree(): Walker::walk() over db_id / menu_item_parent.
    let privacy_policy_url = {
        let id = wprs_options::get(ctx, "wp_page_for_privacy_policy", None)?.to_int();
        let mut url = Vec::new();
        if id != 0
            && let Some(post) = crate::comments::get_post(ctx, id)?
            && field(&post, "post_status") == b"publish"
        {
            url = content::get_permalink(ctx, &post)?;
        }
        string(
            filter(ctx, "privacy_policy_url", text(&url), &[Value::Int(id)])?,
            "privacy_policy_url",
        )?
    };
    let mut walk = Walk {
        args: args.clone(),
        privacy_policy_url,
        out: Vec::new(),
        children: Vec::new(),
    };
    let max_depth = args.depth;
    if max_depth < -1 {
        return Ok(false);
    }
    if max_depth == -1 {
        for item in &items {
            walk.display(ctx, item, 1, 0)?;
        }
    } else if !items.is_empty() {
        let mut top: Vec<&MenuItem> = Vec::new();
        for item in &items {
            if item.menu_item_parent == 0 {
                top.push(item);
            } else {
                match walk
                    .children
                    .iter_mut()
                    .find(|(id, _)| *id == item.menu_item_parent)
                {
                    Some((_, kids)) => kids.push(item),
                    None => walk.children.push((item.menu_item_parent, vec![item])),
                }
            }
        }
        if top.is_empty() {
            return unsupported("menus without top-level items");
        }
        for item in top {
            walk.display(ctx, item, max_depth, 0)?;
        }
        if max_depth == 0 && !walk.children.is_empty() {
            let orphans: Vec<&MenuItem> =
                walk.children.drain(..).flat_map(|(_, kids)| kids).collect();
            for orphan in orphans {
                walk.display(ctx, orphan, 1, 0)?;
            }
        }
    }
    let items_html = walk.out;
    let wrap_id = if !args.menu_id.is_empty() {
        args.menu_id.clone()
    } else {
        let mut wrap_id = [b"menu-".as_slice(), &slug].concat();
        let used = &ctx.theme_state().classic.menu_id_slugs.0;
        while used.contains(&wrap_id) {
            return_unsupported_if_numbered(&wrap_id)?;
            wrap_id.extend(b"-1");
        }
        wrap_id
    };
    ctx.theme_state()
        .classic
        .menu_id_slugs
        .0
        .push(wrap_id.clone());
    let filter_slug = format!("wp_nav_menu_{}_items", String::from_utf8_lossy(&slug));
    crate::comments::require_unhooked(ctx, &[&filter_slug])?;
    if items_html.is_empty() {
        return Ok(false);
    }
    let wrap_id = content::esc_attr(ctx, &wrap_id)?;
    let wrap_class = content::esc_attr(ctx, &args.menu_class)?;
    let wrapped = sprintf3(&args.items_wrap, &wrap_id, &wrap_class, &items_html)?;
    nav_menu.extend(wrapped);
    if show_container {
        nav_menu.extend(b"</");
        nav_menu.extend(args.container.clone().unwrap_or_default());
        nav_menu.extend(b">");
    }
    echo(ctx, nav_menu);
    Ok(true)
}

fn return_unsupported_if_numbered(wrap_id: &[u8]) -> Result<(), ThemeError> {
    if wrap_id.last().is_some_and(u8::is_ascii_digit) {
        return unsupported("renumbered nav menu ids");
    }
    Ok(())
}

/// sprintf( $items_wrap, $wrap_id, $wrap_class, $items ).
fn sprintf3(format: &[u8], a: &[u8], b: &[u8], c: &[u8]) -> Result<Vec<u8>, ThemeError> {
    let values = [a, b, c];
    let mut out = Vec::new();
    let mut i = 0;
    let mut next = 0;
    while i < format.len() {
        if format[i] != b'%' {
            out.push(format[i]);
            i += 1;
            continue;
        }
        let rest = &format[i + 1..];
        if rest.first() == Some(&b'%') {
            out.push(b'%');
            i += 2;
        } else if rest.len() >= 3
            && (b'1'..=b'3').contains(&rest[0])
            && rest[1] == b'$'
            && rest[2] == b's'
        {
            out.extend_from_slice(values[(rest[0] - b'1') as usize]);
            i += 4;
        } else if rest.first() == Some(&b's') && next < 3 {
            out.extend_from_slice(values[next]);
            next += 1;
            i += 2;
        } else {
            return unsupported("sprintf() conversions in items_wrap");
        }
    }
    Ok(out)
}

/// `WP_Classic_To_Block_Menu_Converter::convert( $menu )`.
pub fn wp_classic_to_block_menu_convert<C: ThemeContext>(
    ctx: &mut C,
    menu: &Value,
) -> Result<Value, ThemeError> {
    let menu_id = match menu {
        Value::Object { class, properties } if class == "WP_Term" => {
            let tax = properties
                .get_bytes(b"taxonomy")
                .map(Value::to_string_bytes)
                .unwrap_or_default();
            if tax != b"nav_menu" {
                return Ok(wp_invalid_menu_error());
            }
            properties.get_bytes(b"term_id").map_or(0, Value::to_int)
        }
        Value::Int(n) => *n,
        Value::String(s) => Value::String(s.clone()).to_int(),
        _ => return Ok(wp_invalid_menu_error()),
    };
    if menu_id <= 0 {
        return Ok(wp_invalid_menu_error());
    }
    let Some(menu_row) = wp_get_nav_menu_object(ctx, menu_id)? else {
        return Ok(wp_invalid_menu_error());
    };
    let items = wp_get_nav_menu_items_without_query(ctx, &menu_row)?;
    if items.is_empty() {
        return Ok(Value::String(Vec::new()));
    }
    let blocks = classic_menu_items_to_blocks(0, &items);
    let serialized = wprs_blocks::serialize::blocks(&blocks).map_err(|_| {
        ThemeError::Unsupported("serialize_blocks in WP_Classic_To_Block_Menu_Converter".into())
    })?;
    Ok(Value::String(serialized))
}

fn wp_invalid_menu_error() -> Value {
    let mut errors = PhpArray::new();
    let mut msgs = PhpArray::new();
    msgs.insert(
        Key::Int(0),
        Value::String(b"The menu provided is not a valid menu.".to_vec()),
    );
    errors.insert(
        Key::from_bytes(b"invalid_menu".to_vec()),
        Value::Array(msgs),
    );
    let mut props = PhpArray::new();
    props.insert(Key::from_bytes(b"errors".to_vec()), Value::Array(errors));
    props.insert(
        Key::from_bytes(b"error_data".to_vec()),
        Value::Array(PhpArray::new()),
    );
    Value::Object {
        class: "WP_Error".into(),
        properties: props,
    }
}

fn classic_menu_items_to_blocks(
    parent: i64,
    items: &[MenuItem],
) -> Vec<wprs_blocks::parser::Block> {
    let mut blocks = Vec::new();
    for item in items.iter().filter(|i| i.menu_item_parent == parent) {
        let has_children = items.iter().any(|i| i.menu_item_parent == item.id);
        let text = |b: &[u8]| Value::String(b.to_vec());
        let class_name = if item.classes.is_empty() {
            Value::Null
        } else {
            text(&item.classes.join(&b' '))
        };
        let id = if item.object == b"custom" {
            Value::Null
        } else {
            text(item.object_id.to_string().as_bytes())
        };
        let kind: Vec<u8> = item
            .kind
            .iter()
            .map(|c| if *c == b'_' { b'-' } else { *c })
            .collect();
        let rel = if item.xfn.is_empty() {
            Value::Null
        } else {
            text(&item.xfn)
        };
        let mut attrs = PhpArray::new();
        for (k, v) in [
            ("className", class_name),
            ("description", text(&item.description)),
            ("id", id),
            ("kind", text(&kind)),
            ("label", text(&item.title)),
            ("opensInNewTab", Value::Bool(item.target == b"_blank")),
            ("rel", rel),
            ("title", text(&item.attr_title)),
            ("type", text(&item.object)),
            ("url", text(&item.url)),
        ] {
            attrs.insert(Key::from_bytes(k.as_bytes().to_vec()), v);
        }
        let inner_blocks = if has_children {
            classic_menu_items_to_blocks(item.id, items)
        } else {
            Vec::new()
        };
        let inner_content = inner_blocks
            .iter()
            .map(|b| Some(wprs_blocks::serialize::block(b).unwrap_or_default()))
            .collect();
        blocks.push(wprs_blocks::parser::Block {
            name: Some(if has_children {
                b"core/navigation-submenu".to_vec()
            } else {
                b"core/navigation-link".to_vec()
            }),
            attrs: Value::Array(attrs),
            inner_blocks,
            inner_content,
            inner_html: Vec::new(),
        });
    }
    blocks
}
