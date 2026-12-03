//! Port of 4 REST controllers (78 class/method symbols):
//! - `WP_REST_Templates_Controller` (`wp-includes/rest-api/endpoints/class-wp-rest-templates-controller.php`: 1 class + 22 methods)
//! - `WP_REST_Global_Styles_Controller` (`wp-includes/rest-api/endpoints/class-wp-rest-global-styles-controller.php`: 1 class + 18 methods)
//! - `WP_REST_Comments_Controller` (`wp-includes/rest-api/endpoints/class-wp-rest-comments-controller.php`: 18 methods)
//! - `WP_REST_Users_Controller` (`wp-includes/rest-api/endpoints/class-wp-rest-users-controller.php`: 18 methods)

use std::collections::BTreeMap;

use wprs_hooks::{HookContext, apply_filters};
use wprs_php::Value;

use super::rest_plugins_apppass_fonts_api::RestError;

// ============================================================================
// WP_REST_Templates_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct RestTemplateItem {
    pub id: String,
    pub theme: String,
    pub slug: String,
    pub source: String,
    pub origin: String,
    pub content: String,
    pub title: String,
    pub description: String,
    pub status: String,
    pub wp_id: u64,
    pub has_theme_file: bool,
    pub is_custom: bool,
    pub author: u64,
    pub area: String,
    pub plugin: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestTemplatesController {
    pub post_type: String,
    pub namespace: String,
    pub rest_base: String,
    pub templates: BTreeMap<String, RestTemplateItem>,
    next_wp_id: u64,
}

impl WpRestTemplatesController {
    pub fn new(post_type: &str) -> Self {
        let rest_base = if post_type == "wp_template_part" {
            "template-parts"
        } else {
            "templates"
        };
        Self {
            post_type: post_type.to_string(),
            namespace: "wp/v2".to_string(),
            rest_base: rest_base.to_string(),
            templates: BTreeMap::new(),
            next_wp_id: 200,
        }
    }

    pub fn register_routes(&self) -> Vec<String> {
        vec![
            format!("/{}/{}", self.namespace, self.rest_base),
            format!("/{}/{}/lookup", self.namespace, self.rest_base),
            format!(
                "/{}/{}/(?P<id>[^/]+//[^/]+)",
                self.namespace, self.rest_base
            ),
        ]
    }

    pub fn permissions_check(
        &self,
        can_edit_theme_options: bool,
        logged_in: bool,
    ) -> Result<(), RestError> {
        if !can_edit_theme_options {
            return Err(RestError::new(
                "rest_cannot_manage_templates",
                "Sorry, you are not allowed to access the templates on this site.",
                if logged_in { 403 } else { 401 },
            ));
        }
        Ok(())
    }

    pub fn _sanitize_template_id(&self, id: &str) -> String {
        let decoded = id.replace("%2F", "/").replace("%2f", "/");
        if let Some(pos) = decoded.rfind('/') {
            let before = &decoded[..pos];
            let after = &decoded[pos + 1..];
            if before.ends_with('/') {
                return decoded;
            }
            return format!("{before}//{after}");
        }
        decoded
    }

    pub fn get_items_permissions_check(
        &self,
        can_edit: bool,
        logged_in: bool,
    ) -> Result<(), RestError> {
        self.permissions_check(can_edit, logged_in)
    }

    pub fn get_items(&self, area: Option<&str>) -> Vec<BTreeMap<String, String>> {
        self.templates
            .values()
            .filter(|t| area.is_none_or(|a| t.area == a))
            .map(|t| self.prepare_item_for_response(t))
            .collect()
    }

    pub fn get_item_permissions_check(
        &self,
        can_edit: bool,
        logged_in: bool,
    ) -> Result<(), RestError> {
        self.permissions_check(can_edit, logged_in)
    }

    pub fn get_item(&self, id: &str) -> Result<BTreeMap<String, String>, RestError> {
        let item = self.templates.get(id).ok_or_else(|| {
            RestError::new(
                "rest_template_not_found",
                "No templates exist with that id.",
                404,
            )
        })?;
        Ok(self.prepare_item_for_response(item))
    }

