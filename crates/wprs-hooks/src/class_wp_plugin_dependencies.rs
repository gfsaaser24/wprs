//! Port of `WP_Plugin_Dependencies` (`wp-includes/class-wp-plugin-dependencies.php`).

use std::collections::{BTreeMap, BTreeSet};
use wprs_php::Value;

use crate::{HookContext, apply_filters};

/// Metadata for an installed plugin (`get_plugins()`).
#[derive(Debug, Clone, Default)]
pub struct PluginHeader {
    pub name: String,
    pub requires_plugins: String,
}

/// Result of `WP_Plugin_Dependencies::check_plugin_dependencies_during_ajax()`.
#[derive(Debug, Clone)]
pub struct AjaxDependencyCheck {
    pub success: bool,
    pub slug: String,
    pub plugin_name: String,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub message: Option<String>,
}

/// Rust port of `WP_Plugin_Dependencies`.
#[derive(Debug, Clone, Default)]
pub struct WpPluginDependencies {
    plugins: Option<BTreeMap<String, PluginHeader>>,
    plugin_dirnames: Option<BTreeMap<String, String>>,
    dependencies: Option<BTreeMap<String, Vec<String>>>,
    dependency_slugs: Option<Vec<String>>,
    dependent_slugs: Option<BTreeMap<String, String>>,
    dependency_api_data: Option<BTreeMap<String, BTreeMap<String, String>>>,
    dependency_filepaths: Option<BTreeMap<String, Option<String>>>,
    circular_dependencies_pairs: Option<Vec<(String, String)>>,
    circular_dependencies_slugs: Option<Vec<String>>,
    active_plugins: BTreeSet<String>,
    initialized: bool,
}

impl WpPluginDependencies {
    pub fn new(plugins: BTreeMap<String, PluginHeader>, active_plugins: BTreeSet<String>) -> Self {
        Self {
            plugins: Some(plugins),
            active_plugins,
            ..Default::default()
        }
    }

    pub fn set_api_data(&mut self, data: BTreeMap<String, BTreeMap<String, String>>) {
        self.dependency_api_data = Some(data);
    }

    /// `WP_Plugin_Dependencies::initialize()`
    pub fn initialize<C: HookContext>(&mut self, ctx: &mut C) {
        if !self.initialized {
            self.read_dependencies_from_plugin_headers(ctx);
            self.get_dependency_api_data(false, "");
            self.initialized = true;
        }
    }

    /// `WP_Plugin_Dependencies::convert_to_slug( $plugin_file )`
    pub fn convert_to_slug(plugin_file: &str) -> String {
        if plugin_file == "hello.php" {
            return "hello-dolly".to_string();
        }
        if let Some((dir, _)) = plugin_file.rsplit_once('/') {
            dir.to_string()
        } else {
            plugin_file.replace(".php", "")
        }
    }

    /// `WP_Plugin_Dependencies::sanitize_dependency_slugs( $slugs )`
    pub fn sanitize_dependency_slugs<C: HookContext>(ctx: &mut C, slugs: &str) -> Vec<String> {
        let mut sanitized: BTreeSet<String> = BTreeSet::new();
        for raw in slugs.split(',') {
            let trimmed = raw.trim();
            let filtered = apply_filters(
                ctx,
                "wp_plugin_dependencies_slug",
                Value::String(trimmed.as_bytes().to_vec()),
                &[],
            );
            let slug = String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned();
            if Self::is_valid_wporg_slug(&slug) {
                sanitized.insert(slug);
            }
        }
        sanitized.into_iter().collect()
    }

