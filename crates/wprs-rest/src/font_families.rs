//! WP_REST_Font_Families_Controller and WP_REST_Font_Faces_Controller reads:
//! the font library of the site editor's typography styles. Both extend the
//! posts controller over the wp_font_family / wp_font_face post types (every
//! capability edit_theme_options). Writes (font installs and uploads) refuse.
use crate::url::rest_url;
use crate::{
    Links, Matched, Outcome, RestContext, RestError, RestErrorResponse, RestResponse, add_link,
    assoc, for_collection, list, require_unhooked, text, unsupported,
};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;
use wprs_query::wp_query::{WpQuery, post_field};

/// LATEST_THEME_JSON_VERSION_SUPPORTED.
const THEME_JSON_VERSION: i64 = 3;

/// The font_face_settings properties of the faces schema, in order.
const FACE_SETTINGS: &[&str] = &[
    "fontFamily",
    "fontStyle",
    "fontWeight",
    "fontDisplay",
    "src",
    "fontStretch",
    "ascentOverride",
    "descentOverride",
    "fontVariant",
    "fontFeatureSettings",
    "fontVariationSettings",
    "lineGapOverride",
    "sizeAdjust",
    "unicodeRange",
    "preview",
];

pub(crate) const FAMILIES: &str = "/wp/v2/font-families";
pub(crate) const FAMILY: &str = r"/wp/v2/font-families/(?P<id>[\d]+)";
pub(crate) const FACES: &str = r"/wp/v2/font-families/(?P<font_family_id>[\d]+)/font-faces";
pub(crate) const FACE: &str =
    r"/wp/v2/font-families/(?P<font_family_id>[\d]+)/font-faces/(?P<id>[\d]+)";

fn field(row: &Row, name: &str) -> Vec<u8> {
    post_field(row, name).unwrap_or_default().to_vec()
}
fn int(bytes: &[u8]) -> i64 {
    Value::String(bytes.to_vec()).to_int()
}
fn id_of(row: &Row) -> i64 {
    int(&field(row, "ID"))
}

/// get_items_permissions_check: the post type's `read` capability.
pub(crate) fn get_items_permission<C: RestContext>(
    ctx: &mut C,
    faces: bool,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    if crate::can(ctx, b"edit_theme_options", &[])? {
        return Ok(Ok(()));
    }
    Ok(Err(RestErrorResponse {
        code: "rest_cannot_read",
        message: if faces {
            "Sorry, you are not allowed to access font faces."
        } else {
            "Sorry, you are not allowed to access font families."
        },
        status: crate::auth_required_code(ctx),
    }))
}

/// WP_REST_Posts_Controller::get_post for the controller's post type.
fn get_post<C: RestContext>(
    ctx: &mut C,
    id: i64,
    post_type: &[u8],
) -> Result<Result<Row, RestErrorResponse>, RestError> {
    let invalid = RestErrorResponse {
        code: "rest_post_invalid_id",
        message: "Invalid post ID.",
        status: 404,
    };
    if id <= 0 {
        return Ok(Err(invalid));
    }
    match crate::posts::get_post(ctx, id)? {
        Some(post) if id_of(&post) != 0 && field(&post, "post_type") == post_type => Ok(Ok(post)),
        _ => Ok(Err(invalid)),
    }
}

/// get_item_permissions_check: the post exists and read_post.
pub(crate) fn get_item_permission<C: RestContext>(
    ctx: &mut C,
    matched: &Matched,
    faces: bool,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    let id = int(matched.param("id").unwrap_or_default());
    let post_type: &[u8] = if faces {
        b"wp_font_face"
    } else {
        b"wp_font_family"
    };
    let post = match get_post(ctx, id, post_type)? {
        Ok(post) => post,
        Err(error) => return Ok(Err(error)),
    };
    if crate::can(ctx, b"read_post", &[Value::Int(id_of(&post))])? {
        return Ok(Ok(()));
    }
    Ok(Err(RestErrorResponse {
        code: "rest_cannot_read",
        message: if faces {
            "Sorry, you are not allowed to access this font face."
        } else {
            "Sorry, you are not allowed to access this font family."
        },
        status: crate::auth_required_code(ctx),
    }))
}

/// rest_is_field_included against `_fields`.
fn included(requested: Option<&[Vec<u8>]>, name: &[u8]) -> bool {
    requested.is_none_or(|f| crate::index::field_included(name, f))
}

/// WP_Query( post_parent, post_type wp_font_face, 99 ids by ID ASC ).
fn font_face_ids<C: RestContext>(ctx: &mut C, family: i64) -> Result<Vec<i64>, RestError> {
    let mut vars = PhpArray::new();
    for (name, value) in [
        ("fields", text(b"ids")),
        ("post_parent", Value::Int(family)),
        ("post_type", text(b"wp_font_face")),
        ("posts_per_page", Value::Int(99)),
        ("order", text(b"ASC")),
        ("orderby", text(b"id")),
        ("update_post_meta_cache", Value::Bool(false)),
        ("update_post_term_cache", Value::Bool(false)),
    ] {
        vars.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
    }
    let mut query = WpQuery::default();
    query.query(ctx, vars)?;
    Ok(query.posts.iter().map(id_of).collect())
}

/// WP_REST_Font_Families_Controller::prepare_item_for_response.
fn prepare_family<C: RestContext>(
    ctx: &mut C,
    post: &Row,
    requested: Option<&[Vec<u8>]>,
) -> Result<RestResponse, RestError> {
    require_unhooked(ctx, "rest_prepare_wp_font_family")?;
    let id = id_of(post);
    let mut fields = Vec::new();
    if included(requested, b"id") {
        fields.push(("id", Value::Int(id)));
    }
    if included(requested, b"theme_json_version") {
        fields.push(("theme_json_version", Value::Int(THEME_JSON_VERSION)));
    }
    if included(requested, b"font_faces") {
        let faces = font_face_ids(ctx, id)?;
        fields.push((
            "font_faces",
            list(faces.into_iter().map(Value::Int).collect()),
        ));
    }
    if included(requested, b"font_family_settings") {
        fields.push(("font_family_settings", family_settings(post)));
    }
    let mut response = RestResponse::new(assoc(fields));
    if included(requested, b"_links") {
        let mut links = Links::new();
        let href = rest_url(ctx, format!("{FAMILIES}/{id}").as_bytes())?;
        add_link(&mut links, "self", href, Vec::new());
        let href = rest_url(ctx, FAMILIES.as_bytes())?;
        add_link(&mut links, "collection", href, Vec::new());
        // prepare_font_face_links; add_links() skips an empty relation.
        for face in font_face_ids(ctx, id)? {
            let href = rest_url(ctx, format!("{FAMILIES}/{id}/font-faces/{face}").as_bytes())?;
            add_link(
                &mut links,
                "font_faces",
                href,
                vec![("embeddable".into(), Value::Bool(true))],
            );
        }
        response.links = links;
    }
    Ok(response)
}

/// json_decode( $post->post_content, true ).
fn decoded_content(post: &Row) -> Option<Value> {
    serde_json::from_slice::<serde_json::Value>(&field(post, "post_content"))
        .ok()
        .map(Value::from_json)
}

/// get_settings_from_post for a font family.
fn family_settings(post: &Row) -> Value {
    let settings = match decoded_content(post) {
        Some(Value::Array(settings)) => settings,
        _ => PhpArray::new(),
    };
    let setting = |name: &str| match settings.get(&Key::from_bytes(name.as_bytes().to_vec())) {
        Some(value) if value.to_bool() => value.clone(),
        _ => text(b""),
    };
    let or_empty = |value: Vec<u8>| {
        if Value::String(value.clone()).to_bool() {
            text(&value)
        } else {
            text(b"")
        }
    };
    assoc(vec![
        ("name", or_empty(field(post, "post_title"))),
        ("slug", or_empty(field(post, "post_name"))),
        ("fontFamily", setting("fontFamily")),
        ("preview", setting("preview")),
    ])
}

/// get_settings_from_post for a font face: the schema's keys, in the
/// stored order (array_intersect_key).
fn face_settings(post: &Row) -> Result<Value, RestError> {
    let settings = match decoded_content(post) {
        // null === json_decode(...): the required properties, empty.
        None | Some(Value::Null) => {
            return Ok(assoc(vec![
                ("fontFamily", text(b"")),
                ("src", list(Vec::new())),
            ]));
        }
        Some(Value::Array(settings)) => settings,
        Some(_) => return unsupported("scalar font face settings"),
    };
    let mut out = PhpArray::new();
    for (key, value) in settings.iter() {
        if matches!(key, Key::String(k) if FACE_SETTINGS.iter().any(|p| p.as_bytes() == k.as_slice()))
        {
            out.insert(key.clone(), value.clone());
        }
    }
    Ok(Value::Array(out))
}

