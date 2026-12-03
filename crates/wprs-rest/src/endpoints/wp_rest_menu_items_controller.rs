//! class-wp-rest-menu-items-controller.php create_item and update_item (with
//! their permission checks, prepare_item_for_database and prepare_item_for_response) and
//! nav-menu.php wp_update_nav_menu_item / wp_setup_nav_menu_item, for
//! menu items of every type; post type archives only for `post`.
use crate::post_save::{self, Prepared};
use crate::post_writes::{model_error, param};
use crate::url::{add_query_arg, rest_url};
use crate::{
    Links, Outcome, RestContext, RestError, RestErrorResponse, RestResponse, add_link, assoc, list,
    posts, require_unhooked, text, unsupported,
};
use wprs_db::Field;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;

pub(crate) const COLLECTION: &str = "/wp/v2/menu-items";
pub(crate) const ITEM: &str = r"/wp/v2/menu-items/(?P<id>[\d]+)";

/// The request fields create_item reads; anything else that changes the
/// result (meta, author, sticky) is not ported.
const FIELDS: &[&str] = &[
    "title",
    "type",
    "status",
    "parent",
    "attr_title",
    "classes",
    "description",
    "menu_order",
    "object",
    "object_id",
    "target",
    "url",
    "xfn",
    "menus",
    "id",
];

fn error(code: &'static str, message: &'static str, status: u16) -> RestErrorResponse {
    RestErrorResponse {
        code,
        message,
        status,
    }
}

fn filled(args: &PhpArray, name: &str) -> bool {
    param(args, name).is_some_and(|value| !matches!(value, Value::Null) && value.to_bool())
}

/// An integer argument (JSON number or numeric query string) at or above
/// `minimum`; other values would fail rest_validate_value_from_schema.
fn int_arg(args: &PhpArray, name: &str, minimum: i64) -> Result<Option<i64>, RestError> {
    let value = match param(args, name) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Int(value)) => *value,
        Some(Value::String(bytes))
            if !bytes.is_empty()
                && bytes.len() < 18
                && bytes.iter().all(|c| c.is_ascii_digit()) =>
        {
            Value::String(bytes.clone()).to_int()
        }
        Some(_) => return unsupported(format!("menu item {name} values that are not integers")),
    };
    if value < minimum {
        return unsupported(format!("menu item {name} values below the schema minimum"));
    }
    Ok(Some(value))
}

fn string_param(args: &PhpArray, name: &str) -> Result<Option<Vec<u8>>, RestError> {
    match param(args, name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => unsupported(format!("menu item {name} values that are not strings")),
    }
}

fn sanitize_text<C: RestContext>(ctx: &mut C, value: Vec<u8>) -> Result<Vec<u8>, RestError> {
    match wprs_formatting::text::sanitize_text_field(ctx, Value::String(value)) {
        Ok(Value::String(value)) => Ok(value),
        Ok(_) => unsupported("non-string sanitize_text_field results"),
        Err(error) => unsupported(format!("sanitize_text_field: {error:?}")),
    }
}

fn sanitize_url<C: RestContext>(ctx: &mut C, url: &[u8]) -> Result<Vec<u8>, RestError> {
    match wprs_formatting::url::sanitize_url(ctx, Value::String(url.to_vec()), Value::Null) {
        Ok(Value::String(url)) => Ok(url),
        Ok(_) => unsupported("non-string sanitize_url results"),
        Err(error) => unsupported(format!("sanitize_url: {error:?}")),
    }
}

/// The classes/xfn sanitize_callback: array_map( 'sanitize_html_class',
/// wp_parse_list( $value ) ).
fn class_list<C: RestContext>(
    ctx: &mut C,
    args: &PhpArray,
    name: &str,
) -> Result<Option<Vec<Vec<u8>>>, RestError> {
    let items: Vec<Vec<u8>> = match param(args, name) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(value)) => value
            .split(|c| matches!(c, b' ' | b',' | b'\t' | b'\n' | b'\r' | b'\x0c'))
            .filter(|part| !part.is_empty())
            .map(<[u8]>::to_vec)
            .collect(),
        Some(Value::Array(items))
            if items
                .iter()
                .enumerate()
                .all(|(i, (key, _))| *key == Key::Int(i as i64)) =>
        {
            let mut out = Vec::new();
            for (_, item) in items.iter() {
                let Value::String(item) = item else {
                    return unsupported(format!("menu item {name} entries that are not strings"));
                };
                out.push(item.clone());
            }
            out
        }
        Some(_) => return unsupported(format!("menu item {name} values of other types")),
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        out.push(posts::sanitize_html_class(ctx, &item, b"")?);
    }
    Ok(Some(out))
}

/// create_item_permissions_check (WP_REST_Posts_Controller) for nav_menu_item.
pub(crate) fn create_permission<C: RestContext>(
    ctx: &mut C,
    args: &PhpArray,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    if filled(args, "id") {
        return Ok(Err(error(
            "rest_post_exists",
            "Cannot create existing post.",
            400,
        )));
    }
    if param(args, "author").is_some() || param(args, "sticky").is_some() {
        return unsupported("menu item author or sticky arguments");
    }
    // check_assign_terms_permission: assign_term maps to the nav_menu
    // assign_terms cap, edit_theme_options, the same as create_posts.
    posts::create_permission(ctx, &posts::NAV_MENU_ITEM)
}

/// get_items_permissions_check: the posts controller's check, then
/// check_has_read_only_access. Only the Allow header uses it so far; the GET
/// handler is not ported.
pub(crate) fn get_items_permission<C: RestContext>(
    ctx: &mut C,
    q: &crate::params::Query,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    if let Err(denied) = posts::get_items_permission(ctx, &posts::NAV_MENU_ITEM, q)? {
        return Ok(Err(denied));
    }
    read_only_access(ctx)
}

/// get_item_permissions_check: the posts controller's check, then
/// check_has_read_only_access (the self link's targetHints use it).
pub(crate) fn get_item_permission<C: RestContext>(
    ctx: &mut C,
    matched: &crate::Matched,
    q: &crate::params::Query,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    if let Err(denied) = posts::get_item_permission(ctx, &posts::NAV_MENU_ITEM, matched, q)? {
        return Ok(Err(denied));
    }
    read_only_access(ctx)
}

/// check_has_read_only_access.
fn read_only_access<C: RestContext>(
    ctx: &mut C,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    require_unhooked(ctx, "rest_menu_read_access")?;
    // edit_theme_options, edit_posts, then each REST post type's edit_posts
    // capability (edit_pages is the only one not already checked).
    for cap in [&b"edit_theme_options"[..], b"edit_posts", b"edit_pages"] {
        if crate::can(ctx, cap, &[])? {
            return Ok(Ok(()));
        }
    }
    Ok(Err(RestErrorResponse {
        code: "rest_cannot_view",
        message: "Sorry, you are not allowed to view menu items.",
        status: crate::auth_required_code(ctx),
    }))
}

