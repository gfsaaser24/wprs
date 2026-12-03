//! Direct ports of the WordPress 7.1.4 Abilities API category classes,
//! functions, and REST controller:
//!
//! - `wp-includes/abilities-api/class-wp-ability-category.php`
//! - `wp-includes/abilities-api/class-wp-ability-categories-registry.php`
//! - `wp-includes/abilities-api.php` (category functions)
//! - `wp-includes/abilities.php` (`wp_register_core_ability_categories`)
//! - `wp-includes/rest-api/endpoints/class-wp-rest-abilities-v1-categories-controller.php`

use crate::url::{add_query_arg, rest_url};
use crate::{RestContext, RestError, can};
use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn bytes(b: &[u8]) -> Value {
    Value::String(b.to_vec())
}

fn put(arr: &mut PhpArray, k: &str, v: Value) {
    arr.insert(key(k), v);
}

fn list_str(items: &[&str]) -> Value {
    let mut arr = PhpArray::new();
    for (i, s) in items.iter().enumerate() {
        arr.insert(Key::Int(i as i64), text(s));
    }
    Value::Array(arr)
}

fn is_empty_val(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Int(n) => *n == 0,
        Value::Float(f) => *f == 0.0,
        Value::String(s) => s.is_empty() || s == b"0",
        Value::Array(a) => a.is_empty(),
        Value::Object { .. } => false,
    }
}

fn esc_html_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#039;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Validates `/^[a-z0-9]+(?:-[a-z0-9]+)*$/`.
pub fn is_valid_ability_category_slug(slug: &str) -> bool {
    if slug.is_empty() {
        return false;
    }
    let bytes = slug.as_bytes();
    if bytes[0] == b'-' || bytes[bytes.len() - 1] == b'-' {
        return false;
    }
    let mut prev_dash = false;
    for &b in bytes {
        if b == b'-' {
            if prev_dash {
                return false;
            }
            prev_dash = true;
        } else if b.is_ascii_lowercase() || b.is_ascii_digit() {
            prev_dash = false;
        } else {
            return false;
        }
    }
    true
}

fn doing_it_wrong<C: HookContext>(ctx: &mut C, function_name: &str, message: &str, version: &str) {
    do_action(
        ctx,
        "doing_it_wrong_run",
        &[text(function_name), text(message), text(version)],
    );
}

fn wp_error(code: &str, message: &str, data: Option<Value>) -> Value {
    let mut errors = PhpArray::new();
    let mut msgs = PhpArray::new();
    msgs.insert(Key::Int(0), text(message));
    put(&mut errors, code, Value::Array(msgs));

    let mut error_data = PhpArray::new();
    if let Some(d) = data {
        put(&mut error_data, code, d);
    }

    let mut props = PhpArray::new();
    put(&mut props, "errors", Value::Array(errors));
    put(&mut props, "error_data", Value::Array(error_data));
    Value::Object {
        class: "WP_Error".into(),
        properties: props,
    }
}

/// `wp-includes/abilities-api/class-wp-ability-category.php::WP_Ability_Category`.
#[derive(Debug, Clone)]
pub struct WpAbilityCategory {
    slug: String,
    label: String,
    description: String,
    meta: Value,
}

/// Warning recorded by `WP_Ability_Category::__construct` for unknown properties.
#[derive(Debug, Clone)]
pub struct DoingItWrongNotice {
    pub function: String,
    pub message: String,
    pub version: String,
}

