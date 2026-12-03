//! Request-local object cache helpers mirroring WordPress core's
//! comment, post, meta, term and user cache priming and invalidation.

use crate::{QueryContext, QueryError, Row};
pub use wprs_cache::MetaGroup;
use wprs_cache::{CommentQueryCacheEntry, MetaEntries};
use wprs_php::Value;

fn field_i64(row: &Row, name: &str) -> i64 {
    crate::wp_query::post_field(row, name)
        .map(|b| Value::String(b.to_vec()).to_int())
        .unwrap_or(0)
}

/// wp-includes/comment.php::get_comment (WP_Comment::get_instance) backed by
/// the request-local `'comment'` object cache group.
pub fn get_comment<C: QueryContext>(ctx: &mut C, id: i64) -> Result<Option<Row>, QueryError> {
    if id <= 0 {
        return Ok(None);
    }
    if let Some(row) = ctx.cache().get_comment(id) {
        return Ok(Some(row));
    }
    let prefix = ctx.table_prefix();
    let found = ctx
        .query_rows(&format!(
            "SELECT * FROM {prefix}comments WHERE comment_ID = {id} LIMIT 1"
        ))?
        .into_iter()
        .next();
    if let Some(ref row) = found {
        ctx.cache().add_comment(id, row.clone());
    }
    Ok(found)
}

/// wp-includes/comment.php::update_comment_cache (without eager meta priming,
/// matching WP 6.3+ lazy-load behaviour).
pub fn update_comment_cache<C: QueryContext>(ctx: &mut C, comments: &[Row]) {
    let cache = ctx.cache();
    for comment in comments {
        let id = field_i64(comment, "comment_ID");
        if id > 0 {
            cache.add_comment(id, comment.clone());
        }
    }
}

/// wp-includes/comment.php::_prime_comment_caches.
pub fn prime_comment_caches<C: QueryContext>(
    ctx: &mut C,
    comment_ids: &[i64],
) -> Result<(), QueryError> {
    let mut non_cached = Vec::new();
    {
        let cache = ctx.cache();
        for &id in comment_ids {
            if id > 0 && !cache.has_comment(id) && !non_cached.contains(&id) {
                non_cached.push(id);
            }
        }
    }
    if non_cached.is_empty() {
        return Ok(());
    }
    let prefix = ctx.table_prefix();
    let joined = non_cached
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let fresh = ctx.query_rows(&format!(
        "SELECT {prefix}comments.* FROM {prefix}comments WHERE comment_ID IN ({joined})"
    ))?;
    update_comment_cache(ctx, &fresh);
    Ok(())
}

/// wp-includes/class-wp-comment-query.php count query caching in the
/// `'comment-queries'` group salted by `wp_cache_get_last_changed('comment')`.
pub fn cached_comment_count<C: QueryContext>(
    ctx: &mut C,
    cache_key: &str,
    sql: &str,
) -> Result<i64, QueryError> {
    if let Some(CommentQueryCacheEntry::Count(count)) = ctx.cache().get_comment_query(cache_key) {
        return Ok(count);
    }
    let count = ctx
        .query_column(sql)?
        .first()
        .map_or(0, |n| Value::String(n.clone()).to_int());
    ctx.cache()
        .set_comment_query(cache_key.to_owned(), CommentQueryCacheEntry::Count(count));
    Ok(count)
}

/// wp-includes/class-wp-comment-query.php row query caching in `'comment-queries'`,
/// salted by `wp_cache_get_last_changed('comment')`, priming `'comment'` cache.
pub fn cached_comment_rows<C: QueryContext>(
    ctx: &mut C,
    cache_key: &str,
    sql: &str,
) -> Result<Vec<Row>, QueryError> {
    if let Some(CommentQueryCacheEntry::Rows(rows)) = ctx.cache().get_comment_query(cache_key) {
        return Ok(rows);
    }
    let rows = ctx.query_rows(sql)?;
    update_comment_cache(ctx, &rows);
    ctx.cache().set_comment_query(
        cache_key.to_owned(),
        CommentQueryCacheEntry::Rows(rows.clone()),
    );
    Ok(rows)
}

/// wp-includes/comment.php::clean_comment_cache.
pub fn clean_comment_cache<C: QueryContext>(ctx: &mut C, ids: &[i64]) {
    ctx.cache().clean_comment_cache(ids);
}

/// wp-includes/post.php::get_post (WP_Post::get_instance) backed by the
/// request-local `'posts'` object cache group.
pub fn get_post<C: QueryContext>(ctx: &mut C, id: i64) -> Result<Option<Row>, QueryError> {
    if id <= 0 {
        return Ok(None);
    }
    if let Some(row) = ctx.cache().get_post(id) {
        return Ok(Some(row));
    }
    let prefix = ctx.table_prefix();
    let found = ctx
        .query_rows(&format!(
            "SELECT * FROM {prefix}posts WHERE ID = {id} LIMIT 1"
        ))?
        .into_iter()
        .next();
    if let Some(ref row) = found {
        ctx.cache().add_post(id, row.clone());
    }
    Ok(found)
}

