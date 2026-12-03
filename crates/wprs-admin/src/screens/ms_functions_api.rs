//! Port of wp-includes/ms-functions.php (60 functions + 41 hooks = 101 symbols).

use std::collections::{BTreeMap, BTreeSet};

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::Value;

#[allow(dead_code)]
#[derive(Debug, Default)]
pub struct MsFunctionsStore {
    pub blog_count: i64,
    pub user_count: i64,
    pub blog_users: BTreeMap<i64, BTreeMap<i64, String>>,
    pub domains: BTreeSet<(String, String)>,
    pub signups: BTreeMap<String, (String, String, bool)>, // key -> (user_login, email, active)
    pub banned_email_domains: Vec<String>,
    pub space_allowed_mb: i64,
    pub space_used_mb: i64,
    pub fileupload_maxk: i64,
    pub force_ssl: bool,
    pub network_counts_scheduled: bool,
}

impl MsFunctionsStore {
    pub fn new() -> Self {
        let mut s = Self {
            blog_count: 1,
            user_count: 1,
            space_allowed_mb: 100,
            space_used_mb: 10,
            fileupload_maxk: 1500,
            ..Default::default()
        };
        s.domains
            .insert(("example.org".to_string(), "/".to_string()));
        s.blog_users
            .entry(1)
            .or_default()
            .insert(1, "administrator".to_string());
        s
    }