/// WP_REST_Font_Faces_Controller::prepare_item_for_response.
fn prepare_face<C: RestContext>(
    ctx: &mut C,
    post: &Row,
    requested: Option<&[Vec<u8>]>,
) -> Result<RestResponse, RestError> {
    require_unhooked(ctx, "rest_prepare_wp_font_face")?;
    let id = id_of(post);
    let parent = int(&field(post, "post_parent"));
    let mut fields = Vec::new();
    if included(requested, b"id") {
        fields.push(("id", Value::Int(id)));
    }
    if included(requested, b"theme_json_version") {
        fields.push(("theme_json_version", Value::Int(THEME_JSON_VERSION)));
    }
    if included(requested, b"parent") {
        fields.push(("parent", Value::Int(parent)));
    }
    if included(requested, b"font_face_settings") {
        fields.push(("font_face_settings", face_settings(post)?));
    }
    let mut response = RestResponse::new(assoc(fields));
    if included(requested, b"_links") || included(requested, b"_embedded") {
        let mut links = Links::new();
        let href = rest_url(
            ctx,
            format!("{FAMILIES}/{parent}/font-faces/{id}").as_bytes(),
        )?;
        add_link(&mut links, "self", href, Vec::new());
        let href = rest_url(ctx, format!("{FAMILIES}/{parent}/font-faces").as_bytes())?;
        add_link(&mut links, "collection", href, Vec::new());
        let href = rest_url(ctx, format!("{FAMILIES}/{parent}").as_bytes())?;
        add_link(&mut links, "parent", href, Vec::new());
        response.links = links;
    }
    Ok(response)
}

/// The posts controller's get_items over a font post type: the collection
/// parameters both font controllers keep (no status, search or dates;
/// orderby id or include).
fn query_items<C: RestContext + 'static>(
    ctx: &mut C,
    q: &crate::params::Query,
    post_type: &str,
    route: &str,
    faces: bool,
) -> Outcome {
    require_unhooked(ctx, &format!("rest_{post_type}_query"))?;
    let orderby = q.string("orderby").unwrap_or(b"id").to_vec();
    if orderby == b"include" && q.ints("include").is_none_or(<[i64]>::is_empty) {
        return Ok(Err(RestErrorResponse {
            code: "rest_orderby_include_missing_include",
            message: "You need to define an include parameter to order by include.",
            status: 400,
        }));
    }
    let ints = |name: &str| {
        q.ints(name).map_or_else(
            || Value::Array(PhpArray::new()),
            |ids| list(ids.iter().map(|id| Value::Int(*id)).collect()),
        )
    };
    let mut args: Vec<(&str, Value)> = vec![
        ("post__not_in", ints("exclude")),
        ("post__in", ints("include")),
    ];
    if let Some(offset) = q.ints("offset") {
        args.push(("offset", Value::Int(offset[0])));
    }
    let orderby: &[u8] = if orderby == b"include" {
        b"post__in"
    } else {
        b"ID"
    };
    args.extend([
        ("order", text(q.string("order").unwrap_or(b"desc"))),
        ("orderby", text(orderby)),
        ("paged", Value::Int(q.page)),
    ]);
    if let Some(slugs) = &q.slugs {
        args.push((
            "post_name__in",
            list(slugs.iter().map(|slug| text(slug)).collect()),
        ));
    }
    args.push(("posts_per_page", Value::Int(q.per_page)));
    args.push(("post_type", text(post_type.as_bytes())));
    args.push(("ignore_sticky_posts", Value::Bool(true)));
    for (name, _) in &args {
        require_unhooked(ctx, &format!("rest_query_var-{name}"))?;
    }
    let mut vars = PhpArray::new();
    for (name, value) in args {
        vars.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
    }
    let mut query = WpQuery::default();
    query.query(ctx, vars.clone())?;
    let requested = crate::params::requested_fields(&q.raw)?;
    let mut items = Vec::new();
    for post in query.posts.clone() {
        if !crate::posts::check_read_permission(ctx, &post)? {
            continue;
        }
        let response = if faces {
            prepare_face(ctx, &post, requested.as_deref())?
        } else {
            prepare_family(ctx, &post, requested.as_deref())?
        };
        items.push(for_collection(ctx, response)?);
    }
    let mut total = query.found_posts;
    if total < 1 && q.page > 1 {
        vars.remove(&Key::from_bytes(b"paged".to_vec()));
        let mut count = WpQuery::default();
        count.query(ctx, vars)?;
        total = count.found_posts;
    }
    let max_pages = (total + q.per_page - 1) / q.per_page;
    if q.page > max_pages && total > 0 {
        return Ok(Err(RestErrorResponse {
            code: "rest_post_invalid_page_number",
            message: "The page number requested is larger than the number of pages available.",
            status: 400,
        }));
    }
    let mut response = RestResponse::new(list(items));
    response.header("X-WP-Total", total.to_string(), true);
    response.header("X-WP-TotalPages", max_pages.to_string(), true);
    crate::pagination_links(ctx, &mut response, q, route.as_bytes(), q.page, max_pages)?;
    Ok(Ok(response))
}

/// get_parent_font_family_post.
fn parent_family<C: RestContext>(
    ctx: &mut C,
    matched: &Matched,
) -> Result<Result<Row, RestErrorResponse>, RestError> {
    let invalid = RestErrorResponse {
        code: "rest_post_invalid_parent",
        message: "Invalid post parent ID.",
        status: 404,
    };
    let id = int(matched.param("font_family_id").unwrap_or_default());
    if id <= 0 {
        return Ok(Err(invalid));
    }
    match crate::posts::get_post(ctx, id)? {
        Some(post) if id_of(&post) != 0 && field(&post, "post_type") == b"wp_font_family" => {
            Ok(Ok(post))
        }
        _ => Ok(Err(invalid)),
    }
}

pub(crate) fn get_families<C: RestContext + 'static>(
    ctx: &mut C,
    q: &crate::params::Query,
) -> Outcome {
    query_items(ctx, q, "wp_font_family", FAMILIES, false)
}

pub(crate) fn get_family<C: RestContext>(
    ctx: &mut C,
    matched: &Matched,
    q: &crate::params::Query,
) -> Outcome {
    let id = int(matched.param("id").unwrap_or_default());
    let post = match get_post(ctx, id, b"wp_font_family")? {
        Ok(post) => post,
        Err(error) => return Ok(Err(error)),
    };
    let requested = crate::params::requested_fields(&q.raw)?;
    Ok(Ok(prepare_family(ctx, &post, requested.as_deref())?))
}

/// WP_REST_Font_Faces_Controller::get_items: the parent must be a font
/// family, then the posts controller lists every font face (the post type
/// is not hierarchical, so the collection is not limited to the parent).
pub(crate) fn get_faces<C: RestContext + 'static>(
    ctx: &mut C,
    matched: &Matched,
    q: &crate::params::Query,
) -> Outcome {
    if let Err(error) = parent_family(ctx, matched)? {
        return Ok(Err(error));
    }
    let family = int(matched.param("font_family_id").unwrap_or_default());
    query_items(
        ctx,
        q,
        "wp_font_face",
        &format!("{FAMILIES}/{family}/font-faces"),
        true,
    )
}

pub(crate) fn get_face<C: RestContext>(
    ctx: &mut C,
    matched: &Matched,
    q: &crate::params::Query,
) -> Outcome {
    let id = int(matched.param("id").unwrap_or_default());
    let post = match get_post(ctx, id, b"wp_font_face")? {
        Ok(post) => post,
        Err(error) => return Ok(Err(error)),
    };
    let family = match parent_family(ctx, matched)? {
        Ok(family) => family,
        Err(error) => return Ok(Err(error)),
    };
    let family_id = id_of(&family);
    if family_id != int(&field(&post, "post_parent")) {
        return Ok(Err(RestErrorResponse {
            code: "rest_font_face_parent_id_mismatch",
            message: crate::comments::interned(format!(
                "The font face does not belong to the specified font family with id of \"{family_id}\"."
            )),
            status: 404,
        }));
    }
    let requested = crate::params::requested_fields(&q.raw)?;
    Ok(Ok(prepare_face(ctx, &post, requested.as_deref())?))
}

/// The posts controller's write permission checks, which the self links'
/// targetHints read; the writes themselves (font installs) refuse.
pub(crate) fn create_permission<C: RestContext>(
    ctx: &mut C,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    // $post_type->cap->create_posts.
    if crate::can(ctx, b"edit_theme_options", &[])? {
        return Ok(Ok(()));
    }
    Ok(Err(RestErrorResponse {
        code: "rest_cannot_create",
        message: "Sorry, you are not allowed to create posts as this user.",
        status: crate::auth_required_code(ctx),
    }))
}