    pub fn create_item_permissions_check(
        &self,
        can_edit: bool,
        logged_in: bool,
    ) -> Result<(), RestError> {
        self.permissions_check(can_edit, logged_in)
    }

    pub fn create_item(
        &mut self,
        theme: &str,
        slug: &str,
        title: &str,
        content: &str,
    ) -> Result<BTreeMap<String, String>, RestError> {
        let item = self.prepare_item_for_database(theme, slug, title, content);
        let id = item.id.clone();
        self.templates.insert(id, item.clone());
        Ok(self.prepare_item_for_response(&item))
    }

    pub fn update_item_permissions_check(
        &self,
        can_edit: bool,
        logged_in: bool,
    ) -> Result<(), RestError> {
        self.permissions_check(can_edit, logged_in)
    }

    pub fn update_item(
        &mut self,
        id: &str,
        title: Option<&str>,
        content: Option<&str>,
    ) -> Result<BTreeMap<String, String>, RestError> {
        let item = self.templates.get_mut(id).ok_or_else(|| {
            RestError::new(
                "rest_template_not_found",
                "No templates exist with that id.",
                404,
            )
        })?;
        if let Some(t) = title {
            item.title = t.to_string();
        }
        if let Some(c) = content {
            item.content = c.to_string();
        }
        item.source = "custom".to_string();
        let cloned = item.clone();
        Ok(self.prepare_item_for_response(&cloned))
    }

    pub fn delete_item_permissions_check(
        &self,
        can_edit: bool,
        logged_in: bool,
    ) -> Result<(), RestError> {
        self.permissions_check(can_edit, logged_in)
    }

    pub fn delete_item(
        &mut self,
        id: &str,
        force: bool,
    ) -> Result<BTreeMap<String, String>, RestError> {
        let Some(existing) = self.templates.get(id) else {
            return Err(RestError::new(
                "rest_template_not_found",
                "No templates exist with that id.",
                404,
            ));
        };
        if existing.source != "custom" {
            return Err(RestError::new(
                "rest_invalid_template",
                "Templates based on theme files can't be removed.",
                400,
            ));
        }
        if force {
            let removed = self.templates.remove(id).unwrap();
            Ok(self.prepare_item_for_response(&removed))
        } else {
            let item = self.templates.get_mut(id).unwrap();
            item.status = "trash".to_string();
            let cloned = item.clone();
            Ok(self.prepare_item_for_response(&cloned))
        }
    }

    pub fn prepare_item_for_database(
        &mut self,
        theme: &str,
        slug: &str,
        title: &str,
        content: &str,
    ) -> RestTemplateItem {
        let wp_id = self.next_wp_id;
        self.next_wp_id += 1;
        RestTemplateItem {
            id: format!("{theme}//{slug}"),
            theme: theme.to_string(),
            slug: slug.to_string(),
            source: "custom".to_string(),
            origin: String::new(),
            content: content.to_string(),
            title: title.to_string(),
            description: String::new(),
            status: "publish".to_string(),
            wp_id,
            has_theme_file: false,
            is_custom: true,
            author: 1,
            area: if self.post_type == "wp_template_part" {
                "uncategorized".to_string()
            } else {
                String::new()
            },
            plugin: String::new(),
        }
    }