/// wp-includes/post.php::update_post_cache.
pub fn update_post_cache<C: QueryContext>(ctx: &mut C, posts: &[Row]) {
    let cache = ctx.cache();
    for post in posts {
        let id = field_i64(post, "ID");
        if id > 0 {
            cache.add_post(id, post.clone());
        }
    }
}

/// wp-includes/post.php::_prime_post_caches (post rows + optional postmeta).
pub fn prime_post_caches<C: QueryContext>(
    ctx: &mut C,
    post_ids: &[i64],
    prime_meta: bool,
) -> Result<(), QueryError> {
    let mut non_cached = Vec::new();
    {
        let cache = ctx.cache();
        for &id in post_ids {
            if id > 0 && !cache.has_post(id) && !non_cached.contains(&id) {
                non_cached.push(id);
            }
        }
    }
    if !non_cached.is_empty() {
        let prefix = ctx.table_prefix();
        let joined = non_cached
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let fresh = ctx.query_rows(&format!(
            "SELECT {prefix}posts.* FROM {prefix}posts WHERE ID IN ({joined})"
        ))?;
        update_post_cache(ctx, &fresh);
    }
    if prime_meta && !post_ids.is_empty() {
        update_meta_cache(ctx, MetaGroup::Post, post_ids)?;
    }
    Ok(())
}

/// wp-includes/post.php::clean_post_cache.
pub fn clean_post_cache<C: QueryContext>(ctx: &mut C, ids: &[i64]) {
    ctx.cache().clean_post_cache(ids);
}

/// wp-includes/meta.php::update_meta_cache for post/comment/term/user meta.
/// Preserves `meta_id ASC` / `umeta_id ASC` row order and caches empty entries
/// for objects without metadata rows, matching WordPress core.
pub fn update_meta_cache<C: QueryContext>(
    ctx: &mut C,
    group: MetaGroup,
    object_ids: &[i64],
) -> Result<(), QueryError> {
    let mut non_cached = Vec::new();
    {
        let cache = ctx.cache();
        for &id in object_ids {
            if id > 0 && !cache.has_meta(group, id) && !non_cached.contains(&id) {
                non_cached.push(id);
            }
        }
    }
    if non_cached.is_empty() {
        return Ok(());
    }
    let (table, col, id_col) = match group {
        MetaGroup::Post => ("postmeta", "post_id", "meta_id"),
        MetaGroup::Comment => ("commentmeta", "comment_id", "meta_id"),
        MetaGroup::Term => ("termmeta", "term_id", "meta_id"),
        MetaGroup::User => ("usermeta", "user_id", "umeta_id"),
    };
    let prefix = ctx.table_prefix();
    let joined = non_cached
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let rows = ctx.query_rows(&format!(
        "SELECT {col}, meta_key, meta_value FROM {prefix}{table} WHERE {col} IN ({joined}) ORDER BY {id_col} ASC"
    ))?;
    let mut grouped: std::collections::HashMap<i64, MetaEntries> =
        std::collections::HashMap::with_capacity(non_cached.len());
    for &id in &non_cached {
        grouped.insert(id, Vec::new());
    }
    for row in rows {
        let oid = field_i64(&row, col);
        let key = crate::wp_query::post_field(&row, "meta_key")
            .unwrap_or_default()
            .to_vec();
        let val = crate::wp_query::post_field(&row, "meta_value")
            .unwrap_or_default()
            .to_vec();
        if let Some(entries) = grouped.get_mut(&oid) {
            entries.push((key, val));
        }
    }
    let cache = ctx.cache();
    for (id, entries) in grouped {
        cache.set_meta(group, id, entries);
    }
    Ok(())
}

/// All raw `(meta_key, meta_value)` rows for one object in `meta_id ASC` order.
pub fn get_meta_all<C: QueryContext>(
    ctx: &mut C,
    group: MetaGroup,
    object_id: i64,
) -> Result<MetaEntries, QueryError> {
    if object_id <= 0 {
        return Ok(Vec::new());
    }
    if !ctx.cache().has_meta(group, object_id) {
        update_meta_cache(ctx, group, &[object_id])?;
    }
    Ok(ctx
        .cache()
        .get_meta(group, object_id)
        .map(<[(Vec<u8>, Vec<u8>)]>::to_vec)
        .unwrap_or_default())
}

