use std::sync::Arc;
use wprs_cache::ObjectCache;
use wprs_hooks::{Callback, HookContext, Hooks};
use wprs_options::{Flags, OptionError, OptionsContext, Rows, get};
use wprs_php::{Key, PhpArray, Value};

#[derive(Default)]
struct Context {
    hooks: Hooks<Self>,
    utf8: Option<bool>,
    protocols: wprs_formatting::protocols::ProtocolState,
    kses: wprs_formatting::kses::KsesState<<Self as wprs_formatting::utf8::Utf8Context>::Error>,
    entities: wprs_formatting::entities::EntityTables,
    cache: ObjectCache,
    reads: usize,
    multisite: bool,
    external_cache: bool,
    clock: Option<i64>,
    cleanup_calls: Vec<(bool, i64)>,
    cleanup_fail: bool,
}
impl wprs_formatting::utf8::Utf8Context for Context {
    type Error = OptionError;
    fn cached_utf8_charset(&mut self) -> &mut Option<bool> {
        &mut self.utf8
    }
    fn blog_charset(&mut self) -> Result<wprs_php::Value, Self::Error> {
        get(self, "blog_charset", None)
    }
}
impl wprs_formatting::protocols::ProtocolContext for Context {
    fn protocol_state(&mut self) -> &mut wprs_formatting::protocols::ProtocolState {
        &mut self.protocols
    }
}
impl wprs_formatting::url::UrlContext for Context {
    fn url_entity_tables(&self) -> &wprs_formatting::entities::EntityTables {
        &self.entities
    }
}
impl wprs_formatting::escaping::EscapeContext for Context {
    fn entity_tables(&self) -> &wprs_formatting::entities::EntityTables {
        &self.entities
    }
}
impl HookContext for Context {
    fn hooks(&mut self) -> &mut Hooks<Self> {
        &mut self.hooks
    }
}
impl OptionsContext for Context {
    fn cache(&mut self) -> &mut ObjectCache {
        &mut self.cache
    }
    fn option_flags(&self) -> Flags {
        Flags {
            multisite: self.multisite,
            external_cache: self.external_cache,
            ..Flags::default()
        }
    }
    fn option_rows(&mut self, _: Option<&[Vec<u8>]>) -> Result<Rows, OptionError> {
        self.reads += 1;
        Err(OptionError::Database)
    }
    fn option_rows_named(&mut self, _: &[Vec<u8>]) -> Result<Rows, OptionError> {
        panic!("failed alloptions read must stop priming")
    }
    fn option_value(&mut self, _: &[u8]) -> Result<Option<Vec<u8>>, OptionError> {
        panic!("failed alloptions read must stop retrieval")
    }
}
#[test]
fn database_failure_is_explicit_and_does_not_cache_a_missing_option() {
    let mut ctx = Context::default();
    for _ in 0..2 {
        assert_eq!(get(&mut ctx, "subject", None), Err(OptionError::Database));
    }
    assert_eq!(ctx.reads, 2);
}
#[test]
fn deprecated_option_adapter_is_explicitly_unimplemented() {
    let mut ctx = Context::default();
    assert!(matches!(
        get(&mut ctx, "blacklist_keys", None),
        Err(OptionError::Unsupported(_))
    ));
    assert_eq!(ctx.reads, 0);
}