    pub fn prepare_item_for_response(&self, item: &RestTemplateItem) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        out.insert("id".to_string(), item.id.clone());
        out.insert("theme".to_string(), item.theme.clone());
        out.insert("slug".to_string(), item.slug.clone());
        out.insert("source".to_string(), item.source.clone());
        out.insert("origin".to_string(), item.origin.clone());
        out.insert("content".to_string(), item.content.clone());
        out.insert("title".to_string(), item.title.clone());
        out.insert("status".to_string(), item.status.clone());
        out.insert("wp_id".to_string(), item.wp_id.to_string());
        out.insert(
            "has_theme_file".to_string(),
            item.has_theme_file.to_string(),
        );
        out.insert(
            "author_text".to_string(),
            self.get_wp_templates_author_text_field(item),
        );
        out.insert(
            "original_source".to_string(),
            self.get_wp_templates_original_source_field(item)
                .to_string(),
        );
        out
    }

    pub fn get_wp_templates_author_text_field(&self, item: &RestTemplateItem) -> String {
        match self.get_wp_templates_original_source_field(item) {
            "theme" => item.theme.clone(),
            "plugin" => item.plugin.clone(),
            "site" => "Site".to_string(),
            _ => format!("User {}", item.author),
        }
    }

    pub fn get_wp_templates_original_source_field(&self, item: &RestTemplateItem) -> &'static str {
        if item.source == "theme" || item.origin == "theme" {
            "theme"
        } else if item.source == "plugin" || item.origin == "plugin" {
            "plugin"
        } else if item.author == 0 {
            "site"
        } else {
            "user"
        }
    }

    pub fn get_available_actions(&self, can_edit_theme_options: bool) -> Vec<&'static str> {
        if can_edit_theme_options {
            vec!["create", "edit", "delete"]
        } else {
            vec![]
        }
    }

    pub fn prepare_links(&self, id: &str, base_url: &str) -> BTreeMap<String, String> {
        let mut links = BTreeMap::new();
        links.insert(
            "self".to_string(),
            format!("{base_url}/{}/{}/{id}", self.namespace, self.rest_base),
        );
        links.insert(
            "collection".to_string(),
            format!("{base_url}/{}/{}", self.namespace, self.rest_base),
        );
        links
    }

    pub fn get_collection_params(&self) -> Vec<&'static str> {
        vec!["context", "wp_id", "area", "post_type"]
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        let mut props = vec![
            "id",
            "theme",
            "content",
            "slug",
            "source",
            "origin",
            "type",
            "description",
            "title",
            "status",
            "wp_id",
            "has_theme_file",
            "author",
            "modified",
            "author_text",
            "original_source",
            "date",
        ];
        if self.post_type == "wp_template" {
            props.push("is_custom");
            props.push("plugin");
        } else if self.post_type == "wp_template_part" {
            props.push("area");
        }
        props
    }
}

// ============================================================================
// WP_REST_Global_Styles_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct GlobalStylesPost {
    pub id: u64,
    pub title: String,
    pub styles_json: String,
    pub settings_json: String,
    pub custom_css: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestGlobalStylesController {
    pub post_type: String,
    pub namespace: String,
    pub rest_base: String,
    pub posts: BTreeMap<u64, GlobalStylesPost>,
    pub active_stylesheet: String,
    pub variations: Vec<String>,
}

impl Default for WpRestGlobalStylesController {
    fn default() -> Self {
        Self::new("wp_global_styles")
    }
}

impl WpRestGlobalStylesController {
    pub fn new(post_type: &str) -> Self {
        Self {
            post_type: post_type.to_string(),
            namespace: "wp/v2".to_string(),
            rest_base: "global-styles".to_string(),
            posts: BTreeMap::new(),
            active_stylesheet: "twentytwentyfive".to_string(),
            variations: vec!["evening".to_string(), "noon".to_string()],
        }
    }

    pub fn register_routes(&self) -> Vec<String> {
        vec![
            format!(
                "/{}/{}/themes/(?P<stylesheet>[^/]+)/variations",
                self.namespace, self.rest_base
            ),
            format!(
                "/{}/{}/themes/(?P<stylesheet>[^/]+)",
                self.namespace, self.rest_base
            ),
            format!("/{}/{}/(?P<id>[\\d]+)", self.namespace, self.rest_base),
        ]
    }

    pub fn _sanitize_global_styles_callback(&self, stylesheet: &str) -> String {
        stylesheet.replace("%20", " ").replace("%2F", "/")
    }

    pub fn get_post(&self, id: u64) -> Result<&GlobalStylesPost, RestError> {
        if id == 0 {
            return Err(RestError::new(
                "rest_global_styles_not_found",
                "No global styles config exists with that ID.",
                404,
            ));
        }
        self.posts.get(&id).ok_or_else(|| {
            RestError::new(
                "rest_global_styles_not_found",
                "No global styles config exists with that ID.",
                404,
            )
        })
    }

