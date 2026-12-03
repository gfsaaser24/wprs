use wprs_db::{
    DB_VERSION, Database, DatabaseConfig, DatabaseDriver, Field, WPRS_DB_VERSION,
    dialect::{TranslatedSql, canonical_pg_column_name, translate},
    schema, schema_dialect,
};

#[test]
fn postgres_translator_handles_all_core_wordpress_queries() {
    let queries = [
        // WP_Query front page, archive, search, pagination
        "SELECT SQL_CALC_FOUND_ROWS wp_posts.ID FROM wp_posts WHERE 1=1 AND wp_posts.post_type = 'post' AND (wp_posts.post_status = 'publish') ORDER BY wp_posts.post_date DESC LIMIT 0, 10",
        "SELECT FOUND_ROWS()",
        "SELECT LAST_INSERT_ID()",
        "SELECT LAST_INSERT_ID() AS id",
        // WP_Meta_Query with CAST, REGEXP, BINARY
        "SELECT wp_posts.ID FROM wp_posts INNER JOIN wp_postmeta ON (wp_posts.ID = wp_postmeta.post_id) WHERE (wp_postmeta.meta_key = 'price' AND CAST(wp_postmeta.meta_value AS SIGNED) >= 10) AND CAST(wp_postmeta.meta_key AS BINARY) REGEXP BINARY '^foo' LIMIT 10, 20",
        // WP_Date_Query + Archives block + Calendar block
        "SELECT YEAR(post_date) AS `year`, MONTH(post_date) AS `month`, count(ID) as posts FROM wp_posts WHERE post_type = 'post' AND post_status = 'publish' GROUP BY YEAR(post_date), MONTH(post_date) ORDER BY post_date DESC",
        "SELECT DISTINCT YEAR( post_date ) AS year, MONTH( post_date ) AS month FROM wp_posts WHERE post_type = 'attachment' ORDER BY post_date DESC",
        "SELECT DATE_ADD(post_modified_gmt, INTERVAL '0' SECOND) FROM wp_posts WHERE post_status = 'publish' ORDER BY post_modified_gmt DESC LIMIT 1",
        "SELECT ID FROM wp_posts WHERE post_date < DATE_SUB(NOW(), INTERVAL 1 MONTH) AND post_status = 'publish'",
        "SELECT DATE_FORMAT((DATE_ADD('20260101', INTERVAL 15 DAY) ), '%m')",
        "SELECT UNIX_TIMESTAMP(link_updated) AS link_updated_f, IF (DATE_ADD(link_updated, INTERVAL 120 MINUTE) >= NOW(), 1, 0) as recently_updated FROM wp_links",
        // Upserts & locks
        "INSERT IGNORE INTO `wp_options` ( `option_name`, `option_value`, `autoload` ) VALUES ('lock', '1', 'off')",
        "INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES (1, 2, 0) ON DUPLICATE KEY UPDATE term_order = VALUES(term_order)",
        // Ordering by FIELD()
        "SELECT wp_posts.ID FROM wp_posts WHERE ID IN (3,1,2) ORDER BY FIELD(wp_posts.ID, 3, 1, 2)",
        // Site health & introspection
        "SELECT TABLE_ROWS FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME IN ('wp_posts','wp_options')",
        "SELECT SUBSTRING_INDEX(CURRENT_USER(), '@', 1)",
        "SELECT @@character_set_connection",
        "SELECT @@collation_connection",
        "SHOW VARIABLES LIKE 'max_allowed_packet'",
        "SHOW TABLES LIKE 'wp\\_posts'",
        "SHOW COLUMNS FROM `wp_posts` LIKE 'post_category'",
        "SHOW FULL COLUMNS FROM `wp_posts`",
        "SHOW TABLE STATUS",
        // Transients cleanup with CONCAT(?, SUBSTRING(...))
        "SELECT a.option_name, b.option_name, b.option_value FROM `wp_options` a, `wp_options` b WHERE a.option_name LIKE ? AND a.option_name NOT LIKE ? AND b.option_name = CONCAT(?, SUBSTRING(a.option_name, 12))",
        // Escaped single quotes + LIKE
        "SELECT * FROM `wp_posts` WHERE post_title = 'It\\'s a test' AND post_content LIKE '%hello\\_world%'",
    ];

    for q in queries {
        let translated = translate(q, DatabaseDriver::Postgres);
        match translated {
            TranslatedSql::FoundRows | TranslatedSql::LastInsertId { .. } => {}
            TranslatedSql::Statement { sql, .. } => {
                assert!(!sql.contains('`'), "backtick leaked into PG SQL: {sql}");
                let upper = sql.to_ascii_uppercase();
                assert!(
                    !upper.contains("SQL_CALC_FOUND_ROWS"),
                    "SQL_CALC_FOUND_ROWS leaked: {sql}"
                );
                assert!(
                    !upper.contains("INSERT IGNORE"),
                    "INSERT IGNORE leaked: {sql}"
                );
                assert!(
                    !upper.contains("ON DUPLICATE KEY"),
                    "ON DUPLICATE KEY leaked: {sql}"
                );
                assert!(!upper.contains(" REGEXP "), "REGEXP leaked: {sql}");
                assert!(!upper.contains("@@"), "MySQL @@ var leaked: {sql}");
                assert!(!upper.contains("SHOW "), "SHOW leaked: {sql}");
            }
            TranslatedSql::Multi(stmts) => {
                assert!(!stmts.is_empty());
            }
        }
    }

    // Verify canonical mixed-case column restoration for Postgres
    assert_eq!(
        canonical_pg_column_name("SELECT ID, post_title FROM wp_posts", "id"),
        "ID"
    );
    assert_eq!(
        canonical_pg_column_name("SELECT * FROM wp_posts", "id"),
        "ID"
    );
    assert_eq!(
        canonical_pg_column_name("SELECT * FROM wp_site", "id"),
        "id"
    );
    assert_eq!(
        canonical_pg_column_name("SELECT * FROM wp_comments", "comment_id"),
        "comment_ID"
    );
    assert_eq!(
        canonical_pg_column_name("SELECT * FROM wp_commentmeta", "comment_id"),
        "comment_id"
    );
    assert_eq!(
        canonical_pg_column_name("SELECT * FROM wp_comments", "comment_post_id"),
        "comment_post_ID"
    );
    assert_eq!(
        canonical_pg_column_name("SELECT * FROM wp_comments", "comment_author_ip"),
        "comment_author_IP"
    );
}