/// A wp_update_nav_menu_item argument array (the `menu-item-*` keys).
struct NavItem {
    menu_id: i64,
    item_type: Vec<u8>,
    object: Vec<u8>,
    object_id: i64,
    parent_id: i64,
    position: i64,
    title: Vec<u8>,
    url: Vec<u8>,
    description: Vec<u8>,
    attr_title: Vec<u8>,
    target: Vec<u8>,
    classes: Vec<u8>,
    xfn: Vec<u8>,
    status: Vec<u8>,
}

impl NavItem {
    /// The array prepare_item_for_database starts from without a valid ID;
    /// a create request's schema defaults leave it unchanged.
    fn new() -> Self {
        NavItem {
            menu_id: 0,
            item_type: b"custom".to_vec(),
            object: Vec::new(),
            object_id: 0,
            parent_id: 0,
            position: 1,
            title: Vec::new(),
            url: Vec::new(),
            description: Vec::new(),
            attr_title: Vec::new(),
            target: Vec::new(),
            classes: Vec::new(),
            xfn: Vec::new(),
            status: b"publish".to_vec(),
        }
    }
}

/// The array prepare_item_for_database builds from the stored item, to
/// persist its data (trac #28138).
fn stored_item<C: RestContext>(ctx: &mut C, post: &Row, id: i64) -> Result<NavItem, RestError> {
    let item = setup_nav_menu_item(ctx, post, id)?;
    let menu_order = Value::String(crate::post_writes::field(post, "menu_order")).to_int();
    let mut classes = Vec::new();
    for class in &item.classes {
        match class {
            Value::String(class) => classes.push(class.clone()),
            _ => return unsupported("stored menu item classes that are not strings"),
        }
    }
    Ok(NavItem {
        menu_id: nav_menu_item_menu(ctx, id)?.unwrap_or(0),
        item_type: item.item_type,
        object: item.object,
        object_id: item.object_id,
        parent_id: item.parent,
        // Correct the menu position if this was the first item (trac #28140).
        position: if menu_order == 0 { 1 } else { menu_order },
        title: item.title,
        url: item.url,
        description: item.description,
        attr_title: item.attr_title,
        target: item.target,
        classes: classes.join(&b' '),
        xfn: item.xfn,
        status: crate::post_writes::field(post, "post_status"),
    })
}

/// prepare_item_for_database over `base` (NavItem::new() for a new item,
/// stored_item for an update); Err is the WP_Error response.
fn prepare_item<C: RestContext>(
    ctx: &mut C,
    args: &PhpArray,
    base: NavItem,
) -> Result<Result<NavItem, RestErrorResponse>, RestError> {
    for (key, _) in args.iter() {
        let key = match key {
            Key::String(key) => String::from_utf8_lossy(key).into_owned(),
            Key::Int(key) => key.to_string(),
        };
        if key == "meta" || (!FIELDS.contains(&key.as_str()) && !key.starts_with('_')) {
            if matches!(key.as_str(), "context" | "rest_route") {
                continue;
            }
            return unsupported(format!("menu item argument {key}"));
        }
    }
    let mut item = base;
    if let Some(item_type) = string_param(args, "type")? {
        match item_type.as_slice() {
            b"custom" | b"post_type" | b"taxonomy" | b"post_type_archive" => {}
            _ => return unsupported("menu item type values outside the schema enum"),
        }
        item.item_type = item_type;
    }
    if let Some(status) = string_param(args, "status")? {
        if !matches!(
            status.as_slice(),
            b"publish" | b"future" | b"draft" | b"pending" | b"private"
        ) {
            return unsupported("menu item status values outside the schema enum");
        }
        item.status = status;
    }
    if let Some(target) = string_param(args, "target")? {
        if !matches!(target.as_slice(), b"" | b"_blank") {
            return unsupported("menu item target values outside the schema enum");
        }
        item.target = target;
    }
    match string_param(args, "url")? {
        None => {}
        Some(url) if url.is_empty() => item.url = url,
        // The validate_callback accepts what sanitize_url keeps; the default
        // sanitize_callback (format uri) is sanitize_url.
        Some(url) => {
            let sanitized = sanitize_url(ctx, &url)?;
            if sanitized.is_empty() {
                return unsupported("menu item urls that sanitize_url empties");
            }
            item.url = sanitized;
        }
    }
    match param(args, "title") {
        None | Some(Value::Null) => {}
        Some(Value::String(title)) => item.title = title.clone(),
        // ! empty( $request['title']['raw'] ).
        Some(Value::Array(title)) => match title.get(&Key::from_bytes(b"raw".to_vec())) {
            None => {}
            Some(raw) if !raw.to_bool() => {}
            Some(Value::String(raw)) => item.title = raw.clone(),
            Some(_) => return unsupported("menu item title.raw values that are not strings"),
        },
        Some(_) => return unsupported("menu item title values of other types"),
    }
    if let Some(value) = string_param(args, "attr_title")? {
        item.attr_title = sanitize_text(ctx, value)?;
    }
    if let Some(value) = string_param(args, "description")? {
        item.description = sanitize_text(ctx, value)?;
    }
    // object (sanitize_key) and object_id (absint): a custom item's become
    // 'custom' and its own ID on save.
    if let Some(object) = string_param(args, "object")? {
        item.object = crate::comment_writes::sanitize_key(&object);
    }
    if let Some(classes) = class_list(ctx, args, "classes")? {
        item.classes = classes.join(&b' ');
    }
    if let Some(xfn) = class_list(ctx, args, "xfn")? {
        item.xfn = xfn.join(&b' ');
    }
    if let Some(parent) = int_arg(args, "parent", 0)? {
        item.parent_id = parent;
    }
    if let Some(position) = int_arg(args, "menu_order", 1)? {
        item.position = position;
    }
    if let Some(object_id) = int_arg(args, "object_id", 0)? {
        item.object_id = object_id;
    }
    // ! empty( $request['menus'] ): absint.
    if let Some(menu_id) = int_arg(args, "menus", 0)?
        && menu_id != 0
    {
        item.menu_id = menu_id;
    }
    let mut errors = Vec::new();
    // A post_type or taxonomy item without an object takes its post's type
    // or its term's taxonomy.
    if item.object.is_empty() && item.item_type == b"post_type" {
        match posts::get_post(ctx, item.object_id)? {
            Some(post) => item.object = crate::post_writes::field(&post, "post_type"),
            None => errors.push(error("rest_post_invalid_id", "Invalid post ID.", 400)),
        }
    }
    if item.object.is_empty() && item.item_type == b"taxonomy" {
        match term_row(ctx, item.object_id, None)? {
            Some(term) => item.object = crate::post_writes::field(&term, "taxonomy"),
            None => errors.push(error("rest_term_invalid_id", "Invalid term ID.", 400)),
        }
    }
    // A post type archive item needs a registered post type.
    if item.item_type == b"post_type_archive" && !post_type_registered(&item.object)? {
        errors.push(error("rest_post_invalid_type", "Invalid post type.", 400));
    }
    // The custom type requires a title and a url.
    let custom = item.item_type == b"custom";
    if custom && item.title.is_empty() {
        errors.push(error(
            "rest_title_required",
            "The title is required when using a custom menu item type.",
            400,
        ));
    }
    if custom && (item.url.is_empty() || item.url == b"0") {
        errors.push(error(
            "rest_url_required",
            "The url is required when using a custom menu item type.",
            400,
        ));
    }
    match errors.len() {
        0 => {}
        1 => return Ok(Err(errors.remove(0))),
        _ => return unsupported("menu item WP_Error responses with several errors"),
    }
    require_unhooked(ctx, "rest_pre_insert_nav_menu_item")?;
    // Only draft / publish are valid post statuses for menu items.
    if item.status != b"publish" {
        item.status = b"draft".to_vec();
    }
    Ok(Ok(item))
}