    pub fn get_item_permissions_check(
        &self,
        id: u64,
        context: &str,
        can_read: bool,
        can_edit: bool,
    ) -> Result<(), RestError> {
        let _ = self.get_post(id)?;
        if context == "edit" && !can_edit {
            return Err(RestError::new(
                "rest_forbidden_context",
                "Sorry, you are not allowed to edit this global style.",
                403,
            ));
        }
        if !self.check_read_permission(can_read) {
            return Err(RestError::new(
                "rest_cannot_view",
                "Sorry, you are not allowed to view this global style.",
                403,
            ));
        }
        Ok(())
    }

    pub fn check_read_permission(&self, can_read_post: bool) -> bool {
        can_read_post
    }

    pub fn update_item_permissions_check(
        &self,
        id: u64,
        can_edit_theme_options: bool,
    ) -> Result<(), RestError> {
        let _ = self.get_post(id)?;
        if !can_edit_theme_options {
            return Err(RestError::new(
                "rest_cannot_edit",
                "Sorry, you are not allowed to edit the global styles.",
                403,
            ));
        }
        Ok(())
    }

    pub fn prepare_item_for_database(
        &self,
        id: u64,
        styles_json: &str,
        settings_json: &str,
        custom_css: &str,
    ) -> Result<GlobalStylesPost, RestError> {
        self.validate_custom_css(custom_css)?;
        Ok(GlobalStylesPost {
            id,
            title: "Custom Styles".to_string(),
            styles_json: styles_json.to_string(),
            settings_json: settings_json.to_string(),
            custom_css: custom_css.to_string(),
        })
    }

    pub fn prepare_item_for_response(&self, item: &GlobalStylesPost) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        out.insert("id".to_string(), item.id.to_string());
        out.insert("title".to_string(), item.title.clone());
        out.insert("styles".to_string(), item.styles_json.clone());
        out.insert("settings".to_string(), item.settings_json.clone());
        out
    }

    pub fn prepare_links(&self, id: u64, base_url: &str) -> BTreeMap<String, String> {
        let mut links = BTreeMap::new();
        links.insert(
            "self".to_string(),
            format!("{base_url}/{}/{}/{id}", self.namespace, self.rest_base),
        );
        links
    }

    pub fn get_available_actions(
        &self,
        can_edit_css: bool,
        can_edit_theme_options: bool,
    ) -> Vec<&'static str> {
        let mut actions = Vec::new();
        if can_edit_css {
            actions.push("edit-css");
        }
        if can_edit_theme_options {
            actions.push("edit-theme-options");
        }
        actions
    }

    pub fn get_collection_params(&self) -> Vec<&'static str> {
        vec![]
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec!["id", "styles", "settings", "title"]
    }

    pub fn get_theme_item_permissions_check(
        &self,
        can_edit_posts: bool,
        can_edit_theme_options: bool,
    ) -> Result<(), RestError> {
        if can_edit_posts || can_edit_theme_options {
            return Ok(());
        }
        Err(RestError::new(
            "rest_cannot_read_global_styles",
            "Sorry, you are not allowed to access the global styles on this site.",
            403,
        ))
    }

    pub fn get_theme_item(&self, stylesheet: &str) -> Result<BTreeMap<String, String>, RestError> {
        if stylesheet != self.active_stylesheet {
            return Err(RestError::new(
                "rest_theme_not_found",
                "Theme not found.",
                404,
            ));
        }
        let mut out = BTreeMap::new();
        out.insert("settings".to_string(), "{}".to_string());
        out.insert("styles".to_string(), "{}".to_string());
        Ok(out)
    }

    pub fn get_theme_items_permissions_check(
        &self,
        can_edit_posts: bool,
        can_edit_theme_options: bool,
    ) -> Result<(), RestError> {
        self.get_theme_item_permissions_check(can_edit_posts, can_edit_theme_options)
    }

    pub fn get_theme_items(&self, stylesheet: &str) -> Result<Vec<String>, RestError> {
        if stylesheet != self.active_stylesheet {
            return Err(RestError::new(
                "rest_theme_not_found",
                "Theme not found.",
                404,
            ));
        }
        Ok(self.variations.clone())
    }

    pub fn validate_custom_css(&self, css: &str) -> Result<(), RestError> {
        let lower = css.to_ascii_lowercase();
        let bytes = lower.as_bytes();
        let needle = b"</style";
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'<' {
                let rem = bytes.len() - i;
                let cmp_len = rem.min(7);
                if bytes[i..i + cmp_len] == needle[..cmp_len] {
                    if rem < 8 {
                        return Err(RestError::new(
                            "rest_custom_css_illegal_markup",
                            &format!("The CSS must not end in \"{}\".", &css[i..]),
                            400,
                        ));
                    }
                    let next = bytes[i + 7];
                    if matches!(next, b' ' | b'\t' | b'\x0c' | b'\r' | b'\n' | b'/' | b'>') {
                        return Err(RestError::new(
                            "rest_custom_css_illegal_markup",
                            &format!("The CSS must not contain \"{}\".", &css[i..i + 8]),
                            400,
                        ));
                    }
                }
            }
            i += 1;
        }
        Ok(())
    }
}

