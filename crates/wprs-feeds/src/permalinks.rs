//! link-template.php and taxonomy.php link builders for plain and pretty
//! permalinks: get_permalink, get_page_link, get_attachment_link,
//! get_term_link, author, date, feed and search links, get_rest_url.
use crate::links::home_url;
use crate::{FeedContext, FeedError, unsupported};
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;
use wprs_query::rewrite::Rewrite;
use wprs_query::wp_query::{post_field, post_id};

fn text(b: &[u8]) -> Value {
    Value::String(b.to_vec())
}
fn s(row: &Row, name: &str) -> Vec<u8> {
    post_field(row, name).unwrap_or_default().to_vec()
}
fn int_of(b: &[u8]) -> i64 {
    Value::String(b.to_vec()).to_int()
}
fn string_of(value: Value) -> Result<Vec<u8>, FeedError> {
    match value {
        Value::String(s) => Ok(s),
        Value::Bool(false) | Value::Null => Ok(Vec::new()),
        _ => unsupported("link filter result"),
    }
}
fn filter<C: FeedContext>(
    ctx: &mut C,
    name: &str,
    url: Vec<u8>,
    args: &[Value],
) -> Result<Vec<u8>, FeedError> {
    if ctx.hooks().observes_filter(name) {
        string_of(apply_filters(ctx, name, Value::String(url), args))
    } else {
        ctx.hooks().record_unobserved_filter(name);
        Ok(url)
    }
}
fn filter_lazy<C: FeedContext, const N: usize>(
    ctx: &mut C,
    name: &str,
    url: Vec<u8>,
    make_args: impl FnOnce() -> [Value; N],
) -> Result<Vec<u8>, FeedError> {
    if ctx.hooks().observes_filter(name) {
        let args = make_args();
        string_of(apply_filters(ctx, name, Value::String(url), &args))
    } else {
        ctx.hooks().record_unobserved_filter(name);
        Ok(url)
    }
}
fn option_bytes<C: FeedContext>(ctx: &mut C, name: &str) -> Result<Vec<u8>, FeedError> {
    Ok(match wprs_options::get(ctx, name, None)? {
        Value::String(s) => s,
        Value::Int(n) => n.to_string().into_bytes(),
        Value::Bool(true) => b"1".to_vec(),
        _ => Vec::new(),
    })
}
fn q<C: FeedContext>(ctx: &mut C, sql: &str) -> Result<Vec<Row>, FeedError> {
    wprs_query::QueryContext::query_rows(ctx, sql).map_err(|_| FeedError::Database)
}
fn prefix<C: FeedContext>(ctx: &C) -> String {
    wprs_query::QueryContext::table_prefix(ctx)
}
fn quote(bytes: &[u8]) -> Result<String, FeedError> {
    let esc = wprs_db::esc_sql(bytes);
    Ok(format!(
        "'{}'",
        String::from_utf8(esc).map_err(|_| FeedError::Database)?
    ))
}

pub fn rewrite<C: FeedContext>(ctx: &mut C) -> Result<std::sync::Arc<Rewrite>, FeedError> {
    Rewrite::load(ctx).map_err(|e| FeedError::Unsupported(e.to_string()))
}

pub fn trailingslashit(mut url: Vec<u8>) -> Vec<u8> {
    while matches!(url.last(), Some(b'/' | b'\\')) {
        url.pop();
    }
    url.push(b'/');
    url
}
pub fn untrailingslashit(mut url: Vec<u8>) -> Vec<u8> {
    while matches!(url.last(), Some(b'/' | b'\\')) {
        url.pop();
    }
    url
}

/// link-template.php::user_trailingslashit.
pub fn user_trailingslashit<C: FeedContext>(
    ctx: &mut C,
    url: Vec<u8>,
    kind: &str,
) -> Result<Vec<u8>, FeedError> {
    let rw = rewrite(ctx)?;
    user_trailingslashit_with(ctx, rw.use_trailing_slashes, url, kind)
}

fn user_trailingslashit_with<C: FeedContext>(
    ctx: &mut C,
    use_trailing_slashes: bool,
    url: Vec<u8>,
    kind: &str,
) -> Result<Vec<u8>, FeedError> {
    let url = if use_trailing_slashes {
        trailingslashit(url)
    } else {
        untrailingslashit(url)
    };
    filter_lazy(ctx, "user_trailingslashit", url, || [text(kind.as_bytes())])
}

fn home<C: FeedContext>(ctx: &mut C, path: &[u8]) -> Result<Vec<u8>, FeedError> {
    home_url(ctx, path, Value::Null)
}

pub fn post_row<C: FeedContext>(ctx: &mut C, id: i64) -> Result<Option<Row>, FeedError> {
    wprs_query::cache::get_post(ctx, id).map_err(|_| FeedError::Database)
}

/// wp_force_plain_post_permalink for anonymous requests.
/// post.php::get_post_status: attachments with the inherit status take
/// their parent's status (or publish), other attachments publish unless
/// private, trashed or auto-drafts.
pub fn get_post_status<C: FeedContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, FeedError> {
    get_post_status_depth(ctx, post, 0)
}

fn get_post_status_depth<C: FeedContext>(
    ctx: &mut C,
    post: &Row,
    depth: usize,
) -> Result<Vec<u8>, FeedError> {
    if depth > 64 {
        return unsupported("cyclic attachment parents in get_post_status");
    }
    let kind = s(post, "post_type");
    let mut status = s(post, "post_status");
    if kind == b"attachment" && status == b"inherit" {
        let parent = int_of(&s(post, "post_parent"));
        let parent_post = if parent == 0 {
            None
        } else {
            post_row(ctx, parent)?
        };
        status = match parent_post {
            None => b"publish".to_vec(),
            Some(_) if post_id(post) == parent => b"publish".to_vec(),
            Some(parent_post) => {
                let parent_status = get_post_status_depth(ctx, &parent_post, depth + 1)?;
                if parent_status == b"trash" {
                    let stored = wprs_query::cache::get_meta_single(
                        ctx,
                        wprs_query::cache::MetaGroup::Post,
                        parent,
                        b"_wp_trash_meta_status",
                    )
                    .map_err(|_| FeedError::Database)?;
                    let value = match stored {
                        Some(stored) => wprs_php::storage::decode_stored(&stored),
                        None => Value::String(Vec::new()),
                    };
                    match value {
                        v if !v.to_bool() => b"publish".to_vec(),
                        Value::String(st) => st,
                        _ => return unsupported("non-string trash status meta"),
                    }
                } else {
                    parent_status
                }
            }
        };
    } else if kind == b"attachment"
        && !matches!(status.as_slice(), b"private" | b"trash" | b"auto-draft")
    {
        status = b"publish".to_vec();
    }
    if !ctx.hooks().observes_filter("get_post_status") {
        ctx.hooks().record_unobserved_filter("get_post_status");
        return Ok(status);
    }
    match apply_filters(
        ctx,
        "get_post_status",
        Value::String(status),
        &[crate::content::post_value(post)],
    ) {
        Value::String(st) => Ok(st),
        _ => unsupported("non-string get_post_status result"),
    }
}

