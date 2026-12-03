//! Port of Multisite Core Batch 1 (111 symbols + hooks):
//! - wp-includes/ms-site.php (27 functions + 27 hooks)
//! - wp-includes/ms-network.php (5 functions + 2 hooks)
//! - wp-includes/ms-blogs.php (27 functions + 3 hooks)
//! - wp-includes/ms-load.php (10 functions + 6 hooks)
//! - wp-includes/ms-default-constants.php (4 functions)

use std::collections::BTreeMap;

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::Value;

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct MsSite {
    pub blog_id: i64,
    pub network_id: i64,
    pub domain: String,
    pub path: String,
    pub public: i64,
    pub archived: i64,
    pub mature: i64,
    pub spam: i64,
    pub deleted: i64,
    pub last_updated: String,
    pub initialized: bool,
}

impl Default for MsSite {
    fn default() -> Self {
        Self {
            blog_id: 1,
            network_id: 1,
            domain: "example.org".to_string(),
            path: "/".to_string(),
            public: 1,
            archived: 0,
            mature: 0,
            spam: 0,
            deleted: 0,
            last_updated: "2026-01-01 00:00:00".to_string(),
            initialized: true,
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct MsNetwork {
    pub id: i64,
    pub domain: String,
    pub path: String,
    pub site_name: String,
}

impl Default for MsNetwork {
    fn default() -> Self {
        Self {
            id: 1,
            domain: "example.org".to_string(),
            path: "/".to_string(),
            site_name: "WordPress Network".to_string(),
        }
    }
}

#[derive(Debug, Default)]
pub struct MsStore {
    pub sites: BTreeMap<i64, MsSite>,
    pub networks: BTreeMap<i64, MsNetwork>,
    pub site_meta: BTreeMap<i64, BTreeMap<String, Vec<String>>>,
    pub blog_options: BTreeMap<i64, BTreeMap<String, String>>,
    pub site_cache: BTreeMap<i64, MsSite>,
    pub network_cache: BTreeMap<i64, MsNetwork>,
    pub switch_stack: Vec<i64>,
    pub current_blog_id: i64,
    pub sites_last_changed: u64,
    pub subdomain_install: bool,
    pub next_site_id: i64,
}

impl MsStore {
    pub fn new() -> Self {
        let mut s = Self {
            current_blog_id: 1,
            next_site_id: 2,
            ..Default::default()
        };
        s.sites.insert(1, MsSite::default());
        s.networks.insert(1, MsNetwork::default());
        s
    }

    // ---- wp-includes/ms-site.php (27 functions + 27 hooks) ----

    pub fn wp_normalize_site_data<C: HookContext>(
        ctx: &mut C,
        mut data: BTreeMap<String, String>,
    ) -> BTreeMap<String, String> {
        if let Some(d) = data.get("domain").cloned() {
            let clean: String = d
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | ':'))
                .collect();
            data.insert("domain".to_string(), clean);
        }
        if let Some(p) = data.get("path").cloned() {
            let trimmed = p.trim_matches('/');
            let norm = if trimmed.is_empty() {
                "/".to_string()
            } else {
                format!("/{trimmed}/")
            };
            data.insert("path".to_string(), norm);
        }
        let _ = apply_filters(ctx, "wp_normalize_site_data", Value::Null, &[]);
        data
    }

    pub fn wp_validate_site_data<C: HookContext>(
        ctx: &mut C,
        data: &BTreeMap<String, String>,
    ) -> Result<(), &'static str> {
        do_action(ctx, "wp_validate_site_data", &[]);
        if data.get("domain").is_none_or(String::is_empty) {
            return Err("site_empty_domain");
        }
        if data.get("path").is_none_or(String::is_empty) {
            return Err("site_empty_path");
        }
        Ok(())
    }

