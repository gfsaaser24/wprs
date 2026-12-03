//! Ports of `wp-includes/nav-menu.php`: navigation menu CRUD, lookup,
//! item cache priming, auto-add pages, changeset cleanup, parent reset,
//! and nav-menu hooks.

use crate::Ctx;
use crate::theme_functions::{get_theme_mod, set_theme_mod};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext as _;

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn sval(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn sql_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        match ch {
            '\'' => out.push_str("\\'"),
            '\\' => out.push_str("\\\\"),
            '\0' => out.push_str("\\0"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out.push('\'');
    out
}

fn wp_error(code: &str, message: &str) -> Value {
    let mut msgs = PhpArray::new();
    msgs.insert(Key::Int(0), sval(message));
    let mut errors = PhpArray::new();
    errors.insert(key(code), Value::Array(msgs));
    let mut props = PhpArray::new();
    props.insert(key("errors"), Value::Array(errors));
    props.insert(key("error_data"), Value::Array(PhpArray::new()));
    props.insert(key("additional_data"), Value::Array(PhpArray::new()));
    Value::Object {
        class: "WP_Error".to_string(),
        properties: props,
    }
}

fn term_row_to_value(row: &wprs_query::Row) -> Value {
    let field = |name: &str| -> Vec<u8> { wprs_feeds::content::field(row, name) };
    let parse_i64 = |name: &str| -> i64 {
        String::from_utf8_lossy(&field(name))
            .parse::<i64>()
            .unwrap_or(0)
    };
    let mut props = PhpArray::new();
    props.insert(key("term_id"), Value::Int(parse_i64("term_id")));
    props.insert(key("name"), Value::String(field("name")));
    props.insert(key("slug"), Value::String(field("slug")));
    props.insert(key("term_group"), Value::Int(parse_i64("term_group")));
    props.insert(
        key("term_taxonomy_id"),
        Value::Int(parse_i64("term_taxonomy_id")),
    );
    props.insert(key("taxonomy"), Value::String(field("taxonomy")));
    props.insert(key("description"), Value::String(field("description")));
    props.insert(key("parent"), Value::Int(parse_i64("parent")));
    props.insert(key("count"), Value::Int(parse_i64("count")));
    props.insert(key("filter"), sval("raw"));
    Value::Object {
        class: "WP_Term".to_string(),
        properties: props,
    }
}

fn term_prop_str(v: &Value, prop: &str) -> Option<String> {
    match v {
        Value::Object { properties, .. } => properties
            .get(&key(prop))
            .map(|x| lossy(&x.to_string_bytes())),
        Value::Array(a) => a.get(&key(prop)).map(|x| lossy(&x.to_string_bytes())),
        _ => None,
    }
}

fn term_prop_i64(v: &Value, prop: &str) -> i64 {
    match v {
        Value::Object { properties, .. } => properties.get(&key(prop)).map_or(0, Value::to_int),
        Value::Array(a) => a.get(&key(prop)).map_or(0, Value::to_int),
        _ => 0,
    }
}

/// `wp-includes/nav-menu.php::wp_get_nav_menu_object( $menu )`.
///
/// Dispatches `wp_get_nav_menu_object`.
pub(crate) fn wp_get_nav_menu_object(ctx: &mut Ctx, menu: &Value) -> Result<Value, String> {
    let mut menu_obj = Value::Bool(false);

    if matches!(menu, Value::Object { .. }) {
        menu_obj = menu.clone();
    } else if menu.to_bool() {
        let p = ctx.table_prefix();
        let id = menu.to_int();
        let mut found = None;
        if id > 0 {
            let rows = ctx
                .query_rows(&format!(
                    "SELECT t.term_id, t.name, t.slug, t.term_group, tt.term_taxonomy_id, tt.taxonomy, tt.description, tt.parent, tt.count \
                     FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id \
                     WHERE tt.taxonomy = 'nav_menu' AND t.term_id = {id} LIMIT 1"
                ))
                .map_err(|e| e.to_string())?;
            if let Some(row) = rows.first() {
                found = Some(term_row_to_value(row));
            }
        }
        if found.is_none() {
            let s = lossy(&menu.to_string_bytes());
            let qs = sql_quote(&s);
            let rows = ctx
                .query_rows(&format!(
                    "SELECT t.term_id, t.name, t.slug, t.term_group, tt.term_taxonomy_id, tt.taxonomy, tt.description, tt.parent, tt.count \
                     FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id \
                     WHERE tt.taxonomy = 'nav_menu' AND t.slug = {qs} LIMIT 1"
                ))
                .map_err(|e| e.to_string())?;
            if let Some(row) = rows.first() {
                found = Some(term_row_to_value(row));
            }
        }
        if found.is_none() {
            let s = lossy(&menu.to_string_bytes());
            let qs = sql_quote(&s);
            let rows = ctx
                .query_rows(&format!(
                    "SELECT t.term_id, t.name, t.slug, t.term_group, tt.term_taxonomy_id, tt.taxonomy, tt.description, tt.parent, tt.count \
                     FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id \
                     WHERE tt.taxonomy = 'nav_menu' AND t.name = {qs} LIMIT 1"
                ))
                .map_err(|e| e.to_string())?;
            if let Some(row) = rows.first() {
                found = Some(term_row_to_value(row));
            }
        }
        if let Some(t) = found {
            menu_obj = t;
        }
    }

    Ok(wprs_hooks::apply_filters(
        ctx,
        "wp_get_nav_menu_object",
        menu_obj,
        std::slice::from_ref(menu),
    ))
}

/// `wp-includes/nav-menu.php::is_nav_menu( $menu )`.
pub(crate) fn is_nav_menu(ctx: &mut Ctx, menu: &Value) -> Result<bool, String> {
    if !menu.to_bool() {
        return Ok(false);
    }
    let menu_obj = wp_get_nav_menu_object(ctx, menu)?;
    if !menu_obj.to_bool() {
        return Ok(false);
    }
    if matches!(&menu_obj, Value::Object { class, .. } if class == "WP_Error") {
        return Ok(false);
    }
    Ok(term_prop_str(&menu_obj, "taxonomy").as_deref() == Some("nav_menu"))
}

/// `wp-includes/nav-menu.php::is_nav_menu_item( $menu_item_id = 0 )`.
pub(crate) fn is_nav_menu_item(ctx: &mut Ctx, menu_item_id: &Value) -> Result<bool, String> {
    if matches!(menu_item_id, Value::Object { class, .. } if class == "WP_Error") {
        return Ok(false);
    }
    let id = menu_item_id.to_int();
    if id <= 0 {
        return Ok(false);
    }
    let p = ctx.table_prefix();
    let rows = ctx
        .query_column(&format!(
            "SELECT post_type FROM {p}posts WHERE ID = {id} LIMIT 1"
        ))
        .map_err(|e| e.to_string())?;
    Ok(rows.first().map(Vec::as_slice) == Some(b"nav_menu_item"))
}

/// `wp-includes/nav-menu.php::wp_get_nav_menu_name( $location )`.
///
/// Dispatches `wp_get_nav_menu_name`.
pub(crate) fn wp_get_nav_menu_name(ctx: &mut Ctx, location: &str) -> Result<String, String> {
    let mut menu_name = String::new();
    let locations = get_theme_mod(ctx, "nav_menu_locations", Value::Bool(false))?;
    if let Value::Array(locs) = locations
        && let Some(loc_id) = locs.get(&key(location))
    {
        let menu = wp_get_nav_menu_object(ctx, loc_id)?;
        if let Some(name) = term_prop_str(&menu, "name")
            && !name.is_empty()
        {
            menu_name = name;
        }
    }
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "wp_get_nav_menu_name",
        sval(&menu_name),
        &[sval(location)],
    );
    Ok(lossy(&filtered.to_string_bytes()))
}

/// `wp-includes/nav-menu.php::wp_get_nav_menus( $args = array() )`.
///
/// Dispatches `wp_get_nav_menus`.
pub(crate) fn wp_get_nav_menus(ctx: &mut Ctx, args: &PhpArray) -> Result<Value, String> {
    let p = ctx.table_prefix();
    let rows = ctx
        .query_rows(&format!(
            "SELECT t.term_id, t.name, t.slug, t.term_group, tt.term_taxonomy_id, tt.taxonomy, tt.description, tt.parent, tt.count \
             FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id \
             WHERE tt.taxonomy = 'nav_menu' ORDER BY t.name ASC"
        ))
        .map_err(|e| e.to_string())?;
    let mut list = PhpArray::new();
    for (i, row) in rows.iter().enumerate() {
        list.insert(Key::Int(i as i64), term_row_to_value(row));
    }
    let mut parsed_args = PhpArray::new();
    parsed_args.insert(key("taxonomy"), sval("nav_menu"));
    parsed_args.insert(key("hide_empty"), Value::Bool(false));
    parsed_args.insert(key("orderby"), sval("name"));
    for (k, v) in args.iter() {
        parsed_args.insert(k.clone(), v.clone());
    }
    Ok(wprs_hooks::apply_filters(
        ctx,
        "wp_get_nav_menus",
        Value::Array(list),
        &[Value::Array(parsed_args)],
    ))
}

/// `wp-includes/nav-menu.php::wp_create_nav_menu( $menu_name )` &
/// `wp_update_nav_menu_object( $menu_id = 0, $menu_data = array() )`.
///
/// Dispatches `wp_create_nav_menu` on creation and `wp_update_nav_menu` on update.
pub(crate) fn wp_update_nav_menu_object(
    ctx: &mut Ctx,
    menu_id: i64,
    menu_data: &PhpArray,
) -> Result<Value, String> {
    let existing = wp_get_nav_menu_object(ctx, &Value::Int(menu_id))?;
    let menu_name = menu_data
        .get(&key("menu-name"))
        .map(|v| lossy(&v.to_string_bytes()))
        .unwrap_or_default();
    let description = menu_data
        .get(&key("description"))
        .map(|v| lossy(&v.to_string_bytes()))
        .unwrap_or_default();
    let parent = menu_data.get(&key("parent")).map_or(0, Value::to_int);

    let p = ctx.table_prefix();
    let qname = sql_quote(&menu_name);
    let conflict_rows = ctx
        .query_column(&format!(
            "SELECT t.term_id FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id \
             WHERE tt.taxonomy = 'nav_menu' AND t.name = {qname} LIMIT 1"
        ))
        .map_err(|e| e.to_string())?;
    if let Some(cid_bytes) = conflict_rows.first() {
        let cid = lossy(cid_bytes).parse::<i64>().unwrap_or(0);
        if cid != menu_id {
            let escaped = lossy(&crate::login::esc_html(ctx, menu_name.as_bytes())?);
            return Ok(wp_error(
                "menu_exists",
                &format!(
                    "The menu name <strong>{escaped}</strong> conflicts with another menu name. Please try another."
                ),
            ));
        }
    }

    if !existing.to_bool() {
        let slug = lossy(
            &wprs_formatting::slug::sanitize_title_with_dashes::<String>(
                menu_name.as_bytes(),
                true,
            )
            .map_err(|e| format!("{e:?}"))?,
        );
        let term_id = ctx
            .query_insert_row(
                "terms",
                &[
                    ("name", wprs_db::Field::text(menu_name.as_bytes())),
                    ("slug", wprs_db::Field::text(slug.as_bytes())),
                    ("term_group", wprs_db::Field::Int(0)),
                ],
            )
            .map_err(|e| e.to_string())? as i64;
        ctx.query_insert_row(
            "term_taxonomy",
            &[
                ("term_id", wprs_db::Field::Int(term_id)),
                ("taxonomy", wprs_db::Field::text(b"nav_menu")),
                ("description", wprs_db::Field::text(description.as_bytes())),
                ("parent", wprs_db::Field::Int(parent)),
                ("count", wprs_db::Field::Int(0)),
            ],
        )
        .map_err(|e| e.to_string())?;

        wprs_hooks::do_action(
            ctx,
            "wp_create_nav_menu",
            &[Value::Int(term_id), Value::Array(menu_data.clone())],
        );
        return Ok(Value::Int(term_id));
    }

    let real_id = term_prop_i64(&existing, "term_id");
    if real_id <= 0 {
        return Ok(Value::Int(0));
    }
    let qdesc = sql_quote(&description);
    ctx.query_rows(&format!(
        "UPDATE {p}terms SET name = {qname} WHERE term_id = {real_id}"
    ))
    .map_err(|e| e.to_string())?;
    ctx.query_rows(&format!(
        "UPDATE {p}term_taxonomy SET description = {qdesc}, parent = {parent} WHERE term_id = {real_id} AND taxonomy = 'nav_menu'"
    ))
    .map_err(|e| e.to_string())?;

    wprs_hooks::do_action(
        ctx,
        "wp_update_nav_menu",
        &[Value::Int(real_id), Value::Array(menu_data.clone())],
    );
    Ok(Value::Int(real_id))
}

/// `wp-includes/nav-menu.php::wp_create_nav_menu( $menu_name )`.
pub(crate) fn wp_create_nav_menu(ctx: &mut Ctx, menu_name: &str) -> Result<Value, String> {
    let mut data = PhpArray::new();
    data.insert(key("menu-name"), sval(menu_name));
    wp_update_nav_menu_object(ctx, 0, &data)
}

/// `wp-includes/nav-menu.php::wp_delete_nav_menu( $menu )`.
///
/// Dispatches `wp_delete_nav_menu`.
pub(crate) fn wp_delete_nav_menu(ctx: &mut Ctx, menu: &Value) -> Result<Value, String> {
    let menu_obj = wp_get_nav_menu_object(ctx, menu)?;
    if !menu_obj.to_bool() {
        return Ok(Value::Bool(false));
    }
    let term_id = term_prop_i64(&menu_obj, "term_id");
    let tt_id = term_prop_i64(&menu_obj, "term_taxonomy_id");
    let p = ctx.table_prefix();

    // Delete menu item posts associated with this menu.
    let item_ids = ctx
        .query_column(&format!(
            "SELECT object_id FROM {p}term_relationships WHERE term_taxonomy_id = {tt_id}"
        ))
        .map_err(|e| e.to_string())?;
    for id_bytes in item_ids {
        let oid = lossy(&id_bytes).parse::<i64>().unwrap_or(0);
        if oid > 0 {
            let _ = ctx.query_rows(&format!("DELETE FROM {p}postmeta WHERE post_id = {oid}"));
            let _ = ctx.query_rows(&format!("DELETE FROM {p}posts WHERE ID = {oid}"));
        }
    }
    let _ = ctx.query_rows(&format!(
        "DELETE FROM {p}term_relationships WHERE term_taxonomy_id = {tt_id}"
    ));
    let _ = ctx.query_rows(&format!(
        "DELETE FROM {p}term_taxonomy WHERE term_taxonomy_id = {tt_id}"
    ));
    let _ = ctx.query_rows(&format!("DELETE FROM {p}terms WHERE term_id = {term_id}"));

    // Clear from nav_menu_locations theme mod.
    let mut locations = match get_theme_mod(ctx, "nav_menu_locations", Value::Bool(false))? {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };
    let mut to_zero = Vec::new();
    for (k, v) in locations.iter() {
        if v.to_int() == term_id {
            to_zero.push(k.clone());
        }
    }
    for k in to_zero {
        locations.insert(k, Value::Int(0));
    }
    set_theme_mod(ctx, "nav_menu_locations", Value::Array(locations))?;

    wprs_hooks::do_action(ctx, "wp_delete_nav_menu", &[Value::Int(term_id)]);
    Ok(Value::Bool(true))
}

/// `wp-includes/nav-menu.php::wp_get_nav_menu_items( $menu, $args = array() )`.
///
/// Dispatches `wp_get_nav_menu_items`.
pub(crate) fn wp_get_nav_menu_items(
    ctx: &mut Ctx,
    menu: &Value,
    args: &PhpArray,
) -> Result<Value, String> {
    let menu_obj = wp_get_nav_menu_object(ctx, menu)?;
    if !menu_obj.to_bool() {
        return Ok(Value::Bool(false));
    }
    let tt_id = term_prop_i64(&menu_obj, "term_taxonomy_id");
    let count = term_prop_i64(&menu_obj, "count");
    let p = ctx.table_prefix();

    let mut items = PhpArray::new();
    if count > 0 {
        let rows = ctx
            .query_rows(&format!(
                "SELECT p.ID, p.post_title, p.post_excerpt, p.post_status, p.post_type, p.post_parent, p.menu_order \
                 FROM {p}posts AS p INNER JOIN {p}term_relationships AS tr ON p.ID = tr.object_id \
                 WHERE tr.term_taxonomy_id = {tt_id} AND p.post_type = 'nav_menu_item' AND p.post_status = 'publish' \
                 ORDER BY p.menu_order ASC, p.ID ASC"
            ))
            .map_err(|e| e.to_string())?;
        for (i, row) in rows.iter().enumerate() {
            let id = lossy(&wprs_feeds::content::field(row, "ID"))
                .parse::<i64>()
                .unwrap_or(0);
            let title = wprs_feeds::content::field(row, "post_title");
            let excerpt = wprs_feeds::content::field(row, "post_excerpt");
            let post_parent = lossy(&wprs_feeds::content::field(row, "post_parent"))
                .parse::<i64>()
                .unwrap_or(0);
            let meta_rows = ctx
                .query_rows(&format!(
                    "SELECT meta_key, meta_value FROM {p}postmeta WHERE post_id = {id}"
                ))
                .map_err(|e| e.to_string())?;
            let mut item_type = String::new();
            let mut item_object = String::new();
            let mut item_object_id = String::new();
            let mut item_parent = String::from("0");
            let mut item_url = String::new();
            let mut item_target = String::new();
            let mut item_xfn = String::new();
            let mut item_classes: Option<Vec<u8>> = None;
            for mr in meta_rows {
                let mk = lossy(&wprs_feeds::content::field(&mr, "meta_key"));
                let mv = wprs_feeds::content::field(&mr, "meta_value");
                match mk.as_str() {
                    "_menu_item_type" => item_type = lossy(&mv),
                    "_menu_item_object" => item_object = lossy(&mv),
                    "_menu_item_object_id" => item_object_id = lossy(&mv),
                    "_menu_item_menu_item_parent" => item_parent = lossy(&mv),
                    "_menu_item_url" => item_url = lossy(&mv),
                    "_menu_item_target" => item_target = lossy(&mv),
                    "_menu_item_xfn" => item_xfn = lossy(&mv),
                    "_menu_item_classes" => item_classes = Some(mv),
                    _ => {}
                }
            }
            if item_type.is_empty() {
                item_type = "custom".to_string();
            }
            if item_object.is_empty() && item_type == "custom" {
                item_object = "custom".to_string();
            }
            if item_object_id.is_empty() && item_type == "custom" {
                item_object_id = id.to_string();
            }
            let classes_arr = match item_classes {
                Some(raw) if !raw.is_empty() => match wprs_php::maybe_unserialize_php(&raw) {
                    Value::Array(a) => a,
                    _ => {
                        let mut a = PhpArray::new();
                        a.insert(Key::Int(0), Value::String(raw));
                        a
                    }
                },
                _ => {
                    let mut a = PhpArray::new();
                    a.insert(Key::Int(0), sval(""));
                    a
                }
            };
            let mut resolved_title = title.clone();
            if item_type == "post_type" {
                let oid = item_object_id.parse::<i64>().unwrap_or(0);
                if oid > 0 {
                    if resolved_title.is_empty()
                        && let Ok(trows) = ctx.query_column(&format!(
                            "SELECT post_title FROM {p}posts WHERE ID = {oid} LIMIT 1"
                        ))
                        && let Some(t) = trows.first()
                    {
                        resolved_title = t.clone();
                    }
                    if item_url.is_empty() {
                        let home = wprs_options::get(ctx, "home", Some(sval("")))
                            .ok()
                            .map(|v| lossy(&v.to_string_bytes()))
                            .unwrap_or_default();
                        let home = home.trim_end_matches('/');
                        if item_object == "page" {
                            item_url = format!("{home}/?page_id={oid}");
                        } else {
                            item_url = format!("{home}/?p={oid}");
                        }
                    }
                }
            }
            let mut item = PhpArray::new();
            item.insert(key("ID"), Value::Int(id));
            item.insert(key("db_id"), Value::Int(id));
            item.insert(key("post_title"), Value::String(title));
            item.insert(key("post_excerpt"), Value::String(excerpt.clone()));
            item.insert(key("post_parent"), Value::Int(post_parent));
            item.insert(key("title"), Value::String(resolved_title));
            item.insert(key("attr_title"), Value::String(excerpt));
            item.insert(key("post_type"), sval("nav_menu_item"));
            item.insert(key("menu_order"), Value::Int((i + 1) as i64));
            item.insert(key("type"), sval(&item_type));
            item.insert(key("object"), sval(&item_object));
            item.insert(key("object_id"), sval(&item_object_id));
            item.insert(key("menu_item_parent"), sval(&item_parent));
            item.insert(key("url"), sval(&item_url));
            item.insert(key("target"), sval(&item_target));
            item.insert(key("xfn"), sval(&item_xfn));
            item.insert(key("classes"), Value::Array(classes_arr));
            item.insert(key("current"), Value::Bool(false));
            items.insert(
                Key::Int(i as i64),
                Value::Object {
                    class: "WP_Post".to_string(),
                    properties: item,
                },
            );
        }
    }

    Ok(wprs_hooks::apply_filters(
        ctx,
        "wp_get_nav_menu_items",
        Value::Array(items),
        &[menu_obj, Value::Array(args.clone())],
    ))
}

/// `wp-includes/nav-menu.php::update_menu_item_cache( $menu_items )`.
///
/// Collects linked post IDs and term IDs from `_menu_item_object_id` /
/// `_menu_item_type` meta for `nav_menu_item` posts and primes their caches.
pub(crate) fn update_menu_item_cache(
    ctx: &mut Ctx,
    menu_item_ids: &[i64],
) -> Result<(Vec<i64>, Vec<i64>), String> {
    let mut post_ids = Vec::new();
    let mut term_ids = Vec::new();
    let p = ctx.table_prefix();

    for &id in menu_item_ids {
        if !is_nav_menu_item(ctx, &Value::Int(id))? {
            continue;
        }
        let rows = ctx
            .query_rows(&format!(
                "SELECT meta_key, meta_value FROM {p}postmeta \
                 WHERE post_id = {id} AND meta_key IN ('_menu_item_object_id', '_menu_item_type')"
            ))
            .map_err(|e| e.to_string())?;
        let mut obj_id = 0i64;
        let mut item_type = String::new();
        for row in rows {
            let k = lossy(&wprs_feeds::content::field(&row, "meta_key"));
            let v = lossy(&wprs_feeds::content::field(&row, "meta_value"));
            if k == "_menu_item_object_id" {
                obj_id = v.parse::<i64>().unwrap_or(0);
            } else if k == "_menu_item_type" {
                item_type = v;
            }
        }
        if item_type == "post_type" {
            post_ids.push(obj_id);
        } else if item_type == "taxonomy" {
            term_ids.push(obj_id);
        }
    }

    Ok((post_ids, term_ids))
}

/// `wp-includes/nav-menu.php::_wp_auto_add_pages_to_menu( $new_status, $old_status, $post )`.
pub(crate) fn _wp_auto_add_pages_to_menu(
    ctx: &mut Ctx,
    new_status: &str,
    old_status: &str,
    post_id: i64,
    post_type: &str,
    post_parent: i64,
) -> Result<Vec<i64>, String> {
    if new_status != "publish" || old_status == "publish" || post_type != "page" {
        return Ok(Vec::new());
    }
    if post_parent != 0 {
        return Ok(Vec::new());
    }
    let opt = wprs_options::get(ctx, "nav_menu_options", Some(Value::Bool(false)))
        .map_err(|e| e.to_string())?;
    let auto_add = match opt {
        Value::Array(a) => match a.get(&key("auto_add")) {
            Some(Value::Array(list)) => list.clone(),
            _ => return Ok(Vec::new()),
        },
        _ => return Ok(Vec::new()),
    };
    if auto_add.iter().next().is_none() {
        return Ok(Vec::new());
    }

    let p = ctx.table_prefix();
    let mut created_items = Vec::new();
    for (_, menu_id_val) in auto_add.iter() {
        let menu_id = menu_id_val.to_int();
        let menu_obj = wp_get_nav_menu_object(ctx, &Value::Int(menu_id))?;
        if !menu_obj.to_bool() {
            continue;
        }
        let tt_id = term_prop_i64(&menu_obj, "term_taxonomy_id");
        // Check if this page is already in this menu.
        let dup = ctx
            .query_column(&format!(
                "SELECT p.ID FROM {p}posts AS p \
                 INNER JOIN {p}term_relationships AS tr ON p.ID = tr.object_id \
                 INNER JOIN {p}postmeta AS pm ON p.ID = pm.post_id \
                 WHERE tr.term_taxonomy_id = {tt_id} AND p.post_type = 'nav_menu_item' \
                 AND p.post_status IN ('publish','draft') \
                 AND pm.meta_key = '_menu_item_object_id' AND pm.meta_value = '{post_id}' LIMIT 1"
            ))
            .map_err(|e| e.to_string())?;
        if !dup.is_empty() {
            continue;
        }
        let item_id = ctx
            .query_insert_row(
                "posts",
                &[
                    ("post_author", wprs_db::Field::Int(1)),
                    ("post_date", wprs_db::Field::text(b"2025-01-01 00:00:00")),
                    (
                        "post_date_gmt",
                        wprs_db::Field::text(b"2025-01-01 00:00:00"),
                    ),
                    ("post_content", wprs_db::Field::text(b"")),
                    ("post_title", wprs_db::Field::text(b"")),
                    ("post_excerpt", wprs_db::Field::text(b"")),
                    ("post_status", wprs_db::Field::text(b"publish")),
                    ("comment_status", wprs_db::Field::text(b"closed")),
                    ("ping_status", wprs_db::Field::text(b"closed")),
                    ("post_password", wprs_db::Field::text(b"")),
                    ("post_name", wprs_db::Field::text(b"")),
                    ("to_ping", wprs_db::Field::text(b"")),
                    ("pinged", wprs_db::Field::text(b"")),
                    (
                        "post_modified",
                        wprs_db::Field::text(b"2025-01-01 00:00:00"),
                    ),
                    (
                        "post_modified_gmt",
                        wprs_db::Field::text(b"2025-01-01 00:00:00"),
                    ),
                    ("post_content_filtered", wprs_db::Field::text(b"")),
                    ("post_parent", wprs_db::Field::Int(0)),
                    ("guid", wprs_db::Field::text(b"")),
                    ("menu_order", wprs_db::Field::Int(1)),
                    ("post_type", wprs_db::Field::text(b"nav_menu_item")),
                    ("post_mime_type", wprs_db::Field::text(b"")),
                    ("comment_count", wprs_db::Field::Int(0)),
                ],
            )
            .map_err(|e| e.to_string())? as i64;
        let post_id_s = post_id.to_string();
        for (mk, mv) in [
            ("_menu_item_type", "post_type"),
            ("_menu_item_object", "page"),
            ("_menu_item_object_id", post_id_s.as_str()),
            ("_menu_item_menu_item_parent", "0"),
        ] {
            ctx.query_insert_row(
                "postmeta",
                &[
                    ("post_id", wprs_db::Field::Int(item_id)),
                    ("meta_key", wprs_db::Field::text(mk.as_bytes())),
                    ("meta_value", wprs_db::Field::text(mv.as_bytes())),
                ],
            )
            .map_err(|e| e.to_string())?;
        }
        ctx.query_insert_row(
            "term_relationships",
            &[
                ("object_id", wprs_db::Field::Int(item_id)),
                ("term_taxonomy_id", wprs_db::Field::Int(tt_id)),
                ("term_order", wprs_db::Field::Int(0)),
            ],
        )
        .map_err(|e| e.to_string())?;
        ctx.query_rows(&format!(
            "UPDATE {p}term_taxonomy SET count = count + 1 WHERE term_taxonomy_id = {tt_id}"
        ))
        .map_err(|e| e.to_string())?;
        created_items.push(item_id);
    }

    Ok(created_items)
}

/// `wp-includes/nav-menu.php::_wp_delete_customize_changeset_dependent_auto_drafts( $post_id )`.
pub(crate) fn _wp_delete_customize_changeset_dependent_auto_drafts(
    ctx: &mut Ctx,
    post_id: i64,
) -> Result<(), String> {
    let p = ctx.table_prefix();
    let rows = ctx
        .query_rows(&format!(
            "SELECT post_type, post_content FROM {p}posts WHERE ID = {post_id} LIMIT 1"
        ))
        .map_err(|e| e.to_string())?;
    let Some(row) = rows.first() else {
        return Ok(());
    };
    if wprs_feeds::content::field(row, "post_type") != b"customize_changeset" {
        return Ok(());
    }
    let content = lossy(&wprs_feeds::content::field(row, "post_content"));
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) else {
        return Ok(());
    };
    let Some(stub_ids) = json
        .get("nav_menus_created_posts")
        .and_then(|v| v.get("value"))
        .and_then(|v| v.as_array())
    else {
        return Ok(());
    };

    for id_val in stub_ids {
        let stub_id = id_val.as_i64().unwrap_or(0);
        if stub_id <= 0 {
            continue;
        }
        let st_rows = ctx
            .query_column(&format!(
                "SELECT post_status FROM {p}posts WHERE ID = {stub_id} LIMIT 1"
            ))
            .map_err(|e| e.to_string())?;
        match st_rows.first().map(Vec::as_slice) {
            Some(b"auto-draft") => {
                ctx.query_rows(&format!(
                    "DELETE FROM {p}postmeta WHERE post_id = {stub_id}"
                ))
                .map_err(|e| e.to_string())?;
                ctx.query_rows(&format!("DELETE FROM {p}posts WHERE ID = {stub_id}"))
                    .map_err(|e| e.to_string())?;
            }
            Some(b"draft") => {
                ctx.query_rows(&format!(
                    "UPDATE {p}posts SET post_status = 'trash' WHERE ID = {stub_id}"
                ))
                .map_err(|e| e.to_string())?;
                ctx.query_rows(&format!(
                    "DELETE FROM {p}postmeta WHERE post_id = {stub_id} AND meta_key = '_customize_changeset_uuid'"
                ))
                .map_err(|e| e.to_string())?;
            }
            _ => {}
        }
    }

    Ok(())
}