impl WpAbilityCategory {
    /// `WP_Ability_Category::__construct( string $slug, array $args )`.
    pub fn new(slug: &str, args: &PhpArray) -> Result<(Self, Vec<DoingItWrongNotice>), String> {
        if slug.is_empty() {
            return Err("The ability category slug cannot be empty.".to_owned());
        }

        let properties = Self::prepare_properties(args)?;
        let mut cat = Self {
            slug: slug.to_owned(),
            label: String::new(),
            description: String::new(),
            meta: Value::Array(PhpArray::new()),
        };
        let mut notices = Vec::new();

        for (k, v) in properties.iter() {
            let prop_name = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            match prop_name.as_str() {
                "slug" => {
                    cat.slug = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
                }
                "label" => {
                    cat.label = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
                }
                "description" => {
                    cat.description = String::from_utf8_lossy(&v.to_string_bytes()).into_owned();
                }
                "meta" => {
                    cat.meta = v.clone();
                }
                _ => {
                    notices.push(DoingItWrongNotice {
                        function: "WP_Ability_Category::__construct".to_owned(),
                        message: format!(
                            "Property \"<code>{}</code>\" is not a valid property for ability category \"<code>{}</code>\". Please check the <code>WP_Ability_Category</code> class for allowed properties.",
                            esc_html_str(&prop_name),
                            esc_html_str(&cat.slug),
                        ),
                        version: "6.9.0".to_owned(),
                    });
                }
            }
        }

        Ok((cat, notices))
    }

    /// `WP_Ability_Category::prepare_properties( array $args ): array`.
    pub fn prepare_properties(args: &PhpArray) -> Result<PhpArray, String> {
        match args.get_bytes(b"label") {
            Some(v @ Value::String(_)) if !is_empty_val(v) => {}
            _ => {
                return Err(
                    "The ability category properties must contain a `label` string.".to_owned(),
                );
            }
        }

        match args.get_bytes(b"description") {
            Some(v @ Value::String(_)) if !is_empty_val(v) => {}
            _ => {
                return Err(
                    "The ability category properties must contain a `description` string."
                        .to_owned(),
                );
            }
        }

        if let Some(meta) = args.get_bytes(b"meta")
            && !matches!(meta, Value::Null | Value::Array(_))
        {
            return Err(
                "The ability category properties should provide a valid `meta` array.".to_owned(),
            );
        }

        Ok(args.clone())
    }

    /// `WP_Ability_Category::get_slug(): string`.
    pub fn get_slug(&self) -> &str {
        &self.slug
    }

    /// `WP_Ability_Category::get_label(): string`.
    pub fn get_label(&self) -> &str {
        &self.label
    }

    /// `WP_Ability_Category::get_description(): string`.
    pub fn get_description(&self) -> &str {
        &self.description
    }

    /// `WP_Ability_Category::get_meta(): array`.
    pub fn get_meta(&self) -> &Value {
        &self.meta
    }

    /// `WP_Ability_Category::__wakeup(): void`.
    pub fn wakeup(&self) -> Result<(), String> {
        Err("WP_Ability_Category should never be unserialized.".to_owned())
    }

    /// `WP_Ability_Category::__sleep(): array`.
    pub fn sleep(&self) -> Result<(), String> {
        Err("WP_Ability_Category should never be serialized.".to_owned())
    }

    /// Converts category properties to a plain `PhpArray` for inspection/serialization.
    pub fn to_php_array(&self) -> PhpArray {
        let mut arr = PhpArray::new();
        put(&mut arr, "slug", text(&self.slug));
        put(&mut arr, "label", text(&self.label));
        put(&mut arr, "description", text(&self.description));
        put(&mut arr, "meta", self.meta.clone());
        arr
    }
}

/// `wp-includes/abilities-api/class-wp-ability-categories-registry.php::WP_Ability_Categories_Registry`.
#[derive(Debug, Default, Clone)]
pub struct WpAbilityCategoriesRegistry {
    registered_categories: Vec<(String, WpAbilityCategory)>,
}

