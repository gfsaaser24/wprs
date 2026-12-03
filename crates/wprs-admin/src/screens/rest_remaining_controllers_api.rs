//! Port of 14 remaining REST API controllers (85 class/method symbols):
//! - `WP_REST_Block_Directory_Controller`
//! - `WP_REST_Block_Renderer_Controller`
//! - `WP_REST_Block_Types_Controller`
//! - `WP_REST_Blocks_Controller`
//! - `WP_REST_Edit_Site_Export_Controller`
//! - `WP_REST_Global_Styles_Revisions_Controller`
//! - `WP_REST_Menus_Controller`
//! - `WP_REST_Pattern_Directory_Controller`
//! - `WP_REST_Post_Types_Controller`
//! - `WP_REST_Settings_Controller`
//! - `WP_REST_Site_Health_Controller`
//! - `WP_REST_Template_Autosaves_Controller`
//! - `WP_REST_Template_Revisions_Controller`

use std::collections::BTreeMap;

use super::rest_plugins_apppass_fonts_api::RestError;

// ============================================================================
// WP_REST_Block_Directory_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct WpRestBlockDirectoryController {
    pub installed_plugins: BTreeMap<String, String>,
}

impl WpRestBlockDirectoryController {
    pub fn find_plugin_for_slug(&self, slug: &str) -> String {
        self.installed_plugins
            .get(slug)
            .cloned()
            .unwrap_or_default()
    }

    pub fn prepare_links(&self, slug: &str, base_url: &str) -> BTreeMap<String, String> {
        let mut links = BTreeMap::new();
        links.insert(
            "https://api.w.org/install-plugin".to_string(),
            format!("{base_url}/wp/v2/plugins?slug={slug}"),
        );
        let fp = self.find_plugin_for_slug(slug);
        if !fp.is_empty() {
            let trimmed = fp.strip_suffix(".php").unwrap_or(&fp);
            links.insert(
                "https://api.w.org/plugin".to_string(),
                format!("{base_url}/wp/v2/plugins/{trimmed}"),
            );
        }
        links
    }

    pub fn prepare_item_for_response(
        &self,
        slug: &str,
        name: &str,
        title: &str,
    ) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("id".to_string(), slug.to_string()),
            ("name".to_string(), name.to_string()),
            ("title".to_string(), title.to_string()),
        ])
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec![
            "name",
            "title",
            "description",
            "id",
            "rating",
            "rating_count",
            "active_installs",
            "author_block_rating",
            "author_block_count",
            "author",
            "icon",
            "last_updated",
            "humanized_updated",
        ]
    }
}

// ============================================================================
// WP_REST_Block_Renderer_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestBlockRendererController {
    pub namespace: String,
    pub rest_base: String,
    pub dynamic_blocks: BTreeMap<String, String>,
}

impl Default for WpRestBlockRendererController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestBlockRendererController {
    pub fn new() -> Self {
        Self {
            namespace: "wp/v2".to_string(),
            rest_base: "block-renderer".to_string(),
            dynamic_blocks: BTreeMap::new(),
        }
    }

    pub fn register_routes(&self) -> Vec<String> {
        vec![format!(
            "/{}/{}/(?P<name>[a-z0-9-]+/[a-z0-9-]+)",
            self.namespace, self.rest_base
        )]
    }

    pub fn get_item_permissions_check(
        &self,
        post_id: u64,
        can_edit: bool,
    ) -> Result<(), RestError> {
        if !can_edit {
            let msg = if post_id > 0 {
                "Sorry, you are not allowed to edit this post."
            } else {
                "Sorry, you are not allowed to render blocks."
            };
            return Err(RestError::new("block_cannot_read", msg, 403));
        }
        Ok(())
    }

    pub fn get_item(&self, name: &str) -> Result<BTreeMap<String, String>, RestError> {
        let Some(rendered) = self.dynamic_blocks.get(name) else {
            return Err(RestError::new("block_invalid", "Invalid block.", 404));
        };
        Ok(BTreeMap::from([("rendered".to_string(), rendered.clone())]))
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec!["rendered"]
    }
}