    fn is_valid_wporg_slug(s: &str) -> bool {
        if s.is_empty() {
            return false;
        }
        s.split('-').all(|seg| {
            !seg.is_empty()
                && seg
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
    }

    /// `WP_Plugin_Dependencies::get_plugins()`
    pub fn get_plugins(&self) -> BTreeMap<String, PluginHeader> {
        self.plugins.clone().unwrap_or_default()
    }

    /// `WP_Plugin_Dependencies::read_dependencies_from_plugin_headers()`
    pub fn read_dependencies_from_plugin_headers<C: HookContext>(&mut self, ctx: &mut C) {
        let mut deps: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut all_slugs: Vec<String> = Vec::new();
        let mut dep_slugs: BTreeMap<String, String> = BTreeMap::new();

        let plugins = self.get_plugins();
        for (plugin, header) in &plugins {
            if header.requires_plugins.is_empty() {
                continue;
            }
            let sanitized = Self::sanitize_dependency_slugs(ctx, &header.requires_plugins);
            for s in &sanitized {
                if !all_slugs.contains(s) {
                    all_slugs.push(s.clone());
                }
            }
            deps.insert(plugin.clone(), sanitized);
            dep_slugs.insert(plugin.clone(), Self::convert_to_slug(plugin));
        }
        self.dependencies = Some(deps);
        self.dependency_slugs = Some(all_slugs);
        self.dependent_slugs = Some(dep_slugs);
    }

    /// `WP_Plugin_Dependencies::get_plugin_dirnames()`
    pub fn get_plugin_dirnames(&mut self) -> BTreeMap<String, String> {
        if let Some(ref map) = self.plugin_dirnames {
            return map.clone();
        }
        let mut map = BTreeMap::new();
        for plugin_file in self.get_plugins().keys() {
            map.insert(Self::convert_to_slug(plugin_file), plugin_file.clone());
        }
        self.plugin_dirnames = Some(map.clone());
        map
    }

    /// `WP_Plugin_Dependencies::get_dependency_filepaths()`
    pub fn get_dependency_filepaths(&mut self) -> BTreeMap<String, Option<String>> {
        if let Some(ref map) = self.dependency_filepaths {
            return map.clone();
        }
        let Some(ref slugs) = self.dependency_slugs.clone() else {
            return BTreeMap::new();
        };
        let dirnames = self.get_plugin_dirnames();
        let mut out = BTreeMap::new();
        for slug in slugs {
            out.insert(slug.clone(), dirnames.get(slug).cloned());
        }
        self.dependency_filepaths = Some(out.clone());
        out
    }

    /// `WP_Plugin_Dependencies::get_dependency_filepath( $slug )`
    pub fn get_dependency_filepath(&mut self, slug: &str) -> Option<String> {
        self.get_dependency_filepaths().get(slug).cloned().flatten()
    }

    /// `WP_Plugin_Dependencies::get_dependency_api_data()`
    pub fn get_dependency_api_data(
        &self,
        is_admin: bool,
        pagenow: &str,
    ) -> Option<BTreeMap<String, BTreeMap<String, String>>> {
        if !is_admin || (pagenow != "plugins.php" && pagenow != "plugin-install.php") {
            return None;
        }
        self.dependency_api_data.clone()
    }

    /// `WP_Plugin_Dependencies::get_dependency_data( $slug )`
    pub fn get_dependency_data(
        &self,
        slug: &str,
        is_admin: bool,
        pagenow: &str,
    ) -> Option<BTreeMap<String, String>> {
        self.get_dependency_api_data(is_admin, pagenow)
            .and_then(|m| m.get(slug).cloned())
    }

    /// `WP_Plugin_Dependencies::has_dependents( $plugin_file )`
    pub fn has_dependents(&self, plugin_file: &str) -> bool {
        let slug = Self::convert_to_slug(plugin_file);
        self.dependency_slugs
            .as_ref()
            .is_some_and(|v| v.contains(&slug))
    }

    /// `WP_Plugin_Dependencies::has_dependencies( $plugin_file )`
    pub fn has_dependencies(&self, plugin_file: &str) -> bool {
        self.dependencies
            .as_ref()
            .is_some_and(|m| m.contains_key(plugin_file))
    }

    /// `WP_Plugin_Dependencies::get_dependents( $slug )`
    pub fn get_dependents(&self, slug: &str) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(ref deps) = self.dependencies {
            for (dependent, reqs) in deps {
                if reqs.iter().any(|s| s == slug) {
                    out.push(dependent.clone());
                }
            }
        }
        out
    }

    /// `WP_Plugin_Dependencies::get_dependencies( $plugin_file )`
    pub fn get_dependencies(&self, plugin_file: &str) -> Vec<String> {
        self.dependencies
            .as_ref()
            .and_then(|m| m.get(plugin_file))
            .cloned()
            .unwrap_or_default()
    }

    /// `WP_Plugin_Dependencies::get_dependent_filepath( $slug )`
    pub fn get_dependent_filepath(&self, slug: &str) -> Option<String> {
        self.dependent_slugs.as_ref().and_then(|m| {
            m.iter()
                .find(|(_, s)| s.as_str() == slug)
                .map(|(fp, _)| fp.clone())
        })
    }

    /// `WP_Plugin_Dependencies::has_active_dependents( $plugin_file )`
    pub fn has_active_dependents(&self, plugin_file: &str) -> bool {
        let slug = Self::convert_to_slug(plugin_file);
        self.get_dependents(&slug)
            .iter()
            .any(|dep| self.active_plugins.contains(dep))
    }

    /// `WP_Plugin_Dependencies::has_unmet_dependencies( $plugin_file )`
    pub fn has_unmet_dependencies(&mut self, plugin_file: &str) -> bool {
        let deps = match self.dependencies.as_ref().and_then(|m| m.get(plugin_file)) {
            Some(d) => d.clone(),
            None => return false,
        };
        for dep in deps {
            match self.get_dependency_filepath(&dep) {
                None => return true,
                Some(fp) if !self.active_plugins.contains(&fp) => return true,
                Some(_) => {}
            }
        }
        false
    }

    /// `WP_Plugin_Dependencies::get_dependent_names( $plugin_file )`
    pub fn get_dependent_names(&self, plugin_file: &str) -> Vec<String> {
        let plugins = self.get_plugins();
        let slug = Self::convert_to_slug(plugin_file);
        let mut names: Vec<String> = self
            .get_dependents(&slug)
            .into_iter()
            .filter_map(|dep| plugins.get(&dep).map(|p| p.name.clone()))
            .collect();
        names.sort();
        names
    }

    /// `WP_Plugin_Dependencies::get_dependency_names( $plugin_file )`
    pub fn get_dependency_names(
        &mut self,
        plugin_file: &str,
        is_admin: bool,
        pagenow: &str,
    ) -> BTreeMap<String, String> {
        let api_data = self.get_dependency_api_data(is_admin, pagenow);
        let deps = self.get_dependencies(plugin_file);
        let plugins = self.get_plugins();
        let mut out = BTreeMap::new();
        for dep in deps {
            let name = if let Some(n) = api_data
                .as_ref()
                .and_then(|m| m.get(&dep))
                .and_then(|d| d.get("name"))
            {
                n.clone()
            } else if let Some(fp) = self.get_dependency_filepath(&dep) {
                plugins
                    .get(&fp)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| dep.clone())
            } else {
                dep.clone()
            };
            out.insert(dep, name);
        }
        out
    }