/// `wp-includes/nav-menu.php::_wp_reset_invalid_menu_item_parent( $menu_item_data )`.
pub(crate) fn _wp_reset_invalid_menu_item_parent(menu_item_data: Value) -> Value {
    let Value::Array(mut arr) = menu_item_data else {
        return menu_item_data;
    };
    let id_val = arr.get(&key("ID")).cloned();
    let parent_val = arr.get(&key("menu_item_parent")).cloned();
    if let (Some(id_v), Some(par_v)) = (id_val, parent_val)
        && id_v.to_bool()
        && par_v.to_bool()
        && id_v.to_int() == par_v.to_int()
    {
        arr.insert(key("menu_item_parent"), Value::Int(0));
    }
    Value::Array(arr)
}

// ---------------------------------------------------------------------------
// wp-includes/nav-menu-template.php
// ---------------------------------------------------------------------------

/// Per-request static state for `wp_nav_menu()` (`$menu_id_slugs`) and
/// `_nav_menu_item_id_use_once()` (`$_used_ids`).
#[derive(Debug, Default)]
pub(crate) struct NavMenuTemplateState {
    pub menu_id_slugs: Vec<String>,
    pub used_item_ids: Vec<Value>,
}

/// Query context consumed by `_wp_menu_item_classes_by_context()`.
#[derive(Debug, Default, Clone)]
pub(crate) struct NavMenuQueryContext {
    pub is_singular: bool,
    pub is_home: bool,
    pub is_page: bool,
    pub is_category: bool,
    pub is_tag: bool,
    pub is_tax: bool,
    pub is_front_page: bool,
    pub post_type_archive: Option<String>,
    pub queried_object_id: i64,
    pub queried_post_type: String,
    pub queried_post_ancestors: Vec<i64>,
    pub queried_taxonomy: String,
    pub queried_term_id: i64,
    pub http_host: Option<String>,
    pub request_uri: String,
    pub is_customize_preview: bool,
}