// ============================================================================
// WP_REST_Comments_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct RestCommentItem {
    pub id: u64,
    pub post_id: u64,
    pub parent: u64,
    pub author: u64,
    pub author_name: String,
    pub author_email: String,
    pub content: String,
    pub status: String,
    pub comment_type: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestCommentsController {
    pub namespace: String,
    pub rest_base: String,
    pub comments: BTreeMap<u64, RestCommentItem>,
    next_id: u64,
}

impl Default for WpRestCommentsController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestCommentsController {
    pub fn new() -> Self {
        Self {
            namespace: "wp/v2".to_string(),
            rest_base: "comments".to_string(),
            comments: BTreeMap::new(),
            next_id: 1,
        }
    }

    pub fn register_routes(&self) -> Vec<String> {
        vec![
            format!("/{}/{}", self.namespace, self.rest_base),
            format!("/{}/{}/(?P<id>[\\d]+)", self.namespace, self.rest_base),
        ]
    }

    pub fn get_comment(&self, id: u64) -> Result<&RestCommentItem, RestError> {
        if id == 0 {
            return Err(RestError::new(
                "rest_comment_invalid_id",
                "Invalid comment ID.",
                404,
            ));
        }
        self.comments
            .get(&id)
            .ok_or_else(|| RestError::new("rest_comment_invalid_id", "Invalid comment ID.", 404))
    }

    pub fn get_item_permissions_check(&self, id: u64, can_read: bool) -> Result<(), RestError> {
        let _ = self.get_comment(id)?;
        if !can_read {
            return Err(RestError::new(
                "rest_cannot_read",
                "Sorry, you are not allowed to read this comment.",
                403,
            ));
        }
        Ok(())
    }

    pub fn get_item(&self, id: u64) -> Result<BTreeMap<String, String>, RestError> {
        let c = self.get_comment(id)?;
        Ok(self.prepare_item_for_response(c))
    }

    pub fn create_item_permissions_check(
        &self,
        post_id: u64,
        allow_anon: bool,
        logged_in: bool,
    ) -> Result<(), RestError> {
        if post_id == 0 {
            return Err(RestError::new(
                "rest_comment_invalid_post_id",
                "Sorry, you are not allowed to create this comment without a post.",
                403,
            ));
        }
        if !logged_in && !allow_anon {
            return Err(RestError::new(
                "rest_comment_login_required",
                "Sorry, you must be logged in to comment.",
                401,
            ));
        }
        Ok(())
    }

    pub fn create_item(
        &mut self,
        ctx: &mut impl HookContext,
        post_id: u64,
        author_name: &str,
        author_email: &str,
        content: &str,
    ) -> Result<BTreeMap<String, String>, RestError> {
        let item = self.prepare_item_for_database(post_id, author_name, author_email, content);
        if !self.check_is_comment_content_allowed(ctx, &item.content, &item.comment_type, None) {
            return Err(RestError::new(
                "rest_comment_content_invalid",
                "Invalid comment content.",
                400,
            ));
        }
        let id = item.id;
        self.comments.insert(id, item.clone());
        Ok(self.prepare_item_for_response(&item))
    }

