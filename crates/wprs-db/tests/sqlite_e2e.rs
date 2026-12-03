use wprs_db::{DB_VERSION, Database, DatabaseConfig, DatabaseDriver, Field, WPRS_DB_VERSION};

fn temp_sqlite_config(label: &str) -> (DatabaseConfig, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("wprs-sqlite-test-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("site.sqlite");
    let cfg = DatabaseConfig::sqlite(db_path.to_string_lossy().into_owned());
    (cfg, dir)
}

#[test]
fn sqlite_full_lifecycle_schema_probes_and_wordpress_queries() {
    let (cfg, dir) = temp_sqlite_config("lifecycle");

    // 1. Fresh empty DB check
    let empty = Database::open_empty(&cfg).unwrap();
    assert!(empty.is_some());

    // 2. Initialize fresh schema + ownership markers
    let count = Database::initialize_fresh(&cfg, |db, mut conn| {
        let r1 = db.insert_option_row(
            &mut conn,
            b"wprs_db_version",
            WPRS_DB_VERSION.as_bytes(),
            b"on",
        );
        let r2 = db.insert_option_row(&mut conn, b"db_version", DB_VERSION.as_bytes(), b"on");
        let r3 = db.insert_option_row(&mut conn, b"blogname", b"SQLite WP", b"on");
        match (r1, r2, r3) {
            (Ok(true), Ok(true), Ok(true)) => (conn, Ok(())),
            (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => (conn, Err(e)),
            _ => (conn, Err(wprs_db::DbError::Query("insert failed"))),
        }
    })
    .unwrap();
    assert_eq!(count, 12);

    // 3. Re-opening as empty must now return None; connect() must succeed.
    assert!(Database::open_empty(&cfg).unwrap().is_none());
    let db = Database::connect(&cfg).unwrap();
    assert_eq!(db.driver(), DatabaseDriver::Sqlite);
    db.ping().unwrap();

    let mut conn = db.connection().unwrap();

    // 4. Built-in WordPress DB parity probes!
    assert!(Database::zero_date_roundtrip(&mut conn).unwrap());
    assert!(db.probe_option_writes(&mut conn).unwrap());
    let cleanup_remaining = db
        .probe_expired_transient_cleanup(&mut conn, 1_700_000_000)
        .unwrap();
    assert!(cleanup_remaining.iter().any(|(k, _, _)| k == "anchor"));
    assert!(
        cleanup_remaining
            .iter()
            .any(|(k, _, _)| k == "_transient_future")
    );
    assert!(
        cleanup_remaining
            .iter()
            .any(|(k, _, _)| k == "_transient_orphan_value")
    );
    assert!(
        !cleanup_remaining
            .iter()
            .any(|(k, _, _)| k == "_transient_expired")
    );
    assert!(
        !cleanup_remaining
            .iter()
            .any(|(k, _, _)| k == "_transient_junk")
    );
    assert!(
        !cleanup_remaining
            .iter()
            .any(|(k, _, _)| k == "_transient_numeric_prefix")
    );

    // 5. Insert posts + test SQL_CALC_FOUND_ROWS / FOUND_ROWS() / LAST_INSERT_ID() / FIELD() / LIMIT offset,count / dates / REGEXP
    for i in 1..=5 {
        let id = db
            .insert_row(
                &mut conn,
                "posts",
                &[
                    ("post_author", Field::Int(1)),
                    ("post_date", Field::text(format!("2026-0{i}-15 10:30:00"))),
                    (
                        "post_date_gmt",
                        Field::text(format!("2026-0{i}-15 10:30:00")),
                    ),
                    (
                        "post_content",
                        Field::text(format!("Body {i} with 'quotes'")),
                    ),
                    ("post_title", Field::text(format!("Post Title {i}"))),
                    ("post_name", Field::text(format!("post-title-{i}"))),
                    ("post_status", Field::text("publish")),
                    ("post_type", Field::text("post")),
                ],
            )
            .unwrap();
        assert_eq!(id, i as u64);
        let lid = db
            .query_column(&mut conn, "SELECT LAST_INSERT_ID()")
            .unwrap();
        assert_eq!(lid, vec![i.to_string().into_bytes()]);
    }

    let rows = db
        .query_rows(
            &mut conn,
            "SELECT SQL_CALC_FOUND_ROWS wp_posts.ID, post_title, YEAR(post_date) AS yr, MONTH(post_date) AS mo \
             FROM wp_posts WHERE post_status = 'publish' AND post_name REGEXP '^post-title-[0-9]+$' \
             ORDER BY FIELD(wp_posts.ID, 4, 2, 5, 1, 3) LIMIT 1, 2",
        )
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0][0].1.as_deref(), Some(b"2".as_slice()));
    assert_eq!(rows[1][0].1.as_deref(), Some(b"5".as_slice()));
    assert_eq!(rows[0][2].1.as_deref(), Some(b"2026".as_slice()));
    assert_eq!(rows[0][3].1.as_deref(), Some(b"2".as_slice()));

    let found = db.query_column(&mut conn, "SELECT FOUND_ROWS()").unwrap();
    assert_eq!(found, vec![b"5".to_vec()]);

    // 6. SHOW TABLES LIKE + SHOW COLUMNS + multisite tables
    let matched_tables = db
        .query_rows(&mut conn, "SHOW TABLES LIKE 'wp\\_posts'")
        .unwrap();
    assert_eq!(matched_tables.len(), 1);
    let cols = db
        .query_rows(&mut conn, "SHOW COLUMNS FROM `wp_posts` LIKE 'post_title'")
        .unwrap();
    assert_eq!(cols.len(), 1);

    assert!(!db.has_multisite_tables(&mut conn).unwrap());
    assert_eq!(db.create_multisite_tables(&mut conn).unwrap(), 6);
    assert!(db.has_multisite_tables(&mut conn).unwrap());
    assert_eq!(db.create_blog_tables(&mut conn, 2).unwrap(), 10);
    db.drop_blog_tables(&mut conn, 2).unwrap();

    // 7. Pool probe + cleanup
    let probe = db.probe_pool().unwrap();
    assert!(probe.zero_date_roundtrip);
    drop(conn);
    drop(db);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sqlite_ignores_litestream_internal_tables_during_setup_and_install() {
    let dir = std::env::temp_dir().join(format!(
        "wprs-sqlite-litestream-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("site.sqlite");
    let cfg = DatabaseConfig::sqlite(db_path.to_str().unwrap());

    // Simulate Litestream attaching to an empty database before install.php?step=2 runs.
    let empty = Database::open_empty(&cfg).unwrap().expect("empty db");
    let mut conn = empty.connection().unwrap();
    empty
        .query_rows(
            &mut conn,
            "CREATE TABLE _litestream_seq (id INTEGER PRIMARY KEY, seq INTEGER)",
        )
        .unwrap();
    empty
        .query_rows(&mut conn, "CREATE TABLE _litestream_lock (id INTEGER)")
        .unwrap();
    drop(conn);
    drop(empty);

    // Database::open_empty and Database::initialize_fresh must ignore _litestream_* tables.
    assert!(Database::open_empty(&cfg).unwrap().is_some());
    let created = Database::initialize_fresh(&cfg, |db, mut conn| {
        let ok = db.insert_option_row(
            &mut conn,
            b"wprs_db_version",
            WPRS_DB_VERSION.as_bytes(),
            b"on",
        );
        match ok {
            Ok(true) => (conn, Ok(())),
            Err(e) => (conn, Err(e)),
            _ => (conn, Err(wprs_db::DbError::Query("insert failed"))),
        }
    })
    .unwrap();
    assert_eq!(created, 12);

    let _ = std::fs::remove_dir_all(&dir);
}
