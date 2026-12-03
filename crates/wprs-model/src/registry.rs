//! Core registrations from wp-includes/post.php::create_initial_post_types,
//! taxonomy.php::create_initial_taxonomies and the core post statuses, as
//! resolved by register_post_type/register_taxonomy/register_post_status for a
//! plain-permalink single site. Only the properties the query and request
//! layers read are kept; labels, capabilities and REST settings are not.
//! `query:registry` compares these tables with the PHP runtime registry.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PostType {
    pub name: &'static str,
    pub public: bool,
    pub publicly_queryable: bool,
    pub exclude_from_search: bool,
    pub hierarchical: bool,
    /// `query_var`; None is `false`.
    pub query_var: Option<&'static str>,
    pub has_archive: bool,
    pub builtin: bool,
}

const fn hidden(name: &'static str, query_var: Option<&'static str>) -> PostType {
    PostType {
        name,
        public: false,
        publicly_queryable: false,
        exclude_from_search: true,
        hierarchical: false,
        query_var,
        has_archive: false,
        builtin: true,
    }
}

pub const POST_TYPES: &[PostType] = &[
    PostType {
        name: "post",
        public: true,
        publicly_queryable: true,
        exclude_from_search: false,
        hierarchical: false,
        query_var: None,
        has_archive: false,
        builtin: true,
    },
    PostType {
        name: "page",
        public: true,
        publicly_queryable: false,
        exclude_from_search: false,
        hierarchical: true,
        query_var: None,
        has_archive: false,
        builtin: true,
    },
    PostType {
        name: "attachment",
        public: true,
        publicly_queryable: true,
        exclude_from_search: false,
        hierarchical: false,
        query_var: None,
        has_archive: false,
        builtin: true,
    },
    hidden("revision", None),
    hidden("nav_menu_item", None),
    hidden("custom_css", None),
    hidden("customize_changeset", None),
    hidden("oembed_cache", None),
    hidden("user_request", None),
    hidden("wp_block", Some("wp_block")),
    hidden("wp_template", Some("wp_template")),
    hidden("wp_template_part", Some("wp_template_part")),
    hidden("wp_global_styles", Some("wp_global_styles")),
    hidden("wp_navigation", Some("wp_navigation")),
    hidden("wp_font_family", None),
    hidden("wp_font_face", None),
];

pub fn post_type(name: &[u8]) -> Option<&'static PostType> {
    POST_TYPES.iter().find(|t| t.name.as_bytes() == name)
}

/// post.php::is_post_type_viewable.
pub fn is_post_type_viewable(t: &PostType) -> bool {
    if t.builtin {
        t.public
    } else {
        t.publicly_queryable
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Taxonomy {
    pub name: &'static str,
    pub public: bool,
    pub publicly_queryable: bool,
    pub hierarchical: bool,
    pub query_var: Option<&'static str>,
    /// `rewrite['hierarchical']`; rewrite is false without permalinks except
    /// for the category/post_tag/post_format arrays core always keeps.
    pub rewrite_hierarchical: bool,
    pub object_type: &'static [&'static str],
}

pub const TAXONOMIES: &[Taxonomy] = &[
    Taxonomy {
        name: "category",
        public: true,
        publicly_queryable: true,
        hierarchical: true,
        query_var: Some("category_name"),
        rewrite_hierarchical: true,
        object_type: &["post"],
    },
    Taxonomy {
        name: "post_tag",
        public: true,
        publicly_queryable: true,
        hierarchical: false,
        query_var: Some("tag"),
        rewrite_hierarchical: false,
        object_type: &["post"],
    },
    Taxonomy {
        name: "nav_menu",
        public: false,
        publicly_queryable: false,
        hierarchical: false,
        query_var: None,
        rewrite_hierarchical: false,
        object_type: &["nav_menu_item"],
    },
    Taxonomy {
        name: "link_category",
        public: false,
        publicly_queryable: false,
        hierarchical: false,
        query_var: None,
        rewrite_hierarchical: false,
        object_type: &["link"],
    },
    Taxonomy {
        name: "post_format",
        public: true,
        publicly_queryable: true,
        hierarchical: false,
        query_var: Some("post_format"),
        rewrite_hierarchical: false,
        object_type: &["post"],
    },
    Taxonomy {
        name: "wp_theme",
        public: false,
        publicly_queryable: false,
        hierarchical: false,
        query_var: None,
        rewrite_hierarchical: false,
        object_type: &["wp_template", "wp_template_part", "wp_global_styles"],
    },
    Taxonomy {
        name: "wp_template_part_area",
        public: false,
        publicly_queryable: false,
        hierarchical: false,
        query_var: None,
        rewrite_hierarchical: false,
        object_type: &["wp_template_part"],
    },
    Taxonomy {
        name: "wp_pattern_category",
        public: false,
        publicly_queryable: false,
        hierarchical: false,
        query_var: None,
        rewrite_hierarchical: false,
        object_type: &["wp_block"],
    },
];

pub fn taxonomy(name: &[u8]) -> Option<&'static Taxonomy> {
    TAXONOMIES.iter().find(|t| t.name.as_bytes() == name)
}

/// taxonomy.php::get_object_taxonomies for a post type name.
pub fn object_taxonomies(post_type: &str) -> Vec<&'static str> {
    TAXONOMIES
        .iter()
        .filter(|t| t.object_type.contains(&post_type))
        .map(|t| t.name)
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PostStatus {
    pub name: &'static str,
    pub public: bool,
    pub protected: bool,
    pub private: bool,
    pub internal: bool,
    pub exclude_from_search: bool,
    pub show_in_admin_all_list: bool,
}

const fn status(name: &'static str, flags: (bool, bool, bool, bool, bool, bool)) -> PostStatus {
    PostStatus {
        name,
        public: flags.0,
        protected: flags.1,
        private: flags.2,
        internal: flags.3,
        exclude_from_search: flags.4,
        show_in_admin_all_list: flags.5,
    }
}

/// Registration order is significant: WP_Query iterates get_post_stati().
pub const POST_STATUSES: &[PostStatus] = &[
    status("publish", (true, false, false, false, false, true)),
    status("future", (false, true, false, false, false, true)),
    status("draft", (false, true, false, false, false, true)),
    status("pending", (false, true, false, false, false, true)),
    status("private", (false, false, true, false, false, true)),
    status("trash", (false, false, false, true, true, false)),
    status("auto-draft", (false, false, false, true, true, false)),
    status("inherit", (false, false, false, true, false, false)),
    status("request-pending", (false, false, false, true, false, false)),
    status(
        "request-confirmed",
        (false, false, false, true, false, false),
    ),
    status("request-failed", (false, false, false, true, false, false)),
    status(
        "request-completed",
        (false, false, false, true, false, false),
    ),
];

pub fn post_status(name: &[u8]) -> Option<&'static PostStatus> {
    POST_STATUSES.iter().find(|s| s.name.as_bytes() == name)
}
