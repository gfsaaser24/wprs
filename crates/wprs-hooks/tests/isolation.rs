use std::sync::Arc;
use wprs_hooks::{Callback, HookContext, Hooks, Registry, apply_filters, do_action};
use wprs_php::Value;

struct Ctx {
    hooks: Hooks<Self>,
    seen: usize,
}
impl HookContext for Ctx {
    fn hooks(&mut self) -> &mut Hooks<Self> {
        &mut self.hooks
    }
}

#[test]
fn all_receives_filter_arguments_and_can_register_the_named_callback() {
    let mut ctx = Ctx {
        hooks: Hooks::default(),
        seen: 0,
    };
    let input = Value::String(b"input".to_vec());
    let extra = [Value::Int(7)];
    assert_eq!(
        apply_filters(&mut ctx, "subject", input.clone(), &extra),
        input
    );
    assert_eq!(ctx.hooks.did_filter("subject"), 1);
    ctx.hooks.add(
        "all",
        "install",
        10,
        Callback {
            accepted_args: 0,
            function: Arc::new(|ctx: &mut Ctx, args| {
                assert_eq!(ctx.hooks.current(), Some("subject"));
                assert_eq!(ctx.hooks.did_filter("subject"), 2);
                assert_eq!(
                    args,
                    [
                        Value::String(b"subject".to_vec()),
                        Value::String(b"input".to_vec()),
                        Value::Int(7)
                    ]
                );
                ctx.hooks.add(
                    "subject",
                    "named",
                    10,
                    Callback {
                        accepted_args: 2,
                        function: Arc::new(|ctx, args| {
                            assert_eq!(ctx.hooks.current(), Some("subject"));
                            assert_eq!(args, [Value::String(b"input".to_vec()), Value::Int(7)]);
                            Value::Int(8)
                        }),
                    },
                );
                Value::Null
            }),
        },
    );
    assert_eq!(
        apply_filters(&mut ctx, "subject", input, &extra),
        Value::Int(8)
    );
    assert_eq!(ctx.hooks.current(), None);
}

#[test]
fn shared_boot_registry_does_not_share_request_registrations_counts_or_state() {
    let mut registry = Registry::default();
    registry.add(
        "subject",
        "base",
        10,
        Callback {
            accepted_args: 1,
            function: Arc::new(|ctx: &mut Ctx, args| {
                ctx.seen += 1;
                if ctx.seen == 1 {
                    ctx.hooks.remove("subject", "base", 10);
                    ctx.hooks.add(
                        "subject",
                        "overlay",
                        20,
                        Callback {
                            accepted_args: 1,
                            function: Arc::new(|_, _| Value::Int(999)),
                        },
                    );
                }
                args[0].clone()
            }),
        },
    );
    let registry = Arc::new(registry);
    let mut first = Ctx {
        hooks: Hooks::new(Arc::clone(&registry)),
        seen: 0,
    };
    let mut second = Ctx {
        hooks: Hooks::new(registry),
        seen: 0,
    };
    assert_eq!(
        apply_filters(&mut first, "subject", Value::Int(7), &[]),
        Value::Int(7)
    );
    assert_eq!(
        apply_filters(&mut first, "subject", Value::Int(7), &[]),
        Value::Int(999)
    );
    assert_eq!(second.seen, 0);
    assert_eq!(second.hooks.did_filter("subject"), 0);
    assert_eq!(
        second.hooks.has("subject", Some("base"), None),
        Value::Int(10)
    );
    assert_eq!(
        second.hooks.has("subject", Some("overlay"), None),
        Value::Bool(false)
    );
    assert_eq!(
        apply_filters(&mut second, "subject", Value::Int(8), &[]),
        Value::Int(8)
    );
    assert_eq!(first.seen, 1);
    assert_eq!(second.seen, 1);
    assert_eq!(first.hooks.did_filter("subject"), 2);
    assert_eq!(second.hooks.did_filter("subject"), 1);
    assert_eq!(first.hooks.current(), None);
    assert_eq!(second.hooks.current(), None);
}

#[test]
fn request_context_and_frozen_registry_can_move_between_worker_threads() {
    let mut registry = Registry::default();
    registry.add(
        "action",
        "count",
        10,
        Callback {
            accepted_args: 0,
            function: Arc::new(|ctx: &mut Ctx, args| {
                assert!(args.is_empty());
                ctx.seen += 1;
                Value::Null
            }),
        },
    );
    let registry = Arc::new(registry);
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let registry = Arc::clone(&registry);
            std::thread::spawn(move || {
                let mut ctx = Ctx {
                    hooks: Hooks::new(registry),
                    seen: 0,
                };
                for _ in 0..100 {
                    do_action(&mut ctx, "action", &[]);
                }
                assert_eq!(ctx.hooks.did_action("action"), 100);
                assert!(!ctx.hooks.doing(None));
                ctx.seen
            })
        })
        .collect();
    for thread in threads {
        assert_eq!(thread.join().unwrap(), 100);
    }
}

#[test]
fn action_unwraps_the_legacy_single_object_array_argument() {
    use wprs_php::{Key, PhpArray};
    let mut registry = Registry::default();
    registry.add(
        "action",
        "object",
        10,
        Callback {
            accepted_args: 1,
            function: Arc::new(|ctx: &mut Ctx, args| {
                assert!(matches!(&args[0], Value::Object { class, .. } if class == "Example"));
                ctx.seen += 1;
                Value::Null
            }),
        },
    );
    let mut ctx = Ctx {
        hooks: Hooks::new(Arc::new(registry)),
        seen: 0,
    };
    let mut wrapper = PhpArray::new();
    wrapper.insert(
        Key::Int(0),
        Value::Object {
            class: "Example".into(),
            properties: PhpArray::new(),
        },
    );
    do_action(&mut ctx, "action", &[Value::Array(wrapper)]);
    assert_eq!(ctx.seen, 1);
}

#[test]
fn abort_from_all_skips_named_callbacks_and_unwinds_nested_dispatch() {
    use wprs_hooks::apply_filters;
    let mut registry = Registry::default();
    registry.add(
        "all",
        "abort",
        10,
        Callback {
            accepted_args: 1,
            function: Arc::new(|ctx: &mut Ctx, _| {
                ctx.hooks.abort();
                do_action(ctx, "nested", &[]);
                Value::Null
            }),
        },
    );
    for name in ["subject", "nested"] {
        registry.add(
            name,
            "must-not-run",
            10,
            Callback {
                accepted_args: 1,
                function: Arc::new(|_, _| panic!("aborted callbacks must not run")),
            },
        );
    }
    let registry = Arc::new(registry);
    let mut ctx = Ctx {
        hooks: Hooks::new(Arc::clone(&registry)),
        seen: 0,
    };
    assert_eq!(
        apply_filters(&mut ctx, "subject", Value::Int(7), &[]),
        Value::Int(7)
    );
    assert!(ctx.hooks.is_aborted());
    assert!(!ctx.hooks.doing(None));
    assert_eq!(ctx.hooks.did_action("nested"), 0);
    assert!(!Hooks::new(registry).is_aborted());
    ctx.hooks.resume();
    ctx.hooks.remove_all("all", None);
    assert_eq!(
        apply_filters(&mut ctx, "other", Value::Int(8), &[]),
        Value::Int(8)
    );
    assert!(!ctx.hooks.doing(None));
}
