//! `WP_Rewrite` registration state touched by post type registration:
//! `init`'s `front`/`root`, `add_rewrite_tag`, `remove_rewrite_tag`,
//! `add_permastruct`, `remove_permastruct` and `add_rule` (index.php rules),
//! plus the `WP::add_query_var` / `WP::remove_query_var` list. All of it is
//! explicit state, so the registration functions can be compared with the
//! pinned PHP on a fresh `WP_Rewrite`.

use wprs_php::{Key, PhpArray, Value};

fn text(s: &str) -> Vec<u8> {
    s.as_bytes().to_vec()
}

/// A PHP list that remembers its next free integer key, so a removal leaves a
/// gap and a later `[] =` does not reuse it.
#[derive(Clone, Debug, Default)]
pub struct Seq {
    pub next: i64,
    pub items: Vec<(i64, Vec<u8>)>,
}

impl Seq {
    pub fn from_list(list: &[&str]) -> Self {
        Self {
            next: list.len() as i64,
            items: list
                .iter()
                .enumerate()
                .map(|(i, s)| (i as i64, text(s)))
                .collect(),
        }
    }

    pub fn push(&mut self, value: Vec<u8>) {
        self.items.push((self.next, value));
        self.next += 1;
    }

    pub fn contains(&self, value: &[u8]) -> bool {
        self.items.iter().any(|(_, v)| v == value)
    }

    /// `array_diff( $list, array( $value ) )`: keys are kept.
    pub fn without(&mut self, value: &[u8]) {
        self.items.retain(|(_, v)| v != value);
    }

    pub fn to_array(&self) -> PhpArray {
        let mut out = PhpArray::new();
        for (key, value) in &self.items {
            out.insert(Key::Int(*key), Value::String(value.clone()));
        }
        out
    }
}

/// Result of `WP_Rewrite::page_uri_index()`: `(page_uris, page_attachment_uris)`.
pub type PageUriIndexResult = (Vec<(Vec<u8>, i64)>, Vec<(Vec<u8>, i64)>);

/// One rewrite tag: key, `%tag%`, regex and query replacement.
pub type TagRow = (i64, Vec<u8>, Vec<u8>, Vec<u8>);

/// `$rewritecode`, `$rewritereplace` and `$queryreplace`, which share keys.
#[derive(Clone, Debug)]
pub struct RewriteTags {
    pub next: i64,
    pub rows: Vec<TagRow>,
}

impl Default for RewriteTags {
    fn default() -> Self {
        let rows: Vec<TagRow> = [
            ("%year%", "([0-9]{4})", "year="),
            ("%monthnum%", "([0-9]{1,2})", "monthnum="),
            ("%day%", "([0-9]{1,2})", "day="),
            ("%hour%", "([0-9]{1,2})", "hour="),
            ("%minute%", "([0-9]{1,2})", "minute="),
            ("%second%", "([0-9]{1,2})", "second="),
            ("%postname%", "([^/]+)", "name="),
            ("%post_id%", "([0-9]+)", "p="),
            ("%author%", "([^/]+)", "author_name="),
            ("%pagename%", "([^/]+?)", "pagename="),
            ("%search%", "(.+)", "s="),
        ]
        .iter()
        .enumerate()
        .map(|(i, (a, b, c))| (i as i64, text(a), text(b), text(c)))
        .collect();
        Self {
            next: rows.len() as i64,
            rows,
        }
    }
}

impl RewriteTags {
    /// `WP_Rewrite::add_rewrite_tag( $tag, $regex, $query )`.
    pub fn add(&mut self, tag: &[u8], regex: &[u8], query: &[u8]) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.1 == tag) {
            row.2 = regex.to_vec();
            row.3 = query.to_vec();
        } else {
            self.rows
                .push((self.next, tag.to_vec(), regex.to_vec(), query.to_vec()));
            self.next += 1;
        }
    }

    /// `WP_Rewrite::remove_rewrite_tag( $tag )`.
    pub fn remove(&mut self, tag: &[u8]) {
        self.rows.retain(|row| row.1 != tag);
    }

    /// The three arrays as PHP holds them.
    pub fn to_arrays(&self) -> (PhpArray, PhpArray, PhpArray) {
        let mut code = PhpArray::new();
        let mut replace = PhpArray::new();
        let mut query = PhpArray::new();
        for (key, c, r, q) in &self.rows {
            code.insert(Key::Int(*key), Value::String(c.clone()));
            replace.insert(Key::Int(*key), Value::String(r.clone()));
            query.insert(Key::Int(*key), Value::String(q.clone()));
        }
        (code, replace, query)
    }
}

