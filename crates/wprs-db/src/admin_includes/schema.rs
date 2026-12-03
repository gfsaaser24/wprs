//! wp-admin/includes/schema.php::wp_get_db_schema, single-site `all` scope.
//! The SQL is a Rust-owned port; the product never reads PHP source.
use crate::DbError;

pub const SINGLE_SITE_TABLES: &[&str] = &[
    "users",
    "usermeta",
    "termmeta",
    "terms",
    "term_taxonomy",
    "term_relationships",
    "commentmeta",
    "comments",
    "links",
    "options",
    "postmeta",
    "posts",
];

/// Tables shared across all sites in a WordPress network (`$wpdb->global_tables`
/// + `$wpdb->ms_global_tables`). Always prefixed with `base_prefix`.
pub const GLOBAL_TABLES: &[&str] = &[
    "users",
    "usermeta",
    "blogs",
    "blogmeta",
    "site",
    "sitemeta",
    "signups",
    "registration_log",
];

/// Multisite-only global tables (`$wpdb->ms_global_tables`).
pub const MS_GLOBAL_TABLES: &[&str] = &[
    "blogs",
    "blogmeta",
    "registration_log",
    "site",
    "sitemeta",
    "signups",
];

/// Per-blog tables created for each site in a WordPress network (`$wpdb->tables`).
pub const BLOG_TABLES: &[&str] = &[
    "termmeta",
    "terms",
    "term_taxonomy",
    "term_relationships",
    "commentmeta",
    "comments",
    "links",
    "options",
    "postmeta",
    "posts",
];

/// Returns true if `name` is a network-global table that always uses `base_prefix`.
pub fn is_global_table(name: &str) -> bool {
    GLOBAL_TABLES.contains(&name)
}

fn validate_schema_args(
    prefix: &str,
    charset: &str,
    collate: &str,
    tables: &[&str],
) -> Result<(), DbError> {
    let identifier = |value: &str| {
        value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
    };
    if !identifier(prefix) || tables.iter().any(|name| prefix.len() + name.len() > 64) {
        return Err(DbError::Configuration(
            "Invalid or overlong schema table prefix",
        ));
    }
    if charset != "utf8mb4" || collate.is_empty() || !identifier(collate) {
        return Err(DbError::Configuration(
            "Invalid schema charset or collation",
        ));
    }
    Ok(())
}

fn render_sql(source: &str, prefix: &str, charset: &str, collate: &str) -> Vec<String> {
    let sql = source
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    let sql = sql.replace("{prefix}", prefix).replace(
        "{charset_collate}",
        &format!("DEFAULT CHARACTER SET {charset} COLLATE {collate}"),
    );
    sql.split(';')
        .map(str::trim)
        .filter(|sql| !sql.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Render the pinned schema with validated identifiers and a resolved charset.
pub fn single_site(prefix: &str, charset: &str, collate: &str) -> Result<Vec<String>, DbError> {
    validate_schema_args(prefix, charset, collate, SINGLE_SITE_TABLES)?;
    Ok(render_sql(
        include_str!("../../schema/single-site.sql"),
        prefix,
        charset,
        collate,
    ))
}

/// Render the 10 per-blog tables for a sub-site prefix (e.g. `wp_2_`).
pub fn blog_tables(prefix: &str, charset: &str, collate: &str) -> Result<Vec<String>, DbError> {
    validate_schema_args(prefix, charset, collate, BLOG_TABLES)?;
    // single-site.sql lists `users` and `usermeta` first, followed by the 10 blog tables.
    let all = render_sql(
        include_str!("../../schema/single-site.sql"),
        prefix,
        charset,
        collate,
    );
    Ok(all
        .into_iter()
        .filter(|stmt| {
            !stmt.starts_with(&format!("CREATE TABLE `{prefix}users`"))
                && !stmt.starts_with(&format!("CREATE TABLE `{prefix}usermeta`"))
        })
        .collect())
}

/// Render the 6 multisite global tables for `base_prefix` (e.g. `wp_`).
pub fn multisite_global_tables(
    base_prefix: &str,
    charset: &str,
    collate: &str,
) -> Result<Vec<String>, DbError> {
    validate_schema_args(base_prefix, charset, collate, MS_GLOBAL_TABLES)?;
    Ok(render_sql(
        include_str!("../../schema/multisite.sql"),
        base_prefix,
        charset,
        collate,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_identifiers_reject_injection_and_mysql_name_overflow() {
        for prefix in ["wp_;DROP TABLE users", "wp_`", "é_", &"p".repeat(47)] {
            assert!(single_site(prefix, "utf8mb4", "utf8mb4_bin").is_err());
        }
        assert!(single_site(&"p".repeat(46), "utf8mb4", "utf8mb4_bin").is_ok());
        assert!(single_site("wp_", "utf8mb4;SELECT 1", "utf8mb4_bin").is_err());
        assert!(single_site("wp_", "utf8mb4", "utf8mb4_bin;SELECT 1").is_err());
    }
}