impl WpAbilityCategoriesRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// `WP_Ability_Categories_Registry::register( string $slug, array $args ): ?WP_Ability_Category`.
    pub fn register<C: HookContext>(
        &mut self,
        ctx: &mut C,
        slug: &str,
        args: PhpArray,
    ) -> Option<WpAbilityCategory> {
        if self.is_registered(slug) {
            doing_it_wrong(
                ctx,
                "WP_Ability_Categories_Registry::register",
                &format!(
                    "Ability category \"{}\" is already registered.",
                    esc_html_str(slug)
                ),
                "6.9.0",
            );
            return None;
        }

        if !is_valid_ability_category_slug(slug) {
            doing_it_wrong(
                ctx,
                "WP_Ability_Categories_Registry::register",
                "Ability category slug must contain only lowercase alphanumeric characters and dashes.",
                "6.9.0",
            );
            return None;
        }

        let filtered = apply_filters(
            ctx,
            "wp_register_ability_category_args",
            Value::Array(args),
            &[text(slug)],
        );
        let filtered_arr = match filtered {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        };

        match WpAbilityCategory::new(slug, &filtered_arr) {
            Ok((cat, notices)) => {
                for n in notices {
                    doing_it_wrong(ctx, &n.function, &n.message, &n.version);
                }
                self.registered_categories
                    .push((slug.to_owned(), cat.clone()));
                Some(cat)
            }
            Err(msg) => {
                doing_it_wrong(
                    ctx,
                    "WP_Ability_Categories_Registry::register",
                    &msg,
                    "6.9.0",
                );
                None
            }
        }
    }

    /// `WP_Ability_Categories_Registry::unregister( string $slug ): ?WP_Ability_Category`.
    pub fn unregister<C: HookContext>(
        &mut self,
        ctx: &mut C,
        slug: &str,
    ) -> Option<WpAbilityCategory> {
        let Some(pos) = self
            .registered_categories
            .iter()
            .position(|(s, _)| s == slug)
        else {
            doing_it_wrong(
                ctx,
                "WP_Ability_Categories_Registry::unregister",
                &format!("Ability category \"{}\" not found.", esc_html_str(slug)),
                "6.9.0",
            );
            return None;
        };
        let (_, cat) = self.registered_categories.remove(pos);
        Some(cat)
    }

    /// `WP_Ability_Categories_Registry::get_all_registered(): array`.
    pub fn get_all_registered(&self) -> &[(String, WpAbilityCategory)] {
        &self.registered_categories
    }

    /// `WP_Ability_Categories_Registry::is_registered( string $slug ): bool`.
    pub fn is_registered(&self, slug: &str) -> bool {
        self.registered_categories.iter().any(|(s, _)| s == slug)
    }

    /// `WP_Ability_Categories_Registry::get_registered( string $slug ): ?WP_Ability_Category`.
    pub fn get_registered<C: HookContext>(
        &self,
        ctx: &mut C,
        slug: &str,
    ) -> Option<&WpAbilityCategory> {
        if let Some((_, cat)) = self.registered_categories.iter().find(|(s, _)| s == slug) {
            return Some(cat);
        }
        doing_it_wrong(
            ctx,
            "WP_Ability_Categories_Registry::get_registered",
            &format!("Ability category \"{}\" not found.", esc_html_str(slug)),
            "6.9.0",
        );
        None
    }

    /// `WP_Ability_Categories_Registry::get_instance(): ?self`.
    ///
    /// Returns `true` if the singleton instance is initialized (creating it and firing
    /// `wp_abilities_api_categories_init` on first call after `init`), or `false` if
    /// `init` has not yet fired.
    pub fn ensure_instance<C: HookContext>(
        ctx: &mut C,
        slot: &mut Option<Self>,
        register_core: bool,
    ) -> bool {
        if ctx.hooks().did_action("init") == 0 {
            doing_it_wrong(
                ctx,
                "WP_Ability_Categories_Registry::get_instance",
                "Ability API should not be initialized before the <code>init</code> action has fired.",
                "6.9.0",
            );
            return false;
        }

        if slot.is_none() {
            *slot = Some(Self::new());
            if register_core {
                // In WordPress core, wp_register_core_ability_categories is hooked to
                // `wp_abilities_api_categories_init` at priority 10.
                let mut core_args_site = PhpArray::new();
                put(&mut core_args_site, "label", text("Site"));
                put(
                    &mut core_args_site,
                    "description",
                    text("Abilities that retrieve or modify site information and settings."),
                );
                let mut core_args_user = PhpArray::new();
                put(&mut core_args_user, "label", text("User"));
                put(
                    &mut core_args_user,
                    "description",
                    text("Abilities that retrieve or modify user information and settings."),
                );
                if let Some(reg) = slot.as_mut() {
                    reg.register(ctx, "site", core_args_site);
                    reg.register(ctx, "user", core_args_user);
                }
            }
            do_action(ctx, "wp_abilities_api_categories_init", &[]);
        }

        true
    }

    /// `WP_Ability_Categories_Registry::__wakeup(): void`.
    pub fn wakeup(&self) -> Result<(), String> {
        Err("WP_Ability_Categories_Registry should never be unserialized.".to_owned())
    }

    /// `WP_Ability_Categories_Registry::__sleep(): array`.
    pub fn sleep(&self) -> Result<(), String> {
        Err("WP_Ability_Categories_Registry should never be serialized.".to_owned())
    }
}