#[derive(Clone, Debug)]
pub struct RewriteState {
    pub permalink_structure: Vec<u8>,
    pub front: Vec<u8>,
    pub root: Vec<u8>,
    pub index: Vec<u8>,
    pub pagination_base: Vec<u8>,
    pub feeds: Vec<Vec<u8>>,
    pub tags: RewriteTags,
    /// `$extra_permastructs`: name => args (with `struct`).
    pub extra_permastructs: PhpArray,
    pub extra_rules: PhpArray,
    pub extra_rules_top: PhpArray,
    /// `$non_wp_rules`: external rules, regex => query.
    pub non_wp_rules: PhpArray,
    /// `$endpoints`: `[ places, name, query_var ]` rows.
    pub endpoints: Vec<[Value; 3]>,
    pub use_trailing_slashes: bool,
    pub use_verbose_page_rules: bool,
    pub rules: Value,
    pub matches: Vec<u8>,
}

/// Minimal page / attachment row used by `WP_Rewrite::page_uri_index()`.
#[derive(Debug, Clone)]
pub struct PageUriRow {
    pub id: i64,
    pub post_name: Vec<u8>,
    pub post_parent: i64,
    pub post_type: String,
    pub post_status: String,
}

/// Options backing `WP_Rewrite` setters and `refresh_rewrite_rules()`.
#[derive(Debug, Clone, Default)]
pub struct RewriteOptions {
    pub permalink_structure: Vec<u8>,
    pub category_base: Vec<u8>,
    pub tag_base: Vec<u8>,
    pub rewrite_rules: Option<Value>,
}

impl RewriteState {
    /// `WP_Rewrite::__construct()` — calls `init()` with the `permalink_structure` option.
    pub fn new(permalink_structure: &[u8]) -> Self {
        let mut state = Self {
            permalink_structure: Vec::new(),
            front: Vec::new(),
            root: Vec::new(),
            index: text("index.php"),
            pagination_base: text("page"),
            feeds: ["feed", "rdf", "rss", "rss2", "atom"]
                .iter()
                .map(|s| text(s))
                .collect(),
            tags: RewriteTags::default(),
            extra_permastructs: PhpArray::new(),
            extra_rules: PhpArray::new(),
            extra_rules_top: PhpArray::new(),
            non_wp_rules: PhpArray::new(),
            endpoints: Vec::new(),
            use_trailing_slashes: false,
            use_verbose_page_rules: false,
            rules: Value::Null,
            matches: Vec::new(),
        };
        state.init(permalink_structure);
        state
    }

    /// `WP_Rewrite::init()`: derives `front`, `root`, `use_trailing_slashes`
    /// and `use_verbose_page_rules`.
    pub fn init(&mut self, permalink_structure: &[u8]) {
        self.extra_rules = PhpArray::new();
        self.non_wp_rules = PhpArray::new();
        self.endpoints = Vec::new();
        self.permalink_structure = permalink_structure.to_vec();
        // substr( $structure, 0, strpos( $structure, '%' ) ): strpos false is 0.
        self.front = match permalink_structure.iter().position(|b| *b == b'%') {
            Some(at) => permalink_structure[..at].to_vec(),
            None => Vec::new(),
        };
        self.root = Vec::new();
        if self.using_index_permalinks() {
            self.root = self.index.clone();
            self.root.push(b'/');
        }
        self.use_trailing_slashes = self.permalink_structure.ends_with(b"/");
        self.use_verbose_page_rules = wprs_php::pcre::preg_match(
            b"/^[^%]*%(?:postname|category|tag|author)%/",
            &self.permalink_structure,
        )
        .ok()
        .flatten()
        .is_some();
    }

