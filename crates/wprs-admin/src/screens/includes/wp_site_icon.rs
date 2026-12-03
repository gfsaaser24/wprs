//! Ported `WP_Site_Icon` (`wp-admin/includes/class-wp-site-icon.php`).

use crate::Ctx;
use std::sync::{Arc, Mutex};
use wprs_hooks::{Callback, HookContext, apply_filters};
use wprs_media::image::wp_getimagesize;
use wprs_php::{Key, PhpArray, Value};
use wprs_theme::attachment::wp_get_attachment_url;

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn push_arr(arr: &mut PhpArray, v: Value) {
    let idx = arr.iter().count() as i64;
    arr.insert(Key::Int(idx), v);
}

fn wp_basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Port of `wp-admin/includes/class-wp-site-icon.php::WP_Site_Icon`.
#[derive(Debug, Clone)]
pub(crate) struct WpSiteIcon {
    pub min_size: i64,
    pub page_crop: i64,
    pub site_icon_sizes: Vec<i64>,
}

impl Default for WpSiteIcon {
    fn default() -> Self {
        Self {
            min_size: 512,
            page_crop: 512,
            site_icon_sizes: vec![270, 192, 180, 64, 32],
        }
    }
}

impl WpSiteIcon {
    /// `WP_Site_Icon::__construct()`.
    ///
    /// Registers `delete_attachment` -> `delete_attachment_data` and
    /// `get_post_metadata` -> `get_post_metadata` (priority 10, 4 args).
    pub(crate) fn new(ctx: &mut Ctx) -> Self {
        let icon = Self::default();
        ctx.hooks().add(
            "delete_attachment",
            "WP_Site_Icon::delete_attachment_data",
            10,
            Callback {
                accepted_args: 1,
                function: Arc::new(|_, _| Value::Null),
            },
        );
        ctx.hooks().add(
            "get_post_metadata",
            "WP_Site_Icon::get_post_metadata",
            10,
            Callback {
                accepted_args: 4,
                function: Arc::new(|_, args| args.first().cloned().unwrap_or(Value::Null)),
            },
        );
        icon
    }

    /// Remove the hooks registered by `new()`.
    pub(crate) fn unregister_hooks(ctx: &mut Ctx) {
        ctx.hooks().remove(
            "delete_attachment",
            "WP_Site_Icon::delete_attachment_data",
            10,
        );
        ctx.hooks()
            .remove("get_post_metadata", "WP_Site_Icon::get_post_metadata", 10);
        ctx.hooks().remove(
            "intermediate_image_sizes",
            "WP_Site_Icon::intermediate_image_sizes",
            10,
        );
    }

    /// `WP_Site_Icon::create_attachment_object( $cropped, $parent_attachment_id )`.
    pub(crate) fn create_attachment_object(
        &self,
        ctx: &mut Ctx,
        cropped: &str,
        parent_attachment_id: i64,
    ) -> PhpArray {
        let parent_url = wp_get_attachment_url(ctx, parent_attachment_id)
            .ok()
            .flatten()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        let cropped_base = wp_basename(cropped);
        let parent_base = wp_basename(&parent_url);
        let url = if !parent_base.is_empty() {
            parent_url.replace(parent_base, cropped_base)
        } else {
            cropped_base.to_string()
        };

        let image_type = std::fs::read(cropped)
            .ok()
            .and_then(|bytes| wp_getimagesize(&bytes))
            .map(|info| info.mime.to_string())
            .unwrap_or_else(|| "image/jpeg".to_string());

        let mut attachment = PhpArray::new();
        attachment.insert(key("ID"), Value::Int(parent_attachment_id));
        attachment.insert(key("post_title"), text(cropped_base));
        attachment.insert(key("post_content"), text(&url));
        attachment.insert(key("post_mime_type"), text(&image_type));
        attachment.insert(key("guid"), text(&url));
        attachment.insert(key("context"), text("site-icon"));
        attachment
    }

    /// Applies `site_icon_attachment_metadata` filter as in `WP_Site_Icon::insert_attachment()`.
    pub(crate) fn filter_attachment_metadata(&self, ctx: &mut Ctx, metadata: Value) -> Value {
        apply_filters(ctx, "site_icon_attachment_metadata", metadata, &[])
    }