pub fn force_plain<C: FeedContext>(ctx: &mut C, post: &Row) -> Result<bool, FeedError> {
    // wp_force_plain_post_permalink reads get_post_status().
    let status = get_post_status(ctx, post)?;
    let Some(st) = wprs_model::registry::post_status(&status) else {
        return Ok(true);
    };
    if wprs_model::registry::post_type(&s(post, "post_type")).is_none() {
        return Ok(true);
    }
    if st.public {
        return Ok(false);
    }
    if st.private && wprs_query::QueryContext::current_user_id(ctx) != 0 {
        return Ok(!ctx.query_can("read_post", &[Value::Int(post_id(post))])?);
    }
    Ok(true)
}

/// get_page_uri: ancestors' slugs, then the page's own.
pub fn get_page_uri<C: FeedContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, FeedError> {
    let mut uri = s(post, "post_name");
    let mut parent = int_of(&s(post, "post_parent"));
    let id = post_id(post);
    let mut seen = vec![id];
    while parent != 0 && !seen.contains(&parent) {
        seen.push(parent);
        let Some(row) = post_row(ctx, parent)? else {
            break;
        };
        let name = s(&row, "post_name");
        if !name.is_empty() {
            uri = [name.as_slice(), b"/", &uri].concat();
        }
        parent = int_of(&s(&row, "post_parent"));
    }
    filter_lazy(ctx, "get_page_uri", uri, || {
        [crate::content::post_value(post)]
    })
}

pub fn get_permalink<C: FeedContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, FeedError> {
    get_permalink_leavename(ctx, post, false)
}

pub fn get_permalink_leavename<C: FeedContext>(
    ctx: &mut C,
    post: &Row,
    leavename: bool,
) -> Result<Vec<u8>, FeedError> {
    match s(post, "post_type").as_slice() {
        b"page" => get_page_link_leavename(ctx, post, leavename),
        b"attachment" => get_attachment_link(ctx, post),
        // Every other type takes the post branch: the registry holds only
        // built-in types, so get_post_types( [ '_builtin' => false ] ) is empty.
        _ => get_post_link_leavename(ctx, post, leavename),
    }
}

fn get_post_link_leavename<C: FeedContext>(
    ctx: &mut C,
    post: &Row,
    leavename: bool,
) -> Result<Vec<u8>, FeedError> {
    let id = post_id(post);
    let structure = option_bytes(ctx, "permalink_structure")?;
    let structure = filter_lazy(ctx, "pre_post_link", structure, || {
        [crate::content::post_value(post), Value::Bool(leavename)]
    })?;
    let link = if !structure.is_empty() && !force_plain(ctx, post)? {
        let tpl = String::from_utf8_lossy(&structure).into_owned();
        let mut category = Vec::new();
        if tpl.contains("%category%") {
            category = post_category_slug(ctx, id, post)?;
        }
        let mut author = Vec::new();
        if tpl.contains("%author%") {
            let author_id = int_of(&s(post, "post_author"));
            author = wprs_query::cache::get_user_field(ctx, author_id, "user_nicename")
                .map_err(|_| FeedError::Database)?
                .unwrap_or_default();
        }
        let date = s(post, "post_date");
        let date = String::from_utf8_lossy(&date).into_owned();
        let parts: Vec<&str> = date.split(['-', ':', ' ']).collect();
        let get = |i: usize| parts.get(i).copied().unwrap_or("");
        let name = String::from_utf8_lossy(&s(post, "post_name")).into_owned();
        let mut out = tpl;
        for (code, value) in [
            ("%year%", get(0).to_string()),
            ("%monthnum%", get(1).to_string()),
            ("%day%", get(2).to_string()),
            ("%hour%", get(3).to_string()),
            ("%minute%", get(4).to_string()),
            ("%second%", get(5).to_string()),
            (
                "%postname%",
                if leavename {
                    "%postname%".to_string()
                } else {
                    name.clone()
                },
            ),
            ("%post_id%", id.to_string()),
            (
                "%category%",
                String::from_utf8_lossy(&category).into_owned(),
            ),
            ("%author%", String::from_utf8_lossy(&author).into_owned()),
            (
                "%pagename%",
                if leavename {
                    "%pagename%".to_string()
                } else {
                    name
                },
            ),
        ] {
            out = out.replace(code, &value);
        }
        let link = home(ctx, out.as_bytes())?;
        user_trailingslashit(ctx, link, "single")?
    } else {
        home(ctx, format!("?p={id}").as_bytes())?
    };
    filter_lazy(ctx, "post_link", link, || {
        [crate::content::post_value(post), Value::Bool(leavename)]
    })
}