/// update_item_permissions_check / delete_item_permissions_check for the
/// item `id` of the controller's post type.
pub(crate) fn write_permission<C: RestContext>(
    ctx: &mut C,
    matched: &Matched,
    faces: bool,
    delete: bool,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    let id = int(matched.param("id").unwrap_or_default());
    let post_type: &[u8] = if faces {
        b"wp_font_face"
    } else {
        b"wp_font_family"
    };
    let post = match get_post(ctx, id, post_type)? {
        Ok(post) => post,
        Err(error) => return Ok(Err(error)),
    };
    let (cap, code, message): (&[u8], _, _) = if delete {
        (
            b"delete_post",
            "rest_cannot_delete",
            "Sorry, you are not allowed to delete this post.",
        )
    } else {
        (
            b"edit_post",
            "rest_cannot_edit",
            "Sorry, you are not allowed to edit this post.",
        )
    };
    if crate::can(ctx, cap, &[Value::Int(id_of(&post))])? {
        return Ok(Ok(()));
    }
    Ok(Err(RestErrorResponse {
        code,
        message,
        status: crate::auth_required_code(ctx),
    }))
}

// ---------------------------------------------------------------------
// Writes: WP_REST_Font_Families_Controller create/update/delete and
// WP_REST_Font_Faces_Controller delete.
// ---------------------------------------------------------------------

/// The font_family_settings properties of the families schema, in order,
/// and the required ones.
const FAMILY_SETTINGS: &[&str] = &["name", "slug", "fontFamily", "preview"];
const FAMILY_REQUIRED: &[&str] = &["name", "slug", "fontFamily"];

fn arg<'a>(args: &'a PhpArray, name: &str) -> Option<&'a Value> {
    args.get(&Key::from_bytes(name.as_bytes().to_vec()))
        .filter(|value| !matches!(value, Value::Null))
}

/// PHP truthiness of a decoded JSON value.
fn truthy(value: &Value) -> bool {
    value.to_bool()
}

/// One entry of a rest_invalid_param response: the message and the
/// rest_convert_error_to_response( $error )->get_data() details.
struct Invalid {
    message: String,
    details: Value,
}

/// A WP_Error( $code, $message, $data ) as has_valid_params reports it.
/// `additional` is the data add_data( array( 'status' => 400 ) ) moved
/// aside (the schema validator's `param` data).
fn invalid(code: &str, message: String, data: Value, additional: Option<Value>) -> Invalid {
    let mut fields = vec![
        ("code", text(code.as_bytes())),
        ("message", text(message.as_bytes())),
        ("data", data),
    ];
    if let Some(additional) = additional {
        fields.push(("additional_data", list(vec![additional])));
    }
    Invalid {
        message,
        details: assoc(fields),
    }
}

fn status_400() -> Value {
    assoc(vec![("status", Value::Int(400))])
}

fn param_data(param: &str) -> Value {
    assoc(vec![("param", text(param.as_bytes()))])
}

/// The WP_Error( 'rest_invalid_param' ) response of has_valid_params or
/// sanitize_params for one argument.
fn invalid_param_response(name: &str, error: Invalid) -> RestResponse {
    let mut response = RestResponse::new(assoc(vec![
        ("code", text(b"rest_invalid_param")),
        (
            "message",
            text(format!("Invalid parameter(s): {name}").as_bytes()),
        ),
        (
            "data",
            assoc(vec![
                ("status", Value::Int(400)),
                (
                    "params",
                    assoc(vec![(name, text(error.message.as_bytes()))]),
                ),
                ("details", assoc(vec![(name, error.details)])),
            ]),
        ),
    ]));
    response.status = 400;
    response
}

fn missing_param_response(name: &str) -> RestResponse {
    let mut response = RestResponse::new(assoc(vec![
        ("code", text(b"rest_missing_callback_param")),
        (
            "message",
            text(format!("Missing parameter(s): {name}").as_bytes()),
        ),
        (
            "data",
            assoc(vec![
                ("status", Value::Int(400)),
                ("params", list(vec![text(name.as_bytes())])),
            ]),
        ),
    ]));
    response.status = 400;
    response
}

/// json_decode( $value, true ); None for null (invalid JSON or `null`).
fn json_decode(value: &[u8]) -> Option<Value> {
    serde_json::from_slice::<serde_json::Value>(value)
        .ok()
        .map(Value::from_json)
        .filter(|value| !matches!(value, Value::Null))
}

fn key_text(key: &Key) -> String {
    match key {
        Key::Int(i) => i.to_string(),
        Key::String(s) => String::from_utf8_lossy(s).into_owned(),
    }
}

/// validate_font_family_settings; Ok(Err) is the validation error.
fn validate_family_settings(
    value: &Value,
    update: bool,
    method: &str,
) -> Result<Result<(), Invalid>, RestError> {
    const PARAM: &str = "font_family_settings";
    if method != "POST" {
        // get_endpoint_args_for_item_schema( 'PUT' ) is the posts
        // controller's: font_family_settings is an object there.
        return match value {
            Value::String(s) if !s.is_empty() => Ok(Err(invalid(
                "rest_invalid_type",
                format!("{PARAM} is not of type object."),
                param_data(PARAM),
                None,
            ))),
            _ => unsupported("font family PUT/PATCH settings outside non-empty strings"),
        };
    }
    let Value::String(raw) = value else {
        return Ok(Err(invalid(
            "rest_invalid_type",
            format!("{PARAM} is not of type string."),
            param_data(PARAM),
            None,
        )));
    };
    let Some(settings) = json_decode(raw) else {
        return Ok(Err(invalid(
            "rest_invalid_param",
            format!("{PARAM} parameter must be a valid JSON string."),
            status_400(),
            None,
        )));
    };
    if update
        && let Value::Array(settings) = &settings
        && arg(settings, "slug").is_some()
    {
        return Ok(Err(invalid(
            "rest_invalid_param",
            format!("{PARAM}[slug] cannot be updated."),
            status_400(),
            None,
        )));
    }
    // rest_validate_value_from_schema( $settings, $schema ), then
    // add_data( array( 'status' => 400 ) ).
    let object = match &settings {
        Value::Array(object) => object.clone(),
        Value::String(s) if s.is_empty() => {
            if update {
                // sanitize_font_family_settings would foreach over a string.
                return unsupported("empty-string font family settings");
            }
            PhpArray::new()
        }
        _ => {
            return Ok(Err(invalid(
                "rest_invalid_type",
                format!("{PARAM} is not of type object."),
                status_400(),
                Some(param_data(PARAM)),
            )));
        }
    };
    if !update {
        for name in FAMILY_REQUIRED {
            if object
                .get(&Key::from_bytes(name.as_bytes().to_vec()))
                .is_none()
            {
                return Ok(Err(invalid(
                    "rest_property_required",
                    format!("{name} is a required property of {PARAM}."),
                    status_400(),
                    None,
                )));
            }
        }
    }
    for (key, value) in object.iter() {
        let known = matches!(key, Key::String(k) if FAMILY_SETTINGS.iter().any(|p| p.as_bytes() == k.as_slice()));
        if !known {
            return Ok(Err(invalid(
                "rest_additional_properties_forbidden",
                format!("{} is not a valid property of Object.", key_text(key)),
                status_400(),
                None,
            )));
        }
        if !matches!(value, Value::String(_)) {
            let param = format!("{PARAM}[{}]", key_text(key));
            return Ok(Err(invalid(
                "rest_invalid_type",
                format!("{param} is not of type string."),
                status_400(),
                Some(param_data(&param)),
            )));
        }
    }
    for name in FAMILY_REQUIRED {
        if let Some(value) = arg(&object, name)
            && !truthy(value)
        {
            return Ok(Err(invalid(
                "rest_invalid_param",
                format!("{PARAM}[ {name} ] cannot be empty."),
                status_400(),
                None,
            )));
        }
    }
    Ok(Ok(()))
}

/// The theme_json_version argument's rest_parse_request_arg (integer,
/// 2 to 3): only the values that pass are ported.
fn check_theme_json_version(args: &PhpArray) -> Result<(), RestError> {
    match arg(args, "theme_json_version") {
        None | Some(Value::Int(2 | 3)) => Ok(()),
        Some(Value::String(s)) if s == b"2" || s == b"3" => Ok(()),
        Some(_) => unsupported("font theme_json_version values outside 2 and 3"),
    }
}