/// wp_get_nav_menu_object( $menu_id ): whether the nav_menu term exists.
/// get_post_type_object( $name ) is not null.
fn post_type_registered(name: &[u8]) -> Result<bool, RestError> {
    Ok(crate::type_objects::post_type_args(&String::from_utf8_lossy(name)).is_some())
}

/// get_term( $id ) (any taxonomy) or get_term( $id, $taxonomy ): the term
/// row, or None for a missing term or an unregistered taxonomy.
fn term_row<C: RestContext>(
    ctx: &mut C,
    id: i64,
    taxonomy: Option<&[u8]>,
) -> Result<Option<Row>, RestError> {
    if id <= 0 {
        return Ok(None);
    }
    if let Some(taxonomy) = taxonomy
        && wprs_model::registry::taxonomy(taxonomy).is_none()
    {
        return Ok(None);
    }
    require_unhooked(ctx, "get_term")?;
    let prefix = ctx.table_prefix();
    let rows: Vec<Row> = ctx
        .query_rows(&format!(
            "SELECT t.*, tt.* FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE t.term_id = {id}"
        ))?
        .into_iter()
        .filter(|row| {
            let tax = crate::post_writes::field(row, "taxonomy");
            taxonomy.is_none_or(|wanted| tax == wanted)
        })
        .collect();
    match rows.len() {
        0 => Ok(None),
        1 => {
            let row = rows.into_iter().next().unwrap_or_default();
            let tax = crate::post_writes::field(&row, "taxonomy");
            if wprs_model::registry::taxonomy(&tax).is_none() {
                return Ok(None);
            }
            require_unhooked(ctx, &format!("get_{}", String::from_utf8_lossy(&tax)))?;
            Ok(Some(row))
        }
        _ => unsupported("menu items of terms shared between taxonomies"),
    }
}

fn menu_exists<C: RestContext>(ctx: &mut C, menu_id: i64) -> Result<bool, RestError> {
    let prefix = ctx.table_prefix();
    Ok(!ctx
        .query_column(&format!(
            "SELECT tt.term_id FROM {prefix}term_taxonomy AS tt WHERE tt.term_id = {menu_id} AND tt.taxonomy = 'nav_menu' LIMIT 1"
        ))?
        .is_empty())
}

/// update_post_meta for an array value (stored like maybe_serialize): adds
/// the row when the key is absent, else rewrites every row of the key.
fn update_array_meta<C: RestContext>(
    ctx: &mut C,
    id: i64,
    key: &str,
    values: &[Vec<u8>],
) -> Result<(), RestError> {
    let value = list(values.iter().map(|v| text(v)).collect());
    let stored = wprs_php::encode_stored(&value)
        .map_err(|_| RestError::Unsupported("post meta encoding".into()))?;
    for hook in [
        "add_post_metadata",
        "update_post_metadata",
        "add_post_meta",
        "added_post_meta",
        "update_post_meta",
        "updated_post_meta",
    ] {
        require_unhooked(ctx, hook)?;
    }
    if post_save::meta_values(ctx, id, key)?.is_empty() {
        ctx.insert_row(
            "postmeta",
            &[
                ("post_id", Field::Int(id)),
                ("meta_key", Field::text(key)),
                ("meta_value", Field::Text(stored)),
            ],
        )
        .map_err(model_error)?;
    } else {
        ctx.update_rows(
            "postmeta",
            &[("meta_value", Field::Text(stored))],
            &[("post_id", Field::Int(id)), ("meta_key", Field::text(key))],
        )
        .map_err(model_error)?;
    }
    Ok(())
}

/// is_object_in_term( $id, 'nav_menu', $menu_id ).
fn in_menu<C: RestContext>(ctx: &mut C, id: i64, menu_id: i64) -> Result<bool, RestError> {
    let prefix = ctx.table_prefix();
    Ok(!ctx
        .query_column(&format!(
            "SELECT tt.term_id FROM {prefix}term_taxonomy AS tt INNER JOIN {prefix}term_relationships AS tr ON tr.term_taxonomy_id = tt.term_taxonomy_id WHERE tt.taxonomy = 'nav_menu' AND tr.object_id = {id} AND tt.term_id = {menu_id} LIMIT 1"
        ))?
        .is_empty())
}

