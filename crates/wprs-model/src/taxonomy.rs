//! Core Taxonomy API helpers from pinned `wp-includes/taxonomy.php` and
//! `wp-includes/post.php::_get_custom_object_labels`:
//! `taxonomy_exists`, `is_taxonomy_hierarchical`, `is_taxonomy_viewable`,
//! `get_taxonomies`, `is_object_in_taxonomy`, `register_taxonomy`,
//! `unregister_taxonomy`, `register_taxonomy_for_object_type`,
//! `unregister_taxonomy_for_object_type`, `_get_custom_object_labels`,
//! `get_taxonomy_labels`, `register_term_meta`, `unregister_term_meta`,
//! `sanitize_term_field`, `sanitize_term`, `get_term_field`, `get_term_to_edit`,
//! `term_is_ancestor_of`, `_get_term_children`, `wp_defer_term_counting`,
//! `wp_cache_set_terms_last_changed`, `wp_check_term_meta_support_prefilter`,
//! `wp_get_split_terms`, `wp_get_split_term`, `update_term_cache`,
//! `wp_lazyload_term_meta`.

use std::collections::{HashMap, HashSet};
use wprs_cache::ObjectCache;
use wprs_formatting::{
    escaping::{EscapeContext, EscapeError, esc_attr, esc_html, esc_js},
    query_arg::wp_parse_args,
    slug::sanitize_title_with_dashes,
};
use wprs_hooks::{
    HookContext, apply_filters, do_action, doing_it_wrong, wp_cache_set_last_changed,
};
use wprs_php::{Key, PhpArray, Value, functions_php::wp_filter_object_list};

use crate::{
    meta_api::{MetaApiContext, register_meta, unregister_meta_key},
    meta_lazyloader::{LazyloaderContext, MetadataLazyloader},
    registry::post_type,
};

fn put(arr: &mut PhpArray, key: &str, value: Value) {
    arr.insert(Key::from_bytes(key.as_bytes().to_vec()), value);
}

fn push_seq(arr: &mut PhpArray, value: Value) {
    let idx = arr.iter().count() as i64;
    arr.insert(Key::Int(idx), value);
}

/// Error returned by `register_taxonomy` / `unregister_taxonomy` (mirrors `WP_Error`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxonomyError {
    pub code: &'static str,
    pub message: &'static str,
}

/// Full runtime representation of a registered `WP_Taxonomy` object.
#[derive(Clone, Debug)]
pub struct TaxonomyObject {
    pub name: Vec<u8>,
    pub label: Vec<u8>,
    pub labels: PhpArray,
    pub description: Vec<u8>,
    pub public: bool,
    pub publicly_queryable: bool,
    pub hierarchical: bool,
    pub show_ui: bool,
    pub show_in_menu: bool,
    pub show_in_nav_menus: bool,
    pub show_tagcloud: bool,
    pub show_in_quick_edit: bool,
    pub show_admin_column: bool,
    pub meta_box_cb: Value,
    pub meta_box_sanitize_cb: Value,
    pub object_type: Vec<Vec<u8>>,
    pub cap: PhpArray,
    pub rewrite: Value,
    pub query_var: Value,
    pub update_count_callback: Value,
    pub show_in_rest: bool,
    pub rest_base: Value,
    pub rest_namespace: Value,
    pub rest_controller_class: Value,
    pub rest_controller: Value,
    pub default_term: Value,
    pub sort: Value,
    pub args: Value,
    pub builtin: bool,
}

impl TaxonomyObject {
    /// Convert to a `Value::Object` (`WP_Taxonomy`) for filter/list operations.
    pub fn to_value(&self) -> Value {
        let mut properties = PhpArray::new();
        put(&mut properties, "name", Value::String(self.name.clone()));
        put(&mut properties, "label", Value::String(self.label.clone()));
        put(
            &mut properties,
            "labels",
            Value::Object {
                class: "stdClass".to_owned(),
                properties: self.labels.clone(),
            },
        );
        put(
            &mut properties,
            "description",
            Value::String(self.description.clone()),
        );
        put(&mut properties, "public", Value::Bool(self.public));
        put(
            &mut properties,
            "publicly_queryable",
            Value::Bool(self.publicly_queryable),
        );
        put(
            &mut properties,
            "hierarchical",
            Value::Bool(self.hierarchical),
        );
        put(&mut properties, "show_ui", Value::Bool(self.show_ui));
        put(
            &mut properties,
            "show_in_menu",
            Value::Bool(self.show_in_menu),
        );
        put(
            &mut properties,
            "show_in_nav_menus",
            Value::Bool(self.show_in_nav_menus),
        );
        put(
            &mut properties,
            "show_tagcloud",
            Value::Bool(self.show_tagcloud),
        );
        put(
            &mut properties,
            "show_in_quick_edit",
            Value::Bool(self.show_in_quick_edit),
        );
        put(
            &mut properties,
            "show_admin_column",
            Value::Bool(self.show_admin_column),
        );
        put(&mut properties, "meta_box_cb", self.meta_box_cb.clone());
        put(
            &mut properties,
            "meta_box_sanitize_cb",
            self.meta_box_sanitize_cb.clone(),
        );
        let mut obj_types = PhpArray::new();
        for ot in &self.object_type {
            push_seq(&mut obj_types, Value::String(ot.clone()));
        }
        put(&mut properties, "object_type", Value::Array(obj_types));
        put(
            &mut properties,
            "cap",
            Value::Object {
                class: "stdClass".to_owned(),
                properties: self.cap.clone(),
            },
        );
        put(&mut properties, "rewrite", self.rewrite.clone());
        put(&mut properties, "query_var", self.query_var.clone());
        put(
            &mut properties,
            "update_count_callback",
            self.update_count_callback.clone(),
        );
        put(
            &mut properties,
            "show_in_rest",
            Value::Bool(self.show_in_rest),
        );
        put(&mut properties, "rest_base", self.rest_base.clone());
        put(
            &mut properties,
            "rest_namespace",
            self.rest_namespace.clone(),
        );
        put(
            &mut properties,
            "rest_controller_class",
            self.rest_controller_class.clone(),
        );
        put(
            &mut properties,
            "rest_controller",
            self.rest_controller.clone(),
        );
        put(&mut properties, "default_term", self.default_term.clone());
        put(&mut properties, "sort", self.sort.clone());
        put(&mut properties, "args", self.args.clone());
        put(&mut properties, "_builtin", Value::Bool(self.builtin));
        Value::Object {
            class: "WP_Taxonomy".to_owned(),
            properties,
        }
    }

    /// Convert to a `Value::Array` matching `(array) $taxonomy_object` for hooks.
    pub fn to_array(&self) -> Value {
        match self.to_value() {
            Value::Object { properties, .. } => Value::Array(properties),
            _ => unreachable!(),
        }
    }

    /// `WP_Taxonomy::__construct( $taxonomy, $object_type, $args = array() )`.
    pub fn new<C: HookContext>(
        ctx: &mut C,
        taxonomy: &[u8],
        object_type: &Value,
        args_in: &Value,
        is_admin: bool,
        permalink_structure: &[u8],
    ) -> Self {
        let mut obj = Self {
            name: taxonomy.to_vec(),
            label: Vec::new(),
            labels: PhpArray::new(),
            description: Vec::new(),
            public: true,
            publicly_queryable: true,
            hierarchical: false,
            show_ui: true,
            show_in_menu: true,
            show_in_nav_menus: true,
            show_tagcloud: true,
            show_in_quick_edit: true,
            show_admin_column: false,
            meta_box_cb: Value::Null,
            meta_box_sanitize_cb: Value::Null,
            object_type: Vec::new(),
            cap: PhpArray::new(),
            rewrite: Value::Bool(true),
            query_var: Value::String(taxonomy.to_vec()),
            update_count_callback: Value::String(Vec::new()),
            show_in_rest: false,
            rest_base: Value::Bool(false),
            rest_namespace: Value::Bool(false),
            rest_controller_class: Value::Bool(false),
            rest_controller: Value::Null,
            default_term: Value::Null,
            sort: Value::Null,
            args: Value::Null,
            builtin: false,
        };
        obj.set_props(ctx, object_type, args_in, is_admin, permalink_structure);
        obj
    }