#[test]
fn postgres_config_parses_neon_and_vercel_urls() {
    let neon = DatabaseConfig::postgres_url(
        "postgresql://neondb_owner:npg_test123@ep-shiny-brook-a1b2c3d4-pooler.us-east-1.aws.neon.tech/neondb?sslmode=require",
    );
    assert_eq!(neon.resolved_driver().unwrap(), DatabaseDriver::Postgres);
    neon.validate().unwrap();

    // Auto-detection from url without explicit driver
    let mut auto_pg = DatabaseConfig::postgres_url("postgres://user:pass@db.example.com:5432/wp");
    auto_pg.driver = None;
    assert_eq!(auto_pg.resolved_driver().unwrap(), DatabaseDriver::Postgres);
    auto_pg.validate().unwrap();

    // All 18 WordPress tables translate cleanly for Postgres
    let mut ddl = schema::single_site("wp_", "utf8mb4", "utf8mb4_unicode_ci").unwrap();
    ddl.extend(schema::multisite_global_tables("wp_", "utf8mb4", "utf8mb4_unicode_ci").unwrap());
    let pg_stmts: Vec<String> = ddl
        .iter()
        .flat_map(|s| schema_dialect::translate_create_table(s, DatabaseDriver::Postgres))
        .collect();
    assert!(pg_stmts.len() >= 18);
    assert!(pg_stmts.iter().any(|s| s.contains("BIGSERIAL")));
    assert!(pg_stmts.iter().any(|s| s.contains("CREATE UNIQUE INDEX")));
}