/// wp_update_nav_menu_item( $menu_id, $db_id, $item, false ): `before` is
/// the stored post of an update, None for a new item.
fn save_nav_menu_item<C: RestContext>(
    ctx: &mut C,
    item: &NavItem,
    before: Option<Row>,
) -> Result<Result<i64, RestErrorResponse>, RestError> {
    let update = before.is_some();
    if item.menu_id != 0 && !menu_exists(ctx, item.menu_id)? {
        return Ok(Err(error("invalid_menu_id", "Invalid menu ID.", 400)));
    }
    for hook in ["wp_add_nav_menu_item", "wp_update_nav_menu_item"] {
        require_unhooked(ctx, hook)?;
    }
    let position = if item.menu_id == 0 { 1 } else { item.position };
    let custom = item.item_type == b"custom";
    let mut title = item.title.clone();
    let mut description = item.description.clone();
    // get_post_field( 'post_parent', $menu_item_db_id ).
    let mut original_parent = match &before {
        Some(post) => Value::String(crate::post_writes::field(post, "post_parent")).to_int(),
        None => 0,
    };
    if !custom {
        // The item keeps no URL, and a title equal to its object's is
        // stored empty.
        let mut original_title = Vec::new();
        match item.item_type.as_slice() {
            b"taxonomy" => {
                if let Some(term) = term_row(ctx, item.object_id, Some(&item.object))? {
                    original_parent =
                        Value::String(crate::post_writes::field(&term, "parent")).to_int();
                    original_title = crate::post_writes::field(&term, "name");
                }
            }
            b"post_type" => {
                if let Some(original) = posts::get_post(ctx, item.object_id)? {
                    original_parent =
                        Value::String(crate::post_writes::field(&original, "post_parent")).to_int();
                    original_title = crate::post_writes::field(&original, "post_title");
                }
            }
            _ => {
                let name = String::from_utf8_lossy(&item.object).into_owned();
                if post_type_registered(&item.object)?
                    && let Some(label) = crate::type_objects::post_type_archives_label(ctx, &name)?
                {
                    original_title = label.into_bytes();
                }
            }
        }
        if title == original_title {
            title.clear();
        }
        // Hack to get wp to create a post object when too many properties
        // are empty.
        if title.is_empty() && description.is_empty() {
            description = b" ".to_vec();
        }
    }
    let mut prepared: Prepared = vec![
        ("menu_order", position.to_string().into_bytes()),
        ("ping_status", Vec::new()),
        ("post_content", description),
        ("post_excerpt", item.attr_title.clone()),
        ("post_parent", original_parent.to_string().into_bytes()),
        ("post_title", title),
        ("post_type", b"nav_menu_item".to_vec()),
    ];
    // wp_resolve_post_date( '', '' ): current_time( 'mysql' ), which an
    // update stores next to the unchanged post_date_gmt.
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    prepared.push(("post_date", crate::post_writes::site_time(ctx, now)?));
    let id = match &before {
        Some(post) => Value::String(crate::post_writes::field(post, "ID")).to_int(),
        None => {
            // A new item: draft unless publish.
            prepared.push(("post_status", item.status.clone()));
            match post_save::insert_post_with(
                ctx,
                &posts::NAV_MENU_ITEM,
                None,
                &prepared,
                false,
                false,
            )? {
                Ok(id) => id,
                // wp_insert_post's WP_Error gets status 500 (db_insert_error) or 400.
                Err(error) => return Ok(Err(error)),
            }
        }
    };
    if item.menu_id != 0 && (!update || !in_menu(ctx, id, item.menu_id)?) {
        post_save::set_object_terms(ctx, id, &[item.menu_id], "nav_menu")?;
    }
    // A custom item points at itself.
    let (object_id, object) = if custom {
        (id, b"custom".to_vec())
    } else {
        (item.object_id, item.object.clone())
    };
    let parent = if item.parent_id == id {
        0
    } else {
        item.parent_id
    };
    let item_type = crate::comment_writes::sanitize_key(&item.item_type);
    let object = crate::comment_writes::sanitize_key(&object);
    let target = crate::comment_writes::sanitize_key(&item.target);
    post_save::update_metadata(ctx, id, "_menu_item_type", &item_type)?;
    post_save::update_metadata(
        ctx,
        id,
        "_menu_item_menu_item_parent",
        parent.to_string().as_bytes(),
    )?;
    post_save::update_metadata(
        ctx,
        id,
        "_menu_item_object_id",
        object_id.to_string().as_bytes(),
    )?;
    post_save::update_metadata(ctx, id, "_menu_item_object", &object)?;
    post_save::update_metadata(ctx, id, "_menu_item_target", &target)?;
    let mut classes = Vec::new();
    for class in item.classes.split(|c| *c == b' ') {
        classes.push(posts::sanitize_html_class(ctx, class, b"")?);
    }
    let mut xfn = Vec::new();
    for class in item.xfn.split(|c| *c == b' ') {
        xfn.push(posts::sanitize_html_class(ctx, class, b"")?);
    }
    update_array_meta(ctx, id, "_menu_item_classes", &classes)?;
    post_save::update_metadata(ctx, id, "_menu_item_xfn", &xfn.join(&b' '))?;
    let url = if custom {
        sanitize_url(ctx, item.url.trim_ascii())?
    } else {
        Vec::new()
    };
    post_save::update_metadata(ctx, id, "_menu_item_url", &url)?;
    if item.menu_id == 0 {
        post_save::update_metadata(ctx, id, "_menu_item_orphaned", now.to_string().as_bytes())?;
    } else if !post_save::meta_values(ctx, id, "_menu_item_orphaned")?.is_empty() {
        // delete_post_meta( $id, '_menu_item_orphaned' ).
        for hook in [
            "delete_post_metadata",
            "delete_post_meta",
            "deleted_post_meta",
        ] {
            require_unhooked(ctx, hook)?;
        }
        let prefix = ctx.table_prefix();
        ctx.query_column(&format!(
            "DELETE FROM {prefix}postmeta WHERE post_id = {id} AND meta_key = '_menu_item_orphaned'"
        ))?;
    }
    if update {
        // Update an existing item: publish unless draft.
        let status: &[u8] = if item.status == b"draft" {
            b"draft"
        } else {
            b"publish"
        };
        prepared.push(("post_status", status.to_vec()));
        // wp_update_post( $post, true ) re-reads the stored row.
        let current = posts::get_post(ctx, id)?.ok_or(RestError::Database)?;
        if let Err(error) = post_save::insert_post_with(
            ctx,
            &posts::NAV_MENU_ITEM,
            Some(current),
            &prepared,
            false,
            false,
        )? {
            return Ok(Err(error));
        }
    }
    Ok(Ok(id))
}

/// Save the parent metadata and the wp_update_post calls from a classic menu move.
pub fn save_nav_menu_item_move<C: RestContext>(
    ctx: &mut C,
    id: i64,
    parent: i64,
    posts: &[(&Row, i64)],
) -> Result<(), RestError> {
    post_save::update_metadata(
        ctx,
        id,
        "_menu_item_menu_item_parent",
        parent.to_string().as_bytes(),
    )?;
    for &(post, order) in posts {
        let mut fields = vec![("menu_order", order.to_string().into_bytes())];
        // The screen casts the setup post to an array and passes the raw
        // fields to wp_update_post(), which expects slashed input.
        for key in [
            "post_title",
            "post_content",
            "post_excerpt",
            "post_content_filtered",
            "post_password",
        ] {
            let value = crate::post_writes::field(post, key);
            if value.contains(&b'\\') {
                fields.push((key, wprs_formatting::comment::stripslashes(&value)));
            }
        }
        let _ = post_save::insert_post_with(
            ctx,
            &crate::posts::NAV_MENU_ITEM,
            Some(post.clone()),
            &fields,
            false,
            false,
        )?;
    }
    Ok(())
}

