//! Core metadata lazyloader from pinned `wp-includes/class-wp-metadata-lazyloader.php`
//! and `wp-includes/meta.php::wp_metadata_lazyloader`.

use std::collections::BTreeMap;
use std::sync::Arc;
use wprs_hooks::{Callback, deprecated_function, do_action};
use wprs_php::{Key, PhpArray, Value};

use crate::meta_api::{MetaApiContext, update_meta_cache};

/// Error returned by `MetadataLazyloader::queue_objects` / `reset_queue` on invalid type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LazyloaderError {
    pub code: &'static str,
    pub message: &'static str,
}

/// Supported object types for `WP_Metadata_Lazyloader`.
const SUPPORTED_TYPES: &[(&str, &str)] = &[
    ("term", "get_term_metadata"),
    ("comment", "get_comment_metadata"),
    ("blog", "get_blog_metadata"),
];

const CALLBACK_ID: &str = "WP_Metadata_Lazyloader::lazyload_meta_callback";

/// Context providing the singleton `WP_Metadata_Lazyloader` instance.
pub trait LazyloaderContext: MetaApiContext + 'static {
    fn metadata_lazyloader(&mut self) -> &mut MetadataLazyloader;
}

/// `wp-includes/class-wp-metadata-lazyloader.php::WP_Metadata_Lazyloader`.
#[derive(Clone, Debug, Default)]
pub struct MetadataLazyloader {
    /// Queued object IDs per object type, preserving insertion order via `Vec<i64>`
    /// (deduplicated like PHP `$pending_objects[$type][$id] = 1`).
    pending_objects: BTreeMap<String, Vec<i64>>,
}

impl MetadataLazyloader {
    /// `WP_Metadata_Lazyloader::__construct`.
    pub fn new() -> Self {
        Self::default()
    }

    fn filter_for(object_type: &str) -> Option<&'static str> {
        SUPPORTED_TYPES
            .iter()
            .find(|(ty, _)| *ty == object_type)
            .map(|(_, filter)| *filter)
    }

    /// Pending IDs currently queued for `object_type`.
    pub fn pending_ids(&self, object_type: &str) -> &[i64] {
        self.pending_objects
            .get(object_type)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// `WP_Metadata_Lazyloader::queue_objects`.
    pub fn queue_objects<C: LazyloaderContext>(
        ctx: &mut C,
        object_type: &str,
        object_ids: &[i64],
    ) -> Result<(), LazyloaderError> {
        let Some(filter_name) = Self::filter_for(object_type) else {
            return Err(LazyloaderError {
                code: "invalid_object_type",
                message: "Invalid object type.",
            });
        };

        {
            let loader = ctx.metadata_lazyloader();
            let entry = loader
                .pending_objects
                .entry(object_type.to_owned())
                .or_default();
            for &id in object_ids {
                if !entry.contains(&id) {
                    entry.push(id);
                }
            }
        }

        ctx.hooks().add(
            filter_name,
            CALLBACK_ID,
            10,
            Callback {
                function: Arc::new(|ctx: &mut C, args| {
                    let check = args.first().cloned().unwrap_or(Value::Null);
                    let oid = match args.get(1) {
                        Some(Value::Int(n)) => *n,
                        _ => 0,
                    };
                    let mtype = match args.get(4) {
                        Some(Value::String(b)) => String::from_utf8_lossy(b).into_owned(),
                        _ => String::new(),
                    };
                    Self::lazyload_meta_callback(ctx, check, oid, &mtype)
                }),
                accepted_args: 5,
            },
        );

        let mut ids_arr = PhpArray::new();
        for (idx, &id) in object_ids.iter().enumerate() {
            ids_arr.insert(Key::Int(idx as i64), Value::Int(id));
        }
        do_action(
            ctx,
            "metadata_lazyloader_queued_objects",
            &[
                Value::Array(ids_arr),
                Value::String(object_type.as_bytes().to_vec()),
                Value::Object {
                    class: "WP_Metadata_Lazyloader".into(),
                    properties: PhpArray::new(),
                },
            ],
        );

        Ok(())
    }

    /// `WP_Metadata_Lazyloader::reset_queue`.
    pub fn reset_queue<C: LazyloaderContext>(
        ctx: &mut C,
        object_type: &str,
    ) -> Result<(), LazyloaderError> {
        let Some(filter_name) = Self::filter_for(object_type) else {
            return Err(LazyloaderError {
                code: "invalid_object_type",
                message: "Invalid object type.",
            });
        };

        ctx.metadata_lazyloader()
            .pending_objects
            .insert(object_type.to_owned(), Vec::new());
        ctx.hooks().remove(filter_name, CALLBACK_ID, 10);
        Ok(())
    }

    /// `WP_Metadata_Lazyloader::lazyload_term_meta` (deprecated 6.3.0).
    pub fn lazyload_term_meta<C: LazyloaderContext>(ctx: &mut C, check: Value) -> Value {
        deprecated_function(
            ctx,
            b"WP_Metadata_Lazyloader::lazyload_term_meta",
            b"6.3.0",
            b"WP_Metadata_Lazyloader::lazyload_meta_callback",
            ctx.wp_debug(),
        );
        Self::lazyload_meta_callback(ctx, check, 0, "term")
    }

    /// `WP_Metadata_Lazyloader::lazyload_comment_meta` (deprecated 6.3.0).
    pub fn lazyload_comment_meta<C: LazyloaderContext>(ctx: &mut C, check: Value) -> Value {
        deprecated_function(
            ctx,
            b"WP_Metadata_Lazyloader::lazyload_comment_meta",
            b"6.3.0",
            b"WP_Metadata_Lazyloader::lazyload_meta_callback",
            ctx.wp_debug(),
        );
        Self::lazyload_meta_callback(ctx, check, 0, "comment")
    }

    /// `WP_Metadata_Lazyloader::lazyload_meta_callback`.
    pub fn lazyload_meta_callback<C: LazyloaderContext>(
        ctx: &mut C,
        check: Value,
        object_id: i64,
        meta_type: &str,
    ) -> Value {
        let mut object_ids = ctx
            .metadata_lazyloader()
            .pending_objects
            .get(meta_type)
            .cloned()
            .unwrap_or_default();
        if object_ids.is_empty() {
            return check;
        }
        if object_id != 0 && !object_ids.contains(&object_id) {
            object_ids.push(object_id);
        }

        let mut ids_arr = PhpArray::new();
        for (idx, &id) in object_ids.iter().enumerate() {
            ids_arr.insert(Key::Int(idx as i64), Value::Int(id));
        }
        let _ = update_meta_cache(
            ctx,
            &Value::String(meta_type.as_bytes().to_vec()),
            &Value::Array(ids_arr),
        );
        let _ = Self::reset_queue(ctx, meta_type);

        check
    }
}

/// `wp-includes/meta.php::wp_metadata_lazyloader`.
pub fn wp_metadata_lazyloader<C: LazyloaderContext>(ctx: &mut C) -> &mut MetadataLazyloader {
    ctx.metadata_lazyloader()
}