    pub fn delete_item_permissions_check(
        &self,
        id: u64,
        current_user_id: u64,
        can_moderate: bool,
        can_edit: bool,
    ) -> Result<(), RestError> {
        let c = self.get_comment(id)?;
        if !self.check_edit_permission(c, current_user_id, can_moderate, can_edit) {
            return Err(RestError::new(
                "rest_cannot_delete",
                "Sorry, you are not allowed to delete this comment.",
                403,
            ));
        }
        Ok(())
    }

    pub fn prepare_status_response(&self, comment_approved: &str) -> String {
        match comment_approved {
            "hold" | "0" => "hold".to_string(),
            "approve" | "1" => "approved".to_string(),
            other => other.to_string(),
        }
    }

    pub fn prepare_item_for_database(
        &mut self,
        post_id: u64,
        author_name: &str,
        author_email: &str,
        content: &str,
    ) -> RestCommentItem {
        let id = self.next_id;
        self.next_id += 1;
        RestCommentItem {
            id,
            post_id,
            parent: 0,
            author: 1,
            author_name: author_name.to_string(),
            author_email: author_email.to_string(),
            content: content.to_string(),
            status: "1".to_string(),
            comment_type: "comment".to_string(),
        }
    }

    pub fn prepare_item_for_response(&self, item: &RestCommentItem) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        out.insert("id".to_string(), item.id.to_string());
        out.insert("post".to_string(), item.post_id.to_string());
        out.insert("parent".to_string(), item.parent.to_string());
        out.insert("author_name".to_string(), item.author_name.clone());
        out.insert("content".to_string(), item.content.clone());
        out.insert(
            "status".to_string(),
            self.prepare_status_response(&item.status),
        );
        out.insert("type".to_string(), item.comment_type.clone());
        out
    }

    pub fn prepare_links(&self, id: u64, base_url: &str) -> BTreeMap<String, String> {
        let mut links = BTreeMap::new();
        links.insert(
            "self".to_string(),
            format!("{base_url}/{}/{}/{id}", self.namespace, self.rest_base),
        );
        links.insert(
            "collection".to_string(),
            format!("{base_url}/{}/{}", self.namespace, self.rest_base),
        );
        links
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec![
            "id",
            "author",
            "author_email",
            "author_ip",
            "author_name",
            "author_url",
            "author_user_agent",
            "content",
            "date",
            "date_gmt",
            "link",
            "parent",
            "post",
            "status",
            "type",
        ]
    }

    pub fn get_collection_params(&self) -> Vec<&'static str> {
        vec![
            "context",
            "page",
            "per_page",
            "search",
            "after",
            "author",
            "author_exclude",
            "author_email",
            "before",
            "exclude",
            "include",
            "offset",
            "order",
            "orderby",
            "parent",
            "parent_exclude",
            "post",
            "status",
            "type",
            "password",
        ]
    }

    pub fn check_edit_permission(
        &self,
        comment: &RestCommentItem,
        current_user_id: u64,
        can_moderate: bool,
        can_edit_comment: bool,
    ) -> bool {
        if current_user_id == 0 {
            return false;
        }
        if comment.comment_type.eq_ignore_ascii_case("note") {
            return can_edit_comment;
        }
        if can_moderate {
            return true;
        }
        can_edit_comment
    }

    pub fn check_comment_author_email(&self, value: &str) -> Result<String, RestError> {
        if value.is_empty() {
            return Ok(String::new());
        }
        if value.contains('@') && value.contains('.') && !value.contains(' ') {
            Ok(value.to_string())
        } else {
            Err(RestError::new(
                "rest_invalid_param",
                "Invalid email address.",
                400,
            ))
        }
    }

    pub fn check_is_comment_content_allowed(
        &self,
        ctx: &mut impl HookContext,
        content: &str,
        comment_type: &str,
        note_status: Option<&str>,
    ) -> bool {
        let allow_empty =
            apply_filters(ctx, "allow_empty_comment", Value::Bool(false), &[]).to_bool();
        if allow_empty {
            return true;
        }
        if comment_type == "note" && matches!(note_status, Some("resolved" | "reopen")) {
            return true;
        }
        !content.is_empty()
    }

    pub fn check_post_type_supports_notes(&self, post_type: &str) -> bool {
        matches!(post_type, "post" | "page")
    }
}