/// The `%category%` replacement: lowest-ID category (with ancestors), else the default.
fn post_category_slug<C: FeedContext>(
    ctx: &mut C,
    id: i64,
    post: &Row,
) -> Result<Vec<u8>, FeedError> {
    let p = prefix(ctx);
    let rows = q(
        ctx,
        &format!(
            "SELECT t.term_id, t.name, t.slug, tt.parent, tt.taxonomy FROM {p}terms t INNER JOIN {p}term_taxonomy tt ON t.term_id = tt.term_id INNER JOIN {p}term_relationships tr ON tt.term_taxonomy_id = tr.term_taxonomy_id WHERE tr.object_id = {id} AND tt.taxonomy = 'category' ORDER BY t.term_id ASC"
        ),
    )?;
    if let Some(first) = rows.first() {
        let (mut slug, parent) = if ctx.hooks().has("post_link_category", None, None).to_bool() {
            let row_to_val = |r: &Row| {
                let mut a = wprs_php::PhpArray::new();
                a.insert(
                    wprs_php::Key::from_bytes(b"term_id".to_vec()),
                    Value::Int(int_of(&s(r, "term_id"))),
                );
                a.insert(
                    wprs_php::Key::from_bytes(b"name".to_vec()),
                    Value::String(s(r, "name")),
                );
                a.insert(
                    wprs_php::Key::from_bytes(b"slug".to_vec()),
                    Value::String(s(r, "slug")),
                );
                a.insert(
                    wprs_php::Key::from_bytes(b"parent".to_vec()),
                    Value::Int(int_of(&s(r, "parent"))),
                );
                a.insert(
                    wprs_php::Key::from_bytes(b"taxonomy".to_vec()),
                    Value::String(s(r, "taxonomy")),
                );
                Value::Array(a)
            };
            let mut cats = wprs_php::PhpArray::new();
            for (i, r) in rows.iter().enumerate() {
                cats.insert(wprs_php::Key::Int(i as i64), row_to_val(r));
            }
            let first_val = row_to_val(first);
            let post_val = crate::content::post_value(post);
            let chosen = wprs_hooks::apply_filters(
                ctx,
                "post_link_category",
                first_val,
                &[Value::Array(cats), post_val],
            );
            if let Value::Array(arr) = chosen {
                let chosen_id = arr
                    .get(&wprs_php::Key::from_bytes(b"term_id".to_vec()))
                    .map(Value::to_int)
                    .unwrap_or(0);
                if let Some(row) = rows.iter().find(|r| int_of(&s(r, "term_id")) == chosen_id) {
                    (s(row, "slug"), int_of(&s(row, "parent")))
                } else if chosen_id > 0
                    && let Some(row) = term_row(ctx, chosen_id, "category")?
                {
                    (s(&row, "slug"), int_of(&s(&row, "parent")))
                } else {
                    let sl = arr
                        .get(&wprs_php::Key::from_bytes(b"slug".to_vec()))
                        .map(Value::to_string_bytes)
                        .unwrap_or_default();
                    let pr = arr
                        .get(&wprs_php::Key::from_bytes(b"parent".to_vec()))
                        .map(Value::to_int)
                        .unwrap_or(0);
                    (sl, pr)
                }
            } else {
                let chosen_id = chosen.to_int();
                if chosen_id > 0
                    && let Some(row) = term_row(ctx, chosen_id, "category")?
                {
                    (s(&row, "slug"), int_of(&s(&row, "parent")))
                } else {
                    (Vec::new(), 0)
                }
            }
        } else {
            (s(first, "slug"), int_of(&s(first, "parent")))
        };
        if parent != 0 {
            slug = [category_parents(ctx, parent)?.as_slice(), &slug].concat();
        }
        if !slug.is_empty() {
            return Ok(slug);
        }
    }
    let default = int_of(&option_bytes(ctx, "default_category")?);
    let rows = q(
        ctx,
        &format!(
            "SELECT t.slug FROM {p}terms t INNER JOIN {p}term_taxonomy tt ON t.term_id = tt.term_id WHERE t.term_id = {default} AND tt.taxonomy = 'category'"
        ),
    )?;
    Ok(rows.first().map(|r| s(r, "slug")).unwrap_or_default())
}

/// get_category_parents($id, false, '/', true): "grand/parent/".
fn category_parents<C: FeedContext>(ctx: &mut C, id: i64) -> Result<Vec<u8>, FeedError> {
    let p = prefix(ctx);
    let mut chain: Vec<Vec<u8>> = Vec::new();
    let mut next = id;
    let mut seen = Vec::new();
    while next != 0 && !seen.contains(&next) {
        seen.push(next);
        let rows = q(
            ctx,
            &format!(
                "SELECT t.slug, tt.parent FROM {p}terms t INNER JOIN {p}term_taxonomy tt ON t.term_id = tt.term_id WHERE t.term_id = {next} AND tt.taxonomy = 'category'"
            ),
        )?;
        let Some(row) = rows.first() else { break };
        chain.push(s(row, "slug"));
        next = int_of(&s(row, "parent"));
    }
    let mut out = Vec::new();
    for slug in chain.iter().rev() {
        out.extend_from_slice(slug);
        out.push(b'/');
    }
    Ok(out)
}

pub fn get_page_link<C: FeedContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, FeedError> {
    get_page_link_leavename(ctx, post, false)
}

fn get_page_link_leavename<C: FeedContext>(
    ctx: &mut C,
    post: &Row,
    leavename: bool,
) -> Result<Vec<u8>, FeedError> {
    let id = post_id(post);
    let link = if option_bytes(ctx, "show_on_front")? == b"page"
        && int_of(&option_bytes(ctx, "page_on_front")?) == id
    {
        home(ctx, b"/")?
    } else {
        _get_page_link_leavename(ctx, post, leavename)?
    };
    filter(
        ctx,
        "page_link",
        link,
        &[Value::Int(id), Value::Bool(leavename)],
    )
}

pub fn _get_page_link<C: FeedContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, FeedError> {
    _get_page_link_leavename(ctx, post, false)
}

fn _get_page_link_leavename<C: FeedContext>(
    ctx: &mut C,
    post: &Row,
    leavename: bool,
) -> Result<Vec<u8>, FeedError> {
    let id = post_id(post);
    let force_plain = force_plain(ctx, post)?;
    let rw = rewrite(ctx)?;
    let link = match rw.page_permastruct() {
        Some(struct_) if !force_plain => {
            let link = if leavename {
                struct_.to_string()
            } else {
                let uri = get_page_uri(ctx, post)?;
                struct_.replace("%pagename%", &String::from_utf8_lossy(&uri))
            };
            let link = home(ctx, link.as_bytes())?;
            user_trailingslashit_with(ctx, rw.use_trailing_slashes, link, "page")?
        }
        _ => home(ctx, format!("?page_id={id}").as_bytes())?,
    };
    filter(ctx, "_get_page_link", link, &[Value::Int(id)])
}