fn push_unique_str(vec: &mut Vec<String>, s: String) {
    if !vec.iter().any(|x| x == &s) {
        vec.push(s);
    }
}

fn get_item_classes(item: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let val = match item {
        Value::Object { properties, .. } => properties.get(&key("classes")),
        Value::Array(a) => a.get(&key("classes")),
        _ => None,
    };
    if let Some(v) = val {
        match v {
            Value::Array(a) => {
                for (_, cv) in a.iter() {
                    out.push(lossy(&cv.to_string_bytes()));
                }
            }
            other => {
                let s = lossy(&other.to_string_bytes());
                if !s.is_empty() {
                    out.push(s);
                }
            }
        }
    }
    out
}

fn set_item_prop(item: &mut Value, name: &str, val: Value) {
    match item {
        Value::Object { properties, .. } | Value::Array(properties) => {
            properties.insert(key(name), val);
        }
        _ => {}
    }
}

fn vec_to_php_array(items: &[String]) -> Value {
    let mut a = PhpArray::new();
    for (i, s) in items.iter().enumerate() {
        a.insert(Key::Int(i as i64), sval(s));
    }
    Value::Array(a)
}

fn collect_menu_item_ancestors(
    ctx: &mut Ctx,
    start_db_id: i64,
    active_ancestor_item_ids: &mut Vec<i64>,
) -> Result<(), String> {
    let p = ctx.table_prefix();
    let mut ancestor_id = start_db_id;
    loop {
        let rows = ctx
            .query_column(&format!(
                "SELECT meta_value FROM {p}postmeta WHERE post_id = {ancestor_id} AND meta_key = '_menu_item_menu_item_parent' LIMIT 1"
            ))
            .map_err(|e| e.to_string())?;
        let next = rows
            .first()
            .and_then(|b| lossy(b).parse::<i64>().ok())
            .unwrap_or(0);
        if next <= 0 || active_ancestor_item_ids.contains(&next) {
            break;
        }
        active_ancestor_item_ids.push(next);
        ancestor_id = next;
    }
    Ok(())
}