// ============================================================================
// WP_REST_Block_Types_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestBlockTypesController {
    pub namespace: String,
    pub rest_base: String,
    pub blocks: BTreeMap<String, String>,
}

impl Default for WpRestBlockTypesController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestBlockTypesController {
    #[allow(dead_code)]
    pub const NAME_PATTERN: &'static str = "^[a-z][a-z0-9-]*/[a-z][a-z0-9-]*$";

    pub fn new() -> Self {
        Self {
            namespace: "wp/v2".to_string(),
            rest_base: "block-types".to_string(),
            blocks: BTreeMap::new(),
        }
    }

    pub fn register_routes(&self) -> Vec<String> {
        vec![
            format!("/{}/{}", self.namespace, self.rest_base),
            format!(
                "/{}/{}/(?P<namespace>[a-zA-Z0-9_-]+)",
                self.namespace, self.rest_base
            ),
            format!(
                "/{}/{}/(?P<namespace>[a-zA-Z0-9_-]+)/(?P<name>[a-zA-Z0-9_-]+)",
                self.namespace, self.rest_base
            ),
        ]
    }

    pub fn check_read_permission(&self, can_edit_posts: bool) -> Result<(), RestError> {
        if !can_edit_posts {
            return Err(RestError::new(
                "rest_block_type_cannot_view",
                "Sorry, you are not allowed to manage block types.",
                403,
            ));
        }
        Ok(())
    }

    pub fn get_items_permissions_check(&self, can_edit_posts: bool) -> Result<(), RestError> {
        self.check_read_permission(can_edit_posts)
    }

    pub fn get_item_permissions_check(&self, can_edit_posts: bool) -> Result<(), RestError> {
        self.check_read_permission(can_edit_posts)
    }

    pub fn get_block(&self, name: &str) -> Result<(&String, &String), RestError> {
        self.blocks
            .get_key_value(name)
            .ok_or_else(|| RestError::new("rest_block_type_invalid", "Invalid block type.", 404))
    }

    pub fn get_items(&self, ns_filter: Option<&str>) -> Vec<BTreeMap<String, String>> {
        self.blocks
            .iter()
            .filter(|(k, _)| ns_filter.is_none_or(|ns| k.starts_with(&format!("{ns}/"))))
            .map(|(k, v)| self.prepare_item_for_response(k, v))
            .collect()
    }

    pub fn get_item(&self, name: &str) -> Result<BTreeMap<String, String>, RestError> {
        let (k, v) = self.get_block(name)?;
        Ok(self.prepare_item_for_response(k, v))
    }

    pub fn prepare_item_for_response(&self, name: &str, title: &str) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("name".to_string(), name.to_string()),
            ("title".to_string(), title.to_string()),
        ])
    }

    pub fn prepare_links(&self, name: &str, base_url: &str) -> BTreeMap<String, String> {
        BTreeMap::from([
            (
                "collection".to_string(),
                format!("{base_url}/{}/{}", self.namespace, self.rest_base),
            ),
            (
                "self".to_string(),
                format!("{base_url}/{}/{}/{name}", self.namespace, self.rest_base),
            ),
        ])
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec![
            "api_version",
            "title",
            "name",
            "description",
            "icon",
            "is_dynamic",
            "category",
            "styles",
            "supports",
            "attributes",
            "keywords",
            "variations",
        ]
    }

    pub fn get_collection_params(&self) -> Vec<&'static str> {
        vec!["context", "namespace"]
    }
}

// ============================================================================
// WP_REST_Blocks_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct WpRestBlocksController;

impl WpRestBlocksController {
    pub fn check_read_permission(&self, can_read_post: bool) -> bool {
        can_read_post
    }