/// All raw `meta_value` bytes for `(object_id, meta_key)` in `meta_id ASC` order.
pub fn get_meta_values<C: QueryContext>(
    ctx: &mut C,
    group: MetaGroup,
    object_id: i64,
    key: &[u8],
) -> Result<Vec<Vec<u8>>, QueryError> {
    if object_id <= 0 {
        return Ok(Vec::new());
    }
    if !ctx.cache().has_meta(group, object_id) {
        update_meta_cache(ctx, group, &[object_id])?;
    }
    Ok(ctx
        .cache()
        .get_meta(group, object_id)
        .map(|entries| {
            entries
                .iter()
                .filter(|(k, _)| k.as_slice() == key)
                .map(|(_, v)| v.clone())
                .collect()
        })
        .unwrap_or_default())
}

/// First raw `meta_value` bytes for `(object_id, meta_key)` in `meta_id ASC` order.
pub fn get_meta_single<C: QueryContext>(
    ctx: &mut C,
    group: MetaGroup,
    object_id: i64,
    key: &[u8],
) -> Result<Option<Vec<u8>>, QueryError> {
    if object_id <= 0 {
        return Ok(None);
    }
    if !ctx.cache().has_meta(group, object_id) {
        update_meta_cache(ctx, group, &[object_id])?;
    }
    Ok(ctx.cache().get_meta(group, object_id).and_then(|entries| {
        entries
            .iter()
            .find(|(k, _)| k.as_slice() == key)
            .map(|(_, v)| v.clone())
    }))
}

pub fn clean_meta_cache<C: QueryContext>(ctx: &mut C, group: MetaGroup, object_id: i64) {
    ctx.cache().clean_meta_cache(group, object_id);
}

/// wp-includes/taxonomy.php::update_term_cache.
pub fn update_term_cache<C: QueryContext>(ctx: &mut C, terms: &[Row]) {
    let cache = ctx.cache();
    for term in terms {
        let id = field_i64(term, "term_id");
        if id > 0 {
            cache.add_term(id, term.clone());
        }
    }
}

/// wp-includes/taxonomy.php::get_term (WP_Term::get_instance) backed by the
/// request-local `'terms'` object cache group.
pub fn get_term<C: QueryContext>(
    ctx: &mut C,
    id: i64,
    taxonomy: Option<&str>,
) -> Result<Option<Row>, QueryError> {
    if id <= 0 {
        return Ok(None);
    }
    if let Some(row) = ctx.cache().get_term(id) {
        if let Some(tax) = taxonomy {
            if crate::wp_query::post_field(&row, "taxonomy") == Some(tax.as_bytes()) {
                return Ok(Some(row));
            }
            return Ok(None);
        }
        return Ok(Some(row));
    }
    let prefix = ctx.table_prefix();
    let rows = ctx.query_rows(&format!(
        "SELECT t.*, tt.* FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE t.term_id = {id}"
    ))?;
    // Only cache non-shared single-taxonomy term_ids in 'terms' (matching WP 4.2+).
    if rows.len() == 1 {
        ctx.cache().add_term(id, rows[0].clone());
    }
    let found = match taxonomy {
        Some(tax) => rows
            .into_iter()
            .find(|r| crate::wp_query::post_field(r, "taxonomy") == Some(tax.as_bytes())),
        None => rows.into_iter().next(),
    };
    Ok(found)
}

/// wp-includes/class-wp-term-query.php query caching in `'term-queries'`
/// salted by `wp_cache_get_last_changed('terms')`.
pub fn cached_term_query<C: QueryContext>(
    ctx: &mut C,
    cache_key: &str,
    sql: &str,
) -> Result<Vec<Row>, QueryError> {
    if let Some(rows) = ctx.cache().get_term_query(cache_key) {
        return Ok(rows);
    }
    let rows = ctx.query_rows(sql)?;
    update_term_cache(ctx, &rows);
    ctx.cache()
        .set_term_query(cache_key.to_owned(), rows.clone());
    Ok(rows)
}

/// wp-includes/taxonomy.php::clean_term_cache.
pub fn clean_term_cache<C: QueryContext>(ctx: &mut C, ids: &[i64]) {
    ctx.cache().clean_term_cache(ids);
}

/// wp-includes/taxonomy.php::clean_object_term_cache.
pub fn clean_object_term_cache<C: QueryContext>(
    ctx: &mut C,
    object_ids: &[i64],
    taxonomy: Option<&str>,
) {
    ctx.cache().clean_object_term_cache(object_ids, taxonomy);
}

/// wp-includes/class-wp-user.php::get_data_by('id') backed by `'users'` cache.
pub fn get_user<C: QueryContext>(ctx: &mut C, id: i64) -> Result<Option<Row>, QueryError> {
    if id <= 0 {
        return Ok(None);
    }
    if let Some(row) = ctx.cache().get_user(id) {
        return Ok(Some(row));
    }
    let prefix = ctx.table_prefix();
    let found = ctx
        .query_rows(&format!(
            "SELECT * FROM {prefix}users WHERE ID = {id} LIMIT 1"
        ))?
        .into_iter()
        .next();
    if let Some(ref row) = found {
        let login = crate::wp_query::post_field(row, "user_login").map(<[u8]>::to_vec);
        ctx.cache().add_user(id, row.clone(), login);
    }
    Ok(found)
}