#[test]
fn cached_alloptions_preserves_filter_counts_and_observers() {
    let mut ctx = Context::default();
    let subject = Key::from_bytes(b"42".to_vec());
    let other = Key::from_bytes(b"other".to_vec());
    let stored = Value::String(b"stored".to_vec());
    let mut options = PhpArray::new();
    options.insert(subject.clone(), stored.clone());
    options.insert(other.clone(), Value::Int(17));
    ctx.cache
        .set(
            &Value::String(b"alloptions".to_vec()),
            Value::Array(options.clone()),
            b"options",
            0,
        )
        .unwrap();
    assert_eq!(get(&mut ctx, "42", None), Ok(stored.clone()));
    assert_eq!(ctx.hooks.did_filter("alloptions"), 1);

    let observed = Value::Array(options);
    ctx.hooks.add(
        "all",
        "observe_alloptions",
        10,
        Callback {
            function: Arc::new(move |ctx: &mut Context, args| {
                if args[0] == Value::String(b"alloptions".to_vec()) {
                    assert_eq!(args[1], observed);
                    ctx.hooks.add(
                        "alloptions",
                        "replace_subject",
                        10,
                        Callback {
                            function: Arc::new(|_, args| {
                                let Value::Array(mut options) = args[0].clone() else {
                                    panic!("alloptions must receive the array");
                                };
                                options.insert(Key::Int(42), Value::String(b"filtered".to_vec()));
                                Value::Array(options)
                            }),
                            accepted_args: 1,
                        },
                    );
                }
                Value::Null
            }),
            accepted_args: 3,
        },
    );
    assert_eq!(
        get(&mut ctx, "42", None),
        Ok(Value::String(b"filtered".to_vec()))
    );
    assert_eq!(ctx.hooks.did_filter("alloptions"), 2);
    ctx.hooks.remove_all("all", None);
    assert_eq!(
        get(&mut ctx, "42", None),
        Ok(Value::String(b"filtered".to_vec()))
    );
    ctx.hooks.remove_all("alloptions", None);
    assert_eq!(get(&mut ctx, "42", None), Ok(stored));
    assert_eq!(ctx.hooks.did_filter("alloptions"), 4);
    assert_eq!(ctx.hooks.did_filter("pre_wp_load_alloptions"), 4);
    assert_eq!(ctx.hooks.did_filter("option_42"), 4);
    assert_eq!(ctx.reads, 0);
}

impl wprs_options::OptionsWriteContext for Context {
    fn autoload_candidates(
        &mut self,
        _: &[Vec<u8>],
        _: &[Vec<u8>],
    ) -> Result<Vec<Vec<u8>>, OptionError> {
        panic!("guarded writes must never reach SQL")
    }
    fn set_autoload_rows(&mut self, _: &[Vec<u8>], _: &[u8]) -> Result<bool, OptionError> {
        panic!("guarded writes must never reach SQL")
    }

    fn update_option_row(
        &mut self,
        _: &[u8],
        _: &[u8],
        _: Option<&[u8]>,
    ) -> Result<bool, OptionError> {
        panic!("guarded writes must never reach SQL")
    }

    fn insert_option_row(&mut self, _: &[u8], _: &[u8], _: &[u8]) -> Result<bool, OptionError> {
        panic!("guarded writes must never reach SQL")
    }

    fn option_autoload(&mut self, _: &[u8]) -> Result<Option<Vec<u8>>, OptionError> {
        panic!("guarded names must never reach SQL")
    }
    fn delete_option_row(&mut self, _: &[u8]) -> Result<bool, OptionError> {
        panic!("guarded names must never reach SQL")
    }
}
#[test]
fn protected_and_empty_option_deletions_do_not_touch_database_or_cache() {
    let mut ctx = Context::default();
    for name in ["alloptions", "notoptions", " alloptions "] {
        assert_eq!(
            wprs_options::delete(&mut ctx, name),
            Err(OptionError::ProtectedOption)
        );
    }
    for name in ["", "0", " \t\0"] {
        assert_eq!(wprs_options::delete(&mut ctx, name), Ok(false));
    }
    assert_eq!((ctx.cache.hits, ctx.cache.misses, ctx.reads), (0, 0, 0));
}

#[test]
fn invalid_url_settings_refuse_before_touching_cache_or_sql() {
    use wprs_php::Value;
    let mut ctx = Context::default();
    for name in ["home", "siteurl"] {
        for value in [
            Value::String(b"javascript:invalid".to_vec()),
            Value::String(b"http://".to_vec()),
            Value::String(b"https://\xff".to_vec()),
            Value::Null,
            Value::Array(Default::default()),
        ] {
            assert!(matches!(
                wprs_options::add(&mut ctx, name, value.clone(), &Value::Null),
                Err(OptionError::Unsupported(_))
            ));
            assert!(matches!(
                wprs_options::update(&mut ctx, name, value, &Value::Null),
                Err(OptionError::Unsupported(_))
            ));
        }
    }
    assert_eq!((ctx.cache.hits, ctx.cache.misses, ctx.reads), (0, 0, 0));
}