pub fn get_attachment_link<C: FeedContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, FeedError> {
    let id = post_id(post);
    let force_plain = force_plain(ctx, post)?;
    let rw = rewrite(ctx)?;
    let parent_id = int_of(&s(post, "post_parent"));
    let parent = if parent_id != 0 {
        post_row(ctx, parent_id)?
    } else {
        None
    };
    let mut parent_valid = true;
    if parent_id != 0 {
        let viewable = parent.as_ref().is_some_and(|p| {
            wprs_model::registry::post_type(&s(p, "post_type"))
                .is_some_and(wprs_model::registry::is_post_type_viewable)
        });
        if parent_id == id || !viewable {
            parent_valid = false;
        }
    }
    let mut link: Option<Vec<u8>> = None;
    if force_plain || !parent_valid {
    } else if rw.using_permalinks()
        && let Some(parent) = &parent
    {
        let parentlink = if s(parent, "post_type") == b"page" {
            _get_page_link(ctx, parent)?
        } else {
            get_permalink(ctx, parent)?
        };
        let name = s(post, "post_name");
        let numeric = !name.is_empty() && name.iter().all(u8::is_ascii_digit);
        let name = if numeric || rw.permalink_structure.contains("%category%") {
            [b"attachment/".as_slice(), &name].concat()
        } else {
            name
        };
        if !parentlink.contains(&b'?') {
            let joined = [trailingslashit(parentlink).as_slice(), b"%postname%"].concat();
            let l = user_trailingslashit(ctx, joined, "")?;
            let replaced =
                String::from_utf8_lossy(&l).replace("%postname%", &String::from_utf8_lossy(&name));
            link = Some(replaced.into_bytes());
        }
    } else if rw.using_permalinks() {
        let l = user_trailingslashit(ctx, s(post, "post_name"), "")?;
        link = Some(home(ctx, &l)?);
    }
    let link = match link {
        Some(l) if !l.is_empty() => l,
        _ => home(ctx, format!("/?attachment_id={id}").as_bytes())?,
    };
    filter(ctx, "attachment_link", link, &[Value::Int(id)])
}

pub fn get_year_link<C: FeedContext>(ctx: &mut C, year: &str) -> Result<Vec<u8>, FeedError> {
    let rw = rewrite(ctx)?;
    let link = match rw.year_permastruct() {
        Some(s_) => {
            let l = s_.replace("%year%", year);
            let l = user_trailingslashit(ctx, l.into_bytes(), "year")?;
            home(ctx, &l)?
        }
        None => home(ctx, format!("?m={year}").as_bytes())?,
    };
    filter(ctx, "year_link", link, &[text(year.as_bytes())])
}

pub fn get_month_link<C: FeedContext>(
    ctx: &mut C,
    year: &str,
    month: i64,
) -> Result<Vec<u8>, FeedError> {
    let rw = rewrite(ctx)?;
    let link = match rw.month_permastruct() {
        Some(s_) => {
            let l = s_
                .replace("%year%", year)
                .replace("%monthnum%", &format!("{month:02}"));
            let l = user_trailingslashit(ctx, l.into_bytes(), "month")?;
            home(ctx, &l)?
        }
        None => home(ctx, format!("?m={year}{month:02}").as_bytes())?,
    };
    filter(
        ctx,
        "month_link",
        link,
        &[text(year.as_bytes()), Value::Int(month)],
    )
}

pub fn get_day_link<C: FeedContext>(
    ctx: &mut C,
    year: &str,
    month: i64,
    day: i64,
) -> Result<Vec<u8>, FeedError> {
    let rw = rewrite(ctx)?;
    let link = match rw.date_permastruct() {
        Some(s_) => {
            let l = s_
                .replace("%year%", year)
                .replace("%monthnum%", &format!("{month:02}"))
                .replace("%day%", &format!("{day:02}"));
            let l = user_trailingslashit(ctx, l.into_bytes(), "day")?;
            home(ctx, &l)?
        }
        None => home(ctx, format!("?m={year}{month:02}{day:02}").as_bytes())?,
    };
    filter(
        ctx,
        "day_link",
        link,
        &[text(year.as_bytes()), Value::Int(month), Value::Int(day)],
    )
}

/// get_term (raw filter) joined with its taxonomy row.
pub fn term_row<C: FeedContext>(
    ctx: &mut C,
    term_id: i64,
    taxonomy: &str,
) -> Result<Option<Row>, FeedError> {
    let p = prefix(ctx);
    let tax = if taxonomy.is_empty() {
        String::new()
    } else {
        format!(" AND tt.taxonomy = {}", quote(taxonomy.as_bytes())?)
    };
    Ok(q(
        ctx,
        &format!("SELECT t.*, tt.term_taxonomy_id, tt.taxonomy, tt.description, tt.parent, tt.count FROM {p}terms t INNER JOIN {p}term_taxonomy tt ON t.term_id = tt.term_id WHERE t.term_id = {term_id}{tax} LIMIT 1"),
    )?
    .into_iter()
    .next())
}

fn term_object(row: &Row) -> Value {
    let mut fields = PhpArray::new();
    for name in [
        "term_id",
        "name",
        "slug",
        "term_group",
        "term_taxonomy_id",
        "taxonomy",
        "description",
        "parent",
        "count",
    ] {
        let raw = s(row, name);
        let value = match name {
            "term_id" | "term_group" | "term_taxonomy_id" | "parent" | "count" => {
                Value::Int(int_of(&raw))
            }
            _ => Value::String(raw),
        };
        fields.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
    }
    fields.insert(Key::from_bytes(b"filter".to_vec()), text(b"raw"));
    Value::Object {
        class: "WP_Term".into(),
        properties: fields,
    }
}