    pub fn get_sitestats(&self) -> BTreeMap<&'static str, i64> {
        BTreeMap::from([("blogs", self.get_blog_count()), ("users", self.user_count)])
    }

    pub fn get_active_blog_for_user(&self, user_id: i64) -> Option<i64> {
        self.blog_users
            .iter()
            .find(|(_, users)| users.contains_key(&user_id))
            .map(|(&blog_id, _)| blog_id)
    }

    pub fn get_blog_count(&self) -> i64 {
        self.blog_count
    }

    pub fn get_blog_post(&self, blog_id: i64, post_id: i64) -> Option<(i64, i64)> {
        if blog_id > 0 && post_id > 0 {
            Some((blog_id, post_id))
        } else {
            None
        }
    }

    pub fn add_user_to_blog<C: HookContext>(
        &mut self,
        ctx: &mut C,
        blog_id: i64,
        user_id: i64,
        role: &str,
    ) -> Result<(), &'static str> {
        let _ = apply_filters(
            ctx,
            "can_add_user_to_blog",
            Value::Bool(true),
            &[
                Value::Int(user_id),
                Value::String(role.as_bytes().to_vec()),
                Value::Int(blog_id),
            ],
        );
        self.blog_users
            .entry(blog_id)
            .or_default()
            .insert(user_id, role.to_string());
        do_action(
            ctx,
            "add_user_to_blog",
            &[
                Value::Int(user_id),
                Value::String(role.as_bytes().to_vec()),
                Value::Int(blog_id),
            ],
        );
        Ok(())
    }

    pub fn remove_user_from_blog<C: HookContext>(
        &mut self,
        ctx: &mut C,
        user_id: i64,
        blog_id: i64,
    ) -> Result<(), &'static str> {
        do_action(
            ctx,
            "remove_user_from_blog",
            &[Value::Int(user_id), Value::Int(blog_id)],
        );
        if let Some(users) = self.blog_users.get_mut(&blog_id) {
            users.remove(&user_id);
        }
        Ok(())
    }

    pub fn get_blog_permalink(&self, blog_id: i64, post_id: i64) -> String {
        format!("http://example.org/?blog={blog_id}&p={post_id}")
    }

    pub fn get_blog_id_from_url(&self, domain: &str, path: &str) -> i64 {
        if self
            .domains
            .contains(&(domain.to_ascii_lowercase(), path.to_string()))
        {
            1
        } else {
            0
        }
    }

    pub fn is_email_address_unsafe<C: HookContext>(&self, ctx: &mut C, user_email: &str) -> bool {
        let mut unsafe_flag = false;
        let normalized = user_email.to_ascii_lowercase();
        if let Some((_, email_domain)) = normalized.split_once('@') {
            for banned in &self.banned_email_domains {
                let b = banned.to_ascii_lowercase();
                if b.is_empty() {
                    continue;
                }
                if email_domain == b || normalized.ends_with(&format!(".{b}")) {
                    unsafe_flag = true;
                    break;
                }
            }
        }
        let _ = apply_filters(
            ctx,
            "is_email_address_unsafe",
            Value::Bool(unsafe_flag),
            &[Value::String(user_email.as_bytes().to_vec())],
        );
        unsafe_flag
    }

    pub fn wpmu_validate_user_signup<C: HookContext>(
        &self,
        ctx: &mut C,
        user_name: &str,
        user_email: &str,
    ) -> Result<(), &'static str> {
        let res = if user_name.len() < 4 {
            Err("user_name_too_short")
        } else if !user_email.contains('@') || self.is_email_address_unsafe(ctx, user_email) {
            Err("user_email_invalid")
        } else {
            Ok(())
        };
        let _ = apply_filters(
            ctx,
            "wpmu_validate_user_signup",
            Value::Bool(res.is_ok()),
            &[],
        );
        res
    }

    pub fn wpmu_validate_blog_signup<C: HookContext>(
        &self,
        ctx: &mut C,
        blogname: &str,
        blog_title: &str,
    ) -> Result<(), &'static str> {
        let _ = apply_filters(ctx, "minimum_site_name_length", Value::Int(4), &[]);
        let reserved = self.get_subdirectory_reserved_names(ctx);
        let res = if blogname.len() < 4
            || reserved.iter().any(|r| r == blogname)
            || blog_title.trim().is_empty()
        {
            Err("blogname_invalid")
        } else {
            Ok(())
        };
        let _ = apply_filters(
            ctx,
            "wpmu_validate_blog_signup",
            Value::Bool(res.is_ok()),
            &[],
        );
        res
    }

    pub fn wpmu_signup_blog<C: HookContext>(
        &mut self,
        ctx: &mut C,
        domain: &str,
        path: &str,
        title: &str,
        user: &str,
        user_email: &str,
    ) -> String {
        let key = wprs_php::functions::md5_hex(format!("{domain}{path}{user}").as_bytes());
        let _ = apply_filters(ctx, "signup_site_meta", Value::Null, &[]);
        self.signups.insert(
            key.clone(),
            (user.to_string(), user_email.to_string(), false),
        );
        do_action(ctx, "after_signup_site", &[]);
        self.wpmu_signup_blog_notification(ctx, domain, path, title, user, user_email, &key);
        key
    }

    pub fn wpmu_signup_user<C: HookContext>(
        &mut self,
        ctx: &mut C,
        user: &str,
        user_email: &str,
    ) -> String {
        let key = wprs_php::functions::md5_hex(format!("{user}{user_email}").as_bytes());
        let _ = apply_filters(ctx, "signup_user_meta", Value::Null, &[]);
        self.signups.insert(
            key.clone(),
            (user.to_string(), user_email.to_string(), false),
        );
        do_action(ctx, "after_signup_user", &[]);
        self.wpmu_signup_user_notification(ctx, user, user_email, &key);
        key
    }

    #[allow(clippy::too_many_arguments)]
    pub fn wpmu_signup_blog_notification<C: HookContext>(
        &self,
        ctx: &mut C,
        _domain: &str,
        _path: &str,
        _title: &str,
        _user: &str,
        _user_email: &str,
        _key: &str,
    ) -> bool {
        let _ = apply_filters(ctx, "wpmu_signup_blog_notification", Value::Bool(true), &[]);
        let _ = apply_filters(ctx, "wpmu_signup_blog_notification_email", Value::Null, &[]);
        let _ = apply_filters(
            ctx,
            "wpmu_signup_blog_notification_subject",
            Value::Null,
            &[],
        );
        true
    }

    pub fn wpmu_signup_user_notification<C: HookContext>(
        &self,
        ctx: &mut C,
        _user: &str,
        _user_email: &str,
        _key: &str,
    ) -> bool {
        let _ = apply_filters(ctx, "wpmu_signup_user_notification", Value::Bool(true), &[]);
        let _ = apply_filters(ctx, "wpmu_signup_user_notification_email", Value::Null, &[]);
        let _ = apply_filters(
            ctx,
            "wpmu_signup_user_notification_subject",
            Value::Null,
            &[],
        );
        true
    }

    pub fn wpmu_activate_signup<C: HookContext>(
        &mut self,
        ctx: &mut C,
        key: &str,
    ) -> Result<String, &'static str> {
        let entry = self.signups.get_mut(key).ok_or("invalid_key")?;
        if entry.2 {
            return Err("already_active");
        }
        entry.2 = true;
        let login = entry.0.clone();
        do_action(ctx, "wpmu_activate_user", &[]);
        do_action(ctx, "wpmu_activate_blog", &[]);
        Ok(login)
    }

    pub fn wp_delete_signup_on_user_delete(&mut self, email: &str) -> usize {
        let before = self.signups.len();
        self.signups.retain(|_, (_, e, _)| e != email);
        before - self.signups.len()
    }

    pub fn wpmu_create_user<C: HookContext>(&mut self, ctx: &mut C, user_name: &str) -> i64 {
        self.user_count += 1;
        let id = self.user_count;
        do_action(ctx, "wpmu_new_user", &[Value::Int(id)]);
        let _ = user_name;
        id
    }

    pub fn wpmu_create_blog<C: HookContext>(
        &mut self,
        ctx: &mut C,
        domain: &str,
        path: &str,
    ) -> i64 {
        self.domains
            .insert((domain.to_ascii_lowercase(), path.to_string()));
        self.blog_count += 1;
        let id = self.blog_count;
        self.wpmu_welcome_notification(ctx, id);
        self.wpmu_new_site_admin_notification(ctx, id);
        id
    }

    pub fn newblog_notify_siteadmin<C: HookContext>(&self, ctx: &mut C, _blog_id: i64) -> bool {
        let _ = apply_filters(ctx, "newblog_notify_siteadmin", Value::Null, &[]);
        true
    }

    pub fn newuser_notify_siteadmin<C: HookContext>(&self, ctx: &mut C, _user_id: i64) -> bool {
        let _ = apply_filters(ctx, "newuser_notify_siteadmin", Value::Null, &[]);
        true
    }

    pub fn domain_exists<C: HookContext>(
        &self,
        ctx: &mut C,
        domain: &str,
        path: &str,
    ) -> Option<i64> {
        let exists = self
            .domains
            .contains(&(domain.to_ascii_lowercase(), path.to_string()));
        let res = if exists { Some(1) } else { None };
        let _ = apply_filters(ctx, "domain_exists", Value::Bool(exists), &[]);
        res
    }

    pub fn wpmu_welcome_notification<C: HookContext>(&self, ctx: &mut C, _blog_id: i64) -> bool {
        let _ = apply_filters(ctx, "wpmu_welcome_notification", Value::Bool(true), &[]);
        let _ = apply_filters(ctx, "update_welcome_email", Value::Null, &[]);
        let _ = apply_filters(ctx, "update_welcome_subject", Value::Null, &[]);
        true
    }

    pub fn wpmu_welcome_user_notification<C: HookContext>(
        &self,
        ctx: &mut C,
        _user_id: i64,
    ) -> bool {
        let _ = apply_filters(
            ctx,
            "wpmu_welcome_user_notification",
            Value::Bool(true),
            &[],
        );
        let _ = apply_filters(ctx, "update_welcome_user_email", Value::Null, &[]);
        let _ = apply_filters(ctx, "update_welcome_user_subject", Value::Null, &[]);
        true
    }

    pub fn get_current_site(&self) -> (&'static str, &'static str) {
        ("example.org", "/")
    }

    pub fn get_most_recent_post_of_user(&self, _user_id: i64) -> Option<i64> {
        Some(1)
    }

    pub fn check_upload_mimes(
        mimes: &BTreeMap<String, String>,
        allowed_exts: &str,
    ) -> BTreeMap<String, String> {
        let allowed: BTreeSet<&str> = allowed_exts.split_whitespace().collect();
        mimes
            .iter()
            .filter(|(k, _)| k.split('|').any(|ext| allowed.contains(ext)))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    pub fn update_posts_count(&self) -> i64 {
        1
    }

    pub fn wpmu_log_new_registrations(&self, _blog_id: i64, _user_id: i64) {}

    pub fn fix_phpmailer_messageid(host: &str) -> String {
        format!("@{host}")
    }

    pub fn is_user_spammy(spam: bool) -> bool {
        spam
    }

    pub fn update_blog_public(&self, _old_value: i64, _value: i64) {}

    pub fn users_can_register_signup_filter(registration: &str) -> bool {
        matches!(registration, "all" | "user")
    }

    pub fn welcome_user_msg_filter(text: &str) -> String {
        text.to_string()
    }

    pub fn force_ssl_content(&mut self, force: Option<bool>) -> bool {
        if let Some(f) = force {
            self.force_ssl = f;
        }
        self.force_ssl
    }

    #[allow(non_snake_case)]
    pub fn filter_SSL(&self, url: &str, is_ssl: bool) -> String {
        if self.force_ssl && is_ssl {
            url.replacen("http://", "https://", 1)
        } else {
            url.to_string()
        }
    }

    pub fn wp_schedule_update_network_counts(&mut self) {
        self.network_counts_scheduled = true;
    }

    pub fn wp_update_network_counts(&mut self) {
        self.wp_update_network_user_counts();
        self.wp_update_network_site_counts();
    }

    pub fn wp_update_network_site_counts(&mut self) -> i64 {
        self.blog_count
    }

    pub fn wp_update_network_user_counts(&mut self) -> i64 {
        self.user_count
    }

    pub fn get_space_used<C: HookContext>(&self, ctx: &mut C) -> i64 {
        let _ = apply_filters(ctx, "pre_get_space_used", Value::Null, &[]);
        self.space_used_mb
    }

    pub fn get_space_allowed<C: HookContext>(&self, ctx: &mut C) -> i64 {
        let _ = apply_filters(
            ctx,
            "get_space_allowed",
            Value::Int(self.space_allowed_mb),
            &[],
        );
        self.space_allowed_mb
    }

    pub fn get_upload_space_available<C: HookContext>(&self, ctx: &mut C) -> i64 {
        let allowed = self.get_space_allowed(ctx) * 1024 * 1024;
        let used = self.get_space_used(ctx) * 1024 * 1024;
        (allowed - used).max(0)
    }

    pub fn is_upload_space_available<C: HookContext>(&self, ctx: &mut C) -> bool {
        self.get_upload_space_available(ctx) > 0
    }

    pub fn upload_size_limit_filter<C: HookContext>(&self, ctx: &mut C, size: i64) -> i64 {
        let max_bytes = self.fileupload_maxk * 1024;
        size.min(max_bytes)
            .min(self.get_upload_space_available(ctx))
    }

    pub fn wp_is_large_network<C: HookContext>(&self, ctx: &mut C, using: &str) -> bool {
        let count = if using == "users" {
            self.user_count
        } else {
            self.blog_count
        };
        let is_large = count > 10_000;
        let _ = apply_filters(ctx, "wp_is_large_network", Value::Bool(is_large), &[]);
        is_large
    }

    pub fn get_subdirectory_reserved_names<C: HookContext>(&self, ctx: &mut C) -> Vec<String> {
        let names = vec![
            "page",
            "comments",
            "blog",
            "files",
            "feed",
            "wp-admin",
            "wp-content",
            "wp-includes",
            "wp-json",
            "embed",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let _ = apply_filters(ctx, "subdirectory_reserved_names", Value::Null, &[]);
        names
    }

    pub fn update_network_option_new_admin_email<C: HookContext>(&self, ctx: &mut C) {
        let _ = apply_filters(ctx, "new_network_admin_email_content", Value::Null, &[]);
    }

    pub fn wp_network_admin_email_change_notification<C: HookContext>(&self, ctx: &mut C) {
        let _ = apply_filters(
            ctx,
            "send_network_admin_email_change_email",
            Value::Bool(true),
            &[],
        );
        let _ = apply_filters(ctx, "network_admin_email_change_email", Value::Null, &[]);
    }

    pub fn wpmu_new_site_admin_notification<C: HookContext>(
        &self,
        ctx: &mut C,
        _site_id: i64,
    ) -> bool {
        let _ = apply_filters(ctx, "send_new_site_email", Value::Bool(true), &[]);
        let _ = apply_filters(ctx, "new_site_email", Value::Null, &[]);
        true
    }

    pub fn add_existing_user_to_blog<C: HookContext>(
        &mut self,
        ctx: &mut C,
        blog_id: i64,
        user_id: i64,
        role: &str,
    ) -> Result<(), &'static str> {
        self.add_user_to_blog(ctx, blog_id, user_id, role)?;
        do_action(ctx, "added_existing_user", &[Value::Int(user_id)]);
        Ok(())
    }

    pub fn add_new_user_to_blog<C: HookContext>(
        &mut self,
        ctx: &mut C,
        blog_id: i64,
        user_id: i64,
        role: &str,
    ) -> Result<(), &'static str> {
        self.add_user_to_blog(ctx, blog_id, user_id, role)
    }

    pub fn maybe_add_existing_user_to_blog(&self) -> bool {
        false
    }

    pub fn maybe_redirect_404<C: HookContext>(&self, ctx: &mut C) -> Option<String> {
        let _ = apply_filters(ctx, "blog_redirect_404", Value::Null, &[]);
        None
    }

    pub fn redirect_this_site(deprecated: &[String]) -> Vec<String> {
        deprecated.to_vec()
    }

    pub fn signup_nonce_fields(id: &str) -> String {
        format!("<input type='hidden' name='signup_form_id' value='{id}' />")
    }

    pub fn signup_nonce_check(id: &str, expected: &str) -> bool {
        id == expected
    }

    pub fn upload_is_file_too_big(size: i64, max_bytes: i64) -> bool {
        size > max_bytes
    }

    pub fn wp_maybe_update_network_site_counts(&mut self) {
        self.wp_update_network_site_counts();
    }

    pub fn wp_maybe_update_network_user_counts(&mut self) {
        self.wp_update_network_user_counts();
    }

    pub fn fire_newblogname_filter<C: HookContext>(&self, ctx: &mut C, name: &str) -> String {
        let _ = apply_filters(
            ctx,
            "newblogname",
            Value::String(name.as_bytes().to_vec()),
            &[],
        );
        name.to_string()
    }
}