/// `wp-includes/nav-menu-template.php::_wp_menu_item_classes_by_context( &$menu_items )`.
pub(crate) fn _wp_menu_item_classes_by_context(
    ctx: &mut Ctx,
    menu_items: &mut PhpArray,
    q: &NavMenuQueryContext,
) -> Result<(), String> {
    let home_page_id = wprs_options::get(ctx, "page_for_posts", Some(Value::Int(0)))
        .ok()
        .map_or(0, |v| v.to_int());
    let front_page_id = wprs_options::get(ctx, "page_on_front", Some(Value::Int(0)))
        .ok()
        .map_or(0, |v| v.to_int());
    let privacy_policy_page_id =
        wprs_options::get(ctx, "wp_page_for_privacy_policy", Some(Value::Int(0)))
            .ok()
            .map_or(0, |v| v.to_int());
    let home_url = wprs_options::get(ctx, "home", Some(sval("")))
        .ok()
        .map(|v| lossy(&v.to_string_bytes()))
        .unwrap_or_default();
    let front_page_url = home_url.trim_end_matches('/').to_string();

    let mut active_object = String::new();
    let mut active_ancestor_item_ids: Vec<i64> = Vec::new();
    let mut active_parent_item_ids: Vec<i64> = Vec::new();
    let mut active_parent_object_ids: Vec<i64> = Vec::new();
    let mut possible_taxonomy_ancestors: std::collections::HashMap<String, Vec<i64>> =
        std::collections::HashMap::new();
    let mut possible_object_parents: Vec<i64> = Vec::new();

    let p = ctx.table_prefix();
    if q.is_singular && !q.queried_post_type.is_empty() && q.queried_post_type == "post" {
        // Non-hierarchical post: check hierarchical taxonomy 'category'.
        let rows = ctx
            .query_column(&format!(
                "SELECT tt.term_id FROM {p}term_relationships AS tr \
                 INNER JOIN {p}term_taxonomy AS tt ON tr.term_taxonomy_id = tt.term_taxonomy_id \
                 WHERE tr.object_id = {} AND tt.taxonomy = 'category'",
                q.queried_object_id
            ))
            .map_err(|e| e.to_string())?;
        let mut terms: Vec<i64> = rows
            .iter()
            .filter_map(|b| lossy(b).parse::<i64>().ok())
            .filter(|&id| id > 0)
            .collect();
        possible_object_parents.extend(terms.iter().copied());
        // Walk category hierarchy for ancestors.
        let hrows = ctx
            .query_rows(&format!(
                "SELECT term_id, parent FROM {p}term_taxonomy WHERE taxonomy = 'category' AND parent > 0"
            ))
            .map_err(|e| e.to_string())?;
        let mut parent_map: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
        for hr in hrows {
            let tid = lossy(&wprs_feeds::content::field(&hr, "term_id"))
                .parse::<i64>()
                .unwrap_or(0);
            let par = lossy(&wprs_feeds::content::field(&hr, "parent"))
                .parse::<i64>()
                .unwrap_or(0);
            if tid > 0 && par > 0 {
                parent_map.insert(tid, par);
            }
        }
        for mut desc in terms.drain(..) {
            while desc > 0 {
                possible_taxonomy_ancestors
                    .entry("category".to_string())
                    .or_default()
                    .push(desc);
                desc = parent_map.remove(&desc).unwrap_or(0);
            }
        }
    } else if !q.queried_taxonomy.is_empty() && q.queried_taxonomy == "category" {
        let hrows = ctx
            .query_rows(&format!(
                "SELECT term_id, parent FROM {p}term_taxonomy WHERE taxonomy = 'category' AND parent > 0"
            ))
            .map_err(|e| e.to_string())?;
        let mut parent_map: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
        for hr in hrows {
            let tid = lossy(&wprs_feeds::content::field(&hr, "term_id"))
                .parse::<i64>()
                .unwrap_or(0);
            let par = lossy(&wprs_feeds::content::field(&hr, "parent"))
                .parse::<i64>()
                .unwrap_or(0);
            if tid > 0 && par > 0 {
                parent_map.insert(tid, par);
            }
        }
        let mut desc = q.queried_term_id;
        while desc > 0 {
            possible_taxonomy_ancestors
                .entry(q.queried_taxonomy.clone())
                .or_default()
                .push(desc);
            desc = parent_map.remove(&desc).unwrap_or(0);
        }
    }

    let keys: Vec<Key> = menu_items.iter().map(|(k, _)| k.clone()).collect();
    for k in &keys {
        let Some(mut item) = menu_items.get(k).cloned() else {
            continue;
        };
        set_item_prop(&mut item, "current", Value::Bool(false));
        let item_type = term_prop_str(&item, "type").unwrap_or_default();
        let item_object = term_prop_str(&item, "object").unwrap_or_default();
        let item_object_id = term_prop_i64(&item, "object_id");
        let item_db_id = term_prop_i64(&item, "db_id");
        let item_parent_id = term_prop_i64(&item, "menu_item_parent");
        let item_post_parent = term_prop_i64(&item, "post_parent");
        let item_url_raw = term_prop_str(&item, "url").unwrap_or_default();

        let mut classes = get_item_classes(&item);
        push_unique_str(&mut classes, "menu-item".to_string());
        push_unique_str(&mut classes, format!("menu-item-type-{item_type}"));
        push_unique_str(&mut classes, format!("menu-item-object-{item_object}"));

        if item_type == "post_type" && front_page_id != 0 && front_page_id == item_object_id {
            push_unique_str(&mut classes, "menu-item-home".to_string());
        }
        if item_type == "post_type"
            && privacy_policy_page_id != 0
            && privacy_policy_page_id == item_object_id
        {
            push_unique_str(&mut classes, "menu-item-privacy-policy".to_string());
        }

        if q.is_singular
            && item_type == "taxonomy"
            && possible_object_parents.contains(&item_object_id)
        {
            active_parent_object_ids.push(item_object_id);
            active_parent_item_ids.push(item_db_id);
            active_object = q.queried_post_type.clone();
        } else if item_object_id == q.queried_object_id
            && ((home_page_id != 0
                && item_type == "post_type"
                && q.is_home
                && home_page_id == item_object_id)
                || (item_type == "post_type" && q.is_singular)
                || (item_type == "taxonomy"
                    && (q.is_category || q.is_tag || q.is_tax)
                    && q.queried_taxonomy == item_object))
        {
            push_unique_str(&mut classes, "current-menu-item".to_string());
            set_item_prop(&mut item, "current", Value::Bool(true));
            collect_menu_item_ancestors(ctx, item_db_id, &mut active_ancestor_item_ids)?;
            if item_type == "post_type" && item_object == "page" {
                push_unique_str(&mut classes, "page_item".to_string());
                push_unique_str(&mut classes, format!("page-item-{item_object_id}"));
                push_unique_str(&mut classes, "current_page_item".to_string());
            }
            active_parent_item_ids.push(item_parent_id);
            active_parent_object_ids.push(item_post_parent);
            active_object = item_object.clone();
        } else if item_type == "post_type_archive"
            && q.post_type_archive.as_deref() == Some(item_object.as_str())
        {
            push_unique_str(&mut classes, "current-menu-item".to_string());
            set_item_prop(&mut item, "current", Value::Bool(true));
            collect_menu_item_ancestors(ctx, item_db_id, &mut active_ancestor_item_ids)?;
            active_parent_item_ids.push(item_parent_id);
        } else if item_object == "custom"
            && let Some(host) = &q.http_host
        {
            let mut root_rel = q.request_uri.trim_end_matches('/').to_string();
            if q.is_customize_preview
                && let Some(pos) = root_rel.find('?')
            {
                root_rel.truncate(pos);
            }
            let current_url = format!("http://{host}{root_rel}");
            let raw_item_url = match item_url_raw.find('#') {
                Some(pos) if pos > 0 => &item_url_raw[..pos],
                _ => item_url_raw.as_str(),
            };
            let item_url = raw_item_url.trim_end_matches('/').to_string();
            let indexless = current_url
                .strip_suffix("index.php")
                .unwrap_or(&current_url)
                .trim_end_matches('/')
                .to_string();

            let matches = [&current_url, &indexless, &root_rel];
            if !raw_item_url.is_empty() && matches.contains(&&item_url) {
                push_unique_str(&mut classes, "current-menu-item".to_string());
                set_item_prop(&mut item, "current", Value::Bool(true));
                collect_menu_item_ancestors(ctx, item_db_id, &mut active_ancestor_item_ids)?;
                if !front_page_url.is_empty()
                    && (current_url.trim_end_matches('/') == front_page_url
                        || indexless.trim_end_matches('/') == front_page_url)
                {
                    push_unique_str(&mut classes, "current_page_item".to_string());
                }
                active_parent_item_ids.push(item_parent_id);
                active_parent_object_ids.push(item_post_parent);
                active_object = item_object.clone();
            } else if !front_page_url.is_empty() && item_url == front_page_url && q.is_front_page {
                push_unique_str(&mut classes, "current-menu-item".to_string());
            }
            if !front_page_url.is_empty() && item_url == front_page_url {
                push_unique_str(&mut classes, "menu-item-home".to_string());
            }
        }

        if home_page_id != 0
            && item_type == "post_type"
            && !q.is_page
            && home_page_id == item_object_id
        {
            push_unique_str(&mut classes, "current_page_parent".to_string());
        }

        set_item_prop(&mut item, "classes", vec_to_php_array(&classes));
        menu_items.insert(k.clone(), item);
    }

    active_ancestor_item_ids.retain(|&id| id != 0);
    active_parent_item_ids.retain(|&id| id != 0);
    active_parent_object_ids.retain(|&id| id != 0);

    for k in &keys {
        let Some(mut item) = menu_items.get(k).cloned() else {
            continue;
        };
        let mut classes = get_item_classes(&item);
        set_item_prop(&mut item, "current_item_ancestor", Value::Bool(false));
        set_item_prop(&mut item, "current_item_parent", Value::Bool(false));

        let item_type = term_prop_str(&item, "type").unwrap_or_default();
        let item_object = term_prop_str(&item, "object").unwrap_or_default();
        let item_object_id = term_prop_i64(&item, "object_id");
        let item_db_id = term_prop_i64(&item, "db_id");

        let is_post_ancestor = item_type == "post_type"
            && q.queried_post_type == "page"
            && q.queried_post_ancestors.contains(&item_object_id)
            && item_object_id != q.queried_object_id;
        let is_tax_ancestor = item_type == "taxonomy"
            && possible_taxonomy_ancestors
                .get(&item_object)
                .is_some_and(|v| v.contains(&item_object_id))
            && (q.queried_term_id == 0 || item_object_id != q.queried_term_id);

        if is_post_ancestor || is_tax_ancestor {
            if !q.queried_taxonomy.is_empty() {
                push_unique_str(
                    &mut classes,
                    format!("current-{}-ancestor", q.queried_taxonomy),
                );
            } else {
                push_unique_str(
                    &mut classes,
                    format!("current-{}-ancestor", q.queried_post_type),
                );
            }
        }

        if active_ancestor_item_ids.contains(&item_db_id) {
            push_unique_str(&mut classes, "current-menu-ancestor".to_string());
            set_item_prop(&mut item, "current_item_ancestor", Value::Bool(true));
        }
        if active_parent_item_ids.contains(&item_db_id) {
            push_unique_str(&mut classes, "current-menu-parent".to_string());
            set_item_prop(&mut item, "current_item_parent", Value::Bool(true));
        }
        if active_parent_object_ids.contains(&item_object_id) && !active_object.is_empty() {
            push_unique_str(&mut classes, format!("current-{active_object}-parent"));
        }

        if item_type == "post_type" && item_object == "page" {
            if classes.iter().any(|c| c == "current-menu-parent") {
                push_unique_str(&mut classes, "current_page_parent".to_string());
            }
            if classes.iter().any(|c| c == "current-menu-ancestor") {
                push_unique_str(&mut classes, "current_page_ancestor".to_string());
            }
        }

        set_item_prop(&mut item, "classes", vec_to_php_array(&classes));
        menu_items.insert(k.clone(), item);
    }

    Ok(())
}