    /// `WP_Plugin_Dependencies::get_circular_dependencies()`
    pub fn get_circular_dependencies(&mut self) -> Vec<(String, String)> {
        if let Some(ref pairs) = self.circular_dependencies_pairs {
            return pairs.clone();
        }
        let Some(deps_map) = self.dependencies.clone() else {
            return Vec::new();
        };
        self.circular_dependencies_slugs = Some(Vec::new());
        let mut pairs = Vec::new();
        for (dependent, deps) in &deps_map {
            let dep_slug = Self::convert_to_slug(dependent);
            pairs.extend(self.check_for_circular_dependencies(vec![dep_slug], deps.clone()));
        }
        self.circular_dependencies_pairs = Some(pairs.clone());
        pairs
    }

    /// `WP_Plugin_Dependencies::check_for_circular_dependencies( $dependents, $dependencies )`
    pub fn check_for_circular_dependencies(
        &mut self,
        mut dependents: Vec<String>,
        mut dependencies: Vec<String>,
    ) -> Vec<(String, String)> {
        let mut pairs: Vec<(String, String)> = Vec::new();

        // Check for self-dependency.
        let self_hits: Vec<String> = dependents
            .iter()
            .filter(|d| dependencies.contains(*d))
            .cloned()
            .collect();
        for hit in self_hits {
            self.circular_dependencies_slugs
                .get_or_insert_with(Vec::new)
                .push(hit.clone());
            pairs.push((hit.clone(), hit.clone()));
            if let Some(pos) = dependencies.iter().position(|x| x == &hit) {
                dependencies.remove(pos);
            }
        }

        for dep in dependencies {
            let dep_file = self.get_dependent_filepath(&dep);
            if let Some(fp) = dep_file {
                let mut next_deps = self.get_dependencies(&fp);
                for dependent in &dependents {
                    if let Some(pos) = next_deps.iter().position(|x| x == dependent) {
                        let slugs = self
                            .circular_dependencies_slugs
                            .get_or_insert_with(Vec::new);
                        slugs.push(dependent.clone());
                        slugs.push(dep.clone());
                        pairs.push((dependent.clone(), dep.clone()));
                        next_deps.remove(pos);
                    }
                }
                dependents.push(dep);
                // Deduplicate next_deps preserving order.
                let mut uniq = Vec::new();
                for x in next_deps {
                    if !uniq.contains(&x) {
                        uniq.push(x);
                    }
                }
                pairs.extend(self.check_for_circular_dependencies(dependents.clone(), uniq));
            }
        }
        pairs
    }