/// get_term_link for a term row.
pub fn get_term_link<C: FeedContext>(ctx: &mut C, term: &Row) -> Result<Vec<u8>, FeedError> {
    let rw = rewrite(ctx)?;
    let taxonomy = String::from_utf8_lossy(&s(term, "taxonomy")).into_owned();
    let term_id = int_of(&s(term, "term_id"));
    let termval = term_object(term);
    let structure = rw.extra_permastruct(&taxonomy).map(str::to_string);
    let structure = match apply_filters(
        ctx,
        "pre_term_link",
        structure.map_or(Value::Bool(false), |s| text(s.as_bytes())),
        std::slice::from_ref(&termval),
    ) {
        Value::String(s) if !s.is_empty() && s != b"0" => {
            Some(String::from_utf8_lossy(&s).into_owned())
        }
        _ => None,
    };
    let slug = String::from_utf8_lossy(&s(term, "slug")).into_owned();
    let tax = wprs_model::registry::taxonomy(taxonomy.as_bytes());
    let link = match structure {
        None => {
            let path = if taxonomy == "category" {
                format!("?cat={term_id}")
            } else if let Some(var) = tax.and_then(|t| t.query_var) {
                format!("?{var}={slug}")
            } else {
                format!("?taxonomy={taxonomy}&term={slug}")
            };
            home(ctx, path.as_bytes())?
        }
        Some(structure) => {
            let value = if tax.is_some_and(|t| t.rewrite_hierarchical && rw.using_permalinks()) {
                let mut slugs: Vec<String> = Vec::new();
                let p = prefix(ctx);
                let mut parent = int_of(&s(term, "parent"));
                let mut seen = vec![term_id];
                while parent != 0 && !seen.contains(&parent) {
                    seen.push(parent);
                    let rows = q(
                        ctx,
                        &format!(
                            "SELECT t.slug, tt.parent FROM {p}terms t INNER JOIN {p}term_taxonomy tt ON t.term_id = tt.term_id WHERE t.term_id = {parent} AND tt.taxonomy = {}",
                            quote(taxonomy.as_bytes())?
                        ),
                    )?;
                    let Some(r) = rows.first() else { break };
                    slugs.push(String::from_utf8_lossy(&s(r, "slug")).into_owned());
                    parent = int_of(&s(r, "parent"));
                }
                slugs.reverse();
                slugs.push(slug.clone());
                slugs.join("/")
            } else {
                slug.clone()
            };
            let l = structure.replace(&format!("%{taxonomy}%"), &value);
            let l = user_trailingslashit(ctx, l.into_bytes(), "category")?;
            home(ctx, &l)?
        }
    };
    let link = if taxonomy == "post_tag" {
        filter(ctx, "tag_link", link, &[Value::Int(term_id)])?
    } else if taxonomy == "category" {
        filter(ctx, "category_link", link, &[Value::Int(term_id)])?
    } else {
        link
    };
    // post-formats.php::_post_format_link, the core `term_link` default.
    let link = if taxonomy == "post_format" {
        let short = slug.replace("post-format-", "");
        if rw.extra_permastruct(&taxonomy).is_some() {
            String::from_utf8_lossy(&link)
                .replace(&format!("/{slug}"), &format!("/{short}"))
                .into_bytes()
        } else {
            // remove_query_arg( 'post_format' ), then add_query_arg.
            let link = wprs_formatting::query_arg::add_query_arg(
                ctx,
                &[(b"post_format".to_vec(), Value::Bool(false))],
                &link,
            )
            .map_err(|error| FeedError::Unsupported(error.to_string()))?;
            wprs_formatting::query_arg::add_query_arg(
                ctx,
                &[(b"post_format".to_vec(), text(short.as_bytes()))],
                &link,
            )
            .map_err(|error| FeedError::Unsupported(error.to_string()))?
        }
    } else {
        link
    };
    filter(
        ctx,
        "term_link",
        link,
        &[termval, text(taxonomy.as_bytes())],
    )
}

pub fn get_author_posts_url<C: FeedContext>(
    ctx: &mut C,
    author_id: i64,
    nicename: &[u8],
) -> Result<Vec<u8>, FeedError> {
    let rw = rewrite(ctx)?;
    let mut nicename = nicename.to_vec();
    let link = match rw.author_permastruct() {
        None => {
            let mut file = home(ctx, b"/")?;
            file.extend_from_slice(format!("?author={author_id}").as_bytes());
            file
        }
        Some(structure) => {
            if nicename.is_empty() {
                nicename = wprs_query::cache::get_user_field(ctx, author_id, "user_nicename")
                    .map_err(|_| FeedError::Database)?
                    .unwrap_or_default();
            }
            let l = structure.replace("%author%", &String::from_utf8_lossy(&nicename));
            let l = user_trailingslashit(ctx, l.into_bytes(), "")?;
            home(ctx, &l)?
        }
    };
    filter(
        ctx,
        "author_link",
        link,
        &[Value::Int(author_id), text(&nicename)],
    )
}

const DEFAULT_FEED: &str = "rss2";

/// get_feed_link (`feed` is as passed, '' for the default).
pub fn get_feed_link<C: FeedContext>(ctx: &mut C, feed: &str) -> Result<Vec<u8>, FeedError> {
    let rw = rewrite(ctx)?;
    let mut feed = feed.to_string();
    let output = match (rw.feed_permastruct(), ()) {
        (Some(mut permalink), ()) => {
            if feed.contains("comments_") {
                feed = feed.replace("comments_", "");
                permalink = rw.comment_feed_permastruct().unwrap_or_default();
            }
            if feed == DEFAULT_FEED {
                feed.clear();
            }
            let permalink = permalink.replace("%feed%", &feed);
            let permalink = format!("/{permalink}");
            let mut collapsed = String::new();
            for c in permalink.chars() {
                if !(c == '/' && collapsed.ends_with('/')) {
                    collapsed.push(c);
                }
            }
            let l = user_trailingslashit(ctx, collapsed.into_bytes(), "feed")?;
            home(ctx, &l)?
        }
        (None, ()) => {
            if feed.is_empty() {
                feed = DEFAULT_FEED.to_string();
            }
            if feed.contains("comments_") {
                feed = feed.replace("comments_", "comments-");
            }
            home(ctx, format!("?feed={feed}").as_bytes())?
        }
    };
    filter(ctx, "feed_link", output, &[text(feed.as_bytes())])
}

pub fn get_search_link<C: FeedContext>(ctx: &mut C, search: &[u8]) -> Result<Vec<u8>, FeedError> {
    let rw = rewrite(ctx)?;
    let encoded = wprs_formatting::query_arg::urlencode(search);
    let (link, filter_search) = match rw.search_permastruct() {
        None => {
            let mut path = b"?s=".to_vec();
            path.extend_from_slice(&encoded);
            (home(ctx, &path)?, search.to_vec())
        }
        Some(structure) => {
            let enc = String::from_utf8_lossy(&encoded).replace("%2F", "/");
            let l = structure.replace("%search%", &enc);
            let l = user_trailingslashit(ctx, l.into_bytes(), "search")?;
            (home(ctx, &l)?, enc.into_bytes())
        }
    };
    // The filter receives the term as the pinned code leaves it: raw for the
    // plain `?s=` form, URL-encoded (with `/` restored) for the pretty form.
    filter(ctx, "search_link", link, &[text(&filter_search)])
}

pub fn get_search_feed_link<C: FeedContext>(
    ctx: &mut C,
    search: &[u8],
) -> Result<Vec<u8>, FeedError> {
    get_search_feed_link_for(ctx, search, DEFAULT_FEED)
}