/// `wp-includes/nav-menu-template.php::walk_nav_menu_tree( $items, $depth, $args )`.
pub(crate) fn walk_nav_menu_tree(
    ctx: &mut Ctx,
    items: &PhpArray,
    max_depth: i64,
    args: &Value,
) -> Vec<u8> {
    let mut output = Vec::new();
    if max_depth < -1 || items.is_empty() {
        return output;
    }

    let privacy_id = wprs_options::get(ctx, "wp_page_for_privacy_policy", Some(Value::Int(0)))
        .ok()
        .map_or(0, |v| v.to_int());
    let privacy_url = if privacy_id > 0 {
        let home = wprs_options::get(ctx, "home", Some(sval("")))
            .ok()
            .map(|v| lossy(&v.to_string_bytes()))
            .unwrap_or_default();
        format!("{}/?page_id={privacy_id}", home.trim_end_matches('/')).into_bytes()
    } else {
        Vec::new()
    };

    let mut walker = crate::nav_menu_walker::WalkerNavMenu::new(privacy_url);
    walker.apply_core_filters = true;

    let mut used_ids = {
        use wprs_theme::ThemeContext as _;
        ctx.theme_state()
            .features
            .get_mut::<NavMenuTemplateState>()
            .used_item_ids
            .clone()
    };

    if max_depth == -1 {
        for (_, elem) in items.iter() {
            walker.start_el_with_used_ids(ctx, &mut output, elem, 0, args, &mut used_ids);
            walker.end_el(&mut output, args);
        }
    } else {
        let mut top_level: Vec<Value> = Vec::new();
        let mut children: std::collections::HashMap<i64, Vec<Value>> =
            std::collections::HashMap::new();
        for (_, elem) in items.iter() {
            let parent_id = term_prop_i64(elem, "menu_item_parent");
            if parent_id == 0 {
                top_level.push(elem.clone());
            } else {
                children.entry(parent_id).or_default().push(elem.clone());
            }
        }
        if top_level.is_empty()
            && let Some((_, first)) = items.iter().next()
        {
            let root_parent = term_prop_i64(first, "menu_item_parent");
            if let Some(root_children) = children.remove(&root_parent) {
                top_level = root_children;
            }
        }

        #[allow(clippy::too_many_arguments)]
        fn display_element(
            ctx: &mut Ctx,
            walker: &crate::nav_menu_walker::WalkerNavMenu,
            elem: &Value,
            children: &mut std::collections::HashMap<i64, Vec<Value>>,
            max_depth: i64,
            depth: i64,
            args: &Value,
            output: &mut Vec<u8>,
            used_ids: &mut Vec<Value>,
        ) {
            walker.start_el_with_used_ids(ctx, output, elem, depth, args, used_ids);
            let id = term_prop_i64(elem, "db_id");
            if (max_depth == 0 || max_depth > depth + 1)
                && let Some(kids) = children.remove(&id)
            {
                walker.start_lvl(ctx, output, depth, args);
                for kid in &kids {
                    display_element(
                        ctx,
                        walker,
                        kid,
                        children,
                        max_depth,
                        depth + 1,
                        args,
                        output,
                        used_ids,
                    );
                }
                walker.end_lvl(output, depth, args);
            }
            walker.end_el(output, args);
        }

        for elem in &top_level {
            display_element(
                ctx,
                &walker,
                elem,
                &mut children,
                max_depth,
                0,
                args,
                &mut output,
                &mut used_ids,
            );
        }
        if max_depth == 0 && !children.is_empty() {
            let mut rem_keys: Vec<i64> = children.keys().copied().collect();
            rem_keys.sort_unstable();
            for rk in rem_keys {
                if let Some(orphans) = children.remove(&rk) {
                    for orphan in &orphans {
                        display_element(
                            ctx,
                            &walker,
                            orphan,
                            &mut children,
                            max_depth,
                            0,
                            args,
                            &mut output,
                            &mut used_ids,
                        );
                    }
                }
            }
        }
    }

    {
        use wprs_theme::ThemeContext as _;
        ctx.theme_state()
            .features
            .get_mut::<NavMenuTemplateState>()
            .used_item_ids = used_ids;
    }

    output
}