    /// `WP_Rewrite::using_index_permalinks()`.
    pub fn using_index_permalinks(&self) -> bool {
        if self.permalink_structure.is_empty() || self.permalink_structure == b"0" {
            return false;
        }
        let stripped: &[u8] = {
            let mut s = self.permalink_structure.as_slice();
            while let [b'/', rest @ ..] = s {
                s = rest;
            }
            s
        };
        stripped.starts_with(&self.index)
    }

    /// `WP_Rewrite::add_permastruct( $name, $struct, $args )` for an array `$args`.
    pub fn add_permastruct(&mut self, name: &[u8], structure: &[u8], args: &PhpArray) {
        let defaults: [(&str, Value); 7] = [
            ("with_front", Value::Bool(true)),
            ("ep_mask", Value::Int(0)),
            ("paged", Value::Bool(true)),
            ("feed", Value::Bool(true)),
            ("forcomments", Value::Bool(false)),
            ("walk_dirs", Value::Bool(true)),
            ("endpoints", Value::Bool(true)),
        ];
        let mut merged = PhpArray::new();
        for (key, default) in defaults {
            let value = args.get_bytes(key.as_bytes()).cloned().unwrap_or(default);
            merged.insert(Key::from_bytes(text(key)), value);
        }
        let mut full = if merged.get_bytes(b"with_front").is_some_and(Value::to_bool) {
            self.front.clone()
        } else {
            self.root.clone()
        };
        full.extend_from_slice(structure);
        merged.insert(Key::from_bytes(text("struct")), Value::String(full));
        self.extra_permastructs
            .insert(Key::from_bytes(name.to_vec()), Value::Array(merged));
    }

    /// `WP_Rewrite::remove_permastruct( $name )`.
    pub fn remove_permastruct(&mut self, name: &[u8]) {
        self.extra_permastructs
            .remove(&Key::from_bytes(name.to_vec()));
    }

    /// `WP_Rewrite::add_rule( $regex, $query, $after )`.
    pub fn add_rule<C: wprs_hooks::HookContext>(
        &mut self,
        ctx: &mut C,
        regex: &[u8],
        query: &Value,
        after: &Value,
    ) {
        let (query, external) = if let Value::Array(args) = query {
            let pairs: Vec<(Vec<u8>, Value)> = args
                .iter()
                .map(|(k, v)| {
                    let name = match k {
                        Key::Int(i) => i.to_string().into_bytes(),
                        Key::String(b) => b.clone(),
                    };
                    (name, v.clone())
                })
                .collect();
            let built = wprs_formatting::query_arg::add_query_arg(ctx, &pairs, b"index.php")
                .unwrap_or_default();
            (built, false)
        } else {
            let text = query.to_string_bytes();
            let index = text.iter().position(|b| *b == b'?').unwrap_or(text.len());
            let external = text[..index] != self.index[..];
            (text, external)
        };
        if external {
            self.add_external_rule(regex, &query);
        } else if matches!(after, Value::String(a) if a == b"bottom") {
            self.extra_rules
                .insert(Key::from_bytes(regex.to_vec()), Value::String(query));
        } else {
            self.extra_rules_top
                .insert(Key::from_bytes(regex.to_vec()), Value::String(query));
        }
    }

    /// `WP_Rewrite::add_external_rule( $regex, $query )`.
    pub fn add_external_rule(&mut self, regex: &[u8], query: &[u8]) {
        self.non_wp_rules.insert(
            Key::from_bytes(regex.to_vec()),
            Value::String(query.to_vec()),
        );
    }

    /// `WP_Rewrite::using_permalinks()`.
    pub fn using_permalinks(&self) -> bool {
        !self.permalink_structure.is_empty() && self.permalink_structure != b"0"
    }