/// Live end-to-end PostgreSQL integration test.
/// Runs automatically when `WPRS_TEST_POSTGRES_URL` is set (e.g. a Neon branch or local PG).
#[test]
fn postgres_live_lifecycle_when_configured() {
    let Ok(url) = std::env::var("WPRS_TEST_POSTGRES_URL") else {
        return;
    };
    if url.trim().is_empty() {
        return;
    }
    let cfg = DatabaseConfig::postgres_url(url);
    let count = Database::initialize_fresh(&cfg, |db, mut conn| {
        let r1 = db.insert_option_row(
            &mut conn,
            b"wprs_db_version",
            WPRS_DB_VERSION.as_bytes(),
            b"on",
        );
        let r2 = db.insert_option_row(&mut conn, b"db_version", DB_VERSION.as_bytes(), b"on");
        let r3 = db.insert_option_row(&mut conn, b"blogname", b"Postgres WP", b"on");
        match (r1, r2, r3) {
            (Ok(true), Ok(true), Ok(true)) => (conn, Ok(())),
            (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => (conn, Err(e)),
            _ => (conn, Err(wprs_db::DbError::Query("insert failed"))),
        }
    })
    .unwrap();
    assert_eq!(count, 12);

    let db = Database::connect(&cfg).unwrap();
    assert_eq!(db.driver(), DatabaseDriver::Postgres);
    db.ping().unwrap();
    let mut conn = db.connection().unwrap();
    assert!(Database::zero_date_roundtrip(&mut conn).unwrap());
    let id = db
        .insert_row(
            &mut conn,
            "posts",
            &[
                ("post_author", Field::Int(1)),
                ("post_date", Field::text("2026-12-03 10:00:00")),
                ("post_date_gmt", Field::text("2026-12-03 10:00:00")),
                ("post_content", Field::text("Hello Neon Postgres")),
                ("post_title", Field::text("Neon Post")),
                ("post_name", Field::text("neon-post")),
                ("post_status", Field::text("publish")),
                ("post_type", Field::text("post")),
            ],
        )
        .unwrap();
    assert!(id >= 1);
    let rows = db
        .query_rows(
            &mut conn,
            "SELECT SQL_CALC_FOUND_ROWS ID, post_title FROM wp_posts WHERE post_status = 'publish' LIMIT 0, 10",
        )
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][0].0, "ID");
    let found = db.query_column(&mut conn, "SELECT FOUND_ROWS()").unwrap();
    assert_eq!(found, vec![b"1".to_vec()]);

    // Verify transient cleanup (CONCAT($3::text, SUBSTRING(...))), SHOW FULL COLUMNS,
    // SHOW TABLE STATUS, and NUMERIC decoding (SUM(bigint)) against live PostgreSQL.
    db.insert_option_row(&mut conn, b"_transient_demo", b"val", b"off")
        .unwrap();
    db.insert_option_row(&mut conn, b"_transient_timeout_demo", b"100", b"off")
        .unwrap();
    db.delete_expired_transient_rows(&mut conn, false, 200)
        .unwrap();
    let remaining = db
        .query_column(
            &mut conn,
            "SELECT option_name FROM wp_options WHERE option_name LIKE '\\_transient\\_%'",
        )
        .unwrap();
    assert!(remaining.is_empty(), "expired transient should be deleted");

    let cols = db
        .query_rows(&mut conn, "SHOW FULL COLUMNS FROM `wp_posts`")
        .unwrap();
    assert!(!cols.is_empty());
    let status = db.query_rows(&mut conn, "SHOW TABLE STATUS").unwrap();
    assert!(!status.is_empty());
    let sum_ids = db
        .query_column(&mut conn, "SELECT SUM(ID) FROM wp_posts")
        .unwrap();
    assert_eq!(sum_ids, vec![id.to_string().into_bytes()]);

    // Verify SELECT DISTINCT ... ORDER BY non-projected column works and strips hidden _wprs_ord_*
    let distinct_posts = db
        .query_rows(
            &mut conn,
            "SELECT DISTINCT ID FROM wp_posts ORDER BY post_title ASC",
        )
        .unwrap();
    assert_eq!(distinct_posts.len(), 1);
    assert_eq!(distinct_posts[0].len(), 1);
    assert_eq!(distinct_posts[0][0].0, "ID");

    // Verify MySQL hex string literal `X'...'` compares cleanly against TEXT on Postgres.
    let by_hex = db
        .query_column(
            &mut conn,
            "SELECT post_name FROM wp_posts WHERE post_name = X'6e656f6e2d706f7374'",
        )
        .unwrap();
    assert_eq!(by_hex, vec![b"neon-post".to_vec()]);

    // Verify explicit-PK insert (like WP installer seeding term_id = 1) advances BIGSERIAL
    // so subsequent auto-increment inserts get term_id = 2 without a duplicate key error.
    let t1 = db
        .insert_row(
            &mut conn,
            "terms",
            &[
                ("term_id", Field::Int(1)),
                ("name", Field::text("Uncategorized")),
                ("slug", Field::text("uncategorized")),
                ("term_group", Field::Int(0)),
            ],
        )
        .unwrap();
    assert_eq!(t1, 1);
    let t2 = db
        .insert_row(
            &mut conn,
            "terms",
            &[
                ("name", Field::text("News")),
                ("slug", Field::text("news")),
                ("term_group", Field::Int(0)),
            ],
        )
        .unwrap();
    assert_eq!(t2, 2);
}