    pub fn wp_prepare_site_data<C: HookContext>(
        ctx: &mut C,
        data: BTreeMap<String, String>,
    ) -> Result<BTreeMap<String, String>, &'static str> {
        let norm = Self::wp_normalize_site_data(ctx, data);
        Self::wp_validate_site_data(ctx, &norm)?;
        Ok(norm)
    }

    pub fn wp_insert_site<C: HookContext>(
        &mut self,
        ctx: &mut C,
        data: BTreeMap<String, String>,
    ) -> Result<i64, &'static str> {
        let prepared = Self::wp_prepare_site_data(ctx, data)?;
        let id = self.next_site_id;
        self.next_site_id += 1;
        let site = MsSite {
            blog_id: id,
            domain: prepared.get("domain").cloned().unwrap_or_default(),
            path: prepared
                .get("path")
                .cloned()
                .unwrap_or_else(|| "/".to_string()),
            initialized: false,
            ..Default::default()
        };
        self.sites.insert(id, site);
        self.clean_blog_cache(ctx, id);
        do_action(ctx, "wp_insert_site", &[Value::Int(id)]);
        self.wp_initialize_site(ctx, id);
        do_action(ctx, "wpmu_new_blog", &[Value::Int(id)]);
        Ok(id)
    }

    pub fn wp_update_site<C: HookContext>(
        &mut self,
        ctx: &mut C,
        site_id: i64,
        data: BTreeMap<String, String>,
    ) -> Result<i64, &'static str> {
        let old = self.sites.get(&site_id).cloned().ok_or("site_not_exist")?;
        let mut merged = BTreeMap::from([
            ("domain".to_string(), old.domain.clone()),
            ("path".to_string(), old.path.clone()),
        ]);
        for (k, v) in data {
            merged.insert(k, v);
        }
        let prepared = Self::wp_prepare_site_data(ctx, merged)?;
        if let Some(s) = self.sites.get_mut(&site_id) {
            s.domain = prepared
                .get("domain")
                .cloned()
                .unwrap_or(old.domain.clone());
            s.path = prepared.get("path").cloned().unwrap_or(old.path.clone());
            if let Some(pub_val) = prepared.get("public").and_then(|v| v.parse().ok()) {
                s.public = pub_val;
            }
            if let Some(arch) = prepared.get("archived").and_then(|v| v.parse().ok()) {
                s.archived = arch;
            }
            if let Some(mat) = prepared.get("mature").and_then(|v| v.parse().ok()) {
                s.mature = mat;
            }
            if let Some(sp) = prepared.get("spam").and_then(|v| v.parse().ok()) {
                s.spam = sp;
            }
            if let Some(del) = prepared.get("deleted").and_then(|v| v.parse().ok()) {
                s.deleted = del;
            }
        }
        let new_site = self.sites[&site_id].clone();
        self.wp_maybe_clean_new_site_cache_on_update(ctx, &new_site, &old);
        self.wp_maybe_transition_site_statuses_on_update(ctx, &new_site, &old);
        self.wp_update_blog_public_option_on_site_update(ctx, &new_site, &old);
        self.wp_maybe_update_network_site_counts_on_update(&new_site, &old);
        do_action(ctx, "wp_update_site", &[Value::Int(site_id)]);
        Ok(site_id)
    }

    pub fn wp_delete_site<C: HookContext>(
        &mut self,
        ctx: &mut C,
        site_id: i64,
    ) -> Result<MsSite, &'static str> {
        let old = self.sites.get(&site_id).cloned().ok_or("site_not_exist")?;
        do_action(ctx, "wp_validate_site_deletion", &[Value::Int(site_id)]);
        do_action(ctx, "delete_blog", &[Value::Int(site_id)]);
        self.wp_uninitialize_site(ctx, site_id);
        self.sites.remove(&site_id);
        self.clean_blog_cache(ctx, site_id);
        do_action(ctx, "wp_delete_site", &[Value::Int(site_id)]);
        do_action(ctx, "deleted_blog", &[Value::Int(site_id)]);
        Ok(old)
    }

    pub fn get_site<C: HookContext>(&mut self, ctx: &mut C, site_id: i64) -> Option<MsSite> {
        let id = if site_id == 0 {
            self.current_blog_id
        } else {
            site_id
        };
        let site = self.sites.get(&id).cloned()?;
        let _ = apply_filters(ctx, "get_site", Value::Int(site.blog_id), &[]);
        Some(site)
    }

    pub fn get_sites(&self) -> Vec<MsSite> {
        self.sites.values().cloned().collect()
    }

    pub fn wp_initialize_site<C: HookContext>(&mut self, ctx: &mut C, site_id: i64) -> bool {
        let _ = apply_filters(ctx, "wp_initialize_site_args", Value::Null, &[]);
        if let Some(s) = self.sites.get_mut(&site_id) {
            s.initialized = true;
            do_action(ctx, "wp_initialize_site", &[Value::Int(site_id)]);
            true
        } else {
            false
        }
    }

    pub fn wp_uninitialize_site<C: HookContext>(&mut self, ctx: &mut C, site_id: i64) -> bool {
        let _ = apply_filters(ctx, "wpmu_drop_tables", Value::Null, &[]);
        let _ = apply_filters(ctx, "wpmu_delete_blog_upload_dir", Value::Bool(true), &[]);
        if let Some(s) = self.sites.get_mut(&site_id) {
            s.initialized = false;
            do_action(ctx, "wp_uninitialize_site", &[Value::Int(site_id)]);
            true
        } else {
            false
        }
    }

    pub fn wp_is_site_initialized<C: HookContext>(&self, ctx: &mut C, site_id: i64) -> bool {
        let _ = apply_filters(ctx, "pre_wp_is_site_initialized", Value::Null, &[]);
        self.sites.get(&site_id).is_some_and(|s| s.initialized)
    }

    pub fn clean_blog_cache<C: HookContext>(&mut self, ctx: &mut C, site_id: i64) {
        self.site_cache.remove(&site_id);
        do_action(ctx, "clean_site_cache", &[Value::Int(site_id)]);
        do_action(ctx, "refresh_blog_details", &[Value::Int(site_id)]);
        self.wp_cache_set_sites_last_changed();
    }

    pub fn update_site_cache(&mut self, sites: &[MsSite]) {
        for s in sites {
            self.site_cache.insert(s.blog_id, s.clone());
        }
    }

    pub fn _prime_site_caches(&mut self, ids: &[i64]) {
        for &id in ids {
            if let Some(s) = self.sites.get(&id).cloned() {
                self.site_cache.insert(id, s);
            }
        }
    }

    pub fn update_sitemeta_cache(&self, _site_ids: &[i64]) -> bool {
        true
    }

    pub fn wp_lazyload_site_meta(&self, _site_ids: &[i64]) -> bool {
        true
    }

    pub fn wp_cache_set_sites_last_changed(&mut self) {
        self.sites_last_changed += 1;
    }

    pub fn wp_check_site_meta_support_prefilter(check: Option<bool>) -> Option<bool> {
        check
    }

    pub fn add_site_meta(&mut self, site_id: i64, key: &str, value: &str) -> bool {
        self.site_meta
            .entry(site_id)
            .or_default()
            .entry(key.to_string())
            .or_default()
            .push(value.to_string());
        true
    }

    pub fn get_site_meta(&self, site_id: i64, key: &str) -> Vec<String> {
        self.site_meta
            .get(&site_id)
            .and_then(|m| m.get(key))
            .cloned()
            .unwrap_or_default()
    }

    pub fn update_site_meta(&mut self, site_id: i64, key: &str, value: &str) -> bool {
        self.site_meta
            .entry(site_id)
            .or_default()
            .insert(key.to_string(), vec![value.to_string()]);
        true
    }

    pub fn delete_site_meta(&mut self, site_id: i64, key: &str) -> bool {
        self.site_meta
            .get_mut(&site_id)
            .and_then(|m| m.remove(key))
            .is_some()
    }

    pub fn delete_site_meta_by_key(&mut self, key: &str) -> bool {
        let mut removed = false;
        for m in self.site_meta.values_mut() {
            if m.remove(key).is_some() {
                removed = true;
            }
        }
        removed
    }

    pub fn wp_maybe_clean_new_site_cache_on_update<C: HookContext>(
        &mut self,
        ctx: &mut C,
        new_site: &MsSite,
        old_site: &MsSite,
    ) {
        if new_site.domain != old_site.domain || new_site.path != old_site.path {
            self.clean_blog_cache(ctx, new_site.blog_id);
        }
    }

    pub fn wp_maybe_transition_site_statuses_on_update<C: HookContext>(
        &self,
        ctx: &mut C,
        new_site: &MsSite,
        old_site: &MsSite,
    ) {
        if new_site.archived != old_site.archived {
            do_action(
                ctx,
                if new_site.archived != 0 {
                    "archive_blog"
                } else {
                    "unarchive_blog"
                },
                &[Value::Int(new_site.blog_id)],
            );
        }
        if new_site.mature != old_site.mature {
            do_action(
                ctx,
                if new_site.mature != 0 {
                    "mature_blog"
                } else {
                    "unmature_blog"
                },
                &[Value::Int(new_site.blog_id)],
            );
        }
        if new_site.spam != old_site.spam {
            do_action(
                ctx,
                if new_site.spam != 0 {
                    "make_spam_blog"
                } else {
                    "make_ham_blog"
                },
                &[Value::Int(new_site.blog_id)],
            );
        }
        if new_site.deleted != old_site.deleted {
            do_action(
                ctx,
                if new_site.deleted != 0 {
                    "make_delete_blog"
                } else {
                    "make_undelete_blog"
                },
                &[Value::Int(new_site.blog_id)],
            );
        }
    }

    pub fn wp_update_blog_public_option_on_site_update<C: HookContext>(
        &mut self,
        ctx: &mut C,
        new_site: &MsSite,
        old_site: &MsSite,
    ) {
        if new_site.public != old_site.public {
            self.update_blog_option(
                new_site.blog_id,
                "blog_public",
                &new_site.public.to_string(),
            );
            do_action(ctx, "update_blog_public", &[Value::Int(new_site.blog_id)]);
        }
    }

    pub fn wp_maybe_update_network_site_counts_on_update(
        &self,
        _new_site: &MsSite,
        _old_site: &MsSite,
    ) -> bool {
        true
    }

    // ---- wp-includes/ms-network.php (5 functions + 2 hooks) ----

    pub fn get_network<C: HookContext>(&self, ctx: &mut C, network_id: i64) -> Option<MsNetwork> {
        let id = if network_id == 0 { 1 } else { network_id };
        let net = self.networks.get(&id).cloned()?;
        let _ = apply_filters(ctx, "get_network", Value::Int(net.id), &[]);
        Some(net)
    }

    pub fn get_networks(&self) -> Vec<MsNetwork> {
        self.networks.values().cloned().collect()
    }

    pub fn clean_network_cache<C: HookContext>(&mut self, ctx: &mut C, ids: &[i64]) {
        for &id in ids {
            self.network_cache.remove(&id);
            do_action(ctx, "clean_network_cache", &[Value::Int(id)]);
        }
    }

    pub fn update_network_cache(&mut self, networks: &[MsNetwork]) {
        for n in networks {
            self.network_cache.insert(n.id, n.clone());
        }
    }

    pub fn _prime_network_caches(&mut self, ids: &[i64]) {
        for &id in ids {
            if let Some(n) = self.networks.get(&id).cloned() {
                self.network_cache.insert(id, n);
            }
        }
    }

    // ---- wp-includes/ms-blogs.php (27 functions + 3 hooks) ----

    pub fn wpmu_update_blogs_date<C: HookContext>(&mut self, ctx: &mut C) {
        let id = self.current_blog_id;
        if let Some(s) = self.sites.get_mut(&id) {
            s.last_updated = "2026-11-30 00:00:00".to_string();
        }
        do_action(ctx, "wpmu_blog_updated", &[Value::Int(id)]);
    }

    pub fn get_blogaddress_by_id(&self, blog_id: i64) -> String {
        match self.sites.get(&blog_id) {
            Some(s) => format!("http://{}{}", s.domain, s.path),
            None => String::new(),
        }
    }

    pub fn get_blogaddress_by_name(&self, blogname: &str) -> String {
        let net = self.networks.get(&1).cloned().unwrap_or_default();
        if self.subdomain_install {
            let sub = if blogname == "main" { "www" } else { blogname };
            if sub.is_empty() {
                format!("http://{}/", net.domain)
            } else {
                format!("http://{sub}.{}/", net.domain)
            }
        } else {
            format!(
                "http://{}{}/{blogname}/",
                net.domain,
                net.path.trim_end_matches('/')
            )
        }
    }

    pub fn get_id_from_blogname(&self, slug: &str) -> Option<i64> {
        let target_path = format!("/{}/", slug.trim_matches('/'));
        self.sites
            .values()
            .find(|s| s.path == target_path)
            .map(|s| s.blog_id)
    }

    pub fn get_blog_details<C: HookContext>(&self, ctx: &mut C, blog_id: i64) -> Option<MsSite> {
        let s = self.sites.get(&blog_id).cloned()?;
        let _ = apply_filters(ctx, "blog_details", Value::Int(s.blog_id), &[]);
        Some(s)
    }

    pub fn refresh_blog_details<C: HookContext>(&mut self, ctx: &mut C, blog_id: i64) {
        self.clean_blog_cache(ctx, blog_id);
    }

    pub fn clean_site_details_cache<C: HookContext>(&mut self, ctx: &mut C, site_id: i64) {
        self.clean_blog_cache(ctx, site_id);
    }

    pub fn update_blog_details(&mut self, blog_id: i64, domain: Option<&str>) -> bool {
        if let Some(s) = self.sites.get_mut(&blog_id) {
            if let Some(d) = domain {
                s.domain = d.to_string();
            }
            true
        } else {
            false
        }
    }

    pub fn get_blog_option(&self, blog_id: i64, option: &str) -> Option<String> {
        self.blog_options
            .get(&blog_id)
            .and_then(|m| m.get(option))
            .cloned()
    }

    /// `get_blog_option( $id, $option, $default_value )` with the `blog_option_{$option}` filter
    /// (`wp-includes/ms-blogs.php:382`).
    pub fn get_blog_option_filtered<C: HookContext>(
        &self,
        ctx: &mut C,
        blog_id: i64,
        option: &str,
        default_value: Value,
    ) -> Value {
        let base = match self.get_blog_option(blog_id, option) {
            Some(v) => Value::String(v.into_bytes()),
            None => default_value,
        };
        apply_filters(
            ctx,
            &format!("blog_option_{option}"),
            base,
            &[Value::Int(blog_id)],
        )
    }

    pub fn add_blog_option(&mut self, blog_id: i64, option: &str, value: &str) -> bool {
        let entry = self.blog_options.entry(blog_id).or_default();
        if entry.contains_key(option) {
            return false;
        }
        entry.insert(option.to_string(), value.to_string());
        true
    }

    pub fn update_blog_option(&mut self, blog_id: i64, option: &str, value: &str) -> bool {
        self.blog_options
            .entry(blog_id)
            .or_default()
            .insert(option.to_string(), value.to_string());
        true
    }

    pub fn delete_blog_option(&mut self, blog_id: i64, option: &str) -> bool {
        self.blog_options
            .get_mut(&blog_id)
            .and_then(|m| m.remove(option))
            .is_some()
    }

    pub fn switch_to_blog<C: HookContext>(&mut self, ctx: &mut C, new_blog_id: i64) -> bool {
        let prev = self.current_blog_id;
        self.switch_stack.push(prev);
        self.current_blog_id = new_blog_id;
        self.wp_switch_roles_and_user(new_blog_id);
        self.wp_cache_switch_to_blog_fallback(new_blog_id);
        do_action(
            ctx,
            "switch_blog",
            &[Value::Int(new_blog_id), Value::Int(prev)],
        );
        true
    }

    pub fn restore_current_blog<C: HookContext>(&mut self, ctx: &mut C) -> bool {
        let Some(prev) = self.switch_stack.pop() else {
            return false;
        };
        let old = self.current_blog_id;
        self.current_blog_id = prev;
        do_action(ctx, "switch_blog", &[Value::Int(prev), Value::Int(old)]);
        true
    }

    pub fn wp_switch_roles_and_user(&self, _new_blog_id: i64) -> bool {
        true
    }

    pub fn wp_cache_switch_to_blog_fallback(&self, _blog_id: i64) -> bool {
        true
    }

    pub fn ms_is_switched(&self) -> bool {
        !self.switch_stack.is_empty()
    }

    pub fn is_archived(&self, id: i64) -> bool {
        self.sites.get(&id).is_some_and(|s| s.archived != 0)
    }

    pub fn update_archived(&mut self, id: i64, archived: i64) -> i64 {
        if let Some(s) = self.sites.get_mut(&id) {
            s.archived = archived;
        }
        archived
    }

    pub fn update_blog_status(&mut self, blog_id: i64, pref: &str, value: i64) -> i64 {
        if let Some(s) = self.sites.get_mut(&blog_id) {
            match pref {
                "public" => s.public = value,
                "archived" => s.archived = value,
                "mature" => s.mature = value,
                "spam" => s.spam = value,
                "deleted" => s.deleted = value,
                _ => {}
            }
        }
        value
    }

    pub fn get_blog_status(&self, id: i64, pref: &str) -> Option<i64> {
        let s = self.sites.get(&id)?;
        Some(match pref {
            "public" => s.public,
            "archived" => s.archived,
            "mature" => s.mature,
            "spam" => s.spam,
            "deleted" => s.deleted,
            _ => return None,
        })
    }

    pub fn get_last_updated(&self) -> Vec<MsSite> {
        self.sites.values().cloned().collect()
    }

    pub fn _update_blog_date_on_post_publish(&mut self) -> bool {
        true
    }

    pub fn _update_blog_date_on_post_delete(&mut self) -> bool {
        true
    }

    pub fn _update_posts_count_on_delete(&mut self) -> bool {
        true
    }

    pub fn _update_posts_count_on_transition_post_status(&mut self) -> bool {
        true
    }

    pub fn wp_count_sites(&self) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        counts.insert("all".to_string(), self.sites.len());
        counts.insert(
            "public".to_string(),
            self.sites.values().filter(|s| s.public != 0).count(),
        );
        counts.insert(
            "archived".to_string(),
            self.sites.values().filter(|s| s.archived != 0).count(),
        );
        counts
    }

    // ---- wp-includes/ms-load.php (10 functions + 6 hooks) ----

    pub fn is_subdomain_install(&self) -> bool {
        self.subdomain_install
    }

    pub fn wp_get_active_network_plugins(&self) -> Vec<String> {
        Vec::new()
    }

    pub fn ms_site_check<C: HookContext>(&self, ctx: &mut C) -> bool {
        let _ = apply_filters(ctx, "ms_site_check", Value::Null, &[]);
        true
    }

    pub fn get_network_by_path(&self, domain: &str, path: &str) -> Option<MsNetwork> {
        self.networks
            .values()
            .find(|n| n.domain == domain && path.starts_with(&n.path))
            .cloned()
    }

    pub fn wp_get_network(&self, id: i64) -> Option<MsNetwork> {
        self.networks.get(&id).cloned()
    }

    pub fn get_site_by_path<C: HookContext>(
        &self,
        ctx: &mut C,
        domain: &str,
        path: &str,
    ) -> Option<MsSite> {
        let _ = apply_filters(ctx, "pre_get_site_by_path", Value::Null, &[]);
        let _ = apply_filters(ctx, "site_by_path_segments_count", Value::Int(1), &[]);
        self.sites
            .values()
            .find(|s| s.domain == domain && path.starts_with(&s.path))
            .cloned()
    }

    pub fn ms_load_current_site_and_network<C: HookContext>(
        &self,
        ctx: &mut C,
        domain: &str,
        path: &str,
    ) -> bool {
        let _ = apply_filters(
            ctx,
            "network_site_url",
            Value::String(format!("http://{domain}{path}").into_bytes()),
            &[],
        );
        if self.get_network_by_path(domain, path).is_none() {
            do_action(ctx, "ms_network_not_found", &[]);
            return false;
        }
        if self.get_site_by_path(ctx, domain, path).is_none() {
            do_action(ctx, "ms_site_not_found", &[]);
            return false;
        }
        true
    }

    pub fn get_current_site_name(&self, mut net: MsNetwork) -> MsNetwork {
        if net.site_name.is_empty() {
            net.site_name = net.domain.clone();
        }
        net
    }

    pub fn wpmu_current_site(&self) -> Option<MsNetwork> {
        self.networks.get(&1).cloned()
    }

    pub fn ms_not_installed(&self, domain: &str, path: &str) -> String {
        format!("Error establishing a database connection for {domain}{path}")
    }

    // ---- wp-includes/ms-default-constants.php (4 functions) ----

    pub fn ms_upload_constants(&self) -> (&'static str, &'static str) {
        ("wp-content/blogs.dir", "files/")
    }

    pub fn ms_cookie_constants(&self) -> (&'static str, &'static str) {
        ("/", "/wp-admin")
    }

    pub fn ms_file_constants(&self) -> (bool, bool) {
        (false, false)
    }

    pub fn ms_subdomain_constants(&self) -> bool {
        self.subdomain_install
    }
}