#[test]
fn autoload_setters_validate_all_names_before_any_database_write() {
    use wprs_php::{Key, PhpArray, Value};
    let mut ctx = Context::default();
    let mut data = PhpArray::new();
    data.insert(Key::String(b"allowed".to_vec()), Value::Bool(true));
    data.insert(Key::String(b"notoptions".to_vec()), Value::Bool(false));
    assert_eq!(
        wprs_options::set_autoload_values(&mut ctx, &data),
        Err(OptionError::ProtectedOption)
    );
    assert!(
        wprs_options::set_options_autoload(&mut ctx, &[], &Value::Null)
            .unwrap()
            .is_empty()
    );
    assert_eq!((ctx.cache.hits, ctx.cache.misses, ctx.reads), (0, 0, 0));
}

impl wprs_options::transients::TransientContext for Context {
    fn unix_time(&self) -> Result<i64, OptionError> {
        self.clock.ok_or(OptionError::Clock)
    }
}
#[test]
fn unported_legacy_transient_hook_refuses_writes_before_side_effects() {
    let mut ctx = Context::default();
    ctx.hooks.add(
        "setted_transient",
        "legacy",
        10,
        wprs_hooks::Callback {
            accepted_args: 3,
            function: std::sync::Arc::new(|_, _| wprs_php::Value::Null),
        },
    );
    assert!(matches!(
        wprs_options::transients::set(
            &mut ctx,
            "subject",
            wprs_php::Value::Int(1),
            &wprs_php::Value::Int(1)
        ),
        Err(OptionError::Unsupported(_))
    ));
    assert_eq!((ctx.cache.hits, ctx.cache.misses, ctx.reads), (0, 0, 0));
}

#[test]
fn multisite_site_option_without_sitemeta_backend_returns_unsupported() {
    use wprs_options::site;
    use wprs_php::Value;
    // This mock `Context` does not override `sitemeta_*` methods, so multisite
    // sitemeta reads/writes fail explicitly with `OptionError::Unsupported`.
    let mut ctx = Context {
        multisite: true,
        ..Context::default()
    };
    assert!(matches!(
        site::get(&mut ctx, "subject", Value::Bool(false)),
        Err(OptionError::Unsupported(_))
    ));
    assert!(matches!(
        site::add(&mut ctx, "subject", Value::Int(1)),
        Err(OptionError::Unsupported(_))
    ));
    assert!(matches!(
        site::update(&mut ctx, "subject", Value::Int(1)),
        Err(OptionError::Unsupported(_))
    ));
    assert!(matches!(
        site::delete(&mut ctx, "subject"),
        Err(OptionError::Unsupported(_))
    ));
    assert!(matches!(
        wprs_options::site::prime(&mut ctx, &["subject"]),
        Err(OptionError::Unsupported(_))
    ));
    assert!(matches!(
        wprs_options::site_transients::get(&mut ctx, "subject"),
        Err(OptionError::Unsupported(_))
    ));
    assert!(matches!(
        wprs_options::site_transients::set(&mut ctx, "subject", Value::Int(1), &Value::Int(1)),
        Err(OptionError::Unsupported(_))
    ));
    assert!(matches!(
        wprs_options::site_transients::delete(&mut ctx, "subject"),
        Err(OptionError::Unsupported(_))
    ));
    assert_eq!(ctx.reads, 0);
}

#[test]
fn unported_legacy_site_transient_hook_refuses_writes_before_side_effects() {
    let mut ctx = Context::default();
    ctx.hooks.add(
        "setted_site_transient",
        "legacy",
        10,
        wprs_hooks::Callback {
            accepted_args: 3,
            function: std::sync::Arc::new(|_, _| wprs_php::Value::Null),
        },
    );
    assert!(matches!(
        wprs_options::site_transients::set(
            &mut ctx,
            "subject",
            wprs_php::Value::Int(1),
            &wprs_php::Value::Int(1)
        ),
        Err(OptionError::Unsupported(_))
    ));
    assert_eq!((ctx.cache.hits, ctx.cache.misses, ctx.reads), (0, 0, 0));
    assert_eq!(ctx.hooks.did_filter("pre_set_site_transient_subject"), 0);
}

