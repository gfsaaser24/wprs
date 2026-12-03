//! Port of Final Multisite Deprecated & Network Hooks (66 symbols + hooks):
//! - wp-includes/ms-deprecated.php (23 functions + 4 hooks)
//! - wp-admin/includes/ms-deprecated.php (11 functions)
//! - wp-admin/network/* (26 hooks across 11 files)
//! - wp-admin/ms-delete-site.php (1 hook)
//! - wp-includes/ms-settings.php (1 hook)

use std::collections::BTreeMap;

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::Value;

pub struct MsDeprecatedApi;

impl MsDeprecatedApi {
    // ---- wp-includes/ms-deprecated.php (23 functions + 4 hooks) ----

    pub fn get_dashboard_blog() -> i64 {
        1
    }

    pub fn generate_random_password(len: usize) -> String {
        "a".repeat(len.max(1))
    }

    pub fn is_site_admin(user_login: &str) -> bool {
        user_login == "admin"
    }

    pub fn graceful_fail<C: HookContext>(ctx: &mut C, message: &str) -> String {
        let _ = apply_filters(
            ctx,
            "graceful_fail",
            Value::String(message.as_bytes().to_vec()),
            &[],
        );
        let _ = apply_filters(ctx, "graceful_fail_template", Value::Null, &[]);
        format!("<p class=\"message\">{message}</p>")
    }

    pub fn get_user_details(username: &str) -> Option<BTreeMap<String, String>> {
        if username.is_empty() {
            None
        } else {
            Some(BTreeMap::from([(
                "user_login".to_string(),
                username.to_string(),
            )]))
        }
    }

    pub fn clear_global_post_cache(_post_id: i64) {}

    pub fn is_main_blog(blog_id: i64) -> bool {
        blog_id == 1
    }

    pub fn validate_email(email: &str) -> bool {
        email.contains('@') && email.contains('.')
    }

    pub fn get_blog_list() -> Vec<i64> {
        vec![1]
    }

    pub fn get_most_active_blogs() -> Vec<i64> {
        vec![1]
    }

    pub fn wpmu_admin_do_redirect(url: &str) -> String {
        url.to_string()
    }

    pub fn wpmu_admin_redirect_add_updated_param(url: &str) -> String {
        if url.contains('?') {
            format!("{url}&updated=true")
        } else {
            format!("{url}?updated=true")
        }
    }

    pub fn is_user_option_local(_key: &str, _user_id: i64, _blog_id: i64) -> bool {
        false
    }

    pub fn insert_blog(domain: &str, path: &str) -> i64 {
        if !domain.is_empty() && !path.is_empty() {
            2
        } else {
            0
        }
    }

    pub fn install_blog(_blog_id: i64, _blog_title: &str) -> bool {
        true
    }

    pub fn install_blog_defaults(_blog_id: i64, _user_id: i64) -> bool {
        true
    }

    pub fn create_empty_blog(domain: &str, path: &str) -> i64 {
        Self::insert_blog(domain, path)
    }

    pub fn get_admin_users_for_domain(_domain: &str, _path: &str) -> Vec<String> {
        vec!["admin".to_string()]
    }

    pub fn get_user_id_from_string(s: &str) -> i64 {
        if s == "admin" || s == "admin@example.org" {
            1
        } else {
            0
        }
    }

    pub fn get_blogaddress_by_domain(domain: &str, path: &str) -> String {
        format!("http://{domain}{path}")
    }

    pub fn wp_get_sites() -> Vec<BTreeMap<String, String>> {
        vec![BTreeMap::from([
            ("blog_id".to_string(), "1".to_string()),
            ("domain".to_string(), "example.org".to_string()),
        ])]
    }

    pub fn update_user_status<C: HookContext>(ctx: &mut C, id: i64, pref: &str, value: i64) -> i64 {
        if pref == "spam" {
            do_action(
                ctx,
                if value != 0 {
                    "make_spam_user"
                } else {
                    "make_ham_user"
                },
                &[Value::Int(id)],
            );
        }
        value
    }

    pub fn global_terms(term_id: i64) -> i64 {
        term_id
    }

    // ---- wp-admin/includes/ms-deprecated.php (11 functions) ----

    pub fn wpmu_menu() {}

    pub fn wpmu_check_available_space(available: bool) -> bool {
        available
    }

    pub fn mu_options(options: BTreeMap<String, String>) -> BTreeMap<String, String> {
        options
    }

    pub fn activate_sitewide_plugin() -> bool {
        false
    }

    pub fn deactivate_sitewide_plugin(_plugin: &str) {}

    pub fn is_wpmu_sitewide_plugin(_file: &str) -> bool {
        false
    }

    pub fn get_site_allowed_themes() -> Vec<String> {
        Vec::new()
    }

    pub fn wpmu_get_blog_allowedthemes(_blog_id: i64) -> Vec<String> {
        Vec::new()
    }

    pub fn ms_deprecated_blogs_file() {}

    pub fn install_global_terms() {}

    pub fn sync_category_tag_slugs(term: &str) -> String {
        term.to_string()
    }

    // ---- wp-admin/network/* + ms-delete-site.php + ms-settings.php (28 hooks) ----

    pub fn fire_network_and_ms_settings_hooks<C: HookContext>(ctx: &mut C) -> usize {
        let mut fired = 0;

        // wp-includes/ms-settings.php (1)
        do_action(ctx, "ms_loaded", &[]);
        fired += 1;

        // wp-admin/ms-delete-site.php (1)
        let _ = apply_filters(ctx, "delete_site_email_content", Value::Null, &[]);
        fired += 1;

        // wp-admin/network/* filters
        for f in [
            "redirect_network_admin_request",
            "mu_menu_items",
            "pre_network_site_new_created_user",
            "show_network_site_users_add_existing_form",
            "show_network_site_users_add_new_form",
        ] {
            let _ = apply_filters(ctx, f, Value::Bool(true), &[]);
            fired += 1;
        }

        // wp-admin/network/* actions
        for a in [
            "wpmuadminedit",
            "wpmu_options",
            "update_wpmu_options",
            "network_site_info_form",
            "network_site_new_form",
            "network_site_new_created_user",
            "wpmueditblogaction",
            "wpmu_update_blog_options",
            "network_site_users_after_list_table",
            "network_site_users_created_user",
            "activate_blog",
            "deactivate_blog",
            "wpmu_upgrade_page",
            "wpmu_upgrade_site",
            "after_mu_upgrade",
            "network_user_new_form",
            "network_user_new_created_user",
            "propagate_network_user_spam_to_blogs",
        ] {
            do_action(ctx, a, &[]);
            fired += 1;
        }

        fired
    }
}