/// get_search_feed_link( $search_query, $feed ) for a non-empty `feed`.
pub fn get_search_feed_link_for<C: FeedContext>(
    ctx: &mut C,
    search: &[u8],
    feed: &str,
) -> Result<Vec<u8>, FeedError> {
    let rw = rewrite(ctx)?;
    let link = get_search_link(ctx, search)?;
    let link = if rw.search_permastruct().is_none() {
        wprs_formatting::query_arg::add_query_arg(
            ctx,
            &[(b"feed".to_vec(), text(feed.as_bytes()))],
            &link,
        )
        .map_err(|error| FeedError::Unsupported(error.to_string()))?
    } else {
        let mut l = trailingslashit(link);
        l.extend_from_slice(format!("feed/{feed}/").as_bytes());
        l
    };
    filter(
        ctx,
        "search_feed_link",
        link,
        &[text(feed.as_bytes()), text(b"posts")],
    )
}

pub fn get_author_feed_link<C: FeedContext>(
    ctx: &mut C,
    author_id: i64,
) -> Result<Vec<u8>, FeedError> {
    let rw = rewrite(ctx)?;
    let link = if !rw.using_permalinks() {
        home(
            ctx,
            format!("?feed={DEFAULT_FEED}&amp;author={author_id}").as_bytes(),
        )?
    } else {
        let link = get_author_posts_url(ctx, author_id, b"")?;
        let tail = user_trailingslashit(ctx, b"feed".to_vec(), "feed")?;
        [trailingslashit(link).as_slice(), &tail].concat()
    };
    filter(
        ctx,
        "author_feed_link",
        link,
        &[text(DEFAULT_FEED.as_bytes())],
    )
}

pub fn get_term_feed_link<C: FeedContext>(ctx: &mut C, term: &Row) -> Result<Vec<u8>, FeedError> {
    let rw = rewrite(ctx)?;
    let taxonomy = String::from_utf8_lossy(&s(term, "taxonomy")).into_owned();
    let term_id = int_of(&s(term, "term_id"));
    let slug = String::from_utf8_lossy(&s(term, "slug")).into_owned();
    let link = if !rw.using_permalinks() {
        let path = if taxonomy == "category" {
            format!("?feed={DEFAULT_FEED}&amp;cat={term_id}")
        } else if taxonomy == "post_tag" {
            format!("?feed={DEFAULT_FEED}&amp;tag={slug}")
        } else if let Some(registered) = wprs_model::registry::taxonomy(taxonomy.as_bytes()) {
            // A taxonomy registered with query_var => false interpolates as ''.
            let var = registered.query_var.unwrap_or_default();
            format!("?feed={DEFAULT_FEED}&amp;{var}={slug}")
        } else {
            return unsupported("feed links for unregistered taxonomies");
        };
        home(ctx, path.as_bytes())?
    } else {
        let link = get_term_link(ctx, term)?;
        let tail = user_trailingslashit(ctx, b"feed".to_vec(), "feed")?;
        [trailingslashit(link).as_slice(), &tail].concat()
    };
    let feed = text(DEFAULT_FEED.as_bytes());
    if taxonomy == "category" {
        filter(ctx, "category_feed_link", link, &[feed])
    } else if taxonomy == "post_tag" {
        filter(ctx, "tag_feed_link", link, &[feed])
    } else {
        filter(
            ctx,
            "taxonomy_feed_link",
            link,
            &[feed, text(taxonomy.as_bytes())],
        )
    }
}

pub fn get_post_comments_feed_link<C: FeedContext>(
    ctx: &mut C,
    post: &Row,
) -> Result<Vec<u8>, FeedError> {
    get_post_comments_feed_link_for(ctx, post, DEFAULT_FEED)
}

/// get_post_comments_feed_link( $post_id, $feed ) for a non-empty `feed`.
pub fn get_post_comments_feed_link_for<C: FeedContext>(
    ctx: &mut C,
    post: &Row,
    feed: &str,
) -> Result<Vec<u8>, FeedError> {
    if ctx.hooks().has("default_feed", None, None).to_bool() {
        return unsupported("default_feed callbacks");
    }
    let id = post_id(post);
    let rw = rewrite(ctx)?;
    let unattached = s(post, "post_type") == b"attachment" && int_of(&s(post, "post_parent")) == 0;
    let url = if rw.using_permalinks() {
        let url = if option_bytes(ctx, "show_on_front")? == b"page"
            && int_of(&option_bytes(ctx, "page_on_front")?) == id
        {
            _get_page_link(ctx, post)?
        } else {
            get_permalink(ctx, post)?
        };
        if unattached {
            let mut url = home(ctx, b"/feed/")?;
            if feed != DEFAULT_FEED {
                url.extend_from_slice(feed.as_bytes());
                url.push(b'/');
            }
            url.extend_from_slice(format!("?attachment_id={id}").as_bytes());
            return filter(ctx, "post_comments_feed_link", url, &[]);
        }
        let mut url = [trailingslashit(url).as_slice(), b"feed"].concat();
        if feed != DEFAULT_FEED {
            url.push(b'/');
            url.extend_from_slice(feed.as_bytes());
        }
        user_trailingslashit(ctx, url, "single_feed")?
    } else {
        let var = if unattached {
            "attachment_id"
        } else if s(post, "post_type") == b"page" {
            "page_id"
        } else {
            "p"
        };
        home(ctx, format!("/?feed={feed}&{var}={id}").as_bytes())?
    };
    filter(ctx, "post_comments_feed_link", url, &[])
}

/// get_rest_url() with the default path, scheme `rest`.
pub fn rest_url<C: FeedContext>(ctx: &mut C, path: &str) -> Result<Vec<u8>, FeedError> {
    let rw = rewrite(ctx)?;
    let path = if path.is_empty() { "/" } else { path };
    let path = format!("/{}", path.trim_start_matches('/'));
    let url = if rw.using_permalinks() {
        let base = if rw.using_index_permalinks() {
            format!("{}/wp-json", rw.index)
        } else {
            "wp-json".to_string()
        };
        let mut u = crate::links::home_url(ctx, base.as_bytes(), text(b"rest"))?;
        u.extend_from_slice(path.as_bytes());
        u
    } else {
        let mut u = trailingslashit(crate::links::home_url(ctx, b"", text(b"rest"))?);
        if !u.ends_with(b"index.php") {
            u.extend_from_slice(b"index.php");
        }
        u.extend_from_slice(b"?rest_route=");
        u.extend_from_slice(path.as_bytes());
        u
    };
    filter(
        ctx,
        "rest_url",
        url,
        &[text(path.as_bytes()), Value::Null, text(b"rest")],
    )
}