    /// `WP_Rewrite::mod_rewrite_rules()` for `use_verbose_rules` false (core
    /// never sets it), given `home_url()`: the `.htaccess` rules text.
    pub fn mod_rewrite_rules<C: wprs_hooks::HookContext>(
        &self,
        ctx: &mut C,
        home_url: &[u8],
    ) -> Vec<u8> {
        if !self.using_permalinks() {
            return Vec::new();
        }
        // parse_url( home_url() )['path'], trailingslashit()ed, else '/'.
        let home_root = match url_path(home_url) {
            Some(path) => wprs_formatting::strings::trailingslashit(path),
            None => b"/".to_vec(),
        };
        let mut rules: Vec<u8> = b"<IfModule mod_rewrite.c>\nRewriteEngine On\n".to_vec();
        rules.extend_from_slice(b"RewriteRule .* - [E=HTTP_AUTHORIZATION:%{HTTP:Authorization}]\n");
        rules.extend_from_slice(b"RewriteBase ");
        rules.extend_from_slice(&home_root);
        rules.extend_from_slice(b"\n");
        rules.extend_from_slice(b"RewriteRule ^index\\.php$ - [L]\n");
        for (match_, query) in self.non_wp_rules.iter() {
            let key = match match_ {
                Key::Int(i) => i.to_string().into_bytes(),
                Key::String(b) => b.clone(),
            };
            let key = replace_bytes(&key, b".+?", b".+");
            rules.extend_from_slice(b"RewriteRule ^");
            rules.extend_from_slice(&key);
            rules.push(b' ');
            rules.extend_from_slice(&home_root);
            rules.extend_from_slice(&query.to_string_bytes());
            rules.extend_from_slice(b" [QSA,L]\n");
        }
        rules.extend_from_slice(
            b"RewriteCond %{REQUEST_FILENAME} !-f\nRewriteCond %{REQUEST_FILENAME} !-d\nRewriteRule . ",
        );
        rules.extend_from_slice(&home_root);
        rules.extend_from_slice(&self.index);
        rules.extend_from_slice(b" [L]\n</IfModule>\n");
        let filtered =
            wprs_hooks::apply_filters(ctx, "mod_rewrite_rules", Value::String(rules), &[]);
        wprs_hooks::apply_filters_deprecated(
            ctx,
            "rewrite_rules",
            &[filtered],
            b"1.5.0",
            b"mod_rewrite_rules",
            b"",
            false,
        )
        .to_string_bytes()
    }

    /// `WP_Rewrite::iis7_url_rewrite_rules( $add_parent_tags = false )`.
    /// Fires the `iis7_url_rewrite_rules` filter.
    pub fn iis7_url_rewrite_rules<C: wprs_hooks::HookContext>(
        &self,
        ctx: &mut C,
        home_url: &[u8],
        add_parent_tags: bool,
    ) -> Vec<u8> {
        if !self.using_permalinks() {
            return Vec::new();
        }
        let mut rules = Vec::new();
        if add_parent_tags {
            rules.extend_from_slice(
                b"<configuration>\n\t<system.webServer>\n\t\t<rewrite>\n\t\t\t<rules>",
            );
        }
        let esc_home = esc_attr_simple(ctx, home_url);
        rules.extend_from_slice(b"\n\t\t\t<rule name=\"WordPress: ");
        rules.extend_from_slice(&esc_home);
        rules.extend_from_slice(
            b"\" patternSyntax=\"Wildcard\">\n\t\t\t\t<match url=\"*\" />\n\t\t\t\t\t<conditions>\n\t\t\t\t\t\t<add input=\"{REQUEST_FILENAME}\" matchType=\"IsFile\" negate=\"true\" />\n\t\t\t\t\t\t<add input=\"{REQUEST_FILENAME}\" matchType=\"IsDirectory\" negate=\"true\" />\n\t\t\t\t\t</conditions>\n\t\t\t\t<action type=\"Rewrite\" url=\"index.php\" />\n\t\t\t</rule>",
        );
        if add_parent_tags {
            rules.extend_from_slice(
                b"\n\t\t\t</rules>\n\t\t</rewrite>\n\t</system.webServer>\n</configuration>",
            );
        }
        wprs_hooks::apply_filters(ctx, "iis7_url_rewrite_rules", Value::String(rules), &[])
            .to_string_bytes()
    }