/// `wp-includes/abilities.php::wp_register_core_ability_categories()`.
pub fn wp_register_core_ability_categories<C: HookContext>(
    ctx: &mut C,
    slot: &mut Option<WpAbilityCategoriesRegistry>,
) {
    let mut site = PhpArray::new();
    put(&mut site, "label", text("Site"));
    put(
        &mut site,
        "description",
        text("Abilities that retrieve or modify site information and settings."),
    );
    let _ = wp_register_ability_category(ctx, slot, "site", site);

    let mut user = PhpArray::new();
    put(&mut user, "label", text("User"));
    put(
        &mut user,
        "description",
        text("Abilities that retrieve or modify user information and settings."),
    );
    let _ = wp_register_ability_category(ctx, slot, "user", user);
}

/// `wp-includes/abilities-api.php::wp_register_ability_category( string $slug, array $args )`.
pub fn wp_register_ability_category<C: HookContext>(
    ctx: &mut C,
    slot: &mut Option<WpAbilityCategoriesRegistry>,
    slug: &str,
    args: PhpArray,
) -> Option<WpAbilityCategory> {
    if !ctx
        .hooks()
        .doing_action(Some("wp_abilities_api_categories_init"))
    {
        doing_it_wrong(
            ctx,
            "wp_register_ability_category",
            &format!(
                "Ability categories must be registered on the <code>wp_abilities_api_categories_init</code> action. The ability category <code>{}</code> was not registered.",
                esc_html_str(slug),
            ),
            "6.9.0",
        );
        return None;
    }

    if !WpAbilityCategoriesRegistry::ensure_instance(ctx, slot, false) {
        return None;
    }
    slot.as_mut()?.register(ctx, slug, args)
}

/// `wp-includes/abilities-api.php::wp_unregister_ability_category( string $slug )`.
pub fn wp_unregister_ability_category<C: HookContext>(
    ctx: &mut C,
    slot: &mut Option<WpAbilityCategoriesRegistry>,
    slug: &str,
) -> Option<WpAbilityCategory> {
    if !WpAbilityCategoriesRegistry::ensure_instance(ctx, slot, true) {
        return None;
    }
    slot.as_mut()?.unregister(ctx, slug)
}

/// `wp-includes/abilities-api.php::wp_has_ability_category( string $slug )`.
pub fn wp_has_ability_category<C: HookContext>(
    ctx: &mut C,
    slot: &mut Option<WpAbilityCategoriesRegistry>,
    slug: &str,
) -> bool {
    if !WpAbilityCategoriesRegistry::ensure_instance(ctx, slot, true) {
        return false;
    }
    slot.as_ref().is_some_and(|r| r.is_registered(slug))
}