/// `wp-includes/nav-menu-template.php::wp_nav_menu( $args = array() )`.
///
/// Dispatches `wp_nav_menu_args`, `pre_wp_nav_menu`,
/// `wp_nav_menu_container_allowedtags`, `wp_nav_menu_objects`,
/// `wp_nav_menu_items`, `wp_nav_menu_{$menu->slug}_items`, and `wp_nav_menu`.
pub(crate) fn wp_nav_menu(
    ctx: &mut Ctx,
    raw_args: &PhpArray,
    query_ctx: &NavMenuQueryContext,
) -> Result<Value, String> {
    let mut args_arr = PhpArray::new();
    let defaults: &[(&str, Value)] = &[
        ("menu", sval("")),
        ("container", sval("div")),
        ("container_class", sval("")),
        ("container_id", sval("")),
        ("container_aria_label", sval("")),
        ("menu_class", sval("menu")),
        ("menu_id", sval("")),
        ("echo", Value::Bool(true)),
        ("fallback_cb", sval("wp_page_menu")),
        ("before", sval("")),
        ("after", sval("")),
        ("link_before", sval("")),
        ("link_after", sval("")),
        (
            "items_wrap",
            sval("<ul id=\"%1$s\" class=\"%2$s\">%3$s</ul>"),
        ),
        ("item_spacing", sval("preserve")),
        ("depth", Value::Int(0)),
        ("walker", sval("")),
        ("theme_location", sval("")),
    ];
    for (k, v) in defaults {
        args_arr.insert(key(k), v.clone());
    }
    for (k, v) in raw_args.iter() {
        args_arr.insert(k.clone(), v.clone());
    }

    let spacing = args_arr
        .get(&key("item_spacing"))
        .map(|v| lossy(&v.to_string_bytes()))
        .unwrap_or_default();
    if spacing != "preserve" && spacing != "discard" {
        args_arr.insert(key("item_spacing"), sval("preserve"));
    }

    let filtered_args =
        wprs_hooks::apply_filters(ctx, "wp_nav_menu_args", Value::Array(args_arr), &[]);
    let mut args_props = match filtered_args {
        Value::Array(a) => a,
        Value::Object { properties, .. } => properties,
        _ => PhpArray::new(),
    };
    let args_obj = Value::Object {
        class: "stdClass".to_string(),
        properties: args_props.clone(),
    };

    let pre = wprs_hooks::apply_filters(
        ctx,
        "pre_wp_nav_menu",
        Value::Null,
        std::slice::from_ref(&args_obj),
    );
    if !matches!(pre, Value::Null) {
        return Ok(pre);
    }

    let arg_menu = args_props.get(&key("menu")).cloned().unwrap_or(sval(""));
    let theme_location = args_props
        .get(&key("theme_location"))
        .map(|v| lossy(&v.to_string_bytes()))
        .unwrap_or_default();

    let mut menu = wp_get_nav_menu_object(ctx, &arg_menu)?;

    let locations =
        get_theme_mod(ctx, "nav_menu_locations", Value::Bool(false)).map_err(|e| e.to_string())?;
    if !menu.to_bool()
        && !theme_location.is_empty()
        && let Value::Array(ref locs) = locations
        && let Some(loc_id) = locs.get(&key(&theme_location))
    {
        menu = wp_get_nav_menu_object(ctx, loc_id)?;
    }

    let mut menu_items_opt: Option<Value> = None;
    if !menu.to_bool() && theme_location.is_empty() {
        let menus = wp_get_nav_menus(ctx, &PhpArray::new())?;
        if let Value::Array(m_arr) = menus {
            for (_, menu_maybe) in m_arr.iter() {
                let tid = term_prop_i64(menu_maybe, "term_id");
                let mut iargs = PhpArray::new();
                iargs.insert(key("update_post_term_cache"), Value::Bool(false));
                let candidate = wp_get_nav_menu_items(ctx, &Value::Int(tid), &iargs)?;
                if candidate.to_bool() && !matches!(&candidate, Value::Array(a) if a.is_empty()) {
                    menu = menu_maybe.clone();
                    menu_items_opt = Some(candidate);
                    break;
                }
            }
        }
    }

    if !arg_menu.to_bool() {
        args_props.insert(key("menu"), menu.clone());
    }

    let is_wp_error = matches!(&menu, Value::Object { class, .. } if class == "WP_Error");
    if menu.to_bool() && !is_wp_error && menu_items_opt.is_none() {
        let tid = term_prop_i64(&menu, "term_id");
        let mut iargs = PhpArray::new();
        iargs.insert(key("update_post_term_cache"), Value::Bool(false));
        menu_items_opt = Some(wp_get_nav_menu_items(ctx, &Value::Int(tid), &iargs)?);
    }

    let items_empty = match &menu_items_opt {
        Some(Value::Array(a)) => a.is_empty(),
        Some(Value::Bool(false)) | Some(Value::Null) => true,
        _ => false,
    };

    if !menu.to_bool()
        || is_wp_error
        || (menu_items_opt.is_some() && items_empty && theme_location.is_empty())
    {
        // Fallback if requested; when fallback_cb is false/empty or no menu exists, return false.
        let fb = args_props
            .get(&key("fallback_cb"))
            .cloned()
            .unwrap_or(Value::Bool(false));
        if fb == sval("wp_page_menu") {
            let mut page_args = args_props.clone();
            page_args.insert(key("echo"), Value::Bool(false));
            let html = wprs_theme::classic::page_list::wp_page_menu(ctx, &Value::Array(page_args))
                .map_err(|e| e.to_string())?
                .unwrap_or_default();
            return Ok(Value::String(html));
        }
        return Ok(Value::Bool(false));
    }

    let menu_slug = term_prop_str(&menu, "slug").unwrap_or_default();
    let args_obj = Value::Object {
        class: "stdClass".to_string(),
        properties: args_props.clone(),
    };

    let mut nav_menu = Vec::new();
    let mut show_container = false;
    let container_val = args_props
        .get(&key("container"))
        .cloned()
        .unwrap_or(Value::Bool(false));
    let container_str = if matches!(container_val, Value::String(_)) {
        lossy(&container_val.to_string_bytes())
    } else {
        String::new()
    };
    if container_val.to_bool() {
        let mut default_tags = PhpArray::new();
        default_tags.insert(Key::Int(0), sval("div"));
        default_tags.insert(Key::Int(1), sval("nav"));
        let allowed = wprs_hooks::apply_filters(
            ctx,
            "wp_nav_menu_container_allowedtags",
            Value::Array(default_tags),
            &[],
        );
        let is_allowed = match allowed {
            Value::Array(a) => a
                .iter()
                .any(|(_, v)| lossy(&v.to_string_bytes()) == container_str),
            _ => false,
        };
        if !container_str.is_empty() && is_allowed {
            show_container = true;
            let c_class = args_props
                .get(&key("container_class"))
                .map(|v| lossy(&v.to_string_bytes()))
                .unwrap_or_default();
            let class_attr = if !c_class.is_empty() {
                let esc = wprs_formatting::escaping::esc_attr(ctx, c_class.as_bytes())
                    .map(|v| lossy(&v.to_string_bytes()))
                    .unwrap_or(c_class);
                format!(" class=\"{esc}\"")
            } else {
                format!(" class=\"menu-{menu_slug}-container\"")
            };
            let c_id = args_props
                .get(&key("container_id"))
                .map(|v| lossy(&v.to_string_bytes()))
                .unwrap_or_default();
            let id_attr = if !c_id.is_empty() {
                let esc = wprs_formatting::escaping::esc_attr(ctx, c_id.as_bytes())
                    .map(|v| lossy(&v.to_string_bytes()))
                    .unwrap_or(c_id);
                format!(" id=\"{esc}\"")
            } else {
                String::new()
            };
            let c_aria = args_props
                .get(&key("container_aria_label"))
                .map(|v| lossy(&v.to_string_bytes()))
                .unwrap_or_default();
            let aria_attr = if container_str == "nav" && !c_aria.is_empty() {
                let esc = wprs_formatting::escaping::esc_attr(ctx, c_aria.as_bytes())
                    .map(|v| lossy(&v.to_string_bytes()))
                    .unwrap_or(c_aria);
                format!(" aria-label=\"{esc}\"")
            } else {
                String::new()
            };
            nav_menu.extend_from_slice(
                format!("<{container_str}{id_attr}{class_attr}{aria_attr}>").as_bytes(),
            );
        }
    }

    let mut menu_items = match menu_items_opt {
        Some(Value::Array(a)) => a,
        _ => PhpArray::new(),
    };
    _wp_menu_item_classes_by_context(ctx, &mut menu_items, query_ctx)?;

    let mut sorted_menu_items = PhpArray::new();
    let mut items_with_children: std::collections::HashSet<i64> = std::collections::HashSet::new();
    for (_, item_val) in menu_items.iter() {
        let mut item = item_val.clone();
        let id_str = term_prop_str(&item, "ID").unwrap_or_default();
        let par_str = term_prop_str(&item, "menu_item_parent").unwrap_or_default();
        if !id_str.is_empty() && id_str == par_str {
            set_item_prop(&mut item, "menu_item_parent", Value::Int(0));
        }
        let parent_id = term_prop_i64(&item, "menu_item_parent");
        if parent_id != 0 {
            items_with_children.insert(parent_id);
        }
        let order = term_prop_i64(&item, "menu_order");
        sorted_menu_items.insert(Key::Int(order), item);
    }

    if !items_with_children.is_empty() {
        let skeys: Vec<Key> = sorted_menu_items.iter().map(|(k, _)| k.clone()).collect();
        for sk in skeys {
            if let Some(mut item) = sorted_menu_items.get(&sk).cloned() {
                let id = term_prop_i64(&item, "ID");
                if items_with_children.contains(&id) {
                    let mut classes = get_item_classes(&item);
                    classes.push("menu-item-has-children".to_string());
                    set_item_prop(&mut item, "classes", vec_to_php_array(&classes));
                    sorted_menu_items.insert(sk, item);
                }
            }
        }
    }

    let sorted_val = wprs_hooks::apply_filters(
        ctx,
        "wp_nav_menu_objects",
        Value::Array(sorted_menu_items),
        std::slice::from_ref(&args_obj),
    );
    let sorted_arr = match sorted_val {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };

    let depth = args_props.get(&key("depth")).map_or(0, Value::to_int);
    let walked = walk_nav_menu_tree(ctx, &sorted_arr, depth, &args_obj);

    let explicit_menu_id = args_props
        .get(&key("menu_id"))
        .map(|v| lossy(&v.to_string_bytes()))
        .unwrap_or_default();
    let wrap_id = {
        use wprs_theme::ThemeContext as _;
        let slugs = &mut ctx
            .theme_state()
            .features
            .get_mut::<NavMenuTemplateState>()
            .menu_id_slugs;
        let id = if !explicit_menu_id.is_empty() {
            explicit_menu_id
        } else {
            let mut candidate = format!("menu-{menu_slug}");
            while slugs.iter().any(|s| s == &candidate) {
                if let Some(dash) = candidate.rfind('-')
                    && let Ok(n) = candidate[dash + 1..].parse::<u64>()
                {
                    candidate = format!("{}-{}", &candidate[..dash], n + 1);
                } else {
                    candidate.push_str("-1");
                }
            }
            candidate
        };
        slugs.push(id.clone());
        id
    };

    let wrap_class = args_props
        .get(&key("menu_class"))
        .map(|v| lossy(&v.to_string_bytes()))
        .unwrap_or_default();

    let items_val = wprs_hooks::apply_filters(
        ctx,
        "wp_nav_menu_items",
        Value::String(walked),
        std::slice::from_ref(&args_obj),
    );
    let slug_hook = format!("wp_nav_menu_{menu_slug}_items");
    let items_val =
        wprs_hooks::apply_filters(ctx, &slug_hook, items_val, std::slice::from_ref(&args_obj));
    let items_bytes = items_val.to_string_bytes();
    if items_bytes.is_empty() {
        return Ok(Value::Bool(false));
    }

    let esc_wrap_id = wprs_formatting::escaping::esc_attr(ctx, wrap_id.as_bytes())
        .map(|v| lossy(&v.to_string_bytes()))
        .unwrap_or(wrap_id);
    let esc_wrap_class = wprs_formatting::escaping::esc_attr(ctx, wrap_class.as_bytes())
        .map(|v| lossy(&v.to_string_bytes()))
        .unwrap_or(wrap_class);
    let items_wrap = args_props
        .get(&key("items_wrap"))
        .map(|v| lossy(&v.to_string_bytes()))
        .unwrap_or_else(|| "<ul id=\"%1$s\" class=\"%2$s\">%3$s</ul>".to_string());
    let wrapped = items_wrap
        .replace("%1$s", &esc_wrap_id)
        .replace("%2$s", &esc_wrap_class)
        .replace("%3$s", &lossy(&items_bytes));
    nav_menu.extend_from_slice(wrapped.as_bytes());

    if show_container {
        nav_menu.extend_from_slice(format!("</{container_str}>").as_bytes());
    }

    let final_nav =
        wprs_hooks::apply_filters(ctx, "wp_nav_menu", Value::String(nav_menu), &[args_obj]);
    Ok(final_nav)
}