    /// `WP_Rewrite::set_permalink_structure( $permalink_structure )`.
    /// Fires `permalink_structure_changed` when changed.
    pub fn set_permalink_structure<C: wprs_hooks::HookContext>(
        &mut self,
        ctx: &mut C,
        opts: &mut RewriteOptions,
        permalink_structure: &[u8],
    ) {
        if self.permalink_structure != permalink_structure {
            let old = self.permalink_structure.clone();
            // update_option( 'permalink_structure', ... ) runs sanitize_option,
            // which reverts a non-empty value with no `%tag%` back to the old value.
            if permalink_structure.is_empty() || permalink_structure.contains(&b'%') {
                opts.permalink_structure = permalink_structure.to_vec();
            }
            self.init(&opts.permalink_structure);
            wprs_hooks::do_action(
                ctx,
                "permalink_structure_changed",
                &[
                    Value::String(old),
                    Value::String(permalink_structure.to_vec()),
                ],
            );
        }
    }

    /// `WP_Rewrite::set_category_base( $category_base )`.
    pub fn set_category_base(&mut self, opts: &mut RewriteOptions, category_base: &[u8]) {
        if opts.category_base != category_base {
            opts.category_base = category_base.to_vec();
            let ps = opts.permalink_structure.clone();
            self.init(&ps);
        }
    }

    /// `WP_Rewrite::set_tag_base( $tag_base )`.
    pub fn set_tag_base(&mut self, opts: &mut RewriteOptions, tag_base: &[u8]) {
        if opts.tag_base != tag_base {
            opts.tag_base = tag_base.to_vec();
            let ps = opts.permalink_structure.clone();
            self.init(&ps);
        }
    }

    /// `WP_Rewrite::refresh_rewrite_rules()` + `flush_rules( $hard )` hook behavior.
    ///
    /// Resets `rules` and `matches`, runs per-permastruct `{$name}_rewrite_rules`
    /// filters, and either defers `flush_rules` to `wp_loaded` or writes
    /// `options.rewrite_rules`. Returns whether a hard flush was allowed by
    /// `flush_rewrite_rules_hard`.
    pub fn refresh_rewrite_rules<C: wprs_hooks::HookContext>(
        &mut self,
        ctx: &mut C,
        opts: &mut RewriteOptions,
        computed_rules: PhpArray,
        permastruct_names: &[String],
        hard: bool,
    ) -> bool {
        self.rules = Value::String(Vec::new());
        self.matches = b"matches".to_vec();

        let mut final_rules = computed_rules;
        for name in permastruct_names {
            let filtered = wprs_hooks::apply_filters(
                ctx,
                &format!("{name}_rewrite_rules"),
                Value::Array(final_rules.clone()),
                &[],
            );
            if let Value::Array(a) = filtered {
                final_rules = a;
            }
        }
        self.rules = if self.using_permalinks() {
            Value::Array(final_rules)
        } else {
            Value::Array(PhpArray::new())
        };

        if ctx.hooks().did_action("wp_loaded") == 0 {
            ctx.hooks().add(
                "wp_loaded",
                "WP_Rewrite::flush_rules",
                10,
                wprs_hooks::Callback {
                    function: std::sync::Arc::new(|_, _| Value::Null),
                    accepted_args: 1,
                },
            );
            return false;
        }
        opts.rewrite_rules = Some(self.rules.clone());

        if !hard {
            return false;
        }
        wprs_hooks::apply_filters(ctx, "flush_rewrite_rules_hard", Value::Bool(true), &[]).to_bool()
    }