/// `wp-includes/abilities-api.php::wp_get_ability_category( string $slug )`.
pub fn wp_get_ability_category<C: HookContext>(
    ctx: &mut C,
    slot: &mut Option<WpAbilityCategoriesRegistry>,
    slug: &str,
) -> Option<WpAbilityCategory> {
    if !WpAbilityCategoriesRegistry::ensure_instance(ctx, slot, true) {
        return None;
    }
    let reg = slot.as_ref()?.clone();
    reg.get_registered(ctx, slug).cloned()
}

/// `wp-includes/abilities-api.php::wp_get_ability_categories()`.
pub fn wp_get_ability_categories<C: HookContext>(
    ctx: &mut C,
    slot: &mut Option<WpAbilityCategoriesRegistry>,
) -> Vec<(String, WpAbilityCategory)> {
    if !WpAbilityCategoriesRegistry::ensure_instance(ctx, slot, true) {
        return Vec::new();
    }
    slot.as_ref()
        .map(|r| r.get_all_registered().to_vec())
        .unwrap_or_default()
}

/// `wp-includes/rest-api/endpoints/class-wp-rest-abilities-v1-categories-controller.php::WP_REST_Abilities_V1_Categories_Controller`.
#[derive(Debug, Clone)]
pub struct WpRestAbilitiesV1CategoriesController {
    pub namespace: String,
    pub rest_base: String,
}

impl Default for WpRestAbilitiesV1CategoriesController {
    fn default() -> Self {
        Self::new()
    }
}

const CATEGORY_CONTEXTS: &[(&str, &[&str])] = &[
    ("slug", &["view", "edit", "embed"]),
    ("label", &["view", "edit", "embed"]),
    ("description", &["view", "edit"]),
    ("meta", &["view", "edit"]),
];