    pub fn filter_response_by_context(
        &self,
        mut data: BTreeMap<String, String>,
    ) -> BTreeMap<String, String> {
        data.remove("title.rendered");
        data.remove("content.rendered");
        let sync = data
            .remove("meta.wp_pattern_sync_status")
            .unwrap_or_default();
        data.insert("wp_pattern_sync_status".to_string(), sync);
        data
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec![
            "id",
            "title.raw",
            "content.raw",
            "status",
            "wp_pattern_sync_status",
        ]
    }
}

// ============================================================================
// WP_REST_Edit_Site_Export_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestEditSiteExportController {
    pub namespace: String,
    pub rest_base: String,
}

impl Default for WpRestEditSiteExportController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestEditSiteExportController {
    pub fn new() -> Self {
        Self {
            namespace: "wp-block-editor/v1".to_string(),
            rest_base: "export".to_string(),
        }
    }

    pub fn register_routes(&self) -> Vec<String> {
        vec![format!("/{}/{}", self.namespace, self.rest_base)]
    }

    pub fn permissions_check(&self, can_export: bool) -> Result<(), RestError> {
        if can_export {
            Ok(())
        } else {
            Err(RestError::new(
                "rest_cannot_export_templates",
                "Sorry, you are not allowed to export templates and template parts.",
                403,
            ))
        }
    }

    pub fn export(&self, theme_name: &str) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("Content-Type".to_string(), "application/zip".to_string()),
            (
                "Content-Disposition".to_string(),
                format!("attachment; filename={theme_name}.zip"),
            ),
        ])
    }
}

// ============================================================================
// WP_REST_Global_Styles_Revisions_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestGlobalStylesRevisionsController {
    pub namespace: String,
    pub parent_base: String,
    pub rest_base: String,
    pub parent_post_type: String,
}

impl Default for WpRestGlobalStylesRevisionsController {
    fn default() -> Self {
        Self::new("wp_global_styles")
    }
}

impl WpRestGlobalStylesRevisionsController {
    pub fn new(parent_post_type: &str) -> Self {
        Self {
            namespace: "wp/v2".to_string(),
            parent_base: "global-styles".to_string(),
            rest_base: "revisions".to_string(),
            parent_post_type: parent_post_type.to_string(),
        }
    }

    pub fn register_routes(&self) -> Vec<String> {
        vec![
            format!(
                "/{}/{}/(?P<parent>[\\d]+)/{}",
                self.namespace, self.parent_base, self.rest_base
            ),
            format!(
                "/{}/{}/(?P<parent>[\\d]+)/{}/(?P<id>[\\d]+)",
                self.namespace, self.parent_base, self.rest_base
            ),
        ]
    }

    pub fn get_decoded_global_styles_json(&self, raw_json: &str) -> Result<String, RestError> {
        let trimmed = raw_json.trim();
        if trimmed.starts_with('{') && trimmed.ends_with('}') {
            Ok(trimmed.to_string())
        } else {
            Err(RestError::new(
                "rest_invalid_json",
                "Invalid JSON in global styles revision.",
                500,
            ))
        }
    }

    pub fn get_items(&self, revisions: &[(u64, String)]) -> Vec<BTreeMap<String, String>> {
        revisions
            .iter()
            .map(|(id, json)| self.prepare_item_for_response(*id, json))
            .collect()
    }

    pub fn prepare_item_for_response(&self, id: u64, json: &str) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("id".to_string(), id.to_string()),
            ("styles".to_string(), json.to_string()),
        ])
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec![
            "author",
            "date",
            "date_gmt",
            "id",
            "modified",
            "modified_gmt",
            "parent",
            "styles",
            "settings",
        ]
    }

    pub fn get_collection_params(&self) -> Vec<&'static str> {
        vec!["context", "page", "per_page", "offset"]
    }
}

// ============================================================================
// WP_REST_Menus_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct WpRestMenusController {
    pub menus: BTreeMap<u64, (String, bool)>,
}

impl WpRestMenusController {
    pub fn get_items_permissions_check(
        &self,
        can_edit_theme_options: bool,
        can_edit_posts: bool,
    ) -> Result<(), RestError> {
        if can_edit_theme_options || can_edit_posts {
            Ok(())
        } else {
            Err(RestError::new(
                "rest_cannot_view",
                "Sorry, you are not allowed to view menus.",
                403,
            ))
        }
    }