/// Save a classic menu form item from unslashed menu-item-* fields.
pub fn wp_update_nav_menu_item<C: RestContext>(
    ctx: &mut C,
    menu_id: i64,
    id: i64,
    args: &PhpArray,
) -> Result<Result<i64, String>, RestError> {
    let before = if id == 0 {
        None
    } else {
        match posts::get_post(ctx, id)? {
            Some(post) if crate::post_writes::field(&post, "post_type") == b"nav_menu_item" => {
                Some(post)
            }
            _ => return Ok(Err("The given object ID is not that of a menu item.".into())),
        }
    };
    require_unhooked(ctx, "wp_after_insert_post")?;
    require_unhooked(ctx, "sanitize_key")?;
    let value = |field: &str| args.get_bytes(field.as_bytes());
    let bytes = |field| match value(field) {
        Some(Value::String(s)) => s.clone(),
        _ => Vec::new(),
    };
    let int = |field| value(field).map_or(0, Value::to_int);
    let mut position = int("menu-item-position");
    if position == 0 {
        // wp_get_nav_menu_items() numbers its sorted output starting at one.
        require_unhooked(ctx, "wp_get_nav_menu_items")?;
        let p = ctx.table_prefix();
        position = ctx
            .query_column(&format!(
                "SELECT COUNT(DISTINCT p.ID) FROM {p}posts p JOIN {p}term_relationships tr ON p.ID = tr.object_id JOIN {p}term_taxonomy tt ON tr.term_taxonomy_id = tt.term_taxonomy_id WHERE tt.taxonomy = 'nav_menu' AND tt.term_id = {menu_id} AND p.post_type = 'nav_menu_item' AND p.post_status IN ('draft', 'publish')"
            ))?
            .first()
            .map_or(0, |count| Value::String(count.clone()).to_int());
        if position > 0 {
            position += 1;
        }
    }
    let item = NavItem {
        menu_id,
        item_type: bytes("menu-item-type"),
        object: bytes("menu-item-object"),
        object_id: int("menu-item-object-id"),
        parent_id: int("menu-item-parent-id"),
        position,
        title: bytes("menu-item-title"),
        url: bytes("menu-item-url"),
        description: bytes("menu-item-description"),
        attr_title: bytes("menu-item-attr-title"),
        target: bytes("menu-item-target"),
        classes: bytes("menu-item-classes"),
        xfn: bytes("menu-item-xfn"),
        // 'menu-item-status' (default ''): a new item is a draft unless
        // 'publish'; an update publishes unless 'draft'.
        status: match (before.is_some(), bytes("menu-item-status").as_slice()) {
            (false, b"publish") | (true, b"draft") => bytes("menu-item-status"),
            (false, _) => b"draft".to_vec(),
            (true, _) => b"publish".to_vec(),
        },
    };
    Ok(save_nav_menu_item(ctx, &item, before)?.map_err(|error| error.message.to_string()))
}

/// WP_REST_Menu_Items_Controller::create_item.
pub(crate) fn create_item<C: RestContext + 'static>(ctx: &mut C, args: &PhpArray) -> Outcome {
    if filled(args, "id") {
        return Ok(Err(error(
            "rest_post_exists",
            "Cannot create existing post.",
            400,
        )));
    }
    let item = match prepare_item(ctx, args, NavItem::new())? {
        Ok(item) => item,
        Err(error) => return Ok(Err(error)),
    };
    let id = match save_nav_menu_item(ctx, &item, None)? {
        Ok(id) => id,
        Err(error) => return Ok(Err(error)),
    };
    for hook in [
        "rest_insert_nav_menu_item",
        "rest_after_insert_nav_menu_item",
        "wp_after_insert_post",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let mut response = item_response(ctx, id, true)?;
    response.status = 201;
    response.header(
        "Location",
        String::from_utf8_lossy(&rest_url(ctx, format!("wp/v2/menu-items/{id}").as_bytes())?)
            .into_owned(),
        true,
    );
    Ok(Ok(response))
}

/// WP_REST_Menu_Items_Controller::update_item.
pub(crate) fn update_item<C: RestContext + 'static>(
    ctx: &mut C,
    matched: &crate::Matched,
    args: &PhpArray,
) -> Outcome {
    let id = Value::String(matched.param("id").unwrap_or_default().to_vec()).to_int();
    // The permission check already refused a missing or foreign post.
    let post = posts::get_post(ctx, id)?.ok_or(RestError::Database)?;
    let base = stored_item(ctx, &post, id)?;
    let item = match prepare_item(ctx, args, base)? {
        Ok(item) => item,
        Err(error) => return Ok(Err(error)),
    };
    if let Err(error) = save_nav_menu_item(ctx, &item, Some(post))? {
        return Ok(Err(error));
    }
    for hook in [
        "rest_insert_nav_menu_item",
        "rest_after_insert_nav_menu_item",
        "wp_after_insert_post",
    ] {
        require_unhooked(ctx, hook)?;
    }
    // $request->set_param( 'context', 'edit' ).
    Ok(Ok(item_response(ctx, id, true)?))
}

fn meta_value<C: RestContext>(ctx: &mut C, id: i64, key: &str) -> Result<Vec<u8>, RestError> {
    Ok(post_save::meta_values(ctx, id, key)?
        .into_iter()
        .next()
        .unwrap_or_default())
}

/// wp_setup_nav_menu_item for a custom-link or post_type nav_menu_item post.
struct MenuItem {
    title: Vec<u8>,
    type_label: Vec<u8>,
    invalid: bool,
    url: Vec<u8>,
    item_type: Vec<u8>,
    object: Vec<u8>,
    object_id: i64,
    parent: i64,
    target: Vec<u8>,
    attr_title: Vec<u8>,
    description: Vec<u8>,
    classes: Vec<Value>,
    xfn: Vec<u8>,
}