#[test]
fn invalid_email_settings_refuse_writes_without_diagnostic_fallback() {
    use wprs_php::Value;
    for name in ["admin_email", "new_admin_email"] {
        let mut ctx = Context::default();
        assert!(matches!(
            wprs_options::add(
                &mut ctx,
                name,
                Value::String(b"invalid".to_vec()),
                &Value::Bool(false)
            ),
            Err(OptionError::Unsupported(_))
        ));
        assert_eq!((ctx.cache.hits, ctx.cache.misses, ctx.reads), (0, 0, 0));
    }
}

#[test]
fn site_name_invalid_text_and_coercion_refuse_before_database_or_cache_access() {
    use wprs_php::{PhpArray, Value};
    for name in ["blogname", "blogdescription"] {
        let mut ctx = Context::default();
        for value in [Value::String(vec![0xff]), Value::Array(PhpArray::new())] {
            assert!(matches!(
                wprs_options::add(&mut ctx, name, value.clone(), &Value::Null),
                Err(OptionError::Unsupported(_))
            ));
            assert!(matches!(
                wprs_options::update(&mut ctx, name, value, &Value::Null),
                Err(OptionError::Unsupported(_))
            ));
        }
        assert_eq!((ctx.cache.hits, ctx.cache.misses, ctx.reads), (0, 0, 0));
    }
}

#[test]
fn site_name_charset_lookup_failure_keeps_database_error_and_prevents_writes() {
    use wprs_php::Value;
    for update in [false, true] {
        let mut ctx = Context::default();
        let result = if update {
            wprs_options::update(
                &mut ctx,
                "blogname",
                Value::String(b"<name>".to_vec()),
                &Value::Null,
            )
        } else {
            wprs_options::add(
                &mut ctx,
                "blogname",
                Value::String(b"<name>".to_vec()),
                &Value::Null,
            )
        };
        assert_eq!(result, Err(OptionError::Database));
        assert_eq!(ctx.reads, 1);
        assert_eq!(ctx.utf8, None);
        assert_eq!(ctx.hooks.did_filter("esc_html"), 0);
        assert_eq!(ctx.hooks.did_filter("sanitize_option_blogname"), 0);
    }
}

impl wprs_options::transients::TransientCleanupContext for Context {
    fn delete_expired_rows(&mut self, site: bool, before: i64) -> Result<(), OptionError> {
        self.cleanup_calls.push((site, before));
        if self.cleanup_fail {
            Err(OptionError::Database)
        } else {
            Ok(())
        }
    }
}
#[test]
fn bulk_transient_cleanup_respects_external_cache_force_and_multisite() {
    use wprs_options::transients::delete_expired;
    let mut ctx = Context {
        external_cache: true,
        ..Context::default()
    };
    assert_eq!(delete_expired(&mut ctx, false), Ok(()));
    assert_eq!(delete_expired(&mut ctx, true), Err(OptionError::Clock));
    assert!(ctx.cleanup_calls.is_empty());
    ctx.clock = Some(42);
    assert_eq!(delete_expired(&mut ctx, true), Ok(()));
    assert_eq!(ctx.cleanup_calls, [(false, 42), (true, 42)]);
    assert_eq!((ctx.reads, ctx.cache.hits, ctx.cache.misses), (0, 0, 0));
    // On multisite, delete_expired runs blog-level transient cleanup (site
    // transients live in wp_sitemeta).
    ctx.multisite = true;
    assert_eq!(delete_expired(&mut ctx, true), Ok(()));
    assert_eq!(ctx.cleanup_calls, [(false, 42), (true, 42), (false, 42)]);
}
#[test]
fn bulk_transient_cleanup_attempts_both_source_queries_even_if_first_fails() {
    let mut ctx = Context {
        clock: Some(42),
        cleanup_fail: true,
        ..Context::default()
    };
    assert_eq!(
        wprs_options::transients::delete_expired(&mut ctx, false),
        Err(OptionError::Database)
    );
    assert_eq!(ctx.cleanup_calls, [(false, 42), (true, 42)]);
}