    pub fn get_item_permissions_check(
        &self,
        can_edit_theme_options: bool,
        can_edit_posts: bool,
    ) -> Result<(), RestError> {
        self.get_items_permissions_check(can_edit_theme_options, can_edit_posts)
    }

    pub fn get_term(&self, id: u64) -> Result<&(String, bool), RestError> {
        self.menus
            .get(&id)
            .ok_or_else(|| RestError::new("rest_term_invalid", "Term does not exist.", 404))
    }

    pub fn prepare_item_for_database(&self, name: &str, auto_add: bool) -> (String, bool) {
        (name.trim().to_string(), auto_add)
    }

    pub fn prepare_links(&self, id: u64, base_url: &str) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("self".to_string(), format!("{base_url}/wp/v2/menus/{id}")),
            ("collection".to_string(), format!("{base_url}/wp/v2/menus")),
        ])
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec![
            "id",
            "description",
            "name",
            "slug",
            "meta",
            "locations",
            "auto_add",
        ]
    }
}

// ============================================================================
// WP_REST_Pattern_Directory_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestPatternDirectoryController {
    pub namespace: String,
    pub rest_base: String,
}

impl Default for WpRestPatternDirectoryController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestPatternDirectoryController {
    pub fn new() -> Self {
        Self {
            namespace: "wp/v2".to_string(),
            rest_base: "pattern-directory".to_string(),
        }
    }

    pub fn register_routes(&self) -> Vec<String> {
        vec![format!("/{}/{}/patterns", self.namespace, self.rest_base)]
    }

    pub fn get_items_permissions_check(&self, can_edit_posts: bool) -> Result<(), RestError> {
        if can_edit_posts {
            Ok(())
        } else {
            Err(RestError::new(
                "rest_pattern_directory_cannot_view",
                "Sorry, you are not allowed to browse the local block pattern directory.",
                403,
            ))
        }
    }

    pub fn get_transient_key(&self, mut slugs: Vec<String>) -> String {
        slugs.sort();
        let joined = slugs.join(",");
        let hash = wprs_php::functions::md5_hex(joined.as_bytes());
        format!("wp_remote_block_patterns_{hash}")
    }

    pub fn get_items(&self, patterns: &[(u64, String)]) -> Vec<BTreeMap<String, String>> {
        patterns
            .iter()
            .map(|(id, title)| self.prepare_item_for_response(*id, title))
            .collect()
    }

    pub fn prepare_item_for_response(&self, id: u64, title: &str) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("id".to_string(), id.to_string()),
            ("title".to_string(), title.to_string()),
        ])
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec![
            "id",
            "title",
            "content",
            "categories",
            "keywords",
            "description",
            "viewport_width",
            "block_types",
        ]
    }

    pub fn get_collection_params(&self) -> Vec<&'static str> {
        vec![
            "context", "page", "per_page", "search", "category", "keyword", "slug", "offset",
            "order", "orderby",
        ]
    }
}

// ============================================================================
// WP_REST_Post_Types_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestPostTypesController {
    pub namespace: String,
    pub rest_base: String,
    pub types: BTreeMap<String, String>,
}

impl Default for WpRestPostTypesController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestPostTypesController {
    pub fn new() -> Self {
        Self {
            namespace: "wp/v2".to_string(),
            rest_base: "types".to_string(),
            types: BTreeMap::from([
                ("post".to_string(), "Posts".to_string()),
                ("page".to_string(), "Pages".to_string()),
            ]),
        }
    }

    pub fn register_routes(&self) -> Vec<String> {
        vec![
            format!("/{}/{}", self.namespace, self.rest_base),
            format!("/{}/{}/(?P<type>[\\w-]+)", self.namespace, self.rest_base),
        ]
    }

    pub fn get_items(&self) -> BTreeMap<String, BTreeMap<String, String>> {
        self.types
            .iter()
            .map(|(k, v)| (k.clone(), self.prepare_item_for_response(k, v)))
            .collect()
    }