/// has_valid_params and sanitize_params for the font write routes, which
/// run before the permission callbacks. Some(response) is the error.
pub(crate) fn validate_params<C: RestContext>(
    ctx: &mut C,
    route: &str,
    method: &str,
    args: &PhpArray,
    files: &[(Vec<u8>, crate::media_writes::UploadedFile)],
) -> Result<Option<RestResponse>, RestError> {
    let update = match (route, method) {
        (FAMILIES, "POST") => {
            if args.get(&Key::from_bytes(b"id".to_vec())).is_some() {
                return unsupported("font family creation with an id argument");
            }
            false
        }
        (FAMILY, "POST" | "PUT" | "PATCH") => true,
        (FACES, "POST") => return validate_face_params(ctx, args, files),
        _ => return Ok(None),
    };
    let Some(settings) = arg(args, "font_family_settings") else {
        return Ok(Some(missing_param_response("font_family_settings")));
    };
    if let Err(error) = validate_family_settings(settings, update, method)? {
        return Ok(Some(invalid_param_response("font_family_settings", error)));
    }
    check_theme_json_version(args)?;
    Ok(None)
}

/// WP_Font_Utils::maybe_add_quotes.
fn maybe_add_quotes(item: &[u8]) -> Vec<u8> {
    let item = php_trim(item, b" \t\n\r\0\x0b");
    let generic = item
        .strip_prefix(b"generic(")
        .and_then(|rest| rest.strip_suffix(b")"))
        .is_some_and(|inner| {
            !inner.is_empty() && inner.iter().all(|c| c.is_ascii_alphabetic() || *c == b'-')
        });
    let keyword = item.iter().all(|c| c.is_ascii_alphabetic() || *c == b'-');
    // `.+` needs a first character other than a newline.
    if !item.is_empty() && item[0] != b'\n' && !generic && !keyword {
        let inner = php_trim(item, b"\"'");
        return [b"\"".as_slice(), inner, b"\""].concat();
    }
    item.to_vec()
}

fn php_trim<'a>(value: &'a [u8], chars: &[u8]) -> &'a [u8] {
    let start = value
        .iter()
        .position(|c| !chars.contains(c))
        .unwrap_or(value.len());
    let end = value
        .iter()
        .rposition(|c| !chars.contains(c))
        .map_or(start, |i| i + 1);
    &value[start..end]
}

fn sanitize_text<C: RestContext>(ctx: &mut C, value: &[u8]) -> Result<Vec<u8>, RestError> {
    match wprs_formatting::text::sanitize_text_field(ctx, text(value))
        .map_err(|e| RestError::Unsupported(e.to_string()))?
    {
        Value::String(clean) => Ok(clean),
        _ => unsupported("non-string sanitize_text_field results"),
    }
}

/// WP_Font_Utils::sanitize_font_family.
fn sanitize_font_family<C: RestContext>(ctx: &mut C, value: &[u8]) -> Result<Vec<u8>, RestError> {
    if !Value::String(value.to_vec()).to_bool() {
        return Ok(Vec::new());
    }
    let output = sanitize_text(ctx, value)?;
    if output.contains(&b',') {
        let items: Vec<Vec<u8>> = output
            .split(|c| *c == b',')
            .map(maybe_add_quotes)
            .filter(|item| Value::String(item.clone()).to_bool())
            .collect();
        return Ok(items.join(b", ".as_slice()));
    }
    Ok(maybe_add_quotes(&output))
}

/// sanitize_font_family_settings: the decoded settings with each value
/// through its schema property's sanitize_callback.
fn sanitized_family_settings<C: RestContext>(
    ctx: &mut C,
    args: &PhpArray,
) -> Result<PhpArray, RestError> {
    let Some(Value::String(raw)) = arg(args, "font_family_settings") else {
        return unsupported("unvalidated font family settings");
    };
    let Some(Value::Array(settings)) = json_decode(raw) else {
        return unsupported("unvalidated font family settings");
    };
    let mut out = PhpArray::new();
    for (key, value) in settings.iter() {
        let Value::String(value) = value else {
            return unsupported("unvalidated font family settings");
        };
        let clean = match key {
            Key::String(k) if k == b"name" => sanitize_text(ctx, value)?,
            Key::String(k) if k == b"slug" => crate::post_writes::title_slug(ctx, value, b"")?,
            Key::String(k) if k == b"fontFamily" => sanitize_font_family(ctx, value)?,
            Key::String(k) if k == b"preview" => {
                match wprs_formatting::url::sanitize_url(ctx, text(value), Value::Null) {
                    Ok(Value::String(url)) => url,
                    Ok(_) => return unsupported("non-string sanitized preview URLs"),
                    Err(error) => return unsupported(error.to_string()),
                }
            }
            _ => return unsupported("unvalidated font family settings"),
        };
        out.insert(key.clone(), Value::String(clean));
    }
    Ok(out)
}

fn setting(settings: &PhpArray, name: &str) -> Vec<u8> {
    match arg(settings, name) {
        Some(Value::String(s)) => s.clone(),
        _ => Vec::new(),
    }
}

/// WP_REST_Font_Families_Controller::prepare_item_for_database for the
/// (merged) settings.
fn prepare_family_for_database<C: RestContext>(
    ctx: &mut C,
    mut settings: PhpArray,
) -> Result<crate::post_save::Prepared, RestError> {
    let title = setting(&settings, "name");
    let slug = crate::post_writes::title_slug(ctx, &setting(&settings, "slug"), b"")?;
    settings.remove(&Key::from_bytes(b"name".to_vec()));
    settings.remove(&Key::from_bytes(b"slug".to_vec()));
    let content = crate::json::encode(&Value::Array(settings))?;
    Ok(vec![
        ("post_status", b"publish".to_vec()),
        ("post_title", title),
        ("post_name", slug),
        ("post_content", content),
    ])
}

fn write_hooks<C: RestContext>(ctx: &mut C, post_type: &str) -> Result<(), RestError> {
    for hook in [
        format!("rest_pre_insert_{post_type}"),
        format!("rest_insert_{post_type}"),
        format!("rest_after_insert_{post_type}"),
        "wp_after_insert_post".to_string(),
    ] {
        require_unhooked(ctx, &hook)?;
    }
    Ok(())
}

/// The saved post's response (context edit).
fn saved_family<C: RestContext>(
    ctx: &mut C,
    id: i64,
    args: &PhpArray,
) -> Result<RestResponse, RestError> {
    let post = crate::posts::get_post(ctx, id)?.ok_or(RestError::Database)?;
    let requested = crate::params::requested_fields(args)?;
    prepare_family(ctx, &post, requested.as_deref())
}

/// WP_REST_Font_Families_Controller::create_item, then the posts
/// controller's.
pub(crate) fn create_family<C: RestContext + 'static>(ctx: &mut C, args: &PhpArray) -> Outcome {
    write_hooks(ctx, "wp_font_family")?;
    let settings = sanitized_family_settings(ctx, args)?;
    let slug = setting(&settings, "slug");
    // Check that the font family slug is unique.
    let mut vars = PhpArray::new();
    for (name, value) in [
        ("post_type", text(b"wp_font_family")),
        ("posts_per_page", Value::Int(1)),
        ("name", text(&slug)),
        ("update_post_meta_cache", Value::Bool(false)),
        ("update_post_term_cache", Value::Bool(false)),
    ] {
        vars.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
    }
    let mut query = WpQuery::default();
    query.query(ctx, vars)?;
    if !query.posts.is_empty() {
        return Ok(Err(RestErrorResponse {
            code: "rest_duplicate_font_family",
            message: crate::comments::interned(format!(
                "A font family with slug \"{}\" already exists.",
                String::from_utf8_lossy(&slug)
            )),
            status: 400,
        }));
    }
    let prepared = prepare_family_for_database(ctx, settings)?;
    let id = match crate::post_save::insert_post_with(
        ctx,
        &crate::posts::WP_FONT_FAMILY,
        None,
        &prepared,
        false,
        false,
    )? {
        Ok(id) => id,
        Err(mut error) => {
            error.status = 400;
            return Ok(Err(error));
        }
    };
    let mut response = saved_family(ctx, id, args)?;
    response.status = 201;
    let location = rest_url(ctx, format!("{FAMILIES}/{id}").as_bytes())?;
    response.header(
        "Location",
        String::from_utf8_lossy(&location).into_owned(),
        true,
    );
    Ok(Ok(response))
}