fn field_included(field: &str, request: &PhpArray) -> bool {
    let Some(fields_val) = request.get_bytes(b"_fields") else {
        return true;
    };
    let raw = match fields_val {
        Value::String(s) => String::from_utf8_lossy(s).into_owned(),
        Value::Array(a) => a
            .iter()
            .map(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .collect::<Vec<_>>()
            .join(","),
        _ => return true,
    };
    if raw.trim().is_empty() {
        return true;
    }
    raw.split(',')
        .map(str::trim)
        .any(|f| f == field || f.starts_with(&format!("{field}.")))
}

impl WpRestAbilitiesV1CategoriesController {
    pub fn new() -> Self {
        Self {
            namespace: "wp-abilities/v1".to_owned(),
            rest_base: "categories".to_owned(),
        }
    }

    /// `WP_REST_Abilities_V1_Categories_Controller::register_routes(): void`.
    pub fn register_routes(&self) -> Value {
        let mut routes = PhpArray::new();

        let collection_route = format!("/{}/{}", self.namespace, self.rest_base);
        let mut col_ep = PhpArray::new();
        put(&mut col_ep, "methods", text("GET"));
        put(&mut col_ep, "args", self.get_collection_params());
        let mut col_list = PhpArray::new();
        col_list.insert(Key::Int(0), Value::Array(col_ep));
        put(&mut routes, &collection_route, Value::Array(col_list));

        let item_route = format!(
            "/{}/{}/(?P<slug>[a-z0-9]+(?:-[a-z0-9]+)*)",
            self.namespace, self.rest_base
        );
        let mut slug_arg = PhpArray::new();
        put(
            &mut slug_arg,
            "description",
            text("Unique identifier for the ability category."),
        );
        put(&mut slug_arg, "type", text("string"));
        put(&mut slug_arg, "pattern", text("^[a-z0-9]+(?:-[a-z0-9]+)*$"));
        let mut item_args = PhpArray::new();
        put(&mut item_args, "slug", Value::Array(slug_arg));
        let mut item_ep = PhpArray::new();
        put(&mut item_ep, "methods", text("GET"));
        put(&mut item_ep, "args", Value::Array(item_args));
        let mut item_list = PhpArray::new();
        item_list.insert(Key::Int(0), Value::Array(item_ep));
        put(&mut routes, &item_route, Value::Array(item_list));

        Value::Array(routes)
    }

    /// `WP_REST_Abilities_V1_Categories_Controller::get_collection_params(): array`.
    pub fn get_collection_params(&self) -> Value {
        let mut context = PhpArray::new();
        put(
            &mut context,
            "description",
            text("Scope under which the request is made; determines fields present in response."),
        );
        put(&mut context, "type", text("string"));
        put(&mut context, "sanitize_callback", text("sanitize_key"));
        put(
            &mut context,
            "validate_callback",
            text("rest_validate_request_arg"),
        );
        put(&mut context, "enum", list_str(&["view", "embed", "edit"]));
        put(&mut context, "default", text("view"));

        let mut page = PhpArray::new();
        put(
            &mut page,
            "description",
            text("Current page of the collection."),
        );
        put(&mut page, "type", text("integer"));
        put(&mut page, "default", Value::Int(1));
        put(&mut page, "minimum", Value::Int(1));

        let mut per_page = PhpArray::new();
        put(
            &mut per_page,
            "description",
            text("Maximum number of items to be returned in result set."),
        );
        put(&mut per_page, "type", text("integer"));
        put(&mut per_page, "default", Value::Int(50));
        put(&mut per_page, "minimum", Value::Int(1));
        put(&mut per_page, "maximum", Value::Int(100));

        let mut out = PhpArray::new();
        put(&mut out, "context", Value::Array(context));
        put(&mut out, "page", Value::Array(page));
        put(&mut out, "per_page", Value::Array(per_page));
        Value::Array(out)
    }

    /// `WP_REST_Abilities_V1_Categories_Controller::get_item_schema(): array`.
    pub fn get_item_schema(&self) -> Value {
        let mut slug = PhpArray::new();
        put(
            &mut slug,
            "description",
            text("Unique identifier for the ability category."),
        );
        put(&mut slug, "type", text("string"));
        put(&mut slug, "context", list_str(&["view", "edit", "embed"]));
        put(&mut slug, "readonly", Value::Bool(true));

        let mut label = PhpArray::new();
        put(
            &mut label,
            "description",
            text("Display label for the category."),
        );
        put(&mut label, "type", text("string"));
        put(&mut label, "context", list_str(&["view", "edit", "embed"]));
        put(&mut label, "readonly", Value::Bool(true));

        let mut description = PhpArray::new();
        put(
            &mut description,
            "description",
            text("Description of the category."),
        );
        put(&mut description, "type", text("string"));
        put(&mut description, "context", list_str(&["view", "edit"]));
        put(&mut description, "readonly", Value::Bool(true));

        let mut meta = PhpArray::new();
        put(
            &mut meta,
            "description",
            text("Meta information about the category."),
        );
        put(&mut meta, "type", text("object"));
        put(&mut meta, "context", list_str(&["view", "edit"]));
        put(&mut meta, "readonly", Value::Bool(true));

        let mut properties = PhpArray::new();
        put(&mut properties, "slug", Value::Array(slug));
        put(&mut properties, "label", Value::Array(label));
        put(&mut properties, "description", Value::Array(description));
        put(&mut properties, "meta", Value::Array(meta));

        let mut schema = PhpArray::new();
        put(
            &mut schema,
            "$schema",
            text("http://json-schema.org/draft-04/schema#"),
        );
        put(&mut schema, "title", text("ability-category"));
        put(&mut schema, "type", text("object"));
        put(&mut schema, "properties", Value::Array(properties));
        Value::Array(schema)
    }

    /// `WP_REST_Abilities_V1_Categories_Controller::get_items_permissions_check( $request )`.
    pub fn get_items_permissions_check<C: RestContext>(
        &self,
        ctx: &mut C,
    ) -> Result<bool, RestError> {
        can(ctx, b"read", &[])
    }

    /// `WP_REST_Abilities_V1_Categories_Controller::get_item_permissions_check( $request )`.
    pub fn get_item_permissions_check<C: RestContext>(
        &self,
        ctx: &mut C,
    ) -> Result<bool, RestError> {
        can(ctx, b"read", &[])
    }

    /// `WP_REST_Abilities_V1_Categories_Controller::prepare_item_for_response( $category, $request )`.
    pub fn prepare_item_for_response<C: RestContext>(
        &self,
        ctx: &mut C,
        category: &WpAbilityCategory,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        let context = request
            .get_bytes(b"context")
            .and_then(|v| match v {
                Value::String(s) => Some(String::from_utf8_lossy(s).into_owned()),
                _ => None,
            })
            .unwrap_or_else(|| "view".to_owned());

        let raw_fields = [
            ("slug", text(category.get_slug())),
            ("label", text(category.get_label())),
            ("description", text(category.get_description())),
            ("meta", category.get_meta().clone()),
        ];

        let mut data = PhpArray::new();
        for (name, val) in raw_fields {
            let allowed = CATEGORY_CONTEXTS
                .iter()
                .find(|(n, _)| *n == name)
                .is_some_and(|(_, ctxs)| ctxs.contains(&context.as_str()));
            if allowed {
                put(&mut data, name, val);
            }
        }

        let mut links = PhpArray::new();
        if field_included("_links", request) || field_included("_embedded", request) {
            let self_href = rest_url(
                ctx,
                format!(
                    "/{}/{}/{}",
                    self.namespace,
                    self.rest_base,
                    category.get_slug()
                )
                .as_bytes(),
            )?;
            let col_href = rest_url(
                ctx,
                format!("/{}/{}", self.namespace, self.rest_base).as_bytes(),
            )?;
            let abilities_href = rest_url(
                ctx,
                format!(
                    "/{}/abilities?category={}",
                    self.namespace,
                    category.get_slug()
                )
                .as_bytes(),
            )?;

            let make_link = |href: Vec<u8>| {
                let mut item = PhpArray::new();
                put(&mut item, "href", bytes(&href));
                put(&mut item, "attributes", Value::Array(PhpArray::new()));
                let mut list = PhpArray::new();
                list.insert(Key::Int(0), Value::Array(item));
                Value::Array(list)
            };

            put(&mut links, "self", make_link(self_href));
            put(&mut links, "collection", make_link(col_href));
            put(&mut links, "abilities", make_link(abilities_href));
        }

        let mut resp = PhpArray::new();
        put(&mut resp, "data", Value::Array(data));
        put(&mut resp, "links", Value::Array(links));
        put(&mut resp, "status", Value::Int(200));
        Ok(Value::Array(resp))
    }

    /// `WP_REST_Abilities_V1_Categories_Controller::get_item( $request )`.
    pub fn get_item<C: RestContext>(
        &self,
        ctx: &mut C,
        registry: &WpAbilityCategoriesRegistry,
        request: &PhpArray,
    ) -> Result<Value, RestError> {
        let slug = request
            .get_bytes(b"slug")
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();

        if !registry.is_registered(&slug) {
            let mut err_data = PhpArray::new();
            put(&mut err_data, "status", Value::Int(404));
            return Ok(wp_error(
                "rest_ability_category_not_found",
                "Ability category not found.",
                Some(Value::Array(err_data)),
            ));
        }

        let Some(cat) = registry.get_registered(ctx, &slug) else {
            let mut err_data = PhpArray::new();
            put(&mut err_data, "status", Value::Int(404));
            return Ok(wp_error(
                "rest_ability_category_not_found",
                "Ability category not found.",
                Some(Value::Array(err_data)),
            ));
        };

        self.prepare_item_for_response(ctx, cat, request)
    }

    /// `WP_REST_Abilities_V1_Categories_Controller::get_items( $request )`.
    pub fn get_items<C: RestContext>(
        &self,
        ctx: &mut C,
        categories: &[(String, WpAbilityCategory)],
        request: &PhpArray,
        method: &str,
        query_params: &PhpArray,
    ) -> Result<Value, RestError> {
        let page = request
            .get_bytes(b"page")
            .map(Value::to_int)
            .filter(|&n| n >= 1)
            .unwrap_or(1);
        let per_page = request
            .get_bytes(b"per_page")
            .map(Value::to_int)
            .filter(|&n| n >= 1)
            .unwrap_or(50);

        let total_categories = categories.len() as i64;
        let max_pages = if total_categories == 0 {
            0
        } else {
            (total_categories + per_page - 1) / per_page
        };

        let mut items_arr = PhpArray::new();
        if !method.eq_ignore_ascii_case("HEAD") {
            let offset = ((page - 1) * per_page) as usize;
            let end = (offset + per_page as usize).min(categories.len());
            if offset < categories.len() {
                for (i, (_, cat)) in categories[offset..end].iter().enumerate() {
                    let prepared = self.prepare_item_for_response(ctx, cat, request)?;
                    if let Value::Array(prep_arr) = prepared {
                        let mut item = match prep_arr.get_bytes(b"data") {
                            Some(Value::Array(d)) => d.clone(),
                            _ => PhpArray::new(),
                        };
                        if let Some(Value::Array(links)) = prep_arr.get_bytes(b"links")
                            && !links.is_empty()
                        {
                            let mut compact = PhpArray::new();
                            for (rel, entries) in links.iter() {
                                if let Value::Array(ent_arr) = entries {
                                    let mut compact_list = PhpArray::new();
                                    for (idx, entry) in ent_arr.iter() {
                                        if let Value::Array(e) = entry {
                                            let mut ce = PhpArray::new();
                                            if let Some(href) = e.get_bytes(b"href") {
                                                put(&mut ce, "href", href.clone());
                                            }
                                            compact_list.insert(idx.clone(), Value::Array(ce));
                                        }
                                    }
                                    compact.insert(rel.clone(), Value::Array(compact_list));
                                }
                            }
                            put(&mut item, "_links", Value::Array(compact));
                        }
                        items_arr.insert(Key::Int(i as i64), Value::Array(item));
                    }
                }
            }
        }

        let mut headers = PhpArray::new();
        put(
            &mut headers,
            "X-WP-Total",
            text(&total_categories.to_string()),
        );
        put(
            &mut headers,
            "X-WP-TotalPages",
            text(&max_pages.to_string()),
        );

        let mut base = rest_url(
            ctx,
            format!("/{}/{}", self.namespace, self.rest_base).as_bytes(),
        )?;
        let mut qp_args: Vec<(Vec<u8>, Value)> = Vec::new();
        for (k, v) in query_params.iter() {
            let ks = match k {
                Key::String(b) => b.clone(),
                Key::Int(n) => n.to_string().into_bytes(),
            };
            qp_args.push((ks, v.clone()));
        }
        if !qp_args.is_empty() {
            base = add_query_arg(ctx, &qp_args, &base)?;
        }

        let mut link_headers = Vec::new();
        if page > 1 {
            let prev = add_query_arg(ctx, &[(b"page".to_vec(), Value::Int(page - 1))], &base)?;
            link_headers.push(format!(
                "<{}>; rel=\"prev\"",
                String::from_utf8_lossy(&prev)
            ));
        }
        if page < max_pages {
            let next = add_query_arg(ctx, &[(b"page".to_vec(), Value::Int(page + 1))], &base)?;
            link_headers.push(format!(
                "<{}>; rel=\"next\"",
                String::from_utf8_lossy(&next)
            ));
        }
        if !link_headers.is_empty() {
            put(&mut headers, "Link", text(&link_headers.join(", ")));
        }

        let mut resp = PhpArray::new();
        put(&mut resp, "data", Value::Array(items_arr));
        put(&mut resp, "headers", Value::Array(headers));
        put(&mut resp, "status", Value::Int(200));
        Ok(Value::Array(resp))
    }
}