    pub fn get_item(&self, slug: &str) -> Result<BTreeMap<String, String>, RestError> {
        let Some(name) = self.types.get(slug) else {
            return Err(RestError::new(
                "rest_type_invalid",
                "Invalid post type.",
                404,
            ));
        };
        Ok(self.prepare_item_for_response(slug, name))
    }

    pub fn prepare_item_for_response(&self, slug: &str, name: &str) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("slug".to_string(), slug.to_string()),
            ("name".to_string(), name.to_string()),
        ])
    }

    pub fn prepare_links(&self, slug: &str, base_url: &str) -> BTreeMap<String, String> {
        BTreeMap::from([
            (
                "collection".to_string(),
                format!("{base_url}/{}/{}", self.namespace, self.rest_base),
            ),
            (
                "https://api.w.org/items".to_string(),
                format!("{base_url}/wp/v2/{slug}s"),
            ),
        ])
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec![
            "capabilities",
            "description",
            "hierarchical",
            "viewable",
            "labels",
            "name",
            "slug",
            "supports",
            "has_archive",
            "taxonomies",
            "rest_base",
            "rest_namespace",
        ]
    }

    pub fn get_collection_params(&self) -> Vec<&'static str> {
        vec!["context"]
    }
}

// ============================================================================
// WP_REST_Settings_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestSettingsController {
    pub namespace: String,
    pub rest_base: String,
}

impl Default for WpRestSettingsController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestSettingsController {
    pub fn new() -> Self {
        Self {
            namespace: "wp/v2".to_string(),
            rest_base: "settings".to_string(),
        }
    }

    pub fn register_routes(&self) -> Vec<String> {
        vec![format!("/{}/{}", self.namespace, self.rest_base)]
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec![
            "title",
            "description",
            "url",
            "email",
            "timezone",
            "date_format",
            "time_format",
        ]
    }

    pub fn sanitize_callback(&self, value: Option<&str>) -> Option<String> {
        value.map(|v| v.trim().to_string())
    }

    pub fn set_additional_properties_to_false(
        &self,
        mut schema: BTreeMap<String, String>,
    ) -> BTreeMap<String, String> {
        if schema.get("type").map(String::as_str) == Some("object") {
            schema
                .entry("additionalProperties".to_string())
                .or_insert_with(|| "false".to_string());
        }
        schema
    }
}

// ============================================================================
// WP_REST_Site_Health_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestSiteHealthController {
    pub namespace: String,
    pub rest_base: String,
}

impl Default for WpRestSiteHealthController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestSiteHealthController {
    pub fn new() -> Self {
        Self {
            namespace: "wp-site-health/v1".to_string(),
            rest_base: "tests".to_string(),
        }
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec!["test", "label", "status", "badge", "description", "actions"]
    }

    pub fn load_admin_textdomain(&self) -> bool {
        true
    }
}

// ============================================================================
// WP_REST_Template_Autosaves_Controller & WP_REST_Template_Revisions_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestTemplateAutosavesController {
    pub namespace: String,
    pub parent_base: String,
    pub rest_base: String,
    pub parent_post_type: String,
}

impl WpRestTemplateAutosavesController {
    pub fn new(parent_post_type: &str) -> Self {
        Self {
            namespace: "wp/v2".to_string(),
            parent_base: if parent_post_type == "wp_template_part" {
                "template-parts".to_string()
            } else {
                "templates".to_string()
            },
            rest_base: "autosaves".to_string(),
            parent_post_type: parent_post_type.to_string(),
        }
    }

    pub fn register_routes(&self) -> Vec<String> {
        vec![
            format!(
                "/{}/{}/(?P<id>[^/]+//[^/]+)/{}",
                self.namespace, self.parent_base, self.rest_base
            ),
            format!(
                "/{}/{}/(?P<parent>[^/]+//[^/]+)/{}/(?P<id>[\\d]+)",
                self.namespace, self.parent_base, self.rest_base
            ),
        ]
    }