/// get_search_comments_feed_link( $search_query, $feed ) for a non-empty `feed`.
pub fn get_search_comments_feed_link<C: FeedContext>(
    ctx: &mut C,
    search: &[u8],
    feed: &str,
) -> Result<Vec<u8>, FeedError> {
    let rw = rewrite(ctx)?;
    let link = get_search_feed_link_for(ctx, search, feed)?;
    let (key, value) = if rw.search_permastruct().is_none() {
        (
            b"feed".to_vec(),
            text(format!("comments-{feed}").as_bytes()),
        )
    } else {
        (b"withcomments".to_vec(), Value::Int(1))
    };
    let link = wprs_formatting::query_arg::add_query_arg(ctx, &[(key, value)], &link)
        .map_err(|error| FeedError::Unsupported(error.to_string()))?;
    filter(
        ctx,
        "search_feed_link",
        link,
        &[text(feed.as_bytes()), text(b"comments")],
    )
}

/// get_category_feed_link( $cat, $feed ): false for a missing term.
pub fn get_category_feed_link<C: FeedContext>(
    ctx: &mut C,
    cat: i64,
) -> Result<Option<Vec<u8>>, FeedError> {
    match term_row(ctx, cat, "category")? {
        Some(term) => get_term_feed_link(ctx, &term).map(Some),
        None => Ok(None),
    }
}

/// get_tag_feed_link( $tag, $feed ): false for a missing term.
pub fn get_tag_feed_link<C: FeedContext>(
    ctx: &mut C,
    tag: i64,
) -> Result<Option<Vec<u8>>, FeedError> {
    match term_row(ctx, tag, "post_tag")? {
        Some(term) => get_term_feed_link(ctx, &term).map(Some),
        None => Ok(None),
    }
}

/// get_post_type_archive_link( $post_type ). The registry holds only the
/// built-in types, of which only `post` has an archive.
pub fn get_post_type_archive_link<C: FeedContext>(
    ctx: &mut C,
    post_type: &str,
) -> Result<Option<Vec<u8>>, FeedError> {
    let Some(object) = wprs_model::registry::post_type(post_type.as_bytes()) else {
        return Ok(None);
    };
    if post_type == "post" {
        let page_for_posts = option_bytes(ctx, "page_for_posts")?;
        let link = if option_bytes(ctx, "show_on_front")? == b"page"
            && Value::String(page_for_posts.clone()).to_bool()
        {
            match post_row(ctx, int_of(&page_for_posts))? {
                Some(post) => get_permalink(ctx, &post)?,
                None => return unsupported("post type archive of a missing posts page"),
            }
        } else {
            home(ctx, b"")?
        };
        return filter(
            ctx,
            "post_type_archive_link",
            link,
            &[text(post_type.as_bytes())],
        )
        .map(Some);
    }
    if !object.has_archive {
        return Ok(None);
    }
    unsupported("archives of custom post types")
}

/// get_post_type_archive_feed_link( $post_type, $feed ) for a non-empty `feed`.
pub fn get_post_type_archive_feed_link<C: FeedContext>(
    ctx: &mut C,
    post_type: &str,
    feed: &str,
) -> Result<Option<Vec<u8>>, FeedError> {
    let Some(link) = get_post_type_archive_link(ctx, post_type)? else {
        return Ok(None);
    };
    // Built-in types register no rewrite array, so the query-string form applies.
    let link = wprs_formatting::query_arg::add_query_arg(
        ctx,
        &[(b"feed".to_vec(), text(feed.as_bytes()))],
        &link,
    )
    .map_err(|error| FeedError::Unsupported(error.to_string()))?;
    filter(
        ctx,
        "post_type_archive_feed_link",
        link,
        &[text(feed.as_bytes())],
    )
    .map(Some)
}

/// get_preview_post_link( $post ) without query arguments or a preview link.
pub fn get_preview_post_link<C: FeedContext>(
    ctx: &mut C,
    post: &Row,
) -> Result<Vec<u8>, FeedError> {
    get_preview_post_link_with(ctx, post, &[], b"")
}

/// get_preview_post_link( $post, $query_args, $preview_link ) for a resolved post.
pub fn get_preview_post_link_with<C: FeedContext>(
    ctx: &mut C,
    post: &Row,
    query_args: &[(Vec<u8>, Value)],
    preview_link: &[u8],
) -> Result<Vec<u8>, FeedError> {
    let mut link = preview_link.to_vec();
    if wprs_model::post_read::post_type_viewable(ctx, &text(&s(post, "post_type"))) {
        if link.is_empty() || link == b"0" {
            let permalink = get_permalink(ctx, post)?;
            let url = wprs_formatting::protocols::trim(&permalink);
            // set_url_scheme( $url ) on the server's plain-HTTP request.
            link = if url.starts_with(b"//") {
                [b"http:".as_slice(), url].concat()
            } else {
                let scheme_end = url
                    .iter()
                    .position(|b| !(b.is_ascii_alphanumeric() || *b == b'_'))
                    .filter(|i| *i > 0 && url[*i..].starts_with(b"://"));
                match scheme_end {
                    Some(end) => [b"http".as_slice(), &url[end..]].concat(),
                    None => url.to_vec(),
                }
            };
            link = filter(ctx, "set_url_scheme", link, &[text(b"http"), Value::Null])?;
        }
        let mut args = query_args.to_vec();
        if let Some(slot) = args.iter_mut().find(|(k, _)| k.as_slice() == b"preview") {
            slot.1 = text(b"true");
        } else {
            args.push((b"preview".to_vec(), text(b"true")));
        }
        link = wprs_formatting::query_arg::add_query_arg(ctx, &args, &link)
            .map_err(|error| FeedError::Unsupported(error.to_string()))?;
    }
    filter_lazy(ctx, "preview_post_link", link, || {
        [crate::content::post_value(post)]
    })
}

fn admin(ctx: &mut impl FeedContext, path: &str) -> Result<Vec<u8>, FeedError> {
    crate::links::admin_url(ctx, path.as_bytes())
}

fn current_user<C: FeedContext>(ctx: &C) -> i64 {
    wprs_query::QueryContext::current_user_id(ctx) as i64
}

/// get_dashboard_url( $user_id, $path ) on a single site.
pub fn get_dashboard_url<C: FeedContext>(
    ctx: &mut C,
    user_id: i64,
    path: &str,
) -> Result<Vec<u8>, FeedError> {
    let user_id = if user_id != 0 {
        user_id
    } else {
        current_user(ctx)
    };
    let url = admin(ctx, path)?;
    filter(
        ctx,
        "user_dashboard_url",
        url,
        &[Value::Int(user_id), text(path.as_bytes()), text(b"admin")],
    )
}