fn setup_nav_menu_item<C: RestContext>(
    ctx: &mut C,
    post: &Row,
    id: i64,
) -> Result<MenuItem, RestError> {
    for hook in ["pre_wp_setup_nav_menu_item", "wp_setup_nav_menu_item"] {
        require_unhooked(ctx, hook)?;
    }
    let item_type = meta_value(ctx, id, "_menu_item_type")?;
    let object = meta_value(ctx, id, "_menu_item_object")?;
    let object_id_meta = meta_value(ctx, id, "_menu_item_object_id")?;
    let object_id = Value::String(object_id_meta.clone()).to_int();
    let post_title = crate::post_writes::field(post, "post_title");
    let mut invalid = false;
    // Any type but post_type, post_type_archive and taxonomy (an empty one
    // too) takes the custom-link branch.
    let (title, url, type_label) = match item_type.as_slice() {
        b"post_type_archive" => {
            if object != b"post" {
                // Other core types have no archive link (false) or a
                // description, and an unregistered one leaves the title unset.
                return unsupported("post type archive menu items of types other than post");
            }
            let title = if post_title.is_empty() {
                crate::type_objects::post_type_archives_label(ctx, "post")?
                    .unwrap_or_default()
                    .into_bytes()
            } else {
                post_title
            };
            (
                title,
                post_archive_link(ctx)?,
                b"Post Type Archive".to_vec(),
            )
        }
        b"taxonomy" => {
            let object_name = String::from_utf8_lossy(&object).into_owned();
            let type_label = if wprs_model::registry::taxonomy(&object).is_some() {
                match crate::type_objects::taxonomy_singular_name(ctx, &object_name)? {
                    Some(label) => label.into_bytes(),
                    None => return unsupported("menu items of this taxonomy"),
                }
            } else {
                invalid = true;
                object.clone()
            };
            let (url, original_title) = match term_row(ctx, object_id, Some(&object))? {
                Some(term) => {
                    let Some(tax) = crate::terms::by_name(&object) else {
                        return unsupported("term links of this taxonomy");
                    };
                    let url = crate::terms::term_link(ctx, tax, &term)?;
                    (url, crate::post_writes::field(&term, "name"))
                }
                None => {
                    invalid = true;
                    (Vec::new(), Vec::new())
                }
            };
            let original_title = if original_title.is_empty() {
                // sprintf( '#%d (no title)', $menu_item->object_id ).
                format!("#{object_id} (no title)").into_bytes()
            } else {
                original_title
            };
            let title = if post_title.is_empty() {
                original_title
            } else {
                post_title
            };
            (title, url, type_label)
        }
        b"post_type" => {
            let object_name = String::from_utf8_lossy(&object).into_owned();
            // get_post_states is an admin function, not loaded for REST
            // requests, so the label is the type's singular name.
            let type_label = match crate::type_objects::post_type_singular_name(ctx, &object_name)?
            {
                Some(label) => label.into_bytes(),
                None => {
                    invalid = true;
                    object.clone()
                }
            };
            let (url, original_title) = match posts::get_post(ctx, object_id)? {
                Some(original) => {
                    if crate::post_writes::field(&original, "post_status") == b"trash" {
                        invalid = true;
                    }
                    let url = wprs_feeds::content::get_permalink(ctx, &original)?;
                    // apply_filters( 'the_title', $post_title, $ID ).
                    let mut title_row = original.clone();
                    crate::post_writes::set(&mut title_row, "post_password", Vec::new());
                    crate::post_writes::set(&mut title_row, "post_status", b"publish".to_vec());
                    (url, wprs_feeds::content::get_the_title(ctx, &title_row)?)
                }
                None => {
                    invalid = true;
                    (Vec::new(), Vec::new())
                }
            };
            let original_title = if original_title.is_empty() {
                // sprintf( '#%d (no title)', $menu_item->object_id ): %d of
                // the meta string.
                format!("#{object_id} (no title)").into_bytes()
            } else {
                original_title
            };
            let title = if post_title.is_empty() {
                original_title
            } else {
                post_title
            };
            (title, url, type_label)
        }
        _ => (
            post_title,
            meta_value(ctx, id, "_menu_item_url")?,
            b"Custom Link".to_vec(),
        ),
    };
    // apply_filters( 'nav_menu_attr_title', $menu_item->post_excerpt ) and
    // apply_filters( 'nav_menu_description', wp_trim_words( $menu_item->post_content, 200 ) ).
    let attr_title = display_filter(
        ctx,
        "nav_menu_attr_title",
        crate::post_writes::field(post, "post_excerpt"),
    )?;
    let trimmed = wprs_formatting::chars::wp_trim_words(
        ctx,
        &crate::post_writes::field(post, "post_content"),
        200,
        None,
    )
    .map_err(|e| RestError::Unsupported(format!("wp_trim_words: {e:?}")))?;
    let description = display_filter(ctx, "nav_menu_description", trimmed)?;
    // (array) get_post_meta( $id, '_menu_item_classes', true ): a missing or
    // empty value is array( '' ).
    let classes = match wprs_php::decode_stored(&meta_value(ctx, id, "_menu_item_classes")?) {
        Value::Array(items) => items.iter().map(|(_, v)| v.clone()).collect(),
        Value::Null => Vec::new(),
        other => vec![other],
    };
    Ok(MenuItem {
        title,
        type_label,
        invalid,
        url,
        object,
        object_id,
        parent: Value::String(meta_value(ctx, id, "_menu_item_menu_item_parent")?).to_int(),
        target: meta_value(ctx, id, "_menu_item_target")?,
        item_type,
        attr_title,
        description,
        classes,
        xfn: meta_value(ctx, id, "_menu_item_xfn")?,
    })
}

/// apply_filters( $hook, $value ) for a string display filter.
fn display_filter<C: RestContext>(
    ctx: &mut C,
    hook: &str,
    value: Vec<u8>,
) -> Result<Vec<u8>, RestError> {
    match wprs_hooks::apply_filters(ctx, hook, Value::String(value), &[]) {
        Value::String(s) => Ok(s),
        _ => unsupported(format!("non-string {hook} results")),
    }
}

/// get_the_terms( $item, 'nav_menu' ): the first menu's ID, None for none.
pub fn nav_menu_item_menu<C: RestContext>(ctx: &mut C, id: i64) -> Result<Option<i64>, RestError> {
    let prefix = ctx.table_prefix();
    // wp_get_object_terms orders by name.
    Ok(ctx
        .query_column(&format!(
            "SELECT t.term_id FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id INNER JOIN {prefix}term_relationships AS tr ON tr.term_taxonomy_id = tt.term_taxonomy_id WHERE tt.taxonomy = 'nav_menu' AND tr.object_id = {id} ORDER BY t.name ASC"
        ))?
        .first()
        .map(|term| Value::String(term.clone()).to_int()))
}