    /// `WP_Rewrite::page_uri_index()` over the site's page & attachment rows.
    /// Returns `(page_uris, page_attachment_uris)` in exact WordPress order.
    pub fn page_uri_index(rows: &[PageUriRow]) -> PageUriIndexResult {
        // 1. Filter pages where post_type == 'page' && post_status != 'auto-draft'.
        let pages: Vec<&PageUriRow> = rows
            .iter()
            .filter(|r| r.post_type == "page" && r.post_status != "auto-draft")
            .collect();
        if pages.is_empty() {
            return (Vec::new(), Vec::new());
        }

        // 2. Build get_page_hierarchy( $pages ) using the exact recursive traversal.
        let mut hierarchy: Vec<(i64, Vec<u8>)> = Vec::new();
        let mut children: std::collections::BTreeMap<i64, Vec<&PageUriRow>> =
            std::collections::BTreeMap::new();
        for p in &pages {
            children.entry(p.post_parent).or_default().push(*p);
        }
        let page_ids: std::collections::BTreeSet<i64> = pages.iter().map(|p| p.id).collect();
        let mut roots: Vec<&PageUriRow> = Vec::new();
        for p in &pages {
            if p.post_parent == 0 || !page_ids.contains(&p.post_parent) {
                roots.push(*p);
            }
        }
        fn traverse(
            node: &PageUriRow,
            children: &std::collections::BTreeMap<i64, Vec<&PageUriRow>>,
            out: &mut Vec<(i64, Vec<u8>)>,
        ) {
            out.push((node.id, node.post_name.clone()));
            if let Some(kids) = children.get(&node.id) {
                for k in kids {
                    traverse(k, children, out);
                }
            }
        }
        for r in roots {
            traverse(r, &children, &mut hierarchy);
        }

        // 3. Reverse so children precede parents.
        hierarchy.reverse();

        let by_id: std::collections::BTreeMap<i64, &PageUriRow> =
            rows.iter().map(|r| (r.id, r)).collect();

        let compute_uri = |start_id: i64| -> Vec<u8> {
            let Some(post) = by_id.get(&start_id) else {
                return Vec::new();
            };
            let mut uri = post.post_name.clone();
            let mut cur_parent = post.post_parent;
            let mut seen = std::collections::BTreeSet::new();
            seen.insert(start_id);
            while cur_parent != 0 && seen.insert(cur_parent) {
                let Some(parent) = by_id.get(&cur_parent) else {
                    break;
                };
                if !parent.post_name.is_empty() {
                    let mut next = parent.post_name.clone();
                    next.push(b'/');
                    next.extend_from_slice(&uri);
                    uri = next;
                }
                cur_parent = parent.post_parent;
            }
            uri
        };

        let mut page_uris: Vec<(Vec<u8>, i64)> = Vec::new();
        let mut attach_uris: Vec<(Vec<u8>, i64)> = Vec::new();
        for (id, _) in hierarchy {
            let uri = compute_uri(id);
            for att in rows
                .iter()
                .filter(|r| r.post_type == "attachment" && r.post_parent == id)
            {
                let auri = compute_uri(att.id);
                if let Some(slot) = attach_uris.iter_mut().find(|(k, _)| k == &auri) {
                    slot.1 = att.id;
                } else {
                    attach_uris.push((auri, att.id));
                }
            }
            if let Some(slot) = page_uris.iter_mut().find(|(k, _)| k == &uri) {
                slot.1 = id;
            } else {
                page_uris.push((uri, id));
            }
        }

        (page_uris, attach_uris)
    }
}

fn esc_attr_simple<C: wprs_hooks::HookContext>(ctx: &mut C, input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    for &b in input {
        match b {
            b'&' => out.extend_from_slice(b"&amp;"),
            b'"' => out.extend_from_slice(b"&quot;"),
            b'\'' => out.extend_from_slice(b"&#039;"),
            b'<' => out.extend_from_slice(b"&lt;"),
            b'>' => out.extend_from_slice(b"&gt;"),
            _ => out.push(b),
        }
    }
    wprs_hooks::apply_filters(
        ctx,
        "attribute_escape",
        Value::String(out),
        &[Value::String(input.to_vec())],
    )
    .to_string_bytes()
}

fn replace_bytes(subject: &[u8], search: &[u8], replace: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(subject.len());
    let mut at = 0;
    while at < subject.len() {
        if subject[at..].starts_with(search) {
            out.extend_from_slice(replace);
            at += search.len();
        } else {
            out.push(subject[at]);
            at += 1;
        }
    }
    out
}

/// The `path` of `parse_url( $url )` for `scheme://authority/path?query#fragment`.
fn url_path(url: &[u8]) -> Option<&[u8]> {
    let after_scheme = url
        .windows(3)
        .position(|w| w == b"://")
        .map_or(url, |at| &url[at + 3..]);
    let start = after_scheme.iter().position(|b| *b == b'/')?;
    let rest = &after_scheme[start..];
    let end = rest
        .iter()
        .position(|b| *b == b'?' || *b == b'#')
        .unwrap_or(rest.len());
    Some(&rest[..end])
}