    /// `WP_Plugin_Dependencies::has_circular_dependency( $plugin_file )`
    pub fn has_circular_dependency(&mut self, plugin_file: &str) -> bool {
        if self.circular_dependencies_slugs.is_none() {
            self.get_circular_dependencies();
        }
        let slug = Self::convert_to_slug(plugin_file);
        self.circular_dependencies_slugs
            .as_ref()
            .is_some_and(|v| v.contains(&slug))
    }

    /// `WP_Plugin_Dependencies::display_admin_notice_for_unmet_dependencies()`
    pub fn display_admin_notice_for_unmet_dependencies(
        &mut self,
        screen_base: &str,
        plugins_admin_url: &str,
    ) -> String {
        let fps = self.get_dependency_filepaths();
        if !fps.values().any(Option::is_none) {
            return String::new();
        }
        let mut msg = String::from("Some required plugins are missing or inactive.");
        if screen_base != "plugins" {
            msg.push_str(&format!(
                " <a href=\"{plugins_admin_url}\">Manage plugins</a>."
            ));
        }
        format!("<div class=\"notice notice-warning\"><p>{msg}</p></div>")
    }

    /// `WP_Plugin_Dependencies::display_admin_notice_for_circular_dependencies()`
    pub fn display_admin_notice_for_circular_dependencies(&mut self) -> String {
        let raw = self.get_circular_dependencies();
        if raw.len() <= 1 {
            return String::new();
        }
        let mut uniq: Vec<(String, String)> = Vec::new();
        for pair in raw {
            if !uniq.contains(&pair) {
                uniq.push(pair);
            }
        }
        let plugins = self.get_plugins();
        let dirnames = self.get_plugin_dirnames();
        let mut lines = String::new();
        for (a, b) in uniq {
            let na = dirnames
                .get(&a)
                .and_then(|fp| plugins.get(fp))
                .map(|p| p.name.as_str())
                .unwrap_or("");
            let nb = dirnames
                .get(&b)
                .and_then(|fp| plugins.get(fp))
                .map(|p| p.name.as_str())
                .unwrap_or("");
            lines.push_str(&format!(
                "<li><strong>{na}</strong> requires <strong>{nb}</strong></li>"
            ));
        }
        format!(
            "<div class=\"notice notice-warning\"><p>These plugins cannot be activated because their requirements are invalid.</p><ul>{lines}</ul><p>Please contact the plugin authors for more information.</p></div>"
        )
    }

    /// `WP_Plugin_Dependencies::check_plugin_dependencies_during_ajax()`
    pub fn check_plugin_dependencies_during_ajax<C: HookContext>(
        &mut self,
        ctx: &mut C,
        slug: &str,
    ) -> AjaxDependencyCheck {
        if slug.is_empty() {
            return AjaxDependencyCheck {
                success: false,
                slug: String::new(),
                plugin_name: String::new(),
                error_code: Some("no_plugin_specified".into()),
                error_message: Some("No plugin specified.".into()),
                message: None,
            };
        }
        let dirnames = self.get_plugin_dirnames();
        let Some(plugin_file) = dirnames.get(slug).cloned() else {
            return AjaxDependencyCheck {
                success: false,
                slug: slug.to_string(),
                plugin_name: String::new(),
                error_code: Some("plugin_not_installed".into()),
                error_message: Some("The plugin is not installed.".into()),
                message: None,
            };
        };
        let plugin_name = self
            .get_plugins()
            .get(&plugin_file)
            .map(|p| p.name.clone())
            .unwrap_or_default();

        self.initialize(ctx);
        let deps = self.get_dependencies(&plugin_file);
        if deps.is_empty() {
            return AjaxDependencyCheck {
                success: true,
                slug: slug.to_string(),
                plugin_name,
                error_code: None,
                error_message: None,
                message: Some("The plugin has no required plugins.".into()),
            };
        }

        let mut inactive = Vec::new();
        for dep in &deps {
            let fp = dirnames.get(dep);
            if fp.is_none_or(|f| !self.active_plugins.contains(f)) {
                inactive.push(dep.clone());
            }
        }
        if !inactive.is_empty() {
            return AjaxDependencyCheck {
                success: false,
                slug: slug.to_string(),
                plugin_name,
                error_code: Some("inactive_dependencies".into()),
                error_message: Some(format!(
                    "The following plugins must be activated first: {}.",
                    inactive.join(", ")
                )),
                message: None,
            };
        }

        AjaxDependencyCheck {
            success: true,
            slug: slug.to_string(),
            plugin_name,
            error_code: None,
            error_message: None,
            message: Some("All required plugins are installed and activated.".into()),
        }
    }
}