/// WP_REST_Menu_Items_Controller::prepare_item_for_response.
pub(crate) fn item_response<C: RestContext + 'static>(
    ctx: &mut C,
    id: i64,
    edit: bool,
) -> Result<RestResponse, RestError> {
    require_unhooked(ctx, "rest_prepare_nav_menu_item")?;
    let post = posts::get_post(ctx, id)?.ok_or(RestError::Database)?;
    let item = setup_nav_menu_item(ctx, &post, id)?;
    // apply_filters( 'the_title', $menu_item->title, $menu_item->ID ).
    let mut title_row = post.clone();
    crate::post_writes::set(&mut title_row, "post_title", item.title.clone());
    crate::post_writes::set(&mut title_row, "post_password", Vec::new());
    crate::post_writes::set(&mut title_row, "post_status", b"publish".to_vec());
    let rendered = wprs_feeds::content::get_the_title(ctx, &title_row)?;
    let mut xfn = Vec::new();
    for class in item.xfn.split(|c| *c == b' ') {
        xfn.push(text(&posts::sanitize_html_class(ctx, class, b"")?));
    }
    let title = if edit {
        assoc(vec![
            ("raw", text(&item.title)),
            ("rendered", text(&rendered)),
        ])
    } else {
        assoc(vec![("rendered", text(&rendered))])
    };
    let mut fields = vec![
        ("id", Value::Int(id)),
        ("title", title),
        (
            "status",
            text(&crate::post_writes::field(&post, "post_status")),
        ),
        ("url", text(&item.url)),
        ("attr_title", text(&item.attr_title)),
        ("description", text(&item.description)),
        ("type", text(&item.item_type)),
        ("type_label", text(&item.type_label)),
        ("object", text(&item.object)),
        ("object_id", Value::Int(item.object_id.abs())),
        ("parent", Value::Int(item.parent)),
        (
            "menu_order",
            Value::Int(Value::String(crate::post_writes::field(&post, "menu_order")).to_int()),
        ),
        ("target", text(&item.target)),
        ("classes", list(item.classes.clone())),
        ("xfn", list(xfn)),
        ("invalid", Value::Bool(item.invalid)),
        ("meta", list(Vec::new())),
    ];
    let menu = nav_menu_item_menu(ctx, id)?;
    if let Some(menu) = menu {
        fields.push(("menus", Value::Int(menu)));
    }
    let mut response = RestResponse::new(assoc(fields));
    response.links = prepare_links(ctx, id, &item)?;
    if edit {
        let self_href = response.links["self"][0].0.clone();
        for rel in available_actions(ctx)? {
            add_link(&mut response.links, rel, self_href.clone(), Vec::new());
        }
    }
    Ok(response)
}

/// get_post_type_archive_link( 'post' ): the posts page or the home URL.
fn post_archive_link<C: RestContext>(ctx: &mut C) -> Result<Vec<u8>, RestError> {
    require_unhooked(ctx, "post_type_archive_link")?;
    let show = wprs_options::get(ctx, "show_on_front", None)?;
    let page_for_posts = wprs_options::get(ctx, "page_for_posts", None)?;
    if show == text(b"page") && page_for_posts.to_bool() {
        return match posts::get_post(ctx, page_for_posts.to_int())? {
            Some(page) => Ok(wprs_feeds::content::get_permalink(ctx, &page)?),
            None => unsupported("a missing page_for_posts page"),
        };
    }
    Ok(wprs_feeds::content::home_url(ctx, b"")?)
}

/// WP_REST_Menu_Items_Controller::prepare_links: the posts controller's
/// links (no author, replies, revisions or attachments for nav_menu_item)
/// and, for a post_type item, its linked object.
fn prepare_links<C: RestContext>(
    ctx: &mut C,
    id: i64,
    item: &MenuItem,
) -> Result<Links, RestError> {
    let mut links = Links::new();
    let self_url = rest_url(ctx, format!("{COLLECTION}/{id}").as_bytes())?;
    add_link(&mut links, "self", self_url, Vec::new());
    let collection = rest_url(ctx, COLLECTION.as_bytes())?;
    add_link(&mut links, "collection", collection, Vec::new());
    let about = rest_url(ctx, b"wp/v2/types/nav_menu_item")?;
    add_link(&mut links, "about", about, Vec::new());
    let menus = rest_url(ctx, b"/wp/v2/menus")?;
    let href = add_query_arg(ctx, &[(b"post".to_vec(), Value::Int(id))], &menus)?;
    add_link(
        &mut links,
        "https://api.w.org/term",
        href,
        vec![
            ("taxonomy".into(), text(b"nav_menu")),
            ("embeddable".into(), Value::Bool(true)),
        ],
    );
    if item.object_id != 0 && item.item_type == b"taxonomy" {
        // rest_get_route_for_term( $object_id ) and
        // get_term_field( 'taxonomy', $object_id ).
        if let Some(term) = term_row(ctx, item.object_id, None)? {
            let ty = crate::post_writes::field(&term, "taxonomy");
            let route = match crate::terms::by_name(&ty) {
                Some(tax) if !tax.rest_base.is_empty() => {
                    require_unhooked(ctx, "rest_route_for_taxonomy_items")?;
                    require_unhooked(ctx, "rest_route_for_term")?;
                    format!("/wp/v2/{}/{}", tax.rest_base, item.object_id)
                }
                _ => String::new(),
            };
            if !route.is_empty() {
                let href = rest_url(ctx, route.as_bytes())?;
                add_link(
                    &mut links,
                    "https://api.w.org/menu-item-object",
                    href,
                    vec![
                        ("taxonomy".into(), text(&ty)),
                        ("embeddable".into(), Value::Bool(true)),
                    ],
                );
            }
        }
    }
    if item.object_id != 0 && item.item_type == b"post_type" {
        let path = crate::discovery::route_for_post(ctx, item.object_id)?;
        // get_post_type( $object_id ).
        let ty = posts::get_post(ctx, item.object_id)?
            .map(|post| crate::post_writes::field(&post, "post_type"))
            .unwrap_or_default();
        if !path.is_empty() && !ty.is_empty() {
            let href = rest_url(ctx, &path)?;
            add_link(
                &mut links,
                "https://api.w.org/menu-item-object",
                href,
                vec![
                    ("post_type".into(), text(&ty)),
                    ("embeddable".into(), Value::Bool(true)),
                ],
            );
        }
    }
    Ok(links)
}

/// get_available_actions in the edit context: publish_posts and the nav_menu
/// term caps are all edit_theme_options.
fn available_actions<C: RestContext>(ctx: &mut C) -> Result<Vec<&'static str>, RestError> {
    let mut rels = Vec::new();
    let manage = crate::can(ctx, b"edit_theme_options", &[])?;
    if manage {
        rels.push("https://api.w.org/action-publish");
    }
    if crate::can(ctx, b"unfiltered_html", &[])? {
        rels.push("https://api.w.org/action-unfiltered-html");
    }
    if manage {
        rels.push("https://api.w.org/action-create-menus");
        rels.push("https://api.w.org/action-assign-menus");
    }
    Ok(rels)
}