/// The posts controller's update_item with the font family
/// prepare_item_for_database (settings merged over the stored ones).
pub(crate) fn update_family<C: RestContext + 'static>(
    ctx: &mut C,
    matched: &Matched,
    args: &PhpArray,
) -> Outcome {
    write_hooks(ctx, "wp_font_family")?;
    let id = int(matched.param("id").unwrap_or_default());
    let before = match get_post(ctx, id, b"wp_font_family")? {
        Ok(post) => post,
        Err(error) => return Ok(Err(error)),
    };
    let settings = sanitized_family_settings(ctx, args)?;
    // array_merge( $existing_settings, $settings ): string keys only.
    let Value::Array(mut merged) = family_settings(&before) else {
        unreachable!()
    };
    for (key, value) in settings.iter() {
        merged.insert(key.clone(), value.clone());
    }
    let prepared = prepare_family_for_database(ctx, merged)?;
    if let Err(mut error) = crate::post_save::insert_post_with(
        ctx,
        &crate::posts::WP_FONT_FAMILY,
        Some(before),
        &prepared,
        false,
        false,
    )? {
        error.status = 400;
        return Ok(Err(error));
    }
    Ok(Ok(saved_family(ctx, id, args)?))
}

fn trash_not_supported() -> RestErrorResponse {
    RestErrorResponse {
        code: "rest_trash_not_supported",
        message: "Font faces do not support trashing. Set \"force=true\" to delete.",
        status: 501,
    }
}

/// The posts controller's delete_item up to wp_delete_post, for a forced
/// delete.
fn delete_hooks<C: RestContext>(ctx: &mut C, post_type: &str) -> Result<(), RestError> {
    for hook in [
        format!("rest_{post_type}_trashable"),
        format!("rest_delete_{post_type}"),
    ] {
        require_unhooked(ctx, &hook)?;
    }
    Ok(())
}

/// WP_REST_Font_Families_Controller::delete_item.
pub(crate) fn delete_family<C: RestContext + 'static>(
    ctx: &mut C,
    matched: &Matched,
    args: &PhpArray,
) -> Outcome {
    if !crate::post_deletes::force(args)? {
        return Ok(Err(trash_not_supported()));
    }
    delete_hooks(ctx, "wp_font_family")?;
    let id = int(matched.param("id").unwrap_or_default());
    let post = match get_post(ctx, id, b"wp_font_family")? {
        Ok(post) => post,
        Err(error) => return Ok(Err(error)),
    };
    let previous = prepare_family(ctx, &post, None)?.data;
    delete_font_post(ctx, &post)?;
    Ok(Ok(RestResponse::new(assoc(vec![
        ("deleted", Value::Bool(true)),
        ("previous", previous),
    ]))))
}

/// WP_REST_Font_Faces_Controller::delete_item.
pub(crate) fn delete_face<C: RestContext + 'static>(
    ctx: &mut C,
    matched: &Matched,
    args: &PhpArray,
) -> Outcome {
    let id = int(matched.param("id").unwrap_or_default());
    let post = match get_post(ctx, id, b"wp_font_face")? {
        Ok(post) => post,
        Err(error) => return Ok(Err(error)),
    };
    let family = match parent_family(ctx, matched)? {
        Ok(family) => family,
        Err(error) => return Ok(Err(error)),
    };
    let family_id = id_of(&family);
    if family_id != int(&field(&post, "post_parent")) {
        return Ok(Err(RestErrorResponse {
            code: "rest_font_face_parent_id_mismatch",
            message: crate::comments::interned(format!(
                "The font face does not belong to the specified font family with id of \"{family_id}\"."
            )),
            status: 404,
        }));
    }
    if !crate::post_deletes::force(args)? {
        return Ok(Err(trash_not_supported()));
    }
    delete_hooks(ctx, "wp_font_face")?;
    let previous = prepare_face(ctx, &post, None)?.data;
    delete_font_post(ctx, &post)?;
    Ok(Ok(RestResponse::new(assoc(vec![
        ("deleted", Value::Bool(true)),
        ("previous", previous),
    ]))))
}

/// wp_get_font_dir()['basedir'] (untrailingslashed).
fn font_basedir<C: RestContext>(ctx: &mut C) -> Result<std::path::PathBuf, RestError> {
    require_unhooked(ctx, "font_dir")?;
    let dir = crate::media_writes::upload_dir(ctx, None)?;
    Ok(dir.basedir.join("fonts"))
}

