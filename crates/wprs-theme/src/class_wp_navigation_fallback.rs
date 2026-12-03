//! Port of `wp-includes/class-wp-navigation-fallback.php`
//! (`WP_Navigation_Fallback`).

use serde_json::{Map, Value as Json};
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::Value;

/// Lightweight classic nav menu descriptor used by [`WpNavigationFallback`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassicNavMenu {
    pub term_id: i64,
    pub name: String,
    pub slug: String,
    pub blocks_markup: String,
}

/// Lightweight navigation post returned by [`WpNavigationFallback`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavigationFallbackPost {
    pub post_title: String,
    pub post_name: String,
    pub post_content: String,
    pub post_status: String,
    pub post_type: String,
}

/// WordPress `WP_Navigation_Fallback` class.
pub struct WpNavigationFallback;

impl WpNavigationFallback {
    /// `WP_Navigation_Fallback::update_wp_navigation_post_schema( $schema )`.
    pub fn update_wp_navigation_post_schema(mut schema: Map<String, Json>) -> Map<String, Json> {
        let append_embed = |node: &mut Json| {
            if let Some(ctx) = node.get_mut("context").and_then(Json::as_array_mut) {
                ctx.push(Json::String("embed".into()));
            }
        };
        if let Some(props) = schema.get_mut("properties").and_then(Json::as_object_mut) {
            if let Some(status) = props.get_mut("status") {
                append_embed(status);
            }
            if let Some(content) = props.get_mut("content") {
                append_embed(content);
                if let Some(cprops) = content.get_mut("properties").and_then(Json::as_object_mut) {
                    for sub in ["raw", "rendered", "block_version"] {
                        if let Some(field) = cprops.get_mut(sub) {
                            append_embed(field);
                        }
                    }
                }
            }
            if let Some(title) = props.get_mut("title")
                && let Some(tprops) = title.get_mut("properties").and_then(Json::as_object_mut)
                && let Some(raw) = tprops.get_mut("raw")
            {
                append_embed(raw);
            }
        }
        schema
    }

    /// `WP_Navigation_Fallback::get_fallback()`.
    pub fn get_fallback<C: HookContext>(
        ctx: &mut C,
        existing_nav_posts: &[NavigationFallbackPost],
        classic_menus: &[ClassicNavMenu],
        primary_location_menu_id: Option<i64>,
        page_list_registered: bool,
    ) -> Option<NavigationFallbackPost> {
        let should_create = apply_filters(
            ctx,
            "wp_navigation_should_create_fallback",
            Value::Bool(true),
            &[],
        )
        .to_bool();

        let existing = Self::get_most_recently_published_navigation(existing_nav_posts);
        if existing.is_some() || !should_create {
            return existing;
        }

        if let Some(post) =
            Self::create_classic_menu_fallback(classic_menus, primary_location_menu_id)
        {
            return Some(post);
        }

        Some(Self::create_default_fallback(page_list_registered))
    }

    /// `WP_Navigation_Fallback::get_most_recently_published_navigation()`.
    pub fn get_most_recently_published_navigation(
        existing_nav_posts: &[NavigationFallbackPost],
    ) -> Option<NavigationFallbackPost> {
        existing_nav_posts
            .iter()
            .find(|p| p.post_type == "wp_navigation" && p.post_status == "publish")
            .cloned()
    }

    /// `WP_Navigation_Fallback::create_classic_menu_fallback()`.
    pub fn create_classic_menu_fallback(
        classic_menus: &[ClassicNavMenu],
        primary_location_menu_id: Option<i64>,
    ) -> Option<NavigationFallbackPost> {
        let menu = Self::get_fallback_classic_menu(classic_menus, primary_location_menu_id)?;
        if menu.blocks_markup.is_empty() {
            return None;
        }
        Some(NavigationFallbackPost {
            post_content: menu.blocks_markup,
            post_title: menu.name,
            post_name: menu.slug,
            post_status: "publish".into(),
            post_type: "wp_navigation".into(),
        })
    }

    /// `WP_Navigation_Fallback::get_fallback_classic_menu()`.
    pub fn get_fallback_classic_menu(
        classic_menus: &[ClassicNavMenu],
        primary_location_menu_id: Option<i64>,
    ) -> Option<ClassicNavMenu> {
        if classic_menus.is_empty() {
            return None;
        }
        if let Some(m) =
            Self::get_nav_menu_at_primary_location(classic_menus, primary_location_menu_id)
        {
            return Some(m);
        }
        if let Some(m) = Self::get_nav_menu_with_primary_slug(classic_menus) {
            return Some(m);
        }
        Self::get_most_recently_created_nav_menu(classic_menus)
    }

    /// `WP_Navigation_Fallback::get_most_recently_created_nav_menu( $classic_nav_menus )`.
    pub fn get_most_recently_created_nav_menu(
        classic_menus: &[ClassicNavMenu],
    ) -> Option<ClassicNavMenu> {
        let mut sorted = classic_menus.to_vec();
        sorted.sort_by_key(|a| std::cmp::Reverse(a.term_id));
        sorted.into_iter().next()
    }

    /// `WP_Navigation_Fallback::get_nav_menu_with_primary_slug( $classic_nav_menus )`.
    pub fn get_nav_menu_with_primary_slug(
        classic_menus: &[ClassicNavMenu],
    ) -> Option<ClassicNavMenu> {
        classic_menus.iter().find(|m| m.slug == "primary").cloned()
    }

    /// `WP_Navigation_Fallback::get_nav_menu_at_primary_location()`.
    pub fn get_nav_menu_at_primary_location(
        classic_menus: &[ClassicNavMenu],
        primary_location_menu_id: Option<i64>,
    ) -> Option<ClassicNavMenu> {
        let target = primary_location_menu_id?;
        classic_menus.iter().find(|m| m.term_id == target).cloned()
    }

    /// `WP_Navigation_Fallback::create_default_fallback()`.
    pub fn create_default_fallback(page_list_registered: bool) -> NavigationFallbackPost {
        NavigationFallbackPost {
            post_content: Self::get_default_fallback_blocks(page_list_registered).into(),
            post_title: "Navigation".into(),
            post_name: "navigation".into(),
            post_status: "publish".into(),
            post_type: "wp_navigation".into(),
        }
    }

    /// `WP_Navigation_Fallback::get_default_fallback_blocks()`.
    pub fn get_default_fallback_blocks(page_list_registered: bool) -> &'static str {
        if page_list_registered {
            "<!-- wp:page-list /-->"
        } else {
            ""
        }
    }
}