// ============================================================================
// WP_REST_Users_Controller
// ============================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct RestUserItem {
    pub id: u64,
    pub username: String,
    pub name: String,
    pub email: String,
    pub roles: Vec<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WpRestUsersController {
    pub namespace: String,
    pub rest_base: String,
    pub users: BTreeMap<u64, RestUserItem>,
    pub editable_roles: Vec<String>,
    pub current_user_id: u64,
    next_id: u64,
}

impl Default for WpRestUsersController {
    fn default() -> Self {
        Self::new()
    }
}

impl WpRestUsersController {
    pub fn new() -> Self {
        Self {
            namespace: "wp/v2".to_string(),
            rest_base: "users".to_string(),
            users: BTreeMap::new(),
            editable_roles: vec![
                "administrator".to_string(),
                "editor".to_string(),
                "author".to_string(),
                "subscriber".to_string(),
            ],
            current_user_id: 1,
            next_id: 10,
        }
    }

    pub fn register_routes(&self) -> Vec<String> {
        vec![
            format!("/{}/{}", self.namespace, self.rest_base),
            format!("/{}/{}/(?P<id>[\\d]+)", self.namespace, self.rest_base),
            format!("/{}/{}/me", self.namespace, self.rest_base),
        ]
    }

    pub fn check_reassign(&self, value: &str) -> Result<Option<u64>, RestError> {
        if let Ok(n) = value.parse::<u64>() {
            return Ok(Some(n));
        }
        if value.is_empty() || value == "false" {
            return Ok(None);
        }
        Err(RestError::new(
            "rest_invalid_param",
            "Invalid user parameter(s).",
            400,
        ))
    }

    pub fn get_item(&self, id: u64) -> Result<BTreeMap<String, String>, RestError> {
        let u = self
            .users
            .get(&id)
            .ok_or_else(|| RestError::new("rest_user_invalid_id", "Invalid user ID.", 404))?;
        let mut out = BTreeMap::new();
        out.insert("id".to_string(), u.id.to_string());
        out.insert("username".to_string(), u.username.clone());
        out.insert("name".to_string(), u.name.clone());
        out.insert("email".to_string(), u.email.clone());
        Ok(out)
    }

    pub fn create_item_permissions_check(
        &self,
        can_create: bool,
        logged_in: bool,
    ) -> Result<(), RestError> {
        if !can_create {
            return Err(RestError::new(
                "rest_cannot_create_user",
                "Sorry, you are not allowed to create new users.",
                if logged_in { 403 } else { 401 },
            ));
        }
        Ok(())
    }

    pub fn create_item(
        &mut self,
        ctx: &mut impl HookContext,
        username: &str,
        email: &str,
        password: &str,
    ) -> Result<BTreeMap<String, String>, RestError> {
        let clean_user = self.check_username(ctx, username)?;
        let _ = self.check_user_password(password)?;
        let item = self.prepare_item_for_database(&clean_user, email, None);
        let id = item.id;
        self.users.insert(id, item);
        self.get_item(id)
    }

    pub fn update_item(
        &mut self,
        id: u64,
        name: Option<&str>,
        email: Option<&str>,
    ) -> Result<BTreeMap<String, String>, RestError> {
        let u = self
            .users
            .get_mut(&id)
            .ok_or_else(|| RestError::new("rest_user_invalid_id", "Invalid user ID.", 404))?;
        if let Some(n) = name {
            u.name = n.to_string();
        }
        if let Some(e) = email {
            u.email = e.to_string();
        }
        self.get_item(id)
    }

    pub fn update_current_item_permissions_check(&self, logged_in: bool) -> Result<(), RestError> {
        if !logged_in {
            return Err(RestError::new(
                "rest_not_logged_in",
                "You are not currently logged in.",
                401,
            ));
        }
        Ok(())
    }