    pub fn get_parent(&self, parent_id: &str) -> Result<String, RestError> {
        if parent_id.contains("//") {
            Ok(parent_id.to_string())
        } else {
            Err(RestError::new(
                "rest_post_invalid_parent",
                "Invalid template parent ID.",
                404,
            ))
        }
    }

    pub fn get_item(
        &self,
        parent_id: &str,
        id: u64,
    ) -> Result<BTreeMap<String, String>, RestError> {
        let p = self.get_parent(parent_id)?;
        Ok(self.prepare_item_for_response(&p, id))
    }

    pub fn prepare_item_for_response(&self, parent_id: &str, id: u64) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("wp_id".to_string(), id.to_string()),
            ("parent".to_string(), parent_id.to_string()),
        ])
    }

    pub fn prepare_links(
        &self,
        parent_id: &str,
        id: u64,
        base_url: &str,
    ) -> BTreeMap<String, String> {
        BTreeMap::from([
            (
                "self".to_string(),
                format!(
                    "{base_url}/{}/{}/{parent_id}/{}/{id}",
                    self.namespace, self.parent_base, self.rest_base
                ),
            ),
            (
                "parent".to_string(),
                format!(
                    "{base_url}/{}/{}/{parent_id}",
                    self.namespace, self.parent_base
                ),
            ),
        ])
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec![
            "id", "wp_id", "parent", "author", "date", "modified", "title", "content",
        ]
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestTemplateRevisionsController {
    pub namespace: String,
    pub parent_base: String,
    pub rest_base: String,
    pub parent_post_type: String,
}

impl WpRestTemplateRevisionsController {
    pub fn new(parent_post_type: &str) -> Self {
        Self {
            namespace: "wp/v2".to_string(),
            parent_base: if parent_post_type == "wp_template_part" {
                "template-parts".to_string()
            } else {
                "templates".to_string()
            },
            rest_base: "revisions".to_string(),
            parent_post_type: parent_post_type.to_string(),
        }
    }

    pub fn register_routes(&self) -> Vec<String> {
        vec![
            format!(
                "/{}/{}/(?P<parent>[^/]+//[^/]+)/{}",
                self.namespace, self.parent_base, self.rest_base
            ),
            format!(
                "/{}/{}/(?P<parent>[^/]+//[^/]+)/{}/(?P<id>[\\d]+)",
                self.namespace, self.parent_base, self.rest_base
            ),
        ]
    }

    pub fn get_parent(&self, parent_id: &str) -> Result<String, RestError> {
        if parent_id.contains("//") {
            Ok(parent_id.to_string())
        } else {
            Err(RestError::new(
                "rest_post_invalid_parent",
                "Invalid template parent ID.",
                404,
            ))
        }
    }

    pub fn delete_item_permissions_check(
        &self,
        can_edit_theme_options: bool,
    ) -> Result<(), RestError> {
        if can_edit_theme_options {
            Ok(())
        } else {
            Err(RestError::new(
                "rest_cannot_delete",
                "Sorry, you are not allowed to delete this revision.",
                403,
            ))
        }
    }

    pub fn prepare_item_for_response(&self, parent_id: &str, id: u64) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("wp_id".to_string(), id.to_string()),
            ("parent".to_string(), parent_id.to_string()),
        ])
    }

    pub fn prepare_links(
        &self,
        parent_id: &str,
        id: u64,
        base_url: &str,
    ) -> BTreeMap<String, String> {
        BTreeMap::from([
            (
                "self".to_string(),
                format!(
                    "{base_url}/{}/{}/{parent_id}/{}/{id}",
                    self.namespace, self.parent_base, self.rest_base
                ),
            ),
            (
                "parent".to_string(),
                format!(
                    "{base_url}/{}/{}/{parent_id}",
                    self.namespace, self.parent_base
                ),
            ),
        ])
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec![
            "id", "wp_id", "parent", "author", "date", "modified", "title", "content",
        ]
    }
}