// ---------------------------------------------------------------------------
// wp-admin/includes/nav-menu.php remaining functions & hooks
// ---------------------------------------------------------------------------

/// `wp-admin/includes/nav-menu.php::wp_nav_menu_manage_columns()`.
pub(crate) fn wp_nav_menu_manage_columns() -> PhpArray {
    let mut cols = PhpArray::new();
    cols.insert(key("_title"), sval("Show advanced menu properties"));
    cols.insert(key("cb"), sval("<input type=\"checkbox\" />"));
    cols.insert(key("link-target"), sval("Link Target"));
    cols.insert(key("title-attribute"), sval("Title Attribute"));
    cols.insert(key("css-classes"), sval("CSS Classes"));
    cols.insert(key("xfn"), sval("Link Relationship (XFN)"));
    cols.insert(key("description"), sval("Description"));
    cols
}

/// `wp-admin/includes/nav-menu.php::_wp_nav_menu_meta_box_object( $data_object = null )`.
pub(crate) fn _wp_nav_menu_meta_box_object(mut data_object: Value) -> Value {
    let Some(name) = term_prop_str(&data_object, "name") else {
        return data_object;
    };
    let mut dq = PhpArray::new();
    match name.as_str() {
        "page" => {
            dq.insert(key("orderby"), sval("menu_order title"));
            dq.insert(key("post_status"), sval("publish"));
        }
        "post" => {
            dq.insert(key("post_status"), sval("publish"));
        }
        "category" => {
            dq.insert(key("orderby"), sval("id"));
            dq.insert(key("order"), sval("DESC"));
        }
        _ => {
            dq.insert(key("post_status"), sval("publish"));
        }
    }
    set_item_prop(&mut data_object, "_default_query", Value::Array(dq));
    data_object
}

/// `wp-admin/includes/nav-menu.php::_wp_delete_orphaned_draft_menu_items()`.
pub(crate) fn _wp_delete_orphaned_draft_menu_items(
    ctx: &mut Ctx,
    now_ts: i64,
) -> Result<Vec<i64>, String> {
    let p = ctx.table_prefix();
    let delete_timestamp = now_ts - (86_400 * 30);
    let rows = ctx
        .query_column(&format!(
            "SELECT ID FROM {p}posts AS p \
             LEFT JOIN {p}postmeta AS m ON p.ID = m.post_id \
             WHERE post_type = 'nav_menu_item' AND post_status = 'draft' \
             AND meta_key = '_menu_item_orphaned' AND CAST(meta_value AS SIGNED) < {delete_timestamp}"
        ))
        .map_err(|e| e.to_string())?;
    let mut deleted = Vec::new();
    for raw in rows {
        let id = lossy(&raw).parse::<i64>().unwrap_or(0);
        if id <= 0 {
            continue;
        }
        ctx.query_rows(&format!("DELETE FROM {p}postmeta WHERE post_id = {id}"))
            .map_err(|e| e.to_string())?;
        ctx.query_rows(&format!(
            "DELETE FROM {p}term_relationships WHERE object_id = {id}"
        ))
        .map_err(|e| e.to_string())?;
        ctx.query_rows(&format!("DELETE FROM {p}posts WHERE ID = {id}"))
            .map_err(|e| e.to_string())?;
        deleted.push(id);
    }
    Ok(deleted)
}

fn php_array_replace_recursive(base: &mut PhpArray, incoming: PhpArray) {
    for (k, v) in incoming.iter() {
        if let Value::Array(inc_arr) = v
            && let Some(Value::Array(existing_arr)) = base.get(k).cloned()
        {
            let mut merged = existing_arr;
            php_array_replace_recursive(&mut merged, inc_arr.clone());
            base.insert(k.clone(), Value::Array(merged));
            continue;
        }
        base.insert(k.clone(), v.clone());
    }
}

/// `wp-admin/includes/nav-menu.php::_wp_expand_nav_menu_post_data()`.
pub(crate) fn _wp_expand_nav_menu_post_data(post: &mut PhpArray) {
    let Some(raw_val) = post.get(&key("nav-menu-data")).cloned() else {
        return;
    };
    let raw_str = lossy(&raw_val.to_string_bytes());
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(&raw_str)
    else {
        return;
    };
    for entry in items {
        let Some(name) = entry.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let value = entry
            .get("value")
            .and_then(|v| match v {
                serde_json::Value::String(s) => Some(s.clone()),
                serde_json::Value::Number(n) => Some(n.to_string()),
                serde_json::Value::Bool(b) => Some(if *b { "1" } else { "" }.to_string()),
                _ => None,
            })
            .unwrap_or_default();

        let mut bits: Vec<String> = Vec::new();
        if let Some(open) = name.find('[') {
            bits.push(name[..open].to_string());
            let rest = &name[open + 1..];
            let trimmed = rest.strip_suffix(']').unwrap_or(rest);
            for part in trimmed.split("][") {
                bits.push(part.to_string());
            }
        } else {
            bits.push(name.to_string());
        }

        let mut nested = PhpArray::new();
        for i in (0..bits.len()).rev() {
            let k = if let Ok(n) = bits[i].parse::<i64>() {
                Key::Int(n)
            } else {
                key(&bits[i])
            };
            if i == bits.len() - 1 {
                nested.insert(k, sval(&value));
            } else {
                let mut wrapper = PhpArray::new();
                wrapper.insert(k, Value::Array(nested));
                nested = wrapper;
            }
        }
        php_array_replace_recursive(post, nested);
    }
}

/// `wp-admin/includes/nav-menu.php::wp_nav_menu_post_type_meta_boxes()`.
///
/// Dispatches `nav_menu_meta_box_object`.
pub(crate) fn wp_nav_menu_post_type_meta_boxes(ctx: &mut Ctx, boxes: &mut PhpArray) {
    let post_types = [("post", "Posts"), ("page", "Pages")];
    for (name, label) in post_types {
        let mut labels = PhpArray::new();
        labels.insert(key("name"), sval(label));
        let mut props = PhpArray::new();
        props.insert(key("name"), sval(name));
        props.insert(
            key("labels"),
            Value::Object {
                class: "stdClass".to_string(),
                properties: labels,
            },
        );
        let obj = Value::Object {
            class: "WP_Post_Type".to_string(),
            properties: props,
        };
        let filtered = wprs_hooks::apply_filters(ctx, "nav_menu_meta_box_object", obj, &[]);
        if filtered.to_bool() {
            let id = term_prop_str(&filtered, "name").unwrap_or_else(|| name.to_string());
            let priority = if id == "page" { "core" } else { "default" };
            let box_id = format!("add-post-type-{id}");
            let mut b = PhpArray::new();
            b.insert(key("id"), sval(&box_id));
            b.insert(key("title"), sval(label));
            b.insert(key("callback"), sval("wp_nav_menu_item_post_type_meta_box"));
            b.insert(key("context"), sval("side"));
            b.insert(key("priority"), sval(priority));
            boxes.insert(key(&box_id), Value::Array(b));
        }
    }
}