    pub fn delete_item(
        &mut self,
        id: u64,
        force: bool,
    ) -> Result<BTreeMap<String, String>, RestError> {
        if !force {
            return Err(RestError::new(
                "rest_trash_not_supported",
                "Users do not support trashing. Set 'force=true' to delete.",
                501,
            ));
        }
        let prev = self.get_item(id)?;
        self.users.remove(&id);
        Ok(prev)
    }

    pub fn delete_current_item_permissions_check(
        &self,
        logged_in: bool,
        can_delete: bool,
    ) -> Result<(), RestError> {
        if !logged_in {
            return Err(RestError::new(
                "rest_not_logged_in",
                "You are not currently logged in.",
                401,
            ));
        }
        if !can_delete {
            return Err(RestError::new(
                "rest_user_cannot_delete",
                "Sorry, you are not allowed to delete this user.",
                403,
            ));
        }
        Ok(())
    }

    pub fn delete_current_item(
        &mut self,
        force: bool,
    ) -> Result<BTreeMap<String, String>, RestError> {
        let id = self.current_user_id;
        self.delete_item(id, force)
    }

    pub fn prepare_item_for_database(
        &mut self,
        username: &str,
        email: &str,
        id: Option<u64>,
    ) -> RestUserItem {
        let uid = id.unwrap_or_else(|| {
            let n = self.next_id;
            self.next_id += 1;
            n
        });
        RestUserItem {
            id: uid,
            username: username.to_string(),
            name: username.to_string(),
            email: email.to_string(),
            roles: vec!["subscriber".to_string()],
        }
    }

    pub fn prepare_links(&self, id: u64, base_url: &str) -> BTreeMap<String, String> {
        let mut links = BTreeMap::new();
        links.insert(
            "self".to_string(),
            format!("{base_url}/{}/{}/{id}", self.namespace, self.rest_base),
        );
        links.insert(
            "collection".to_string(),
            format!("{base_url}/{}/{}", self.namespace, self.rest_base),
        );
        links
    }

    pub fn check_role_update(&self, user_id: u64, roles: &[String]) -> Result<(), RestError> {
        for role in roles {
            if !self.editable_roles.contains(role) {
                return Err(RestError::new(
                    "rest_user_invalid_role",
                    &format!("The role {role} does not exist."),
                    400,
                ));
            }
            if user_id == self.current_user_id && role != "administrator" {
                return Err(RestError::new(
                    "rest_user_invalid_role",
                    "Sorry, you are not allowed to give users that role.",
                    403,
                ));
            }
        }
        Ok(())
    }

    pub fn check_username(
        &self,
        ctx: &mut impl HookContext,
        value: &str,
    ) -> Result<String, RestError> {
        let valid = !value.is_empty()
            && value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '@' | ' '));
        if !valid {
            return Err(RestError::new(
                "rest_user_invalid_username",
                "This username is invalid because it uses illegal characters. Please enter a valid username.",
                400,
            ));
        }
        let _ = apply_filters(ctx, "illegal_user_logins", Value::Null, &[]);
        Ok(value.to_string())
    }

    pub fn check_user_password(&self, value: &str) -> Result<String, RestError> {
        if value.is_empty() {
            return Err(RestError::new(
                "rest_user_invalid_password",
                "Passwords cannot be empty.",
                400,
            ));
        }
        if value.contains('\\') {
            return Err(RestError::new(
                "rest_user_invalid_password",
                "Passwords cannot contain the \"\\\" character.",
                400,
            ));
        }
        Ok(value.to_string())
    }

    pub fn get_item_schema(&self) -> Vec<&'static str> {
        vec![
            "id",
            "username",
            "name",
            "first_name",
            "last_name",
            "email",
            "url",
            "description",
            "link",
            "locale",
            "nickname",
            "slug",
            "registered_date",
            "roles",
            "password",
            "capabilities",
            "extra_capabilities",
        ]
    }

    pub fn get_collection_params(&self) -> Vec<&'static str> {
        vec![
            "context",
            "page",
            "per_page",
            "search",
            "exclude",
            "include",
            "offset",
            "order",
            "orderby",
            "slug",
            "roles",
            "capabilities",
            "who",
            "has_published_posts",
        ]
    }
}