#[test]
fn invalid_path_and_list_settings_refuse_before_writes() {
    use wprs_php::Value;
    let mut ctx = Context::default();
    for name in [
        "permalink_structure",
        "category_base",
        "tag_base",
        "moderation_keys",
        "disallowed_keys",
    ] {
        for value in [
            Value::String(b"a\xff".to_vec()),
            Value::Null,
            Value::Array(Default::default()),
        ] {
            assert!(matches!(
                wprs_options::add(&mut ctx, name, value.clone(), &Value::Null),
                Err(OptionError::Unsupported(_))
            ));
            assert!(matches!(
                wprs_options::update(&mut ctx, name, value, &Value::Null),
                Err(OptionError::Unsupported(_))
            ));
        }
    }
    for value in ["/static/", "%a/b%", "%%", "%missing", "https://example.com"] {
        assert!(matches!(
            wprs_options::add(
                &mut ctx,
                "permalink_structure",
                Value::String(value.as_bytes().to_vec()),
                &Value::Null
            ),
            Err(OptionError::Unsupported(_))
        ));
    }
    assert_eq!((ctx.cache.hits, ctx.cache.misses, ctx.reads), (0, 0, 0));
}

#[test]
fn text_sanitizer_preserves_charset_database_errors_and_skips_empty_or_array_inputs() {
    use wprs_php::Value;
    let mut ctx = Context::default();
    assert_eq!(
        wprs_formatting::text::sanitize_text_field(&mut ctx, Value::Array(Default::default()))
            .unwrap(),
        Value::String(Vec::new())
    );
    assert_eq!(
        wprs_formatting::text::sanitize_text_field(&mut ctx, Value::Null).unwrap(),
        Value::String(Vec::new())
    );
    assert_eq!(ctx.reads, 0);
    let error =
        wprs_formatting::text::sanitize_text_field(&mut ctx, Value::String(b"text".to_vec()))
            .unwrap_err();
    assert!(matches!(
        error,
        wprs_formatting::escaping::EscapeError::Context(OptionError::Database)
    ));
    assert_eq!(ctx.utf8, None);
}

impl wprs_formatting::OptionSanitizeContext for Context {}

impl wprs_formatting::kses::KsesContext for Context {
    fn kses_state(&mut self) -> &mut wprs_formatting::kses::KsesState<Self::Error> {
        &mut self.kses
    }
}

#[test]
fn kses_callback_database_failure_stops_filters_and_option_writes() {
    use std::sync::Arc;
    use wprs_hooks::{Callback, Registry};
    use wprs_php::Value;
    for name in [
        "date_format",
        "time_format",
        "mailserver_url",
        "mailserver_login",
        "mailserver_pass",
        "upload_path",
    ] {
        for update in [false, true] {
            let mut registry = Registry::default();
            wprs_formatting::kses::register_defaults(&mut registry);
            // Force the charset-dependent less-than callback after strip_tags,
            // then exercise both same-priority and later-priority aborts.
            registry.add(
                "pre_kses",
                "inject",
                1,
                Callback {
                    accepted_args: 1,
                    function: Arc::new(|_, _| Value::String(b"<".to_vec())),
                },
            );
            for priority in [10, 20] {
                registry.add(
                    "pre_kses",
                    "must-not-run",
                    priority,
                    Callback {
                        accepted_args: 1,
                        function: Arc::new(|_, _| {
                            panic!("callbacks must stop after charset failure")
                        }),
                    },
                );
            }
            let mut ctx = Context {
                hooks: Hooks::new(Arc::new(registry)),
                ..Context::default()
            };
            let value = Value::String(b"setting".to_vec());
            let result = if update {
                wprs_options::update(&mut ctx, name, value, &Value::Null)
            } else {
                wprs_options::add(&mut ctx, name, value, &Value::Null)
            };
            assert_eq!(
                result,
                Err(OptionError::Database),
                "{name}, update={update}"
            );
            assert_eq!(ctx.reads, 1);
            assert!(!ctx.hooks.is_aborted());
            assert!(!ctx.hooks.doing(None));
            assert_eq!(ctx.hooks.did_filter("block_parser_class"), 0);
            assert_eq!(ctx.hooks.did_filter(&format!("sanitize_option_{name}")), 0);
            assert_eq!(
                wprs_hooks::apply_filters(&mut ctx, "unrelated", Value::Int(3), &[]),
                Value::Int(3)
            );
        }
    }
}