    /// `WP_Taxonomy::set_props( $object_type, $args )`.
    pub fn set_props<C: HookContext>(
        &mut self,
        ctx: &mut C,
        object_type: &Value,
        args_in: &Value,
        is_admin: bool,
        permalink_structure: &[u8],
    ) {
        let taxonomy = self.name.clone();
        let parsed_args = wp_parse_args(ctx, args_in, &Value::Array(PhpArray::new()));

        let mut obj_type_arr = PhpArray::new();
        match object_type {
            Value::Array(arr) => {
                for (_, v) in arr.iter() {
                    push_seq(&mut obj_type_arr, v.clone());
                }
            }
            Value::Null => {}
            other => push_seq(&mut obj_type_arr, other.clone()),
        }

        let filtered = apply_filters(
            ctx,
            "register_taxonomy_args",
            Value::Array(parsed_args),
            &[
                Value::String(taxonomy.clone()),
                Value::Array(obj_type_arr.clone()),
            ],
        );
        let dyn_hook = format!(
            "register_{}_taxonomy_args",
            String::from_utf8_lossy(&taxonomy)
        );
        let filtered = apply_filters(
            ctx,
            &dyn_hook,
            filtered,
            &[
                Value::String(taxonomy.clone()),
                Value::Array(obj_type_arr.clone()),
            ],
        );

        let args = match filtered {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };

        let get_arg = |k: &str| args.get_bytes(k.as_bytes()).cloned();

        let raw_public = get_arg("public").unwrap_or(Value::Bool(true));
        let public = raw_public.to_bool();
        let raw_queryable = match get_arg("publicly_queryable") {
            None | Some(Value::Null) => raw_public,
            Some(v) => v,
        };
        let publicly_queryable = raw_queryable.to_bool();
        let queryable_not_false = !matches!(raw_queryable, Value::Bool(false));
        let hierarchical = get_arg("hierarchical").is_some_and(|v| v.to_bool());
        let description = get_arg("description")
            .map(|v| v.to_string_bytes())
            .unwrap_or_default();

        let raw_qv = get_arg("query_var").unwrap_or_else(|| Value::String(taxonomy.clone()));
        let query_var =
            if !matches!(raw_qv, Value::Bool(false)) && (is_admin || queryable_not_false) {
                if matches!(raw_qv, Value::Bool(true)) {
                    Value::String(taxonomy.clone())
                } else {
                    let s = sanitize_title_with_dashes::<()>(&raw_qv.to_string_bytes(), false)
                        .unwrap_or_default();
                    Value::String(s)
                }
            } else {
                Value::Bool(false)
            };

        let raw_rewrite = get_arg("rewrite").unwrap_or(Value::Bool(true));
        let rewrite = if !matches!(raw_rewrite, Value::Bool(false))
            && (is_admin || !permalink_structure.is_empty())
        {
            let mut rw_defaults = PhpArray::new();
            put(&mut rw_defaults, "with_front", Value::Bool(true));
            put(&mut rw_defaults, "hierarchical", Value::Bool(false));
            put(&mut rw_defaults, "ep_mask", Value::Int(0));
            let mut rw = wp_parse_args(ctx, &raw_rewrite, &Value::Array(rw_defaults));
            if is_empty_key(&rw, "slug") {
                let s = sanitize_title_with_dashes::<()>(&taxonomy, false).unwrap_or_default();
                put(&mut rw, "slug", Value::String(s));
            }
            Value::Array(rw)
        } else {
            raw_rewrite
        };

        let show_ui = match get_arg("show_ui") {
            None | Some(Value::Null) => public,
            Some(v) => v.to_bool(),
        };
        let show_in_menu = match get_arg("show_in_menu") {
            None | Some(Value::Null) => show_ui,
            Some(v) => show_ui && v.to_bool(),
        };
        let show_in_nav_menus = match get_arg("show_in_nav_menus") {
            None | Some(Value::Null) => public,
            Some(v) => v.to_bool(),
        };
        let show_tagcloud = match get_arg("show_tagcloud") {
            None | Some(Value::Null) => show_ui,
            Some(v) => v.to_bool(),
        };
        let show_in_quick_edit = match get_arg("show_in_quick_edit") {
            None | Some(Value::Null) => show_ui,
            Some(v) => v.to_bool(),
        };
        let show_admin_column = get_arg("show_admin_column").is_some_and(|v| v.to_bool());
        let show_in_rest = get_arg("show_in_rest").is_some_and(|v| v.to_bool());
        let rest_base = get_arg("rest_base").unwrap_or(Value::Bool(false));
        let mut rest_namespace = get_arg("rest_namespace").unwrap_or(Value::Bool(false));
        if matches!(rest_namespace, Value::Bool(false)) && show_in_rest {
            rest_namespace = Value::String(b"wp/v2".to_vec());
        }
        let rest_controller_class = get_arg("rest_controller_class").unwrap_or(Value::Bool(false));

        let mut cap = PhpArray::new();
        put(
            &mut cap,
            "manage_terms",
            Value::String(b"manage_categories".to_vec()),
        );
        put(
            &mut cap,
            "edit_terms",
            Value::String(b"manage_categories".to_vec()),
        );
        put(
            &mut cap,
            "delete_terms",
            Value::String(b"manage_categories".to_vec()),
        );
        put(
            &mut cap,
            "assign_terms",
            Value::String(b"edit_posts".to_vec()),
        );
        if let Some(Value::Array(custom_caps)) = get_arg("capabilities") {
            for (k, v) in custom_caps.iter() {
                cap.insert(k.clone(), v.clone());
            }
        }

        let mut unique_obj_types: Vec<Vec<u8>> = Vec::new();
        for (_, v) in obj_type_arr.iter() {
            let s = v.to_string_bytes();
            if !unique_obj_types.contains(&s) {
                unique_obj_types.push(s);
            }
        }

        let meta_box_cb = match get_arg("meta_box_cb") {
            None | Some(Value::Null) => {
                if hierarchical {
                    Value::String(b"post_categories_meta_box".to_vec())
                } else {
                    Value::String(b"post_tags_meta_box".to_vec())
                }
            }
            Some(v) => v,
        };

        let meta_box_sanitize_cb = match get_arg("meta_box_sanitize_cb") {
            None | Some(Value::Null) => {
                if matches!(&meta_box_cb, Value::String(s) if s == b"post_categories_meta_box") {
                    Value::String(b"taxonomy_meta_box_sanitize_cb_checkboxes".to_vec())
                } else {
                    Value::String(b"taxonomy_meta_box_sanitize_cb_input".to_vec())
                }
            }
            Some(v) => v,
        };

        let default_term = match get_arg("default_term") {
            Some(v) if v.to_bool() => {
                let as_arr = match v {
                    Value::Array(_) => v,
                    other => {
                        let mut a = PhpArray::new();
                        put(&mut a, "name", other);
                        Value::Array(a)
                    }
                };
                let mut dt_defaults = PhpArray::new();
                put(&mut dt_defaults, "name", Value::String(Vec::new()));
                put(&mut dt_defaults, "slug", Value::String(Vec::new()));
                put(&mut dt_defaults, "description", Value::String(Vec::new()));
                Value::Array(wp_parse_args(ctx, &as_arr, &Value::Array(dt_defaults)))
            }
            Some(v) => v,
            None => Value::Null,
        };

        let update_count_callback =
            get_arg("update_count_callback").unwrap_or_else(|| Value::String(Vec::new()));
        let sort = get_arg("sort").unwrap_or(Value::Null);
        let extra_args = get_arg("args").unwrap_or(Value::Null);
        let builtin = get_arg("_builtin").is_some_and(|v| v.to_bool());

        let labels_arg = match get_arg("labels") {
            Some(Value::Array(a)) | Some(Value::Object { properties: a, .. }) => a,
            _ => PhpArray::new(),
        };
        let label_arg = get_arg("label")
            .or_else(|| (!self.label.is_empty()).then(|| Value::String(self.label.clone())));
        let helps_arg = get_arg("helps");
        let no_tagcloud_arg = get_arg("no_tagcloud");

        let labels = get_taxonomy_labels(
            ctx,
            &taxonomy,
            label_arg.as_ref(),
            hierarchical,
            &labels_arg,
            helps_arg.as_ref(),
            no_tagcloud_arg.as_ref(),
        );
        let label = labels
            .get_bytes(b"name")
            .map(Value::to_string_bytes)
            .unwrap_or_default();

        self.label = label;
        self.labels = labels;
        self.description = description;
        self.public = public;
        self.publicly_queryable = publicly_queryable;
        self.hierarchical = hierarchical;
        self.show_ui = show_ui;
        self.show_in_menu = show_in_menu;
        self.show_in_nav_menus = show_in_nav_menus;
        self.show_tagcloud = show_tagcloud;
        self.show_in_quick_edit = show_in_quick_edit;
        self.show_admin_column = show_admin_column;
        self.meta_box_cb = meta_box_cb;
        self.meta_box_sanitize_cb = meta_box_sanitize_cb;
        self.object_type = unique_obj_types;
        self.cap = cap;
        self.rewrite = rewrite;
        self.query_var = query_var;
        self.update_count_callback = update_count_callback;
        self.show_in_rest = show_in_rest;
        self.rest_base = rest_base;
        self.rest_namespace = rest_namespace;
        self.rest_controller_class = rest_controller_class;
        self.default_term = default_term;
        self.sort = sort;
        self.args = extra_args;
        self.builtin = builtin;
    }

    /// `WP_Taxonomy::add_hooks()`.
    pub fn add_hooks<C: HookContext>(&self, ctx: &mut C) {
        let hook = format!("wp_ajax_add-{}", String::from_utf8_lossy(&self.name));
        ctx.hooks().add(
            &hook,
            "_wp_ajax_add_hierarchical_term",
            10,
            wprs_hooks::Callback {
                accepted_args: 1,
                function: std::sync::Arc::new(|_, args| {
                    args.first().cloned().unwrap_or(Value::Null)
                }),
            },
        );
    }

    /// `WP_Taxonomy::remove_hooks()`.
    pub fn remove_hooks<C: HookContext>(&self, ctx: &mut C) {
        let hook = format!("wp_ajax_add-{}", String::from_utf8_lossy(&self.name));
        ctx.hooks()
            .remove(&hook, "_wp_ajax_add_hierarchical_term", 10);
    }

    /// `WP_Taxonomy::get_rest_controller()`.
    ///
    /// Returns `Value::Null` if `!show_in_rest`, if the configured class does
    /// not exist or is not a `WP_REST_Controller` subclass, or if a previously
    /// cached controller is not an instance of `$class`. Otherwise caches and
    /// returns the controller object (`Value::Object { class, .. }`).
    pub fn get_rest_controller(&mut self) -> Value {
        if !self.show_in_rest {
            return Value::Null;
        }
        let class_name = if self.rest_controller_class.to_bool() {
            String::from_utf8_lossy(&self.rest_controller_class.to_string_bytes()).into_owned()
        } else {
            "WP_REST_Terms_Controller".to_owned()
        };
        if !is_rest_controller_subclass(&class_name) {
            return Value::Null;
        }
        if !self.rest_controller.to_bool() {
            let mut props = PhpArray::new();
            put(&mut props, "taxonomy", Value::String(self.name.clone()));
            let ns = if self.rest_namespace.to_bool() {
                self.rest_namespace.to_string_bytes()
            } else {
                b"wp/v2".to_vec()
            };
            put(&mut props, "namespace", Value::String(ns));
            let base = if self.rest_base.to_bool() {
                self.rest_base.to_string_bytes()
            } else {
                self.name.clone()
            };
            put(&mut props, "rest_base", Value::String(base));
            self.rest_controller = Value::Object {
                class: class_name.clone(),
                properties: props,
            };
        }
        match &self.rest_controller {
            Value::Object { class, .. } if class == &class_name => self.rest_controller.clone(),
            _ => Value::Null,
        }
    }

    /// `WP_Taxonomy::get_default_labels()`.
    pub fn get_default_labels(cache: &mut Option<PhpArray>) -> PhpArray {
        if let Some(existing) = cache {
            return existing.clone();
        }
        let mut out = PhpArray::new();
        for (key, non_hier, hier) in default_taxonomy_labels() {
            let mut pair = PhpArray::new();
            pair.insert(
                Key::Int(0),
                non_hier.map_or(Value::Null, |s| Value::String(s.as_bytes().to_vec())),
            );
            pair.insert(
                Key::Int(1),
                hier.map_or(Value::Null, |s| Value::String(s.as_bytes().to_vec())),
            );
            put(&mut out, key, Value::Array(pair));
        }
        *cache = Some(out.clone());
        out
    }

    /// `WP_Taxonomy::reset_default_labels()`.
    pub fn reset_default_labels(cache: &mut Option<PhpArray>) {
        *cache = None;
    }
}

fn is_rest_controller_subclass(class_name: &str) -> bool {
    matches!(
        class_name.to_ascii_lowercase().as_str(),
        "wp_rest_terms_controller"
            | "wp_rest_posts_controller"
            | "wp_rest_users_controller"
            | "wp_rest_comments_controller"
            | "wp_rest_taxonomies_controller"
            | "wp_rest_post_types_controller"
            | "wp_rest_post_statuses_controller"
            | "wp_rest_attachments_controller"
            | "wp_rest_revisions_controller"
            | "wp_rest_menus_controller"
            | "wp_rest_menu_items_controller"
            | "wp_rest_menu_locations_controller"
            | "wp_rest_widgets_controller"
            | "wp_rest_widget_types_controller"
            | "wp_rest_sidebars_controller"
            | "wp_rest_settings_controller"
            | "wp_rest_themes_controller"
            | "wp_rest_plugins_controller"
            | "wp_rest_search_controller"
            | "wp_rest_block_types_controller"
            | "wp_rest_blocks_controller"
            | "wp_rest_templates_controller"
            | "wp_rest_global_styles_controller"
            | "wp_rest_navigation_fallback_controller"
            | "wp_rest_font_families_controller"
            | "wp_rest_font_faces_controller"
    )
}

/// Global `$wp_taxonomies` registry preserving registration order.
#[derive(Clone, Debug, Default)]
pub struct TaxonomyRegistry {
    order: Vec<Vec<u8>>,
    entries: HashMap<Vec<u8>, TaxonomyObject>,
}