/// Single column from a cached user row (e.g. `display_name`, `user_nicename`, `user_email`).
pub fn get_user_field<C: QueryContext>(
    ctx: &mut C,
    id: i64,
    column: &str,
) -> Result<Option<Vec<u8>>, QueryError> {
    Ok(get_user(ctx, id)?.map(|row| {
        crate::wp_query::post_field(&row, column)
            .unwrap_or_default()
            .to_vec()
    }))
}

/// wp-includes/pluggable.php::cache_users: batch-load uncached user rows.
pub fn cache_users<C: QueryContext>(ctx: &mut C, user_ids: &[i64]) -> Result<(), QueryError> {
    // update_meta_cache( 'user', $user_ids ).
    update_meta_cache(ctx, MetaGroup::User, user_ids)?;
    let mut non_cached = Vec::new();
    {
        let cache = ctx.cache();
        for &id in user_ids {
            if id > 0 && !cache.has_user(id) && !non_cached.contains(&id) {
                non_cached.push(id);
            }
        }
    }
    if non_cached.is_empty() {
        return Ok(());
    }
    let prefix = ctx.table_prefix();
    let joined = non_cached
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let rows = ctx.query_rows(&format!(
        "SELECT * FROM {prefix}users WHERE ID IN ({joined})"
    ))?;
    for row in rows {
        if field_i64(&row, "ID") > 0 {
            crate::user_functions::update_user_caches(ctx, &row);
        }
    }
    Ok(())
}

/// wp-includes/post.php::update_post_author_caches.
pub fn update_post_author_caches<C: QueryContext>(
    ctx: &mut C,
    posts: &[Row],
) -> Result<(), QueryError> {
    let mut author_ids = Vec::new();
    for post in posts {
        let author = field_i64(post, "post_author");
        if author > 0 && !author_ids.contains(&author) {
            author_ids.push(author);
        }
    }
    cache_users(ctx, &author_ids)
}

/// wp-includes/user.php::clean_user_cache.
pub fn clean_user_cache<C: QueryContext>(ctx: &mut C, ids: &[i64]) {
    ctx.cache().clean_user_cache(ids);
}

/// Fail-safe cache invalidation for table writes through `RowContext`
/// (insert_row / update_rows / delete_rows).
pub fn invalidate_table_write(cache: &mut wprs_cache::ObjectCache, table: &str) {
    match table {
        "comments" => cache.invalidate_all_comments(),
        "commentmeta" => cache.invalidate_all_meta(MetaGroup::Comment),
        "posts" => cache.invalidate_all_posts(),
        "postmeta" => cache.invalidate_all_meta(MetaGroup::Post),
        "terms" | "term_taxonomy" | "term_relationships" => cache.invalidate_all_terms(),
        "termmeta" => cache.invalidate_all_meta(MetaGroup::Term),
        "users" => cache.invalidate_all_users(),
        "usermeta" => cache.invalidate_all_meta(MetaGroup::User),
        _ => {}
    }
}

/// Fail-safe cache invalidation for non-SELECT SQL executed through `QueryContext`.
/// Fast path: SELECT queries return immediately after inspecting leading bytes.
pub fn invalidate_sql_write(cache: &mut wprs_cache::ObjectCache, sql: &str) {
    let trimmed = sql.trim_start();
    if trimmed.len() >= 6 && trimmed[..6].eq_ignore_ascii_case("SELECT") {
        return;
    }
    let is_write = (trimmed.len() >= 6
        && (trimmed[..6].eq_ignore_ascii_case("INSERT")
            || trimmed[..6].eq_ignore_ascii_case("UPDATE")
            || trimmed[..6].eq_ignore_ascii_case("DELETE")))
        || (trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("REPLACE"));
    if !is_write {
        return;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("commentmeta") {
        cache.invalidate_all_meta(MetaGroup::Comment);
    }
    if lower.contains("comments") {
        cache.invalidate_all_comments();
    }
    if lower.contains("postmeta") {
        cache.invalidate_all_meta(MetaGroup::Post);
    }
    if lower.contains("posts") {
        cache.invalidate_all_posts();
    }
    if lower.contains("termmeta") {
        cache.invalidate_all_meta(MetaGroup::Term);
    }
    if lower.contains("terms")
        || lower.contains("term_taxonomy")
        || lower.contains("term_relationships")
    {
        cache.invalidate_all_terms();
    }
    if lower.contains("usermeta") {
        cache.invalidate_all_meta(MetaGroup::User);
    }
    if lower.contains("users") {
        cache.invalidate_all_users();
    }
}
