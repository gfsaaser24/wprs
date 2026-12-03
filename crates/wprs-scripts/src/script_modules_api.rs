//! Port of all 8 functions in `wp-includes/script-modules.php`.

use std::collections::BTreeMap;

/// Registered script module entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptModuleRecord {
    pub id: String,
    pub src: String,
    pub deps: Vec<String>,
    pub version: Option<String>,
    pub in_footer: bool,
    pub fetchpriority: String,
    pub textdomain: Option<(String, String)>,
}

/// Registry backing `wp_script_modules()` and its 7 wrapper functions.
#[derive(Debug, Clone, Default)]
pub struct ScriptModulesApi {
    registered: BTreeMap<String, ScriptModuleRecord>,
    enqueued: Vec<String>,
}

impl ScriptModulesApi {
    /// `script-modules.php::wp_script_modules()`
    pub fn wp_script_modules() -> Self {
        Self::default()
    }

    /// `script-modules.php::wp_register_script_module( $id, $src, $deps, $version, $args )`
    pub fn wp_register_script_module(
        &mut self,
        id: &str,
        src: &str,
        deps: &[&str],
        version: Option<&str>,
        in_footer: bool,
        fetchpriority: &str,
    ) {
        if self.registered.contains_key(id) {
            return;
        }
        self.registered.insert(
            id.to_string(),
            ScriptModuleRecord {
                id: id.to_string(),
                src: src.to_string(),
                deps: deps.iter().map(|s| (*s).to_string()).collect(),
                version: version.map(str::to_string),
                in_footer,
                fetchpriority: if fetchpriority.is_empty() {
                    "auto".to_string()
                } else {
                    fetchpriority.to_string()
                },
                textdomain: None,
            },
        );
    }

    /// `script-modules.php::wp_enqueue_script_module( $id, $src, $deps, $version, $args )`
    pub fn wp_enqueue_script_module(
        &mut self,
        id: &str,
        src: &str,
        deps: &[&str],
        version: Option<&str>,
        in_footer: bool,
        fetchpriority: &str,
    ) {
        if !src.is_empty() && !self.registered.contains_key(id) {
            self.wp_register_script_module(id, src, deps, version, in_footer, fetchpriority);
        }
        if !self.enqueued.iter().any(|e| e == id) {
            self.enqueued.push(id.to_string());
        }
    }

    /// `script-modules.php::wp_dequeue_script_module( $id )`
    pub fn wp_dequeue_script_module(&mut self, id: &str) {
        self.enqueued.retain(|e| e != id);
    }

    /// `script-modules.php::wp_deregister_script_module( $id )`
    pub fn wp_deregister_script_module(&mut self, id: &str) {
        self.registered.remove(id);
        self.enqueued.retain(|e| e != id);
    }

    /// `script-modules.php::wp_set_script_module_translations( $id, $domain = 'default', $path = '' )`
    pub fn wp_set_script_module_translations(
        &mut self,
        id: &str,
        domain: &str,
        path: &str,
    ) -> bool {
        let Some(rec) = self.registered.get_mut(id) else {
            return false;
        };
        rec.textdomain = Some((domain.to_string(), path.to_string()));
        true
    }

    /// `script-modules.php::wp_default_script_modules()`
    pub fn wp_default_script_modules(
        &mut self,
        asset_files: &[(&str, &str)],
        includes_url_base: &str,
        suffix: &str,
    ) {
        let base = includes_url_base.trim_end_matches('/');
        for &(file_name, version) in asset_files {
            let trimmed = file_name
                .strip_suffix(".min.js")
                .or_else(|| file_name.strip_suffix(".js"))
                .unwrap_or(file_name);
            let trimmed = trimmed.strip_suffix("/index").unwrap_or(trimmed);
            let module_id = format!("@wordpress/{trimmed}");

            let low_footer = module_id.starts_with("@wordpress/interactivity")
                || module_id.starts_with("@wordpress/block-library")
                || module_id == "@wordpress/a11y";
            let (in_footer, fetchpriority) = if low_footer {
                (true, "low")
            } else {
                (false, "auto")
            };

            let resolved_file =
                if file_name.starts_with("vips/") || file_name == "video-conversion/worker.js" {
                    file_name.replace(".js", ".min.js")
                } else if !suffix.is_empty() {
                    file_name.replace(".js", &format!("{suffix}.js"))
                } else {
                    file_name.to_string()
                };
            let path = format!("{base}/js/dist/script-modules/{resolved_file}");
            self.wp_register_script_module(
                &module_id,
                &path,
                &[],
                Some(version),
                in_footer,
                fetchpriority,
            );
        }
    }

    /// `script-modules.php::wp_enqueue_block_editor_script_modules()`
    pub fn wp_enqueue_block_editor_script_modules(&mut self) {
        self.wp_enqueue_script_module(
            "@wordpress/latex-to-mathml/loader",
            "",
            &[],
            None,
            false,
            "",
        );
    }

    pub fn is_registered(&self, id: &str) -> bool {
        self.registered.contains_key(id)
    }

    pub fn is_enqueued(&self, id: &str) -> bool {
        self.enqueued.iter().any(|e| e == id)
    }

    pub fn get(&self, id: &str) -> Option<&ScriptModuleRecord> {
        self.registered.get(id)
    }
}