impl TaxonomyRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Seeded with the 8 core taxonomies from `create_initial_taxonomies()`.
    pub fn with_core_defaults() -> Self {
        let mut reg = Self::new();
        #[allow(clippy::too_many_arguments)]
        let mut add = |name: &str,
                       label: &str,
                       public: bool,
                       publicly_queryable: bool,
                       hierarchical: bool,
                       show_ui: bool,
                       show_in_menu: bool,
                       show_in_nav_menus: bool,
                       show_tagcloud: bool,
                       show_in_quick_edit: bool,
                       show_admin_column: bool,
                       show_in_rest: bool,
                       rest_base: Value,
                       rest_namespace: Value,
                       query_var: Value,
                       object_type: &[&str]| {
            let mut cap = PhpArray::new();
            let manage = if name == "link_category" {
                b"manage_links".as_slice()
            } else {
                b"manage_categories".as_slice()
            };
            put(&mut cap, "manage_terms", Value::String(manage.to_vec()));
            put(&mut cap, "edit_terms", Value::String(manage.to_vec()));
            put(&mut cap, "delete_terms", Value::String(manage.to_vec()));
            put(
                &mut cap,
                "assign_terms",
                Value::String(if name == "link_category" {
                    b"manage_links".to_vec()
                } else {
                    b"edit_posts".to_vec()
                }),
            );
            let meta_box_cb = if hierarchical {
                Value::String(b"post_categories_meta_box".to_vec())
            } else {
                Value::String(b"post_tags_meta_box".to_vec())
            };
            let meta_box_sanitize_cb = if hierarchical {
                Value::String(b"taxonomy_meta_box_sanitize_cb_checkboxes".to_vec())
            } else {
                Value::String(b"taxonomy_meta_box_sanitize_cb_input".to_vec())
            };
            let obj = TaxonomyObject {
                name: name.as_bytes().to_vec(),
                label: label.as_bytes().to_vec(),
                labels: PhpArray::new(),
                description: Vec::new(),
                public,
                publicly_queryable,
                hierarchical,
                show_ui,
                show_in_menu,
                show_in_nav_menus,
                show_tagcloud,
                show_in_quick_edit,
                show_admin_column,
                meta_box_cb,
                meta_box_sanitize_cb,
                object_type: object_type.iter().map(|s| s.as_bytes().to_vec()).collect(),
                cap,
                rewrite: Value::Bool(false),
                query_var,
                update_count_callback: Value::String(Vec::new()),
                show_in_rest,
                rest_base,
                rest_namespace,
                rest_controller_class: Value::Bool(false),
                rest_controller: Value::Null,
                default_term: Value::Null,
                sort: Value::Null,
                args: Value::Null,
                builtin: true,
            };
            reg.insert(obj);
        };

        add(
            "category",
            "Categories",
            true,
            true,
            true,
            true,
            true,
            true,
            true,
            true,
            true,
            true,
            Value::String(b"categories".to_vec()),
            Value::String(b"wp/v2".to_vec()),
            Value::String(b"category_name".to_vec()),
            &["post"],
        );
        add(
            "post_tag",
            "Tags",
            true,
            true,
            false,
            true,
            true,
            true,
            true,
            true,
            true,
            true,
            Value::String(b"tags".to_vec()),
            Value::String(b"wp/v2".to_vec()),
            Value::String(b"tag".to_vec()),
            &["post"],
        );
        add(
            "nav_menu",
            "Navigation Menus",
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            true,
            Value::String(b"menus".to_vec()),
            Value::String(b"wp/v2".to_vec()),
            Value::Bool(false),
            &["nav_menu_item"],
        );
        add(
            "link_category",
            "Link Categories",
            false,
            false,
            false,
            true,
            true,
            false,
            true,
            true,
            false,
            false,
            Value::Bool(false),
            Value::Bool(false),
            Value::Bool(false),
            &["link"],
        );
        add(
            "post_format",
            "Formats",
            true,
            true,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            Value::Bool(false),
            Value::Bool(false),
            Value::String(b"post_format".to_vec()),
            &["post"],
        );
        add(
            "wp_theme",
            "Themes",
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            Value::Bool(false),
            Value::Bool(false),
            Value::Bool(false),
            &["wp_template", "wp_template_part", "wp_global_styles"],
        );
        add(
            "wp_template_part_area",
            "Template Part Areas",
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            Value::Bool(false),
            Value::Bool(false),
            Value::Bool(false),
            &["wp_template_part"],
        );
        add(
            "wp_pattern_category",
            "Pattern Categories",
            false,
            false,
            false,
            true,
            true,
            false,
            false,
            true,
            true,
            true,
            Value::Bool(false),
            Value::String(b"wp/v2".to_vec()),
            Value::Bool(false),
            &["wp_block"],
        );
        reg
    }

    pub fn insert(&mut self, obj: TaxonomyObject) {
        if !self.entries.contains_key(&obj.name) {
            self.order.push(obj.name.clone());
        }
        self.entries.insert(obj.name.clone(), obj);
    }

    pub fn remove(&mut self, name: &[u8]) -> Option<TaxonomyObject> {
        let removed = self.entries.remove(name)?;
        self.order.retain(|k| k.as_slice() != name);
        Some(removed)
    }

    pub fn get(&self, name: &[u8]) -> Option<&TaxonomyObject> {
        self.entries.get(name)
    }

    pub fn get_mut(&mut self, name: &[u8]) -> Option<&mut TaxonomyObject> {
        self.entries.get_mut(name)
    }

    pub fn iter(&self) -> impl Iterator<Item = &TaxonomyObject> {
        self.order.iter().filter_map(|k| self.entries.get(k))
    }
}

// ---------------------------------------------------------------------------
// Taxonomy Query / Existence / Viewable Helpers
// ---------------------------------------------------------------------------

/// `wp-includes/taxonomy.php::taxonomy_exists( $taxonomy )`.
pub fn taxonomy_exists(reg: &TaxonomyRegistry, taxonomy: &Value) -> bool {
    match taxonomy {
        Value::String(name) => reg.get(name).is_some(),
        _ => false,
    }
}

/// `wp-includes/taxonomy.php::is_taxonomy_hierarchical( $taxonomy )`.
pub fn is_taxonomy_hierarchical(reg: &TaxonomyRegistry, taxonomy: &Value) -> bool {
    match taxonomy {
        Value::String(name) => reg.get(name).is_some_and(|t| t.hierarchical),
        _ => false,
    }
}

/// `wp-includes/taxonomy.php::is_taxonomy_viewable( $taxonomy )`.
pub fn is_taxonomy_viewable(reg: &TaxonomyRegistry, taxonomy: &Value) -> bool {
    match taxonomy {
        Value::String(_) | Value::Int(_) | Value::Float(_) | Value::Bool(_) => {
            if !taxonomy_exists(reg, taxonomy) {
                return false;
            }
            match taxonomy {
                Value::String(name) => reg.get(name).is_some_and(|t| t.publicly_queryable),
                _ => false,
            }
        }
        Value::Object { properties, .. } => properties
            .get_bytes(b"publicly_queryable")
            .is_some_and(Value::to_bool),
        _ => false,
    }
}

/// `wp-includes/taxonomy.php::get_taxonomies( $args = array(), $output = 'names', $operator = 'and' )`.
pub fn get_taxonomies(
    reg: &TaxonomyRegistry,
    args: &PhpArray,
    output: &[u8],
    operator: &[u8],
) -> PhpArray {
    let mut list = PhpArray::new();
    for tax in reg.iter() {
        list.insert(Key::from_bytes(tax.name.clone()), tax.to_value());
    }
    let field = if output == b"names" {
        Value::String(b"name".to_vec())
    } else {
        Value::Bool(false)
    };
    wp_filter_object_list(&Value::Array(list), args, operator, &field)
}

/// `wp-includes/taxonomy.php::get_object_taxonomies( $object_type, $output = 'names' )`
/// against a dynamic `TaxonomyRegistry`.
pub fn get_object_taxonomies(
    reg: &TaxonomyRegistry,
    object_type: &Value,
    output: &[u8],
) -> PhpArray {
    let types: Vec<Vec<u8>> = match object_type {
        Value::Array(arr) => arr.iter().map(|(_, v)| v.to_string_bytes()).collect(),
        Value::Null => Vec::new(),
        Value::Object { properties, .. } => {
            if let Some(pt) = properties.get_bytes(b"post_type") {
                vec![pt.to_string_bytes()]
            } else {
                Vec::new()
            }
        }
        other => vec![other.to_string_bytes()],
    };

    let mut result = PhpArray::new();
    for tax in reg.iter() {
        let intersects = types
            .iter()
            .any(|t| tax.object_type.iter().any(|ot| ot == t));
        if intersects {
            if output == b"names" {
                push_seq(&mut result, Value::String(tax.name.clone()));
            } else {
                result.insert(Key::from_bytes(tax.name.clone()), tax.to_value());
            }
        }
    }
    result
}

/// `wp-includes/taxonomy.php::is_object_in_taxonomy( $object_type, $taxonomy )`.
pub fn is_object_in_taxonomy(
    reg: &TaxonomyRegistry,
    object_type: &Value,
    taxonomy: &Value,
) -> bool {
    let taxonomies = get_object_taxonomies(reg, object_type, b"names");
    if taxonomies.is_empty() {
        return false;
    }
    let Value::String(target) = taxonomy else {
        return false;
    };
    taxonomies
        .iter()
        .any(|(_, v)| matches!(v, Value::String(s) if s == target))
}

// ---------------------------------------------------------------------------
// Labels: `_get_custom_object_labels` & `get_taxonomy_labels`
// ---------------------------------------------------------------------------