/// get_edit_profile_url( $user_id ) outside the network and user admins.
pub fn get_edit_profile_url<C: FeedContext>(
    ctx: &mut C,
    user_id: i64,
) -> Result<Vec<u8>, FeedError> {
    let user_id = if user_id != 0 {
        user_id
    } else {
        current_user(ctx)
    };
    let url = get_dashboard_url(ctx, user_id, "profile.php")?;
    filter(
        ctx,
        "edit_profile_url",
        url,
        &[Value::Int(user_id), text(b"admin")],
    )
}

/// get_edit_user_link( $user_id ): the empty string when not permitted.
pub fn get_edit_user_link<C: FeedContext>(ctx: &mut C, user_id: i64) -> Result<Vec<u8>, FeedError> {
    let user_id = if user_id != 0 {
        user_id
    } else {
        current_user(ctx)
    };
    if user_id == 0 || !ctx.query_can("edit_user", &[Value::Int(user_id)])? {
        return Ok(Vec::new());
    }
    let exists = wprs_query::cache::get_user_field(ctx, user_id, "ID")
        .map_err(|_| FeedError::Database)?
        .is_some();
    if !exists {
        return Ok(Vec::new());
    }
    let link = if current_user(ctx) == user_id {
        get_edit_profile_url(ctx, user_id)?
    } else {
        let base = admin(ctx, "user-edit.php")?;
        wprs_formatting::query_arg::add_query_arg(
            ctx,
            &[(b"user_id".to_vec(), Value::Int(user_id))],
            &base,
        )
        .map_err(|error| FeedError::Unsupported(error.to_string()))?
    };
    filter(ctx, "get_edit_user_link", link, &[Value::Int(user_id)])
}

/// get_edit_comment_link( $comment_id, $context ): null when not permitted.
pub fn get_edit_comment_link<C: FeedContext>(
    ctx: &mut C,
    comment_id: i64,
    context: &str,
) -> Result<Option<Vec<u8>>, FeedError> {
    let Some(comment) =
        wprs_query::cache::get_comment(ctx, comment_id).map_err(|_| FeedError::Database)?
    else {
        return Ok(None);
    };
    let id = int_of(&s(&comment, "comment_ID"));
    if !ctx.query_can("edit_comment", &[Value::Int(id)])? {
        return Ok(None);
    }
    let action = if context == "display" {
        "comment.php?action=editcomment&amp;c="
    } else {
        "comment.php?action=editcomment&c="
    };
    let mut location = admin(ctx, action)?;
    location.extend_from_slice(id.to_string().as_bytes());
    filter(
        ctx,
        "get_edit_comment_link",
        location,
        &[Value::Int(id), text(context.as_bytes())],
    )
    .map(Some)
}

/// get_edit_term_link( $term, $taxonomy ) for a term ID; null when the
/// term is missing or the user cannot edit it. Core taxonomies with an
/// admin UI are category, post_tag, link_category and wp_pattern_category.
pub fn get_edit_term_link<C: FeedContext>(
    ctx: &mut C,
    term_id: i64,
    taxonomy: &str,
) -> Result<Option<Vec<u8>>, FeedError> {
    let Some(term) = term_row(ctx, term_id, taxonomy)? else {
        return Ok(None);
    };
    let tax_name = String::from_utf8_lossy(&s(&term, "taxonomy")).into_owned();
    let term_id = int_of(&s(&term, "term_id"));
    let Some(tax) = wprs_model::registry::taxonomy(tax_name.as_bytes()) else {
        return Ok(None);
    };
    if !ctx.query_can("edit_term", &[Value::Int(term_id)])? {
        return Ok(None);
    }
    let location = if matches!(
        tax.name,
        "category" | "post_tag" | "link_category" | "wp_pattern_category"
    ) {
        let mut args = vec![
            (b"taxonomy".to_vec(), text(tax.name.as_bytes())),
            (b"tag_ID".to_vec(), Value::Int(term_id)),
        ];
        if let Some(post_type) = tax.object_type.first() {
            args.push((b"post_type".to_vec(), text(post_type.as_bytes())));
        }
        let base = admin(ctx, "term.php")?;
        wprs_formatting::query_arg::add_query_arg(ctx, &args, &base)
            .map_err(|error| FeedError::Unsupported(error.to_string()))?
    } else {
        Vec::new()
    };
    filter(
        ctx,
        "get_edit_term_link",
        location,
        &[Value::Int(term_id), text(taxonomy.as_bytes()), text(b"")],
    )
    .map(Some)
}

/// get_edit_tag_link( $tag, $taxonomy ).
pub fn get_edit_tag_link<C: FeedContext>(
    ctx: &mut C,
    term_id: i64,
    taxonomy: &str,
) -> Result<Option<Vec<u8>>, FeedError> {
    match get_edit_term_link(ctx, term_id, taxonomy)? {
        Some(link) => filter(ctx, "get_edit_tag_link", link, &[]).map(Some),
        None => Ok(None),
    }
}

/// get_post_permalink( $post ) for the built-in post types, none of which
/// registers an extra permastruct.
pub fn get_post_permalink<C: FeedContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, FeedError> {
    let force_plain = force_plain(ctx, post)?;
    let post_type = s(post, "post_type");
    // An unregistered type reads null properties: not hierarchical, no query var.
    let object = wprs_model::registry::post_type(&post_type);
    let slug = if object.is_some_and(|o| o.hierarchical) {
        get_page_uri(ctx, post)?
    } else {
        s(post, "post_name")
    };
    let args: Vec<(Vec<u8>, Value)> = match object.and_then(|o| o.query_var) {
        Some(var) if !force_plain => vec![(var.as_bytes().to_vec(), Value::String(slug))],
        _ => vec![
            (b"post_type".to_vec(), Value::String(post_type)),
            (b"p".to_vec(), Value::Int(post_id(post))),
        ],
    };
    let query = wprs_formatting::query_arg::add_query_arg(ctx, &args, b"")
        .map_err(|error| FeedError::Unsupported(error.to_string()))?;
    let link = home(ctx, &query)?;
    filter(
        ctx,
        "post_type_link",
        link,
        &[
            crate::content::post_value(post),
            Value::Bool(false),
            Value::Bool(false),
        ],
    )
}