    fn filtered_sizes(&mut self, ctx: &mut Ctx) -> Vec<i64> {
        let mut arr = PhpArray::new();
        for &sz in &self.site_icon_sizes {
            push_arr(&mut arr, Value::Int(sz));
        }
        let filtered = apply_filters(ctx, "site_icon_image_sizes", Value::Array(arr), &[]);
        if let Value::Array(a) = filtered {
            self.site_icon_sizes = a.iter().map(|(_, v)| v.to_int()).collect();
        }
        self.site_icon_sizes.clone()
    }

    /// `WP_Site_Icon::additional_sizes( $sizes = array() )`.
    pub(crate) fn additional_sizes(&mut self, ctx: &mut Ctx, sizes: &PhpArray) -> PhpArray {
        let mut site_sizes = self.filtered_sizes(ctx);
        // PHP natsort() + array_reverse(): natural sort on decimal strings ascending, then reversed.
        site_sizes.sort_by(|a, b| natcmp(&a.to_string(), &b.to_string()));
        site_sizes.reverse();
        self.site_icon_sizes = site_sizes.clone();

        let mut only_crop_sizes = PhpArray::new();
        for (name, size_array) in sizes.iter() {
            if let Value::Array(sa) = size_array
                && sa
                    .get(&key("crop"))
                    .is_some_and(|v| !matches!(v, Value::Null))
            {
                only_crop_sizes.insert(name.clone(), size_array.clone());
            }
        }

        for size in &site_sizes {
            if *size < self.min_size {
                let mut entry = PhpArray::new();
                // Preserve WordPress core's trailing space in 'width ' key (class-wp-site-icon.php:174).
                entry.insert(key("width "), Value::Int(*size));
                entry.insert(key("height"), Value::Int(*size));
                entry.insert(key("crop"), Value::Bool(true));
                only_crop_sizes.insert(key(&format!("site_icon-{size}")), Value::Array(entry));
            }
        }

        only_crop_sizes
    }

    /// `WP_Site_Icon::intermediate_image_sizes( $sizes = array() )`.
    pub(crate) fn intermediate_image_sizes(
        &mut self,
        ctx: &mut Ctx,
        mut sizes: Vec<String>,
    ) -> Vec<String> {
        let site_sizes = self.filtered_sizes(ctx);
        for size in site_sizes {
            sizes.push(format!("site_icon-{size}"));
        }
        sizes
    }

    /// `WP_Site_Icon::delete_attachment_data( $post_id )`.
    pub(crate) fn delete_attachment_data(ctx: &mut Ctx, post_id: i64) -> bool {
        let site_icon_id = wprs_options::get(ctx, "site_icon", None)
            .ok()
            .map(|v| v.to_int())
            .unwrap_or(0);
        if site_icon_id != 0 && post_id == site_icon_id {
            let _ = wprs_options::delete(ctx, "site_icon");
            return true;
        }
        false
    }

    /// `WP_Site_Icon::get_post_metadata( $value, $post_id, $meta_key, $single )`.
    pub(crate) fn get_post_metadata(
        &self,
        ctx: &mut Ctx,
        value: Value,
        post_id: i64,
        meta_key: &str,
        single: bool,
    ) -> Value {
        if single && meta_key == "_wp_attachment_backup_sizes" {
            let site_icon_id = wprs_options::get(ctx, "site_icon", None)
                .ok()
                .map(|v| v.to_int())
                .unwrap_or(0);
            if post_id == site_icon_id {
                let sizes_shared = Arc::new(Mutex::new(self.site_icon_sizes.clone()));
                ctx.hooks().add(
                    "intermediate_image_sizes",
                    "WP_Site_Icon::intermediate_image_sizes",
                    10,
                    Callback {
                        accepted_args: 1,
                        function: Arc::new(move |_, args| {
                            let mut out = match args.first() {
                                Some(Value::Array(a)) => a.clone(),
                                _ => PhpArray::new(),
                            };
                            let szs = sizes_shared.lock().unwrap().clone();
                            for sz in szs {
                                push_arr(&mut out, text(&format!("site_icon-{sz}")));
                            }
                            Value::Array(out)
                        }),
                    },
                );
            }
        }
        value
    }
}

/// Natural comparison matching PHP's `strnatcmp` for numeric strings.
fn natcmp(a: &str, b: &str) -> std::cmp::Ordering {
    match (a.parse::<i64>(), b.parse::<i64>()) {
        (Ok(na), Ok(nb)) => na.cmp(&nb),
        _ => a.cmp(b),
    }
}