/// `wp-includes/class-wp-taxonomy.php::WP_Taxonomy::get_default_labels()`.
pub fn default_taxonomy_labels() -> Vec<(&'static str, Option<&'static str>, Option<&'static str>)>
{
    let name_desc = "The name is how it appears on your site.";
    let slug_desc = "The &#8220;slug&#8221; is the URL-friendly version of the name. It is usually all lowercase and contains only letters, numbers, and hyphens.";
    let parent_desc = "Assign a parent term to create a hierarchy. The term Jazz, for example, would be the parent of Bebop and Big Band.";
    let desc_desc =
        "The description is not prominent by default; however, some themes may show it.";

    vec![
        ("name", Some("Tags"), Some("Categories")),
        ("singular_name", Some("Tag"), Some("Category")),
        (
            "search_items",
            Some("Search Tags"),
            Some("Search Categories"),
        ),
        ("popular_items", Some("Popular Tags"), None),
        ("all_items", Some("All Tags"), Some("All Categories")),
        ("parent_item", None, Some("Parent Category")),
        ("parent_item_colon", None, Some("Parent Category:")),
        ("name_field_description", Some(name_desc), Some(name_desc)),
        ("slug_field_description", Some(slug_desc), Some(slug_desc)),
        ("parent_field_description", None, Some(parent_desc)),
        ("desc_field_description", Some(desc_desc), Some(desc_desc)),
        ("edit_item", Some("Edit Tag"), Some("Edit Category")),
        ("view_item", Some("View Tag"), Some("View Category")),
        ("update_item", Some("Update Tag"), Some("Update Category")),
        ("add_new_item", Some("Add Tag"), Some("Add Category")),
        (
            "new_item_name",
            Some("New Tag Name"),
            Some("New Category Name"),
        ),
        (
            "separate_items_with_commas",
            Some("Separate tags with commas"),
            None,
        ),
        ("add_or_remove_items", Some("Add or remove tags"), None),
        (
            "choose_from_most_used",
            Some("Choose from the most used tags"),
            None,
        ),
        (
            "not_found",
            Some("No tags found."),
            Some("No categories found."),
        ),
        ("no_terms", Some("No tags"), Some("No categories")),
        ("filter_by_item", None, Some("Filter by category")),
        (
            "items_list_navigation",
            Some("Tags list navigation"),
            Some("Categories list navigation"),
        ),
        ("items_list", Some("Tags list"), Some("Categories list")),
        ("most_used", Some("Most Used"), Some("Most Used")),
        (
            "back_to_items",
            Some("&larr; Go to Tags"),
            Some("&larr; Go to Categories"),
        ),
        ("item_link", Some("Tag Link"), Some("Category Link")),
        (
            "item_link_description",
            Some("A link to a tag."),
            Some("A link to a category."),
        ),
    ]
}

fn is_isset(arr: &PhpArray, key: &str) -> bool {
    arr.get_bytes(key.as_bytes())
        .is_some_and(|v| !matches!(v, Value::Null))
}

fn is_empty_key(arr: &PhpArray, key: &str) -> bool {
    arr.get_bytes(key.as_bytes()).is_none_or(|v| !v.to_bool())
}

/// The first half of `_get_custom_object_labels`: the labels array it writes back
/// to `$data_object->labels` (name, singular_name, name_admin_bar, menu_name,
/// all_items and archives derived from each other).
pub fn normalize_object_labels(
    name: &[u8],
    label: Option<&Value>,
    labels_in: &PhpArray,
) -> PhpArray {
    let mut obj_labels = labels_in.clone();

    if let Some(lbl) = label
        && !matches!(lbl, Value::Null)
        && is_empty_key(&obj_labels, "name")
    {
        put(&mut obj_labels, "name", lbl.clone());
    }

    if !is_isset(&obj_labels, "singular_name")
        && let Some(n) = obj_labels
            .get_bytes(b"name")
            .filter(|v| !matches!(v, Value::Null))
            .cloned()
    {
        put(&mut obj_labels, "singular_name", n);
    }

    if !is_isset(&obj_labels, "name_admin_bar") {
        let val = obj_labels
            .get_bytes(b"singular_name")
            .filter(|v| !matches!(v, Value::Null))
            .cloned()
            .unwrap_or_else(|| Value::String(name.to_vec()));
        put(&mut obj_labels, "name_admin_bar", val);
    }

    if !is_isset(&obj_labels, "menu_name")
        && let Some(n) = obj_labels
            .get_bytes(b"name")
            .filter(|v| !matches!(v, Value::Null))
            .cloned()
    {
        put(&mut obj_labels, "menu_name", n);
    }

    if !is_isset(&obj_labels, "all_items")
        && let Some(mn) = obj_labels
            .get_bytes(b"menu_name")
            .filter(|v| !matches!(v, Value::Null))
            .cloned()
    {
        put(&mut obj_labels, "all_items", mn);
    }

    if !is_isset(&obj_labels, "archives")
        && let Some(ai) = obj_labels
            .get_bytes(b"all_items")
            .filter(|v| !matches!(v, Value::Null))
            .cloned()
    {
        put(&mut obj_labels, "archives", ai);
    }
    obj_labels
}

/// `wp-includes/post.php::_get_custom_object_labels( $data_object, $nohier_vs_hier_defaults )`.
pub fn _get_custom_object_labels(
    name: &[u8],
    label: Option<&Value>,
    hierarchical: bool,
    labels_in: &PhpArray,
    nohier_vs_hier_defaults: &PhpArray,
) -> PhpArray {
    let obj_labels = normalize_object_labels(name, label, labels_in);
    let mut defaults = PhpArray::new();
    let idx = if hierarchical {
        Key::Int(1)
    } else {
        Key::Int(0)
    };
    for (k, v) in nohier_vs_hier_defaults.iter() {
        let chosen = match v {
            Value::Array(pair) => pair.get(&idx).cloned().unwrap_or(Value::Null),
            _ => Value::Null,
        };
        defaults.insert(k.clone(), chosen);
    }

    for (k, v) in obj_labels.iter() {
        defaults.insert(k.clone(), v.clone());
    }
    defaults
}

/// `wp-includes/taxonomy.php::get_taxonomy_labels( $tax )`.
pub fn get_taxonomy_labels<C: HookContext>(
    ctx: &mut C,
    name: &[u8],
    label: Option<&Value>,
    hierarchical: bool,
    labels_in: &PhpArray,
    helps: Option<&Value>,
    no_tagcloud: Option<&Value>,
) -> PhpArray {
    let mut tax_labels = labels_in.clone();
    if let Some(h) = helps
        && !matches!(h, Value::Null)
        && is_empty_key(&tax_labels, "separate_items_with_commas")
    {
        put(&mut tax_labels, "separate_items_with_commas", h.clone());
    }
    if let Some(nt) = no_tagcloud
        && !matches!(nt, Value::Null)
        && is_empty_key(&tax_labels, "not_found")
    {
        put(&mut tax_labels, "not_found", nt.clone());
    }

    let mut defaults_table = PhpArray::new();
    for (key, nohier, hier) in default_taxonomy_labels() {
        let mut pair = PhpArray::new();
        pair.insert(
            Key::Int(0),
            nohier.map_or(Value::Null, |s| Value::String(s.as_bytes().to_vec())),
        );
        pair.insert(
            Key::Int(1),
            hier.map_or(Value::Null, |s| Value::String(s.as_bytes().to_vec())),
        );
        put(&mut defaults_table, key, Value::Array(pair));
    }
    if let Some(name_pair) = defaults_table.get_bytes(b"name").cloned() {
        put(&mut defaults_table, "menu_name", name_pair);
    }

    let had_template_name = is_isset(&tax_labels, "template_name");
    let mut labels =
        _get_custom_object_labels(name, label, hierarchical, &tax_labels, &defaults_table);

    if !had_template_name
        && let Some(sn) = labels
            .get_bytes(b"singular_name")
            .filter(|v| !matches!(v, Value::Null))
            .cloned()
    {
        let mut tmpl = sn.to_string_bytes();
        tmpl.extend_from_slice(b" Archives");
        put(&mut labels, "template_name", Value::String(tmpl));
    }

    let default_labels = labels.clone();
    let hook_name = format!("taxonomy_labels_{}", String::from_utf8_lossy(name));
    let filtered = apply_filters(
        ctx,
        &hook_name,
        Value::Object {
            class: "stdClass".to_owned(),
            properties: labels,
        },
        &[],
    );

    let mut merged = default_labels;
    match filtered {
        Value::Object {
            properties: fields, ..
        }
        | Value::Array(fields) => {
            for (k, v) in fields.iter() {
                merged.insert(k.clone(), v.clone());
            }
        }
        _ => {}
    }
    merged
}

// ---------------------------------------------------------------------------
// Taxonomy Registration / Unregistration / Object-Type Binding
// ---------------------------------------------------------------------------

/// `wp-includes/taxonomy.php::register_taxonomy( $taxonomy, $object_type, $args = array() )`.
#[allow(clippy::too_many_arguments)]
pub fn register_taxonomy<C: HookContext>(
    ctx: &mut C,
    reg: &mut TaxonomyRegistry,
    taxonomy: &[u8],
    object_type: &Value,
    args_in: &Value,
    is_admin: bool,
    permalink_structure: &[u8],
) -> Result<TaxonomyObject, TaxonomyError> {
    if taxonomy.is_empty() || taxonomy.len() > 32 {
        doing_it_wrong(
            ctx,
            b"register_taxonomy",
            b"Taxonomy names must be between 1 and 32 characters in length.",
            b"4.2.0",
            false,
        );
        return Err(TaxonomyError {
            code: "taxonomy_length_invalid",
            message: "Taxonomy names must be between 1 and 32 characters in length.",
        });
    }

    let tax_obj = TaxonomyObject::new(
        ctx,
        taxonomy,
        object_type,
        args_in,
        is_admin,
        permalink_structure,
    );

    reg.insert(tax_obj.clone());

    let tax_arr = tax_obj.to_array();
    do_action(
        ctx,
        "registered_taxonomy",
        &[
            Value::String(taxonomy.to_vec()),
            object_type.clone(),
            tax_arr.clone(),
        ],
    );
    let dyn_reg = format!("registered_taxonomy_{}", String::from_utf8_lossy(taxonomy));
    do_action(
        ctx,
        &dyn_reg,
        &[
            Value::String(taxonomy.to_vec()),
            object_type.clone(),
            tax_arr,
        ],
    );

    Ok(tax_obj)
}

/// `wp-includes/taxonomy.php::unregister_taxonomy( $taxonomy )`.
pub fn unregister_taxonomy<C: HookContext>(
    ctx: &mut C,
    reg: &mut TaxonomyRegistry,
    taxonomy: &Value,
) -> Result<(), TaxonomyError> {
    if !taxonomy_exists(reg, taxonomy) {
        return Err(TaxonomyError {
            code: "invalid_taxonomy",
            message: "Invalid taxonomy.",
        });
    }
    let Value::String(name) = taxonomy else {
        return Err(TaxonomyError {
            code: "invalid_taxonomy",
            message: "Invalid taxonomy.",
        });
    };
    if reg.get(name).is_some_and(|t| t.builtin) {
        return Err(TaxonomyError {
            code: "invalid_taxonomy",
            message: "Unregistering a built-in taxonomy is not allowed.",
        });
    }

    reg.remove(name);
    do_action(ctx, "unregistered_taxonomy", &[Value::String(name.clone())]);
    Ok(())
}

/// `wp-includes/taxonomy.php::register_taxonomy_for_object_type( $taxonomy, $object_type )`.
pub fn register_taxonomy_for_object_type<C: HookContext>(
    ctx: &mut C,
    reg: &mut TaxonomyRegistry,
    taxonomy: &[u8],
    object_type: &[u8],
) -> bool {
    register_taxonomy_for_object_type_in(
        ctx,
        reg,
        taxonomy,
        object_type,
        post_type(object_type).is_some(),
    )
}

/// [`register_taxonomy_for_object_type`] where `post_type_exists` is
/// `get_post_type_object( $object_type )` from the caller's post type registry.
pub fn register_taxonomy_for_object_type_in<C: HookContext>(
    ctx: &mut C,
    reg: &mut TaxonomyRegistry,
    taxonomy: &[u8],
    object_type: &[u8],
    post_type_exists: bool,
) -> bool {
    let Some(tax) = reg.get_mut(taxonomy) else {
        return false;
    };
    if !post_type_exists {
        return false;
    }

    if !tax.object_type.iter().any(|ot| ot == object_type) {
        tax.object_type.push(object_type.to_vec());
    }
    tax.object_type.retain(|ot| !ot.is_empty());

    do_action(
        ctx,
        "registered_taxonomy_for_object_type",
        &[
            Value::String(taxonomy.to_vec()),
            Value::String(object_type.to_vec()),
        ],
    );
    true
}

/// `wp-includes/taxonomy.php::unregister_taxonomy_for_object_type( $taxonomy, $object_type )`.
pub fn unregister_taxonomy_for_object_type<C: HookContext>(
    ctx: &mut C,
    reg: &mut TaxonomyRegistry,
    taxonomy: &[u8],
    object_type: &[u8],
) -> bool {
    unregister_taxonomy_for_object_type_in(
        ctx,
        reg,
        taxonomy,
        object_type,
        post_type(object_type).is_some(),
    )
}

/// [`unregister_taxonomy_for_object_type`] where `post_type_exists` comes
/// from the caller's post type registry.
pub fn unregister_taxonomy_for_object_type_in<C: HookContext>(
    ctx: &mut C,
    reg: &mut TaxonomyRegistry,
    taxonomy: &[u8],
    object_type: &[u8],
    post_type_exists: bool,
) -> bool {
    let Some(tax) = reg.get_mut(taxonomy) else {
        return false;
    };
    if !post_type_exists {
        return false;
    }

    let Some(pos) = tax.object_type.iter().position(|ot| ot == object_type) else {
        return false;
    };
    tax.object_type.remove(pos);

    do_action(
        ctx,
        "unregistered_taxonomy_for_object_type",
        &[
            Value::String(taxonomy.to_vec()),
            Value::String(object_type.to_vec()),
        ],
    );
    true
}

// ---------------------------------------------------------------------------
// Term Meta Registration & Lazyloader
// ---------------------------------------------------------------------------

/// `wp-includes/post.php::wp_queue_posts_for_term_meta_lazyload( $posts )` for
/// `(ID, post_type)` of each `WP_Post` in the list (other entries are skipped
/// by the caller): the term IDs already cached for those posts are queued.
pub fn wp_queue_posts_for_term_meta_lazyload<C: LazyloaderContext>(
    ctx: &mut C,
    reg: &TaxonomyRegistry,
    posts: &[(i64, Vec<u8>)],
) {
    let mut type_taxonomies: Vec<(Vec<u8>, Vec<Vec<u8>>)> = Vec::new();
    let mut prime: Vec<(Vec<u8>, Vec<i64>)> = Vec::new();
    for (id, post_type) in posts {
        let known = type_taxonomies.iter().position(|(t, _)| t == post_type);
        let at = match known {
            Some(at) => at,
            None => {
                let names = get_object_taxonomies(reg, &Value::String(post_type.clone()), b"names");
                let list = names.iter().map(|(_, v)| v.to_string_bytes()).collect();
                type_taxonomies.push((post_type.clone(), list));
                type_taxonomies.len() - 1
            }
        };
        for taxonomy in &type_taxonomies[at].1 {
            match prime.iter_mut().find(|(t, _)| t == taxonomy) {
                Some((_, ids)) => ids.push(*id),
                None => prime.push((taxonomy.clone(), vec![*id])),
            }
        }
    }
    let mut term_ids: Vec<i64> = Vec::new();
    for (taxonomy, post_ids) in &prime {
        let group = format!("{}_relationships", String::from_utf8_lossy(taxonomy));
        for post_id in post_ids {
            let found = ctx
                .object_cache()
                .get(&Value::Int(*post_id), group.as_bytes(), false);
            let Ok(lookup) = found else { continue };
            // array_filter() drops every falsy entry, including a missing one.
            if !lookup.found || !lookup.value.to_bool() {
                continue;
            }
            let Value::Array(entries) = lookup.value else {
                continue;
            };
            for (_, term) in entries.iter() {
                match term {
                    Value::Int(i) => term_ids.push(*i),
                    Value::Float(_) => term_ids.push(term.to_int()),
                    Value::String(s) if is_numeric_bytes(s) => term_ids.push(term.to_int()),
                    Value::Object { properties, .. } => {
                        if let Some(v) = properties
                            .get_bytes(b"term_id")
                            .filter(|v| !matches!(v, Value::Null))
                        {
                            term_ids.push(v.to_int());
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    let mut unique: Vec<i64> = Vec::new();
    for id in term_ids {
        if !unique.contains(&id) {
            unique.push(id);
        }
    }
    wp_lazyload_term_meta(ctx, &unique);
}

/// `wp-includes/taxonomy.php::register_term_meta( $taxonomy, $meta_key, array $args )`.
pub fn register_term_meta<C: MetaApiContext + 'static>(
    ctx: &mut C,
    taxonomy: &str,
    meta_key: &str,
    args: &PhpArray,
) -> bool {
    let mut with_subtype = args.clone();
    put(
        &mut with_subtype,
        "object_subtype",
        Value::String(taxonomy.as_bytes().to_vec()),
    );
    register_meta(
        ctx,
        "term",
        meta_key,
        Value::Array(with_subtype),
        false,
        Value::Null,
        false,
    )
}

/// `wp-includes/taxonomy.php::unregister_term_meta( $taxonomy, $meta_key )`.
pub fn unregister_term_meta<C: MetaApiContext>(
    ctx: &mut C,
    taxonomy: &str,
    meta_key: &str,
) -> bool {
    unregister_meta_key(ctx, "term", meta_key, taxonomy)
}

/// `wp-includes/taxonomy.php::wp_lazyload_term_meta( array $term_ids )`.
pub fn wp_lazyload_term_meta<C: LazyloaderContext>(ctx: &mut C, term_ids: &[i64]) {
    if term_ids.is_empty() {
        return;
    }
    let _ = MetadataLazyloader::queue_objects(ctx, "term", term_ids);
}

/// `wp-includes/taxonomy.php::wp_check_term_meta_support_prefilter( $check )`.
pub fn wp_check_term_meta_support_prefilter(db_version: i64, check: Value) -> Value {
    if db_version < 34370 {
        return Value::Bool(false);
    }
    check
}

// ---------------------------------------------------------------------------
// Term Field Sanitization (`sanitize_term_field`, `sanitize_term`,
// `get_term_field`, `get_term_to_edit`)
// ---------------------------------------------------------------------------

const INT_TERM_FIELDS: &[&[u8]] = &[
    b"parent",
    b"term_id",
    b"count",
    b"term_group",
    b"term_taxonomy_id",
    b"object_id",
];

const SANITIZE_TERM_FIELDS: &[&[u8]] = &[
    b"term_id",
    b"name",
    b"description",
    b"slug",
    b"count",
    b"parent",
    b"term_group",
    b"term_taxonomy_id",
    b"object_id",
];

/// `wp-includes/taxonomy.php::sanitize_term_field( $field, $value, $term_id, $taxonomy, $context )`.
pub fn sanitize_term_field<C: EscapeContext>(
    ctx: &mut C,
    field: &[u8],
    mut value: Value,
    term_id: i64,
    taxonomy: &[u8],
    context: &[u8],
) -> Result<Value, EscapeError<C::Error>> {
    let is_int_field = INT_TERM_FIELDS.contains(&field);
    if is_int_field {
        let mut n = value.to_int();
        if n < 0 {
            n = 0;
        }
        value = Value::Int(n);
    }

    let ctx_lower: Vec<u8> = context.iter().map(u8::to_ascii_lowercase).collect();
    if ctx_lower == b"raw" {
        return Ok(value);
    }

    let field_str = String::from_utf8_lossy(field);
    let tax_str = String::from_utf8_lossy(taxonomy);

    if ctx_lower == b"edit" {
        let h1 = format!("edit_term_{field_str}");
        value = apply_filters(
            ctx,
            &h1,
            value,
            &[Value::Int(term_id), Value::String(taxonomy.to_vec())],
        );
        let h2 = format!("edit_{tax_str}_{field_str}");
        value = apply_filters(ctx, &h2, value, &[Value::Int(term_id)]);

        let bytes = value.to_string_bytes();
        value = if field == b"description" {
            esc_html(ctx, &bytes)?
        } else {
            esc_attr(ctx, &bytes)?
        };
    } else if ctx_lower == b"db" {
        let h1 = format!("pre_term_{field_str}");
        value = apply_filters(ctx, &h1, value, &[Value::String(taxonomy.to_vec())]);
        let h2 = format!("pre_{tax_str}_{field_str}");
        value = apply_filters(ctx, &h2, value, &[]);

        if field == b"slug" {
            value = apply_filters(ctx, "pre_category_nicename", value, &[]);
        }
    } else if ctx_lower == b"rss" {
        let h1 = format!("term_{field_str}_rss");
        value = apply_filters(ctx, &h1, value, &[Value::String(taxonomy.to_vec())]);
        let h2 = format!("{tax_str}_{field_str}_rss");
        value = apply_filters(ctx, &h2, value, &[]);
    } else {
        let h1 = format!("term_{field_str}");
        value = apply_filters(
            ctx,
            &h1,
            value,
            &[
                Value::Int(term_id),
                Value::String(taxonomy.to_vec()),
                Value::String(ctx_lower.clone()),
            ],
        );
        let h2 = format!("{tax_str}_{field_str}");
        value = apply_filters(
            ctx,
            &h2,
            value,
            &[Value::Int(term_id), Value::String(ctx_lower.clone())],
        );
    }

    if ctx_lower == b"attribute" {
        let bytes = value.to_string_bytes();
        value = esc_attr(ctx, &bytes)?;
    } else if ctx_lower == b"js" {
        let bytes = value.to_string_bytes();
        value = esc_js(ctx, &bytes)?;
    }

    if is_int_field {
        value = Value::Int(value.to_int());
    }

    Ok(value)
}

/// `wp-includes/taxonomy.php::sanitize_term( $term, $taxonomy, $context = 'display' )`.
pub fn sanitize_term<C: EscapeContext>(
    ctx: &mut C,
    term: Value,
    taxonomy: &[u8],
    context: &[u8],
) -> Result<Value, EscapeError<C::Error>> {
    match term {
        Value::Object {
            class,
            mut properties,
        } => {
            let term_id = properties.get_bytes(b"term_id").map_or(0, Value::to_int);
            for &f in SANITIZE_TERM_FIELDS {
                let k = Key::from_bytes(f.to_vec());
                if let Some(val) = properties
                    .get(&k)
                    .filter(|v| !matches!(v, Value::Null))
                    .cloned()
                {
                    let sanitized = sanitize_term_field(ctx, f, val, term_id, taxonomy, context)?;
                    properties.insert(k, sanitized);
                }
            }
            put(&mut properties, "filter", Value::String(context.to_vec()));
            Ok(Value::Object { class, properties })
        }
        Value::Array(mut fields) => {
            let term_id = fields.get_bytes(b"term_id").map_or(0, Value::to_int);
            for &f in SANITIZE_TERM_FIELDS {
                let k = Key::from_bytes(f.to_vec());
                if let Some(val) = fields
                    .get(&k)
                    .filter(|v| !matches!(v, Value::Null))
                    .cloned()
                {
                    let sanitized = sanitize_term_field(ctx, f, val, term_id, taxonomy, context)?;
                    fields.insert(k, sanitized);
                }
            }
            put(&mut fields, "filter", Value::String(context.to_vec()));
            Ok(Value::Array(fields))
        }
        other => Ok(other),
    }
}

/// `wp-includes/taxonomy.php::get_term_field( $field, $term, $taxonomy = '', $context = 'display' )`
/// given an already-resolved term `Value`.
/// `new WP_Error( 'invalid_term', __( 'Empty Term.' ) )` as `get_term( null )` returns it.
fn empty_term_error() -> Value {
    let mut messages = PhpArray::new();
    messages.insert(Key::Int(0), Value::String(b"Empty Term.".to_vec()));
    let mut errors = PhpArray::new();
    put(&mut errors, "invalid_term", Value::Array(messages));
    let mut properties = PhpArray::new();
    put(&mut properties, "errors", Value::Array(errors));
    put(&mut properties, "error_data", Value::Array(PhpArray::new()));
    put(
        &mut properties,
        "\0*\0additional_data",
        Value::Array(PhpArray::new()),
    );
    Value::Object {
        class: "WP_Error".to_owned(),
        properties,
    }
}

pub fn get_term_field<C: EscapeContext>(
    ctx: &mut C,
    field: &[u8],
    term: &Value,
    context: &[u8],
) -> Result<Value, EscapeError<C::Error>> {
    if matches!(term, Value::Null) {
        return Ok(empty_term_error());
    }
    let Value::Object { properties, .. } = term else {
        return Ok(Value::String(Vec::new()));
    };
    let Some(val) = properties
        .get_bytes(field)
        .filter(|v| !matches!(v, Value::Null))
        .cloned()
    else {
        return Ok(Value::String(Vec::new()));
    };
    let term_id = properties.get_bytes(b"term_id").map_or(0, Value::to_int);
    let taxonomy = properties
        .get_bytes(b"taxonomy")
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    sanitize_term_field(ctx, field, val, term_id, &taxonomy, context)
}

/// `wp-includes/taxonomy.php::get_term_to_edit( $id, $taxonomy )`
/// given an already-resolved term `Value`.
pub fn get_term_to_edit<C: EscapeContext>(
    ctx: &mut C,
    term: Value,
    taxonomy: &[u8],
) -> Result<Value, EscapeError<C::Error>> {
    if matches!(term, Value::Null) {
        return Ok(empty_term_error());
    }
    if !matches!(term, Value::Object { .. }) {
        return Ok(Value::String(Vec::new()));
    }
    sanitize_term(ctx, term, taxonomy, b"edit")
}

// ---------------------------------------------------------------------------
// Hierarchy Helpers (`term_is_ancestor_of`, `_get_term_children`)
// ---------------------------------------------------------------------------

/// Lightweight term node used by hierarchy helpers (`term_is_ancestor_of`, `_get_term_children`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TermNode {
    pub term_id: i64,
    pub parent: i64,
}

/// `wp-includes/taxonomy.php::term_is_ancestor_of( $term1, $term2, $taxonomy )`.
pub fn term_is_ancestor_of<F>(term1_id: i64, term2_id: i64, lookup: &F) -> bool
where
    F: Fn(i64) -> Option<TermNode>,
{
    let Some(t1) = lookup(term1_id) else {
        return false;
    };
    let Some(mut cur) = lookup(term2_id) else {
        return false;
    };
    if t1.term_id == 0 {
        return false;
    }
    let mut seen = HashSet::new();
    while cur.parent != 0 {
        if cur.parent == t1.term_id {
            return true;
        }
        if !seen.insert(cur.term_id) {
            return false;
        }
        let Some(parent_node) = lookup(cur.parent) else {
            return false;
        };
        cur = parent_node;
    }
    false
}

/// `wp-includes/taxonomy.php::_get_term_children( $term_id, $terms, $taxonomy, &$ancestors = array() )`.
pub fn _get_term_children(
    term_id: i64,
    terms: &[TermNode],
    hierarchy: &HashMap<i64, Vec<i64>>,
) -> Vec<i64> {
    let mut ancestors = HashSet::new();
    get_term_children_rec(term_id, terms, hierarchy, &mut ancestors)
}

fn get_term_children_rec(
    term_id: i64,
    terms: &[TermNode],
    hierarchy: &HashMap<i64, Vec<i64>>,
    ancestors: &mut HashSet<i64>,
) -> Vec<i64> {
    if terms.is_empty() {
        return Vec::new();
    }
    if term_id != 0 && !hierarchy.contains_key(&term_id) {
        return Vec::new();
    }
    if ancestors.is_empty() {
        ancestors.insert(term_id);
    }

    let mut term_list = Vec::new();
    for term in terms {
        if ancestors.contains(&term.term_id) {
            continue;
        }
        if term.parent == term_id {
            term_list.push(term.term_id);
            if !hierarchy.contains_key(&term.term_id) {
                continue;
            }
            ancestors.insert(term.term_id);
            let children = get_term_children_rec(term.term_id, terms, hierarchy, ancestors);
            term_list.extend(children);
        }
    }
    term_list
}

// ---------------------------------------------------------------------------
// Term Counting Deferral, Split Terms & Cache Helpers
// ---------------------------------------------------------------------------

/// Static state backing `wp_defer_term_counting`.
#[derive(Clone, Debug, Default)]
pub struct DeferTermCountingState {
    defer: bool,
}

impl DeferTermCountingState {
    pub fn new() -> Self {
        Self::default()
    }
}

/// `wp-includes/taxonomy.php::wp_defer_term_counting( $defer = null )`.
pub fn wp_defer_term_counting(state: &mut DeferTermCountingState, defer: Option<bool>) -> bool {
    if let Some(d) = defer {
        state.defer = d;
    }
    state.defer
}

/// `wp-includes/taxonomy.php::wp_cache_set_terms_last_changed()`.
pub fn wp_cache_set_terms_last_changed<C: HookContext>(
    ctx: &mut C,
    time: Vec<u8>,
    get_prev: impl FnOnce(&[u8]) -> Value,
    set_val: impl FnOnce(&[u8], Value),
) -> Vec<u8> {
    wp_cache_set_last_changed(ctx, b"terms", time, get_prev, set_val)
}

/// `wp-includes/taxonomy.php::wp_get_split_terms( $old_term_id )`.
pub fn wp_get_split_terms(split_terms_option: &Value, old_term_id: i64) -> PhpArray {
    let Value::Array(map) = split_terms_option else {
        return PhpArray::new();
    };
    match map.get(&Key::Int(old_term_id)) {
        Some(Value::Array(entry)) => entry.clone(),
        _ => PhpArray::new(),
    }
}

/// `wp-includes/taxonomy.php::wp_get_split_term( $old_term_id, $taxonomy )`.
pub fn wp_get_split_term(split_terms_option: &Value, old_term_id: i64, taxonomy: &[u8]) -> Value {
    let terms = wp_get_split_terms(split_terms_option, old_term_id);
    match terms.get_bytes(taxonomy) {
        Some(v) if !matches!(v, Value::Null) => Value::Int(v.to_int()),
        _ => Value::Bool(false),
    }
}

/// `wp-includes/taxonomy.php::update_term_cache( $terms, $taxonomy = '' )`.
pub fn update_term_cache(cache: &mut ObjectCache, terms: &[Value]) {
    // `$data[ $term->term_id ] = $_term` keeps the last term per id; the
    // batch is then added (never overwriting an existing entry).
    let mut data: Vec<(i64, Value)> = Vec::new();
    for term in terms {
        if let Value::Object { class, properties } = term {
            let term_id = properties.get_bytes(b"term_id").map_or(0, Value::to_int);
            let mut cloned = properties.clone();
            cloned.remove(&Key::from_bytes(b"object_id".to_vec()));
            let value = Value::Object {
                class: class.clone(),
                properties: cloned,
            };
            match data.iter_mut().find(|(id, _)| *id == term_id) {
                Some(slot) => slot.1 = value,
                None => data.push((term_id, value)),
            }
        }
    }
    for (term_id, value) in data {
        let _ = cache.add(&Value::Int(term_id), value, b"terms", 0);
    }
}

// ---------------------------------------------------------------------------
// Cache-backed term lookups (get_term and the functions built on it).
// ---------------------------------------------------------------------------

/// A `get_term` / `WP_Term::get_instance` call that needs the database
/// (a term-cache miss). The cache-only port does not answer those.
#[derive(Debug)]
pub enum GetTermError<E> {
    Escape(EscapeError<E>),
    DbMiss,
}

impl<E> From<EscapeError<E>> for GetTermError<E> {
    fn from(e: EscapeError<E>) -> Self {
        GetTermError::Escape(e)
    }
}

/// `new WP_Term( (object) $props )`: declared property defaults in
/// declaration order, then the supplied properties.
pub fn new_wp_term(supplied: &PhpArray) -> Value {
    let mut properties = PhpArray::new();
    put(&mut properties, "term_id", Value::Null);
    put(&mut properties, "name", Value::String(Vec::new()));
    put(&mut properties, "slug", Value::String(Vec::new()));
    put(&mut properties, "term_group", Value::String(Vec::new()));
    put(&mut properties, "term_taxonomy_id", Value::Int(0));
    put(&mut properties, "taxonomy", Value::String(Vec::new()));
    put(&mut properties, "description", Value::String(Vec::new()));
    put(&mut properties, "parent", Value::Int(0));
    put(&mut properties, "count", Value::Int(0));
    put(&mut properties, "filter", Value::String(b"raw".to_vec()));
    for (key, value) in supplied.iter() {
        properties.insert(key.clone(), value.clone());
    }
    Value::Object {
        class: "WP_Term".to_owned(),
        properties,
    }
}

/// `WP_Term::filter( $filter )`.
pub fn wp_term_filter<C: EscapeContext>(
    ctx: &mut C,
    term: Value,
    filter: &[u8],
) -> Result<Value, EscapeError<C::Error>> {
    let taxonomy = match &term {
        Value::Object { properties, .. } => properties
            .get_bytes(b"taxonomy")
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    sanitize_term(ctx, term, &taxonomy, filter)
}

/// `WP_Term::to_array()`.
pub fn wp_term_to_array(term: &Value) -> PhpArray {
    match term {
        Value::Object { properties, .. } => properties.clone(),
        _ => PhpArray::new(),
    }
}

/// `WP_Term::__get( $key )`.
pub fn wp_term_get_property<C: EscapeContext>(
    ctx: &mut C,
    term: &Value,
    key: &[u8],
) -> Result<Value, EscapeError<C::Error>> {
    if key != b"data" {
        return Ok(Value::Null);
    }
    let Value::Object { properties, .. } = term else {
        return Ok(Value::Null);
    };
    let mut data_props = PhpArray::new();
    for column in [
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
        let val = properties
            .get_bytes(column.as_bytes())
            .cloned()
            .unwrap_or(Value::Null);
        put(&mut data_props, column, val);
    }
    let taxonomy = data_props
        .get_bytes(b"taxonomy")
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let data = Value::Object {
        class: "stdClass".to_owned(),
        properties: data_props,
    };
    sanitize_term(ctx, data, &taxonomy, b"raw")
}

/// `wp-includes/category.php::_make_cat_compat( &$category )`.
pub fn _make_cat_compat(category: &mut Value) {
    match category {
        Value::Object { class, properties } if class != "WP_Error" => {
            let term_id = properties
                .get_bytes(b"term_id")
                .cloned()
                .unwrap_or(Value::Null);
            let count = properties
                .get_bytes(b"count")
                .cloned()
                .unwrap_or(Value::Null);
            let description = properties
                .get_bytes(b"description")
                .cloned()
                .unwrap_or(Value::Null);
            let name = properties
                .get_bytes(b"name")
                .cloned()
                .unwrap_or(Value::Null);
            let slug = properties
                .get_bytes(b"slug")
                .cloned()
                .unwrap_or(Value::Null);
            let parent = properties
                .get_bytes(b"parent")
                .cloned()
                .unwrap_or(Value::Null);
            put(properties, "cat_ID", term_id);
            put(properties, "category_count", count);
            put(properties, "category_description", description);
            put(properties, "cat_name", name);
            put(properties, "category_nicename", slug);
            put(properties, "category_parent", parent);
        }
        Value::Array(arr) if is_isset(arr, "term_id") => {
            let term_id = arr.get_bytes(b"term_id").cloned().unwrap_or(Value::Null);
            let count = arr.get_bytes(b"count").cloned().unwrap_or(Value::Null);
            let description = arr
                .get_bytes(b"description")
                .cloned()
                .unwrap_or(Value::Null);
            let name = arr.get_bytes(b"name").cloned().unwrap_or(Value::Null);
            let slug = arr.get_bytes(b"slug").cloned().unwrap_or(Value::Null);
            let parent = arr.get_bytes(b"parent").cloned().unwrap_or(Value::Null);
            put(arr, "cat_ID", term_id);
            put(arr, "category_count", count);
            put(arr, "category_description", description);
            put(arr, "cat_name", name);
            put(arr, "category_nicename", slug);
            put(arr, "category_parent", parent);
        }
        _ => {}
    }
}

/// `wp-includes/category.php::sanitize_category( $category, $context = 'display' )`.
pub fn sanitize_category<C: EscapeContext>(
    ctx: &mut C,
    category: Value,
    context: &[u8],
) -> Result<Value, EscapeError<C::Error>> {
    sanitize_term(ctx, category, b"category", context)
}

/// `wp-includes/category.php::sanitize_category_field( $field, $value, $cat_id, $context )`.
pub fn sanitize_category_field<C: EscapeContext>(
    ctx: &mut C,
    field: &[u8],
    value: Value,
    cat_id: i64,
    context: &[u8],
) -> Result<Value, EscapeError<C::Error>> {
    sanitize_term_field(ctx, field, value, cat_id, b"category", context)
}

fn is_wp_error(value: &Value) -> bool {
    matches!(value, Value::Object { class, .. } if class == "WP_Error")
}

fn wp_error(code: &str, message: &str) -> Value {
    let mut messages = PhpArray::new();
    messages.insert(Key::Int(0), Value::String(message.as_bytes().to_vec()));
    let mut errors = PhpArray::new();
    put(&mut errors, code, Value::Array(messages));
    let mut properties = PhpArray::new();
    put(&mut properties, "errors", Value::Array(errors));
    put(&mut properties, "error_data", Value::Array(PhpArray::new()));
    put(
        &mut properties,
        "\0*\0additional_data",
        Value::Array(PhpArray::new()),
    );
    Value::Object {
        class: "WP_Error".to_owned(),
        properties,
    }
}

/// `WP_Term::get_instance( $term_id, $taxonomy )`, term-cache hits only.
/// Returns `false` for a zero id.
fn wp_term_get_instance<C: EscapeContext>(
    ctx: &mut C,
    cache: &mut ObjectCache,
    term_id: &Value,
    taxonomy: Option<&[u8]>,
) -> Result<Value, GetTermError<C::Error>> {
    let term_id = term_id.to_int();
    if term_id == 0 {
        return Ok(Value::Bool(false));
    }
    let hit = match cache.get(&Value::Int(term_id), b"terms", false) {
        Ok(lookup) if lookup.found => Some(lookup.value),
        _ => None,
    };
    let Some(Value::Object { properties, .. }) = hit else {
        return Err(GetTermError::DbMiss);
    };
    let cached_taxonomy = properties
        .get_bytes(b"taxonomy")
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    if let Some(taxonomy) = taxonomy
        && !taxonomy.is_empty()
        && taxonomy != cached_taxonomy.as_slice()
    {
        return Err(GetTermError::DbMiss);
    }
    let term = new_wp_term(&properties);
    let Value::Object { properties, .. } = &term else {
        unreachable!()
    };
    let filter = properties
        .get_bytes(b"filter")
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let taxonomy = properties
        .get_bytes(b"taxonomy")
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    Ok(sanitize_term(ctx, term, &taxonomy, &filter)?)
}

fn php_empty(value: &Value) -> bool {
    match value {
        Value::Array(a) => a.iter().next().is_none(),
        other => !other.to_bool(),
    }
}

/// `get_term( $term, $taxonomy, OBJECT, $filter )` with the term cache as the
/// only data source.
pub fn get_term<C: EscapeContext>(
    ctx: &mut C,
    cache: &mut ObjectCache,
    reg: &TaxonomyRegistry,
    term: &Value,
    taxonomy: &[u8],
    filter: &[u8],
) -> Result<Value, GetTermError<C::Error>> {
    if php_empty(term) {
        return Ok(wp_error("invalid_term", "Empty Term."));
    }
    if !taxonomy.is_empty() && !taxonomy_exists(reg, &Value::String(taxonomy.to_vec())) {
        return Ok(wp_error("invalid_taxonomy", "Invalid taxonomy."));
    }
    let resolved = match term {
        Value::Object { class, .. } if class == "WP_Term" => term.clone(),
        Value::Object { properties, .. } => {
            let current = properties
                .get_bytes(b"filter")
                .map(Value::to_string_bytes)
                .unwrap_or_default();
            if current.is_empty() || current == b"raw" {
                let sanitized = sanitize_term(ctx, term.clone(), taxonomy, b"raw")?;
                match sanitized {
                    Value::Object { properties, .. } => new_wp_term(&properties),
                    other => other,
                }
            } else {
                let id = properties
                    .get_bytes(b"term_id")
                    .cloned()
                    .unwrap_or(Value::Null);
                wp_term_get_instance(ctx, cache, &id, None)?
            }
        }
        other => wp_term_get_instance(ctx, cache, other, Some(taxonomy))?,
    };
    if is_wp_error(&resolved) {
        return Ok(resolved);
    }
    let Value::Object { properties, .. } = &resolved else {
        return Ok(Value::Null);
    };
    let taxonomy = properties
        .get_bytes(b"taxonomy")
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let old = resolved.clone();
    let tax_arg = Value::String(taxonomy.clone());
    let filtered = apply_filters(ctx, "get_term", resolved, std::slice::from_ref(&tax_arg));
    let hook = format!("get_{}", String::from_utf8_lossy(&taxonomy));
    let filtered = apply_filters(ctx, &hook, filtered, std::slice::from_ref(&tax_arg));
    let Value::Object { properties, class } = &filtered else {
        return Ok(filtered);
    };
    if class != "WP_Term" {
        return Ok(filtered);
    }
    let current_filter = properties
        .get_bytes(b"filter")
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    if filtered != old || current_filter != filter {
        let taxonomy = properties
            .get_bytes(b"taxonomy")
            .map(Value::to_string_bytes)
            .unwrap_or_default();
        return Ok(sanitize_term(ctx, filtered, &taxonomy, filter)?);
    }
    Ok(filtered)
}

/// `wp_get_term_taxonomy_parent_id( $term_id, $taxonomy )`.
pub fn wp_get_term_taxonomy_parent_id<C: EscapeContext>(
    ctx: &mut C,
    cache: &mut ObjectCache,
    reg: &TaxonomyRegistry,
    term_id: &Value,
    taxonomy: &[u8],
) -> Result<Value, GetTermError<C::Error>> {
    let term = get_term(ctx, cache, reg, term_id, taxonomy, b"raw")?;
    match &term {
        Value::Object { properties, .. } if !is_wp_error(&term) => Ok(Value::Int(
            properties.get_bytes(b"parent").map_or(0, Value::to_int),
        )),
        _ => Ok(Value::Bool(false)),
    }
}

/// `is_term_publicly_viewable( $term )`.
pub fn is_term_publicly_viewable<C: EscapeContext>(
    ctx: &mut C,
    cache: &mut ObjectCache,
    reg: &TaxonomyRegistry,
    term: &Value,
) -> Result<bool, GetTermError<C::Error>> {
    let term = get_term(ctx, cache, reg, term, b"", b"raw")?;
    match &term {
        Value::Object { properties, .. } => {
            let taxonomy = properties
                .get_bytes(b"taxonomy")
                .cloned()
                .unwrap_or(Value::Null);
            Ok(is_taxonomy_viewable(reg, &taxonomy))
        }
        _ => Ok(false),
    }
}

/// `get_object_term_cache( $id, $taxonomy )`; every cached relationship id
/// must also be in the term cache (the `_prime_term_caches` query is a miss).
pub fn get_object_term_cache<C: EscapeContext>(
    ctx: &mut C,
    cache: &mut ObjectCache,
    reg: &TaxonomyRegistry,
    id: &Value,
    taxonomy: &[u8],
) -> Result<Value, GetTermError<C::Error>> {
    let group = format!("{}_relationships", String::from_utf8_lossy(taxonomy));
    let cached = match cache.get(id, group.as_bytes(), false) {
        Ok(lookup) if lookup.found => lookup.value,
        _ => return Ok(Value::Bool(false)),
    };
    let Value::Array(entries) = cached else {
        return Ok(Value::Array(PhpArray::new()));
    };
    let mut term_ids = Vec::new();
    for (_, entry) in entries.iter() {
        match entry {
            Value::Int(i) => term_ids.push(*i),
            Value::Float(_) => term_ids.push(entry.to_int()),
            Value::String(s) if is_numeric_bytes(s) => term_ids.push(entry.to_int()),
            Value::Object { properties, .. } => {
                if let Some(v) = properties
                    .get_bytes(b"term_id")
                    .filter(|v| !matches!(v, Value::Null))
                {
                    term_ids.push(v.to_int());
                }
            }
            _ => {}
        }
    }
    let mut terms = PhpArray::new();
    for term_id in term_ids {
        let term = get_term(ctx, cache, reg, &Value::Int(term_id), taxonomy, b"raw")?;
        if is_wp_error(&term) {
            return Ok(term);
        }
        push_seq(&mut terms, term);
    }
    Ok(Value::Array(terms))
}

fn is_numeric_bytes(s: &[u8]) -> bool {
    let t = String::from_utf8_lossy(s);
    let t = t.trim_start();
    !t.is_empty() && t.trim_end().parse::<f64>().is_ok()
}

/// `clean_object_term_cache( $object_ids, $object_type )`.
pub fn clean_object_term_cache<C: HookContext>(
    ctx: &mut C,
    cache: &mut ObjectCache,
    reg: &TaxonomyRegistry,
    suspend_invalidation: bool,
    object_ids: &Value,
    object_type: &Value,
    time: Vec<u8>,
) {
    if suspend_invalidation {
        return;
    }
    let ids = match object_ids {
        Value::Array(a) => a.clone(),
        other => {
            let mut a = PhpArray::new();
            push_seq(&mut a, other.clone());
            a
        }
    };
    let taxonomies = get_object_taxonomies(reg, object_type, b"names");
    for (_, taxonomy) in taxonomies.iter() {
        let group = format!(
            "{}_relationships",
            String::from_utf8_lossy(&taxonomy.to_string_bytes())
        );
        for (_, id) in ids.iter() {
            let _ = cache.delete(id, group.as_bytes());
        }
    }
    let key = Value::String(b"last_changed".to_vec());
    let prev = match cache.get(&key, b"terms", false) {
        Ok(lookup) if lookup.found => lookup.value,
        _ => Value::Bool(false),
    };
    let mut stored = None;
    wp_cache_set_terms_last_changed(ctx, time, |_| prev, |_, v| stored = Some(v));
    if let Some(v) = stored {
        let _ = cache.set(&key, v, b"terms", 0);
    }
    do_action(
        ctx,
        "clean_object_term_cache",
        &[Value::Array(ids), object_type.clone()],
    );
}

// ---------------------------------------------------------------------------
// create_initial_taxonomies
// ---------------------------------------------------------------------------

/// The ambient values `create_initial_taxonomies()` reads.
#[derive(Debug, Clone, Default)]
pub struct InitialTaxonomyEnv {
    /// `did_action( 'init' )`.
    pub init_done: bool,
    /// `apply_filters( 'post_format_rewrite_base', 'type' )`.
    pub post_format_base: Vec<u8>,
    /// `get_option( 'category_base' )` / `get_option( 'tag_base' )`.
    pub category_base: Vec<u8>,
    pub tag_base: Vec<u8>,
    /// `$wp_rewrite->using_index_permalinks()`.
    pub using_index_permalinks: bool,
    /// `current_theme_supports( 'post-formats' )`.
    pub theme_supports_post_formats: bool,
    pub is_admin: bool,
    pub permalink_structure: Vec<u8>,
}

fn s(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn assoc(pairs: &[(&str, Value)]) -> Value {
    let mut arr = PhpArray::new();
    for (key, value) in pairs {
        put(&mut arr, key, value.clone());
    }
    Value::Array(arr)
}

fn caps(manage: &str, edit: &str, delete: &str, assign: &str) -> Value {
    assoc(&[
        ("manage_terms", s(manage)),
        ("edit_terms", s(edit)),
        ("delete_terms", s(delete)),
        ("assign_terms", s(assign)),
    ])
}

/// `wp-includes/taxonomy.php::create_initial_taxonomies()`.
pub fn create_initial_taxonomies<C: HookContext>(
    ctx: &mut C,
    reg: &mut TaxonomyRegistry,
    env: &InitialTaxonomyEnv,
) {
    // EP_CATEGORIES = 512 (1 << 9), EP_TAGS = 1024 (1 << 10).
    let (rw_category, rw_tag, rw_format) = if !env.init_done {
        (Value::Bool(false), Value::Bool(false), Value::Bool(false))
    } else {
        let base_or = |base: &[u8], default: &str| {
            if base.is_empty() || base == b"0" {
                s(default)
            } else {
                Value::String(base.to_vec())
            }
        };
        let with_front = |base: &[u8]| {
            Value::Bool((base.is_empty() || base == b"0") || env.using_index_permalinks)
        };
        (
            assoc(&[
                ("hierarchical", Value::Bool(true)),
                ("slug", base_or(&env.category_base, "category")),
                ("with_front", with_front(&env.category_base)),
                ("ep_mask", Value::Int(512)),
            ]),
            assoc(&[
                ("hierarchical", Value::Bool(false)),
                ("slug", base_or(&env.tag_base, "tag")),
                ("with_front", with_front(&env.tag_base)),
                ("ep_mask", Value::Int(1024)),
            ]),
            if env.post_format_base.is_empty() || env.post_format_base == b"0" {
                Value::Bool(false)
            } else {
                assoc(&[("slug", Value::String(env.post_format_base.clone()))])
            },
        )
    };
    let obj = |names: &[&str]| {
        let mut arr = PhpArray::new();
        for (i, n) in names.iter().enumerate() {
            arr.insert(Key::Int(i as i64), s(n));
        }
        Value::Array(arr)
    };
    let mut register = |name: &str, object_type: Value, args: Value| {
        let _ = register_taxonomy(
            ctx,
            reg,
            name.as_bytes(),
            &object_type,
            &args,
            env.is_admin,
            &env.permalink_structure,
        );
    };
    let names2 = |a: &str, b: &str| assoc(&[("name", s(a)), ("singular_name", s(b))]);

    register(
        "category",
        s("post"),
        assoc(&[
            ("hierarchical", Value::Bool(true)),
            ("query_var", s("category_name")),
            ("rewrite", rw_category),
            ("public", Value::Bool(true)),
            ("show_ui", Value::Bool(true)),
            ("show_admin_column", Value::Bool(true)),
            ("_builtin", Value::Bool(true)),
            (
                "capabilities",
                caps(
                    "manage_categories",
                    "edit_categories",
                    "delete_categories",
                    "assign_categories",
                ),
            ),
            ("show_in_rest", Value::Bool(true)),
            ("rest_base", s("categories")),
            ("rest_controller_class", s("WP_REST_Terms_Controller")),
        ]),
    );
    register(
        "post_tag",
        s("post"),
        assoc(&[
            ("hierarchical", Value::Bool(false)),
            ("query_var", s("tag")),
            ("rewrite", rw_tag),
            ("public", Value::Bool(true)),
            ("show_ui", Value::Bool(true)),
            ("show_admin_column", Value::Bool(true)),
            ("_builtin", Value::Bool(true)),
            (
                "capabilities",
                caps(
                    "manage_post_tags",
                    "edit_post_tags",
                    "delete_post_tags",
                    "assign_post_tags",
                ),
            ),
            ("show_in_rest", Value::Bool(true)),
            ("rest_base", s("tags")),
            ("rest_controller_class", s("WP_REST_Terms_Controller")),
        ]),
    );
    register(
        "nav_menu",
        s("nav_menu_item"),
        assoc(&[
            ("public", Value::Bool(false)),
            ("hierarchical", Value::Bool(false)),
            ("labels", names2("Navigation Menus", "Navigation Menu")),
            ("query_var", Value::Bool(false)),
            ("rewrite", Value::Bool(false)),
            ("show_ui", Value::Bool(false)),
            ("_builtin", Value::Bool(true)),
            ("show_in_nav_menus", Value::Bool(false)),
            (
                "capabilities",
                caps(
                    "edit_theme_options",
                    "edit_theme_options",
                    "edit_theme_options",
                    "edit_theme_options",
                ),
            ),
            ("show_in_rest", Value::Bool(true)),
            ("rest_base", s("menus")),
            ("rest_controller_class", s("WP_REST_Menus_Controller")),
        ]),
    );
    register(
        "link_category",
        s("link"),
        assoc(&[
            ("hierarchical", Value::Bool(false)),
            (
                "labels",
                assoc(&[
                    ("name", s("Link Categories")),
                    ("singular_name", s("Link Category")),
                    ("search_items", s("Search Link Categories")),
                    ("popular_items", Value::Null),
                    ("all_items", s("All Link Categories")),
                    ("edit_item", s("Edit Link Category")),
                    ("update_item", s("Update Link Category")),
                    ("add_new_item", s("Add Link Category")),
                    ("new_item_name", s("New Link Category Name")),
                    ("separate_items_with_commas", Value::Null),
                    ("add_or_remove_items", Value::Null),
                    ("choose_from_most_used", Value::Null),
                    ("back_to_items", s("&larr; Go to Link Categories")),
                ]),
            ),
            (
                "capabilities",
                caps(
                    "manage_links",
                    "manage_links",
                    "manage_links",
                    "manage_links",
                ),
            ),
            ("query_var", Value::Bool(false)),
            ("rewrite", Value::Bool(false)),
            ("public", Value::Bool(false)),
            ("show_ui", Value::Bool(true)),
            ("_builtin", Value::Bool(true)),
        ]),
    );
    register(
        "post_format",
        s("post"),
        assoc(&[
            ("public", Value::Bool(true)),
            ("hierarchical", Value::Bool(false)),
            ("labels", names2("Formats", "Format")),
            ("query_var", Value::Bool(true)),
            ("rewrite", rw_format),
            ("show_ui", Value::Bool(false)),
            ("_builtin", Value::Bool(true)),
            (
                "show_in_nav_menus",
                Value::Bool(env.theme_supports_post_formats),
            ),
        ]),
    );
    register(
        "wp_theme",
        obj(&["wp_template", "wp_template_part", "wp_global_styles"]),
        assoc(&[
            ("public", Value::Bool(false)),
            ("hierarchical", Value::Bool(false)),
            ("labels", names2("Themes", "Theme")),
            ("query_var", Value::Bool(false)),
            ("rewrite", Value::Bool(false)),
            ("show_ui", Value::Bool(false)),
            ("_builtin", Value::Bool(true)),
            ("show_in_nav_menus", Value::Bool(false)),
            ("show_in_rest", Value::Bool(false)),
        ]),
    );
    register(
        "wp_template_part_area",
        obj(&["wp_template_part"]),
        assoc(&[
            ("public", Value::Bool(false)),
            ("hierarchical", Value::Bool(false)),
            (
                "labels",
                names2("Template Part Areas", "Template Part Area"),
            ),
            ("query_var", Value::Bool(false)),
            ("rewrite", Value::Bool(false)),
            ("show_ui", Value::Bool(false)),
            ("_builtin", Value::Bool(true)),
            ("show_in_nav_menus", Value::Bool(false)),
            ("show_in_rest", Value::Bool(false)),
        ]),
    );
    register(
        "wp_pattern_category",
        obj(&["wp_block"]),
        assoc(&[
            ("public", Value::Bool(false)),
            ("publicly_queryable", Value::Bool(false)),
            ("hierarchical", Value::Bool(false)),
            (
                "labels",
                assoc(&[
                    ("name", s("Pattern Categories")),
                    ("singular_name", s("Pattern Category")),
                    ("add_new_item", s("Add Category")),
                    ("add_or_remove_items", s("Add or remove pattern categories")),
                    ("back_to_items", s("&larr; Go to Pattern Categories")),
                    (
                        "choose_from_most_used",
                        s("Choose from the most used pattern categories"),
                    ),
                    ("edit_item", s("Edit Pattern Category")),
                    ("item_link", s("Pattern Category Link")),
                    ("item_link_description", s("A link to a pattern category.")),
                    ("items_list", s("Pattern Categories list")),
                    (
                        "items_list_navigation",
                        s("Pattern Categories list navigation"),
                    ),
                    ("new_item_name", s("New Pattern Category Name")),
                    ("no_terms", s("No pattern categories")),
                    ("not_found", s("No pattern categories found.")),
                    ("popular_items", s("Popular Pattern Categories")),
                    ("search_items", s("Search Pattern Categories")),
                    (
                        "separate_items_with_commas",
                        s("Separate pattern categories with commas"),
                    ),
                    ("update_item", s("Update Pattern Category")),
                    ("view_item", s("View Pattern Category")),
                ]),
            ),
            ("query_var", Value::Bool(false)),
            ("rewrite", Value::Bool(false)),
            ("show_ui", Value::Bool(true)),
            ("_builtin", Value::Bool(true)),
            ("show_in_nav_menus", Value::Bool(false)),
            ("show_in_rest", Value::Bool(true)),
            ("show_admin_column", Value::Bool(true)),
            ("show_tagcloud", Value::Bool(false)),
        ]),
    );
}