/// WP_REST_Menu_Items_Controller::delete_item: menu items are never
/// trashed, and wp_delete_post( $id, true ) removes them.
pub(crate) fn delete_item<C: RestContext + 'static>(
    ctx: &mut C,
    matched: &crate::Matched,
    args: &PhpArray,
) -> Outcome {
    let id = Value::String(matched.param("id").unwrap_or_default().to_vec()).to_int();
    // The permission check already refused a missing or foreign post.
    let post = posts::get_post(ctx, id)?.ok_or(RestError::Database)?;
    if !crate::post_deletes::force(args)? {
        return Ok(Err(error(
            "rest_trash_not_supported",
            "Menu items do not support trashing. Set 'force=true' to delete.",
            501,
        )));
    }
    let status = crate::post_writes::field(&post, "post_status");
    if !matches!(
        status.as_slice(),
        b"draft" | b"pending" | b"trash" | b"publish" | b"private"
    ) {
        return unsupported("menu item deletion outside draft/pending/private/publish/trash");
    }
    // $request['context'] is whatever the request sent ('view' when empty).
    let edit = matches!(param(args, "context"), Some(Value::String(context)) if context == b"edit");
    require_unhooked(ctx, "rest_delete_nav_menu_item")?;
    crate::post_deletes::delete_checks(ctx, &posts::NAV_MENU_ITEM, id, &status)?;
    let previous = item_response(ctx, id, edit)?.data;
    crate::post_deletes::delete_rows(ctx, id)?;
    Ok(Ok(RestResponse::new(crate::assoc(vec![
        ("deleted", Value::Bool(true)),
        ("previous", previous),
    ]))))
}

/// WP_REST_Menu_Items_Controller::prepare_item_for_database when called by
/// WP_REST_Autosaves_Controller::create_item: returns an object with
/// menu-item-* properties (no post_* fields).
pub(crate) fn prepare_autosave<C: RestContext>(
    ctx: &mut C,
    post: &Row,
    id: i64,
    args: &PhpArray,
) -> Result<(), RestError> {
    let base = stored_item(ctx, post, id)?;
    match prepare_item(ctx, args, base)? {
        Ok(_) => Ok(()),
        Err(_) => unsupported("menu item autosaves failing prepare_item_for_database"),
    }
}

/// The handlers of each endpoint (register_routes).
pub(crate) fn handlers<C: RestContext + 'static>() -> Vec<crate::handlers::Handler<C>> {
    use crate::handlers::{CREATABLE, DELETABLE, EDITABLE, Handler, READABLE};
    vec![
        Handler::new(COLLECTION, READABLE, |ctx, c| {
            posts::get_items(ctx, &posts::NAV_MENU_ITEM, c.query)
        }),
        Handler::new(COLLECTION, CREATABLE, |ctx, c| create_item(ctx, c.args)),
        Handler::new(ITEM, READABLE, |ctx, c| {
            posts::get_item(ctx, &posts::NAV_MENU_ITEM, c.matched, c.query)
        }),
        Handler::new(ITEM, EDITABLE, |ctx, c| update_item(ctx, c.matched, c.args)),
        Handler::new(ITEM, DELETABLE, |ctx, c| {
            delete_item(ctx, c.matched, c.args)
        }),
        Handler::new(
            r"/wp/v2/menu-items/(?P<id>[\d]+)/autosaves",
            READABLE,
            |ctx, c| {
                crate::revisions::get_autosaves(ctx, &posts::NAV_MENU_ITEM, c.matched, c.query)
            },
        ),
        Handler::new(
            r"/wp/v2/menu-items/(?P<id>[\d]+)/autosaves",
            CREATABLE,
            |ctx, c| {
                crate::revisions::create_autosave(
                    ctx,
                    &posts::NAV_MENU_ITEM,
                    c.matched,
                    c.args,
                    c.query,
                )
            },
        ),
        Handler::new(
            r"/wp/v2/menu-items/(?P<parent>[\d]+)/autosaves/(?P<id>[\d]+)",
            READABLE,
            |ctx, c| crate::revisions::get_autosave(ctx, &posts::NAV_MENU_ITEM, c.matched, c.query),
        ),
    ]
}

/// The permission_callback of each endpoint.
pub(crate) fn permissions<C: RestContext>() -> Vec<crate::handlers::Permission<C>> {
    use crate::handlers::{CREATABLE, DELETABLE, EDITABLE, Permission, READABLE};
    vec![
        Permission::new(COLLECTION, READABLE, |ctx, c| {
            get_items_permission(ctx, c.query)
        }),
        Permission::new(COLLECTION, CREATABLE, |ctx, c| {
            create_permission(ctx, c.args)
        }),
        Permission::new(ITEM, READABLE, |ctx, c| {
            get_item_permission(ctx, c.matched, c.query)
        }),
        Permission::new(ITEM, EDITABLE, |ctx, c| {
            posts::write_permission(ctx, &posts::NAV_MENU_ITEM, c.matched, false)
        }),
        Permission::new(ITEM, DELETABLE, |ctx, c| {
            posts::write_permission(ctx, &posts::NAV_MENU_ITEM, c.matched, true)
        }),
        Permission::new(
            r"/wp/v2/menu-items/(?P<id>[\d]+)/autosaves",
            READABLE,
            |ctx, c| crate::revisions::permission(ctx, &posts::NAV_MENU_ITEM, c.matched, true),
        ),
        Permission::new(
            r"/wp/v2/menu-items/(?P<id>[\d]+)/autosaves",
            CREATABLE,
            |ctx, c| {
                crate::revisions::create_autosave_permission(
                    ctx,
                    &posts::NAV_MENU_ITEM,
                    c.matched,
                    c.args,
                )
            },
        ),
        Permission::new(
            r"/wp/v2/menu-items/(?P<parent>[\d]+)/autosaves/(?P<id>[\d]+)",
            READABLE,
            |ctx, c| crate::revisions::permission(ctx, &posts::NAV_MENU_ITEM, c.matched, false),
        ),
    ]
}

/// The collection's GET status check (sanitize_post_statuses), as for the
/// other post collections.
pub(crate) fn validators<C: RestContext>() -> Vec<crate::handlers::Validator<C>> {
    use crate::handlers::{READABLE, Validator};
    vec![Validator::new(COLLECTION, READABLE, |ctx, v| {
        posts::status_validator(ctx, &posts::NAV_MENU_ITEM, v)
    })]
}

/// Write arguments create_item validates itself: `menus` is not the
/// collection's GET taxonomy filter here.
pub(crate) const HANDLER_VALIDATED_ARGS: [&str; 1] = ["menus"];