/// wp_delete_post( $id, true ) for a font family or face, with the core
/// callbacks _wp_before_delete_font_face (before_delete_post: the face's
/// files) and _wp_after_delete_font_family (deleted_post: the family's
/// faces).
fn delete_font_post<C: RestContext>(ctx: &mut C, post: &Row) -> Result<(), RestError> {
    let id = id_of(post);
    let post_type = field(post, "post_type");
    let type_name = String::from_utf8_lossy(&post_type).into_owned();
    for hook in [
        "pre_delete_post",
        "before_delete_post",
        "delete_post",
        "deleted_post",
        "after_delete_post",
        "delete_postmeta",
        "deleted_postmeta",
        "delete_post_meta",
        "deleted_post_meta",
        "wp_delete_file",
    ] {
        require_unhooked(ctx, hook)?;
    }
    require_unhooked(ctx, &format!("delete_post_{type_name}"))?;
    require_unhooked(ctx, &format!("deleted_post_{type_name}"))?;
    // _reset_front_page_settings_for_post / _reset_privacy_policy_page_for_post.
    for option in [
        "page_on_front",
        "page_for_posts",
        "wp_page_for_privacy_policy",
    ] {
        if wprs_options::get(ctx, option, None)?.to_int() == id {
            return unsupported("deleting site-setting pages");
        }
    }
    let p = ctx.table_prefix();
    // Children of the same post type are reparented; menu items are deleted.
    if !ctx
        .query_column(&format!(
            "SELECT ID FROM {p}posts WHERE post_parent = {id} AND post_type = '{type_name}' LIMIT 1"
        ))?
        .is_empty()
    {
        return unsupported("deleting font posts with children of their own type");
    }
    if !ctx
        .query_column(&format!(
            "SELECT meta_id FROM {p}postmeta WHERE meta_key = '_menu_item_object_id' AND meta_value = '{id}' LIMIT 1"
        ))?
        .is_empty()
    {
        return unsupported("deleting posts with navigation menu items");
    }
    if !ctx
        .query_column(&format!(
            "SELECT comment_ID FROM {p}comments WHERE comment_post_ID = {id} LIMIT 1"
        ))?
        .is_empty()
    {
        return unsupported("deleting font posts with comments");
    }
    if post_type == b"wp_font_face" {
        // _wp_before_delete_font_face.
        let files = ctx.query_column(&format!(
            "SELECT meta_value FROM {p}postmeta WHERE post_id = {id} AND meta_key = '_wp_font_face_file' ORDER BY meta_id"
        ))?;
        if !files.is_empty() {
            let dir = font_basedir(ctx)?;
            for raw in files {
                let Value::String(file) = wprs_php::decode_stored(&raw) else {
                    return unsupported("non-string font face file meta");
                };
                if file.is_empty()
                    || file.contains(&b'/')
                    || file.contains(&b'\\')
                    || file.starts_with(b".")
                {
                    return unsupported("font face files outside the fonts directory");
                }
                let path = dir.join(String::from_utf8_lossy(&file).as_ref());
                let _ = std::fs::remove_file(path);
            }
        }
    }
    crate::post_deletes::delete_rows(ctx, id)?;
    if post_type == b"wp_font_family" {
        // _wp_after_delete_font_family: get_children( post_status 'any' ).
        let faces = ctx.query_rows(&format!(
            "SELECT * FROM {p}posts WHERE post_parent = {id} AND post_type = 'wp_font_face' AND post_status NOT IN ('trash', 'auto-draft') ORDER BY post_date DESC, ID DESC"
        ))?;
        for face in faces {
            delete_font_post(ctx, &face)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------
// WP_REST_Font_Faces_Controller::create_item.
// ---------------------------------------------------------------------

/// The font_face_settings string properties (fontWeight, src and
/// fontDisplay have their own schemas).
const FACE_STRINGS: &[&str] = &[
    "fontFamily",
    "fontStyle",
    "fontStretch",
    "ascentOverride",
    "descentOverride",
    "fontVariant",
    "fontFeatureSettings",
    "fontVariationSettings",
    "lineGapOverride",
    "sizeAdjust",
    "unicodeRange",
    "preview",
];
const FONT_DISPLAY: &[&str] = &["auto", "block", "fallback", "swap", "optional"];

/// WP_Font_Utils::get_allowed_font_mime_types() on PHP 8.3.
const FONT_MIMES: &[(&str, &str)] = &[
    ("otf", "application/vnd.ms-opentype"),
    ("ttf", "font/sfnt"),
    ("woff", "font/woff"),
    ("woff2", "font/woff2"),
];

/// ltrim() with the default characters.
fn ltrim(value: &[u8]) -> &[u8] {
    let start = value
        .iter()
        .position(|c| !b" \t\n\r\0\x0b".contains(c))
        .unwrap_or(value.len());
    &value[start..]
}

/// wp_http_validate_url; hosts that need a DNS lookup refuse.
fn http_validate_url<C: RestContext>(
    ctx: &mut C,
    url: &[u8],
) -> Result<Option<Vec<u8>>, RestError> {
    if url.is_empty() || Value::String(url.to_vec()).numeric_value().is_some() {
        return Ok(None);
    }
    let mut allowed = PhpArray::new();
    allowed.insert(Key::Int(0), text(b"http"));
    allowed.insert(Key::Int(1), text(b"https"));
    let cleaned = wprs_formatting::protocols::bad_protocol(url, &allowed)
        .map_err(|e| RestError::Unsupported(e.to_string()))?;
    if cleaned.is_empty() || !cleaned.eq_ignore_ascii_case(url) {
        return Ok(None);
    }
    let Value::Array(parsed) = wprs_formatting::url_parse::wp_parse_url(&cleaned, -1) else {
        return Ok(None);
    };
    let part = |name: &str| {
        parsed
            .get(&Key::from_bytes(name.as_bytes().to_vec()))
            .cloned()
    };
    let host = match part("host") {
        Some(Value::String(host)) if !host.is_empty() && host != b"0" => host,
        _ => return Ok(None),
    };
    if part("user").is_some() || part("pass").is_some() {
        return Ok(None);
    }
    if host.iter().any(|c| b":#?[]".contains(c)) {
        return Ok(None);
    }
    let home = crate::string_of(wprs_options::get(ctx, "home", None)?, "home")?;
    let parsed_home = match wprs_formatting::url_parse::wp_parse_url(&home, -1) {
        Value::Array(home) => Some(home),
        _ => None,
    };
    let home_part = |name: &str| {
        parsed_home.as_ref().and_then(|home| {
            home.get(&Key::from_bytes(name.as_bytes().to_vec()))
                .cloned()
        })
    };
    let same_host =
        matches!(home_part("host"), Some(Value::String(h)) if h.eq_ignore_ascii_case(&host));
    let trimmed = php_trim(&host, b".");
    if !same_host {
        let octets: Vec<&[u8]> = trimmed.split(|c| *c == b'.').collect();
        let octet = |o: &[u8]| {
            !o.is_empty()
                && o.len() <= 3
                && o.iter().all(u8::is_ascii_digit)
                && (o.len() == 1 || o[0] != b'0')
                && std::str::from_utf8(o)
                    .ok()
                    .and_then(|o| o.parse::<u32>().ok())
                    .is_some_and(|n| n <= 255)
        };
        if octets.len() != 4 || !octets.iter().all(|o| octet(o)) {
            return unsupported("wp_http_validate_url host name lookups");
        }
        let parts: Vec<u32> = octets
            .iter()
            .map(|o| std::str::from_utf8(o).unwrap_or("0").parse().unwrap_or(0))
            .collect();
        let (a, b, c) = (parts[0], parts[1], parts[2]);
        let local = a == 127
            || a == 10
            || a == 0
            || (a == 172 && (16..=31).contains(&b))
            || (a == 192 && b == 168)
            || (a == 192 && b == 0 && c == 0)
            || (a == 192 && b == 0 && c == 2)
            || (a == 192 && b == 88 && c == 99)
            || (a == 198 && b == 51 && c == 100)
            || (a == 203 && b == 0 && c == 113)
            || (a == 169 && b == 254)
            || (a == 100 && (64..=127).contains(&b))
            || (a == 198 && (18..=19).contains(&b))
            || (224..=239).contains(&a)
            || a >= 240;
        if local {
            require_unhooked(ctx, "http_request_host_is_external")?;
            return Ok(None);
        }
    }
    let port = match part("port") {
        None => return Ok(Some(cleaned)),
        Some(Value::Int(0)) => return Ok(Some(cleaned)),
        Some(Value::Int(port)) => port,
        Some(_) => return unsupported("non-integer URL ports"),
    };
    require_unhooked(ctx, "http_allowed_safe_ports")?;
    if [80, 443, 8080].contains(&port) {
        return Ok(Some(cleaned));
    }
    if same_host && matches!(home_part("port"), Some(Value::Int(p)) if p == port) {
        return Ok(Some(cleaned));
    }
    Ok(None)
}

/// The decoded src values ( is_array( $src ) ? $src : array( $src ) ).
fn srcs_of(src: &Value) -> Vec<Vec<u8>> {
    match src {
        Value::String(s) => vec![s.clone()],
        Value::Array(items) => items
            .iter()
            .map(|(_, v)| match v {
                Value::String(s) => s.clone(),
                _ => Vec::new(),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// validate_create_font_face_settings.
fn validate_face_settings<C: RestContext>(
    ctx: &mut C,
    value: &Value,
    files: &[(Vec<u8>, crate::media_writes::UploadedFile)],
) -> Result<Result<(), Invalid>, RestError> {
    const PARAM: &str = "font_face_settings";
    let Value::String(raw) = value else {
        return Ok(Err(invalid(
            "rest_invalid_type",
            format!("{PARAM} is not of type string."),
            param_data(PARAM),
            None,
        )));
    };
    let Some(settings) = json_decode(raw) else {
        return Ok(Err(invalid(
            "rest_invalid_param",
            format!("{PARAM} parameter must be a valid JSON string."),
            status_400(),
            None,
        )));
    };
    let object = match &settings {
        Value::Array(object) => object.clone(),
        Value::String(s) if s.is_empty() => PhpArray::new(),
        _ => {
            return Ok(Err(invalid(
                "rest_invalid_type",
                format!("{PARAM} is not of type object."),
                status_400(),
                Some(param_data(PARAM)),
            )));
        }
    };
    for name in ["fontFamily", "src"] {
        if object
            .get(&Key::from_bytes(name.as_bytes().to_vec()))
            .is_none()
        {
            return Ok(Err(invalid(
                "rest_property_required",
                format!("{name} is a required property of {PARAM}."),
                status_400(),
                None,
            )));
        }
    }
    for (key, value) in object.iter() {
        let name = key_text(key);
        let param = format!("{PARAM}[{name}]");
        let type_error = |types: &str| {
            Ok(Err(invalid(
                "rest_invalid_type",
                format!("{param} is not of type {types}."),
                status_400(),
                Some(param_data(&param)),
            )))
        };
        match (key, value) {
            (Key::String(k), _) if FACE_STRINGS.iter().any(|p| p.as_bytes() == k.as_slice()) => {
                if !matches!(value, Value::String(_)) {
                    return type_error("string");
                }
            }
            (Key::String(k), _) if k == b"fontWeight" => match value {
                Value::String(_) | Value::Int(_) => {}
                Value::Float(_) => return unsupported("float font weights"),
                _ => return type_error("string,integer"),
            },
            (Key::String(k), _) if k == b"fontDisplay" => {
                let Value::String(display) = value else {
                    return type_error("string");
                };
                if !FONT_DISPLAY
                    .iter()
                    .any(|d| d.as_bytes() == display.as_slice())
                {
                    return Ok(Err(invalid(
                        "rest_not_in_enum",
                        format!("{param} is not one of auto, block, fallback, swap, and optional."),
                        status_400(),
                        None,
                    )));
                }
            }
            (Key::String(k), _) if k == b"src" => {
                let valid = match value {
                    Value::String(_) => true,
                    Value::Array(items) => items.iter().enumerate().all(|(i, (key, item))| {
                        *key == Key::Int(i as i64) && matches!(item, Value::String(_))
                    }),
                    _ => false,
                };
                if !valid {
                    return unsupported("font face src values outside strings and string lists");
                }
            }
            _ => {
                return Ok(Err(invalid(
                    "rest_additional_properties_forbidden",
                    format!("{name} is not a valid property of Object."),
                    status_400(),
                    None,
                )));
            }
        }
    }
    for name in ["fontFamily", "src"] {
        if let Some(value) = arg(&object, name)
            && !truthy(value)
        {
            return Ok(Err(invalid(
                "rest_invalid_param",
                format!("font_face_setting[ {name} ] cannot be empty."),
                status_400(),
                None,
            )));
        }
    }
    let srcs = srcs_of(arg(&object, "src").unwrap_or(&Value::Null));
    for src in &srcs {
        let src = ltrim(src);
        if !Value::String(src.to_vec()).to_bool() {
            return Ok(Err(invalid(
                "rest_invalid_param",
                "font_face_settings[src] values must be non-empty strings.".into(),
                status_400(),
                None,
            )));
        }
        if !files.iter().any(|(name, _)| name == src) && http_validate_url(ctx, src)?.is_none() {
            return Ok(Err(invalid(
                "rest_invalid_param",
                format!(
                    "font_face_settings[src] value \"{}\" must be a valid URL or file reference.",
                    String::from_utf8_lossy(src)
                ),
                status_400(),
                None,
            )));
        }
    }
    for (name, _) in files {
        if !srcs.contains(name) {
            return Ok(Err(invalid(
                "rest_invalid_param",
                format!(
                    "File {} must be used in font_face_settings[src].",
                    String::from_utf8_lossy(name)
                ),
                status_400(),
                None,
            )));
        }
    }
    Ok(Ok(()))
}

/// has_valid_params and sanitize_params for POST font-faces.
pub(crate) fn validate_face_params<C: RestContext>(
    ctx: &mut C,
    args: &PhpArray,
    files: &[(Vec<u8>, crate::media_writes::UploadedFile)],
) -> Result<Option<RestResponse>, RestError> {
    let Some(settings) = arg(args, "font_face_settings") else {
        return Ok(Some(missing_param_response("font_face_settings")));
    };
    if let Err(error) = validate_face_settings(ctx, settings, files)? {
        return Ok(Some(invalid_param_response("font_face_settings", error)));
    }
    check_theme_json_version(args)?;
    Ok(None)
}

/// WP_REST_Font_Faces_Controller::sanitize_src.
fn sanitize_src<C: RestContext>(ctx: &mut C, value: &[u8]) -> Result<Vec<u8>, RestError> {
    let value = ltrim(value);
    if http_validate_url(ctx, value)?.is_none() {
        return Ok(value.to_vec());
    }
    match wprs_formatting::url::sanitize_url(ctx, text(value), Value::Null) {
        Ok(Value::String(url)) => Ok(url),
        Ok(_) => unsupported("non-string sanitized src URLs"),
        Err(error) => unsupported(error.to_string()),
    }
}

/// sanitize_font_face_settings.
fn sanitized_face_settings<C: RestContext>(
    ctx: &mut C,
    args: &PhpArray,
) -> Result<PhpArray, RestError> {
    let Some(Value::String(raw)) = arg(args, "font_face_settings") else {
        return unsupported("unvalidated font face settings");
    };
    let Some(Value::Array(settings)) = json_decode(raw) else {
        return unsupported("unvalidated font face settings");
    };
    let mut out = PhpArray::new();
    for (key, value) in settings.iter() {
        let Key::String(name) = key else {
            return unsupported("unvalidated font face settings");
        };
        let clean = match (name.as_slice(), value) {
            (b"fontFamily", Value::String(v)) => text(&sanitize_font_family(ctx, v)?),
            (b"preview", Value::String(v)) => {
                match wprs_formatting::url::sanitize_url(ctx, text(v), Value::Null) {
                    Ok(Value::String(url)) => Value::String(url),
                    Ok(_) => return unsupported("non-string sanitized preview URLs"),
                    Err(error) => return unsupported(error.to_string()),
                }
            }
            (b"src", Value::String(v)) => text(&sanitize_src(ctx, v)?),
            (b"src", Value::Array(items)) => {
                let mut clean = Vec::new();
                for (_, item) in items.iter() {
                    let Value::String(item) = item else {
                        return unsupported("unvalidated font face settings");
                    };
                    clean.push(text(&sanitize_src(ctx, item)?));
                }
                list(clean)
            }
            (_, Value::String(v)) => text(&sanitize_text(ctx, v)?),
            (b"fontWeight", Value::Int(i)) => text(&sanitize_text(ctx, i.to_string().as_bytes())?),
            _ => return unsupported("unvalidated font face settings"),
        };
        out.insert(key.clone(), clean);
    }
    Ok(out)
}

/// WP_Font_Utils::get_font_face_slug.
fn font_face_slug<C: RestContext>(ctx: &mut C, settings: &PhpArray) -> Result<Vec<u8>, RestError> {
    let get = |name: &str, default: &[u8]| -> Result<Vec<u8>, RestError> {
        match settings.get(&Key::from_bytes(name.as_bytes().to_vec())) {
            None => Ok(default.to_vec()),
            Some(Value::String(s)) => Ok(s.clone()),
            Some(_) => unsupported("non-string font face slug settings"),
        }
    };
    let family = get("fontFamily", b"")?;
    if !family.is_ascii() {
        return unsupported("font face slugs of non-ASCII font families (mb_strtolower)");
    }
    let family = family.to_ascii_lowercase();
    let style = get("fontStyle", b"normal")?.to_ascii_lowercase();
    let weight = get("fontWeight", b"400")?.to_ascii_lowercase();
    let mut stretch = get("fontStretch", b"100%")?.to_ascii_lowercase();
    let range = get("unicodeRange", b"U+0-10FFFF")?.to_ascii_uppercase();
    let weight = wprs_media::filename::str_replace(&weight, b"normal", b"400");
    let weight = wprs_media::filename::str_replace(&weight, b"bold", b"700");
    for (from, to) in [
        ("ultra-condensed", "50%"),
        ("extra-condensed", "62.5%"),
        ("condensed", "75%"),
        ("semi-condensed", "87.5%"),
        ("normal", "100%"),
        ("semi-expanded", "112.5%"),
        ("expanded", "125%"),
        ("extra-expanded", "150%"),
        ("ultra-expanded", "200%"),
    ] {
        stretch = wprs_media::filename::str_replace(&stretch, from.as_bytes(), to.as_bytes());
    }
    let elements: Vec<Vec<u8>> = [family, style, weight, stretch, range]
        .into_iter()
        .map(|elem| {
            let elem: Vec<u8> = elem
                .into_iter()
                .filter(|c| !matches!(c, b'"' | b'\'' | b';'))
                .collect();
            let elem = php_trim(&elem, b" \t\n\r\0\x0b").to_vec();
            // preg_replace( '/,\s+/', ',', $elem ).
            let mut out = Vec::with_capacity(elem.len());
            let mut i = 0;
            while i < elem.len() {
                out.push(elem[i]);
                if elem[i] == b',' {
                    let mut j = i + 1;
                    while j < elem.len()
                        && matches!(elem[j], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
                    {
                        j += 1;
                    }
                    i = j;
                    continue;
                }
                i += 1;
            }
            out
        })
        .collect();
    sanitize_text(ctx, &elements.join(b";".as_slice()))
}

/// WP_REST_Font_Faces_Controller::create_item.
pub(crate) fn create_face<C: RestContext + 'static>(
    ctx: &mut C,
    matched: &Matched,
    args: &PhpArray,
    files: &[(Vec<u8>, crate::media_writes::UploadedFile)],
) -> Outcome {
    write_hooks(ctx, "wp_font_face")?;
    let family = match parent_family(ctx, matched)? {
        Ok(family) => family,
        Err(error) => return Ok(Err(error)),
    };
    let family_id = id_of(&family);
    let mut settings = sanitized_face_settings(ctx, args)?;
    // Check that the necessary font face properties are unique.
    let slug = font_face_slug(ctx, &settings)?;
    let mut vars = PhpArray::new();
    for (name, value) in [
        ("post_type", text(b"wp_font_face")),
        ("posts_per_page", Value::Int(1)),
        ("title", text(&slug)),
        ("update_post_meta_cache", Value::Bool(false)),
        ("update_post_term_cache", Value::Bool(false)),
    ] {
        vars.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
    }
    let mut query = WpQuery::default();
    query.query(ctx, vars)?;
    if !query.posts.is_empty() {
        return Ok(Err(RestErrorResponse {
            code: "rest_duplicate_font_face",
            message: "A font face matching those settings already exists.",
            status: 400,
        }));
    }
    let src = settings
        .get(&Key::from_bytes(b"src".to_vec()))
        .cloned()
        .unwrap_or(Value::Null);
    let mut processed = Vec::new();
    let mut file_meta = Vec::new();
    for src in srcs_of(&src) {
        let Some((_, file)) = files.iter().find(|(name, _)| *name == src) else {
            processed.push(text(&src));
            continue;
        };
        // handle_font_file_upload: wp_handle_upload into the fonts directory
        // with only the font mime types allowed.
        if file.data.is_empty() {
            return Ok(Err(RestErrorResponse {
                code: "rest_font_upload_unknown_error",
                message: "File is empty. Please upload something more substantial. This error could also be caused by uploads being disabled in your php.ini file or by post_max_size being defined as smaller than upload_max_filesize in php.ini.",
                status: 500,
            }));
        }
        let handled = crate::media_writes::move_upload(
            ctx,
            &file.name,
            &file.data,
            FONT_MIMES,
            |ctx: &mut C| {
                let basedir = font_basedir(ctx)?;
                let dir = crate::media_writes::upload_dir(ctx, None)?;
                let baseurl = [dir.baseurl.as_slice(), b"/fonts"].concat();
                Ok(crate::media_writes::UploadDir {
                    path: basedir.clone(),
                    url: baseurl.clone(),
                    subdir: Vec::new(),
                    basedir,
                    baseurl,
                })
            },
            None,
        )?;
        let handled = match handled {
            Ok(handled) => handled,
            Err(message) => {
                let invalid_type =
                    message == "Sorry, you are not allowed to upload this file type.";
                return Ok(Err(RestErrorResponse {
                    code: if invalid_type {
                        "rest_font_upload_invalid_file_type"
                    } else {
                        "rest_font_upload_unknown_error"
                    },
                    message,
                    status: if invalid_type { 400 } else { 500 },
                }));
            }
        };
        processed.push(text(&handled.url));
        // relative_fonts_path.
        file_meta.push(crate::media_writes::relative_upload_path(
            &handled.file,
            &handled.dir.basedir,
        ));
    }
    let src = if processed.len() == 1 {
        processed.remove(0)
    } else {
        list(processed)
    };
    settings.insert(Key::from_bytes(b"src".to_vec()), src);
    // parent::create_item with prepare_item_for_database.
    let title = font_face_slug(ctx, &settings)?;
    let name = crate::post_writes::title_slug(ctx, &title, b"")?;
    let content = crate::json::encode(&Value::Array(settings))?;
    let prepared = vec![
        ("post_parent", family_id.to_string().into_bytes()),
        ("post_status", b"publish".to_vec()),
        ("post_title", title),
        ("post_name", name),
        ("post_content", content),
    ];
    let id = match crate::post_save::insert_post_with(
        ctx,
        &crate::posts::WP_FONT_FACE,
        None,
        &prepared,
        false,
        false,
    )? {
        Ok(id) => id,
        Err(mut error) => {
            error.status = 400;
            return Ok(Err(error));
        }
    };
    let post = crate::posts::get_post(ctx, id)?.ok_or(RestError::Database)?;
    let requested = crate::params::requested_fields(args)?;
    let mut response = prepare_face(ctx, &post, requested.as_deref())?;
    response.status = 201;
    // rest_get_route_for_post: the post type's rest_base is the route
    // pattern itself.
    let location = rest_url(
        ctx,
        format!("/wp/v2/font-families/(?P<font_family_id>[\\d]+)/font-faces/{id}").as_bytes(),
    )?;
    response.header(
        "Location",
        String::from_utf8_lossy(&location).into_owned(),
        true,
    );
    for path in file_meta {
        crate::post_save::add_post_meta(ctx, id, "_wp_font_face_file", &path, false)?;
    }
    Ok(Ok(response))
}

// ---------------------------------------------------------------------
// WP_REST_Font_Collections_Controller. No font collection is registered:
// WordPress's default Google Fonts collection loads its font families from
// s.w.org (docs/DEVIATIONS.md, "The Google Fonts collection is not
// registered").
// ---------------------------------------------------------------------

pub(crate) const COLLECTIONS: &str = "/wp/v2/font-collections";
pub(crate) const COLLECTION: &str = r"/wp/v2/font-collections/(?P<slug>[\/\w-]+)";

/// get_items_permissions_check (both routes).
pub(crate) fn collections_permission<C: RestContext>(
    ctx: &mut C,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    if crate::can(ctx, b"edit_theme_options", &[])? {
        return Ok(Ok(()));
    }
    Ok(Err(RestErrorResponse {
        code: "rest_cannot_read",
        message: "Sorry, you are not allowed to access font collections.",
        status: crate::auth_required_code(ctx),
    }))
}

/// WP_REST_Font_Collections_Controller::get_items over no collections.
pub(crate) fn get_collections<C: RestContext>(ctx: &mut C, q: &crate::params::Query) -> Outcome {
    require_unhooked(ctx, "rest_font_collections_collection_params")?;
    let (total, max_pages) = (0, 0);
    let mut response = RestResponse::new(list(Vec::new()));
    response.header("X-WP-Total", total.to_string(), true);
    response.header("X-WP-TotalPages", max_pages.to_string(), true);
    crate::pagination_links(
        ctx,
        &mut response,
        q,
        COLLECTIONS.as_bytes(),
        q.page,
        max_pages,
    )?;
    Ok(Ok(response))
}

/// WP_REST_Font_Collections_Controller::get_item: no collection exists.
pub(crate) fn get_collection<C: RestContext>(_ctx: &mut C) -> Outcome {
    Ok(Err(RestErrorResponse {
        code: "rest_font_collection_not_found",
        message: "Font collection not found.",
        status: 404,
    }))
}

/// This module's REST handlers (see `crate::handlers`).
pub(crate) fn handlers<C: RestContext + 'static>() -> Vec<crate::handlers::Handler<C>> {
    use crate::handlers::{CREATABLE, DELETABLE, EDITABLE, Handler, READABLE};
    vec![
        Handler::new(FAMILIES, READABLE, |ctx, c| get_families(ctx, c.query)),
        Handler::new(FAMILY, READABLE, |ctx, c| {
            get_family(ctx, c.matched, c.query)
        }),
        Handler::new(FACES, READABLE, |ctx, c| get_faces(ctx, c.matched, c.query)),
        Handler::new(FACE, READABLE, |ctx, c| get_face(ctx, c.matched, c.query)),
        Handler::new(COLLECTIONS, READABLE, |ctx, c| {
            get_collections(ctx, c.query)
        }),
        Handler::new(COLLECTION, READABLE, |ctx, _| get_collection(ctx)),
        Handler::new(FAMILIES, CREATABLE, |ctx, c| create_family(ctx, c.args)),
        Handler::new(FAMILY, EDITABLE, |ctx, c| {
            update_family(ctx, c.matched, c.args)
        }),
        Handler::new(FAMILY, DELETABLE, |ctx, c| {
            delete_family(ctx, c.matched, c.args)
        }),
        Handler::new(FACES, CREATABLE, |ctx, c| {
            create_face(ctx, c.matched, c.args, c.files)
        }),
        Handler::new(FACE, DELETABLE, |ctx, c| {
            delete_face(ctx, c.matched, c.args)
        }),
    ]
}

/// The argument check of each endpoint.
pub(crate) fn validators<C: RestContext>() -> Vec<crate::handlers::Validator<C>> {
    use crate::handlers::{CREATABLE, EDITABLE, Validator};
    fn check<C: RestContext>(
        ctx: &mut C,
        v: &crate::handlers::Validate<'_>,
    ) -> Result<Option<RestResponse>, RestError> {
        validate_params(ctx, v.route, v.method, v.args, v.files)
    }
    vec![
        Validator::new(FAMILIES, CREATABLE, check),
        Validator::new(FAMILY, EDITABLE, check),
        Validator::new(FACES, CREATABLE, check),
    ]
}

/// The permission_callback of each endpoint.
pub(crate) fn permissions<C: RestContext>() -> Vec<crate::handlers::Permission<C>> {
    use crate::handlers::{CREATABLE, DELETABLE, EDITABLE, Permission, READABLE};
    vec![
        Permission::new(FAMILIES, READABLE, |ctx, _| {
            get_items_permission(ctx, false)
        }),
        Permission::new(FACES, READABLE, |ctx, _| get_items_permission(ctx, true)),
        Permission::new(FAMILY, READABLE, |ctx, c| {
            get_item_permission(ctx, c.matched, false)
        }),
        Permission::new(FACE, READABLE, |ctx, c| {
            get_item_permission(ctx, c.matched, true)
        }),
        Permission::new(COLLECTIONS, READABLE, |ctx, _| collections_permission(ctx)),
        Permission::new(COLLECTION, READABLE, |ctx, _| collections_permission(ctx)),
        Permission::new(FAMILIES, CREATABLE, |ctx, _| create_permission(ctx)),
        Permission::new(FACES, CREATABLE, |ctx, _| create_permission(ctx)),
        Permission::new(FAMILY, EDITABLE, |ctx, c| {
            write_permission(ctx, c.matched, false, false)
        }),
        Permission::new(FAMILY, DELETABLE, |ctx, c| {
            write_permission(ctx, c.matched, false, true)
        }),
        Permission::new(FACE, DELETABLE, |ctx, c| {
            write_permission(ctx, c.matched, true, true)
        }),
    ]
}