/// `wp-admin/includes/nav-menu.php::wp_nav_menu_taxonomy_meta_boxes()`.
///
/// Dispatches `nav_menu_meta_box_object`.
pub(crate) fn wp_nav_menu_taxonomy_meta_boxes(ctx: &mut Ctx, boxes: &mut PhpArray) {
    let taxonomies = [("category", "Categories"), ("post_tag", "Tags")];
    for (name, label) in taxonomies {
        let mut labels = PhpArray::new();
        labels.insert(key("name"), sval(label));
        let mut props = PhpArray::new();
        props.insert(key("name"), sval(name));
        props.insert(
            key("labels"),
            Value::Object {
                class: "stdClass".to_string(),
                properties: labels,
            },
        );
        let obj = Value::Object {
            class: "WP_Taxonomy".to_string(),
            properties: props,
        };
        let filtered = wprs_hooks::apply_filters(ctx, "nav_menu_meta_box_object", obj, &[]);
        if filtered.to_bool() {
            let id = term_prop_str(&filtered, "name").unwrap_or_else(|| name.to_string());
            let box_id = format!("add-{id}");
            let mut b = PhpArray::new();
            b.insert(key("id"), sval(&box_id));
            b.insert(key("title"), sval(label));
            b.insert(key("callback"), sval("wp_nav_menu_item_taxonomy_meta_box"));
            b.insert(key("context"), sval("side"));
            b.insert(key("priority"), sval("default"));
            boxes.insert(key(&box_id), Value::Array(b));
        }
    }
}

/// `wp-admin/includes/nav-menu.php::wp_nav_menu_setup()`.
pub(crate) fn wp_nav_menu_setup(
    ctx: &mut Ctx,
    user_id: i64,
    boxes: &mut PhpArray,
) -> Result<(), String> {
    wp_nav_menu_post_type_meta_boxes(ctx, boxes);
    let mut custom = PhpArray::new();
    custom.insert(key("id"), sval("add-custom-links"));
    custom.insert(key("title"), sval("Custom Links"));
    custom.insert(key("callback"), sval("wp_nav_menu_item_link_meta_box"));
    custom.insert(key("context"), sval("side"));
    custom.insert(key("priority"), sval("default"));
    boxes.insert(key("add-custom-links"), Value::Array(custom));
    wp_nav_menu_taxonomy_meta_boxes(ctx, boxes);

    let p = ctx.table_prefix();
    let existing = ctx
        .query_column(&format!(
            "SELECT meta_value FROM {p}usermeta WHERE user_id = {user_id} AND meta_key = 'managenav-menuscolumnshidden' LIMIT 1"
        ))
        .map_err(|e| e.to_string())?;
    if existing.is_empty() {
        let mut hidden = PhpArray::new();
        for (i, col) in [
            "link-target",
            "css-classes",
            "xfn",
            "description",
            "title-attribute",
        ]
        .iter()
        .enumerate()
        {
            hidden.insert(Key::Int(i as i64), sval(col));
        }
        let serialized =
            wprs_php::functions_php::maybe_serialize(&Value::Array(hidden)).to_string_bytes();
        ctx.query_insert_row(
            "usermeta",
            &[
                ("user_id", wprs_db::Field::Int(user_id)),
                (
                    "meta_key",
                    wprs_db::Field::text(b"managenav-menuscolumnshidden"),
                ),
                ("meta_value", wprs_db::Field::text(&serialized)),
            ],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// `wp-admin/includes/nav-menu.php::wp_initial_nav_menu_meta_boxes()`.
pub(crate) fn wp_initial_nav_menu_meta_boxes(
    ctx: &mut Ctx,
    user_id: i64,
    boxes: &PhpArray,
) -> Result<Vec<String>, String> {
    let p = ctx.table_prefix();
    let existing = ctx
        .query_column(&format!(
            "SELECT meta_value FROM {p}usermeta WHERE user_id = {user_id} AND meta_key = 'metaboxhidden_nav-menus' LIMIT 1"
        ))
        .map_err(|e| e.to_string())?;
    if !existing.is_empty() {
        return Ok(Vec::new());
    }
    let initial = [
        "add-post-type-page",
        "add-post-type-post",
        "add-custom-links",
        "add-category",
    ];
    let mut hidden: Vec<String> = Vec::new();
    for (_, bval) in boxes.iter() {
        if let Some(id) = term_prop_str(bval, "id")
            && !initial.contains(&id.as_str())
        {
            hidden.push(id);
        }
    }
    let mut hidden_arr = PhpArray::new();
    for (i, h) in hidden.iter().enumerate() {
        hidden_arr.insert(Key::Int(i as i64), sval(h));
    }
    let serialized =
        wprs_php::functions_php::maybe_serialize(&Value::Array(hidden_arr)).to_string_bytes();
    ctx.query_insert_row(
        "usermeta",
        &[
            ("user_id", wprs_db::Field::Int(user_id)),
            ("meta_key", wprs_db::Field::text(b"metaboxhidden_nav-menus")),
            ("meta_value", wprs_db::Field::text(&serialized)),
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(hidden)
}

/// `wp-admin/includes/nav-menu.php::wp_nav_menu_update_menu_items( $nav_menu_selected_id, $nav_menu_selected_title )`.
///
/// Dispatches `wp_update_nav_menu`.
pub(crate) fn wp_nav_menu_update_menu_items(
    ctx: &mut Ctx,
    nav_menu_selected_id: i64,
    nav_menu_selected_title: &str,
    auto_add_pages: bool,
) -> Result<Vec<String>, String> {
    let opt = wprs_options::get(ctx, "nav_menu_options", Some(Value::Array(PhpArray::new())))
        .map_err(|e| e.to_string())?;
    let mut opt_arr = match opt {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };
    let mut auto_add: Vec<i64> = match opt_arr.get(&key("auto_add")) {
        Some(Value::Array(a)) => a.iter().map(|(_, v)| v.to_int()).collect(),
        _ => Vec::new(),
    };
    if auto_add_pages {
        if !auto_add.contains(&nav_menu_selected_id) {
            auto_add.push(nav_menu_selected_id);
        }
    } else {
        auto_add.retain(|&id| id != nav_menu_selected_id);
    }
    let existing_menus = wp_get_nav_menus(ctx, &PhpArray::new())?;
    let valid_ids: Vec<i64> = match existing_menus {
        Value::Array(a) => a.iter().map(|(_, m)| term_prop_i64(m, "term_id")).collect(),
        _ => Vec::new(),
    };
    auto_add.retain(|id| valid_ids.contains(id));
    let mut aa_arr = PhpArray::new();
    for (i, id) in auto_add.iter().enumerate() {
        aa_arr.insert(Key::Int(i as i64), Value::Int(*id));
    }
    opt_arr.insert(key("auto_add"), Value::Array(aa_arr));
    let _ = wprs_options::update(
        ctx,
        "nav_menu_options",
        Value::Array(opt_arr),
        &Value::Bool(false),
    );

    wprs_hooks::do_action(
        ctx,
        "wp_update_nav_menu",
        &[
            Value::Int(nav_menu_selected_id),
            Value::Array(PhpArray::new()),
        ],
    );

    let notice = format!(
        "<div id=\"message\" class=\"notice is-dismissible updated\"><p><strong>{nav_menu_selected_title}</strong> has been updated.</p></div>"
    );
    Ok(vec![notice])
}

/// Dispatches `wp_edit_nav_menu_walker` as in `wp_get_nav_menu_to_edit()`.
pub(crate) fn wp_edit_nav_menu_walker_name(ctx: &mut Ctx, menu_id: i64) -> Value {
    let cls = wprs_hooks::apply_filters(
        ctx,
        "wp_edit_nav_menu_walker",
        sval("Walker_Nav_Menu_Edit"),
        &[Value::Int(menu_id)],
    );
    let cls_str = lossy(&cls.to_string_bytes());
    if cls_str == "Walker_Nav_Menu_Edit" || cls_str == "Walker_Nav_Menu" {
        cls
    } else {
        wp_error(
            "menu_walker_not_exist",
            &format!("The Walker class named <strong>{cls_str}</strong> does not exist."),
        )
    }
}

/// Dispatches `wp_ajax_menu_quick_search_args` as in `_wp_ajax_menu_quick_search()`.
pub(crate) fn wp_ajax_menu_quick_search_args_filter(
    ctx: &mut Ctx,
    post_type: &str,
    query: &str,
) -> Value {
    let mut qargs = PhpArray::new();
    qargs.insert(key("no_found_rows"), Value::Bool(true));
    qargs.insert(key("update_post_meta_cache"), Value::Bool(false));
    qargs.insert(key("update_post_term_cache"), Value::Bool(false));
    qargs.insert(key("posts_per_page"), Value::Int(10));
    qargs.insert(key("post_type"), sval(post_type));
    qargs.insert(key("s"), sval(query));
    let mut sc = PhpArray::new();
    sc.insert(Key::Int(0), sval("post_title"));
    qargs.insert(key("search_columns"), Value::Array(sc));
    wprs_hooks::apply_filters(
        ctx,
        "wp_ajax_menu_quick_search_args",
        Value::Array(qargs),
        &[],
    )
}

/// Dispatches `nav_menu_items_{$post_type_name}` and `nav_menu_items_{$post_type_name}_recent`.
pub(crate) fn wp_nav_menu_post_type_items_filters(
    ctx: &mut Ctx,
    post_type_name: &str,
    posts: Value,
    recent: Value,
    args: Value,
    post_type_obj: Value,
) -> (Value, Value) {
    let all_hook = format!("nav_menu_items_{post_type_name}");
    let recent_hook = format!("nav_menu_items_{post_type_name}_recent");
    let filtered_all = wprs_hooks::apply_filters(
        ctx,
        &all_hook,
        posts,
        &[args.clone(), post_type_obj.clone()],
    );
    let filtered_recent = wprs_hooks::apply_filters(
        ctx,
        &recent_hook,
        recent,
        &[args.clone(), post_type_obj, args],
    );
    (filtered_all, filtered_recent)
}
