//! The edit-context facts of the REST-visible core post types and taxonomies:
//! the registration arguments of create_initial_post_types (post.php) and
//! create_initial_taxonomies (taxonomy.php), and the derivations WordPress
//! applies to them at registration: get_post_type_capabilities,
//! WP_Post_Type::add_supports, get_post_type_labels, get_taxonomy_labels,
//! _get_custom_object_labels and WP_Taxonomy::set_props capability defaults.
use crate::{RestContext, RestError, assoc, list, require_unhooked, text};
use wprs_php::{Key, PhpArray, Value};

/// A `supports` entry: a bare feature, or `editor => array( 'notes' => true )`.
#[derive(Clone, Copy)]
pub(crate) enum Feature {
    On(&'static str),
    Notes(&'static str),
}
use Feature::{Notes, On};

/// The registration arguments a REST post type response reads.
pub(crate) struct PostTypeArgs {
    pub name: &'static str,
    /// `label` (only wp_global_styles registers one instead of labels).
    pub label: Option<&'static str>,
    /// `labels`, in registration order.
    pub labels: &'static [(&'static str, &'static str)],
    pub public: bool,
    pub publicly_queryable: Option<bool>,
    pub show_ui: Option<bool>,
    pub show_in_nav_menus: Option<bool>,
    pub hierarchical: bool,
    /// `capability_type` as (singular, plural) bases.
    pub capability_type: (&'static str, &'static str),
    pub capabilities: &'static [(&'static str, &'static str)],
    pub map_meta_cap: bool,
    /// `supports`; None registers the default features.
    pub supports: Option<&'static [Feature]>,
    /// remove_post_type_support( $name, 'autosave' ) after registration.
    pub remove_autosave: bool,
}

const THEME_CAPS_TEMPLATE: &[(&str, &str)] = &[
    ("create_posts", "edit_theme_options"),
    ("delete_posts", "edit_theme_options"),
    ("delete_others_posts", "edit_theme_options"),
    ("delete_private_posts", "edit_theme_options"),
    ("delete_published_posts", "edit_theme_options"),
    ("edit_posts", "edit_theme_options"),
    ("edit_others_posts", "edit_theme_options"),
    ("edit_private_posts", "edit_theme_options"),
    ("edit_published_posts", "edit_theme_options"),
    ("publish_posts", "edit_theme_options"),
    ("read", "edit_theme_options"),
    ("read_private_posts", "edit_theme_options"),
];
const FONT_CAPS: &[(&str, &str)] = &[
    ("read", "edit_theme_options"),
    ("read_private_posts", "edit_theme_options"),
    ("create_posts", "edit_theme_options"),
    ("publish_posts", "edit_theme_options"),
    ("edit_posts", "edit_theme_options"),
    ("edit_others_posts", "edit_theme_options"),
    ("edit_published_posts", "edit_theme_options"),
    ("delete_posts", "edit_theme_options"),
    ("delete_others_posts", "edit_theme_options"),
    ("delete_published_posts", "edit_theme_options"),
];
const TEMPLATE_SUPPORTS: &[Feature] = &[
    On("title"),
    On("slug"),
    On("excerpt"),
    On("editor"),
    On("revisions"),
    On("author"),
];

/// The value create_initial_post_types computes for the attachment
/// `view_item` label from the wp_attachment_pages_enabled option.
const ATTACHMENT_VIEW_ITEM: &str = "\0attachment-view-item";

/// The core post types (REST-visible or not), in registration order.
pub(crate) const POST_TYPES: &[PostTypeArgs] = &[
    PostTypeArgs {
        name: "post",
        label: None,
        labels: &[("name_admin_bar", "Post")],
        public: true,
        publicly_queryable: None,
        show_ui: None,
        show_in_nav_menus: None,
        hierarchical: false,
        capability_type: ("post", "posts"),
        capabilities: &[],
        map_meta_cap: true,
        supports: Some(&[
            On("title"),
            Notes("editor"),
            On("author"),
            On("thumbnail"),
            On("excerpt"),
            On("trackbacks"),
            On("custom-fields"),
            On("comments"),
            On("revisions"),
            On("post-formats"),
        ]),
        remove_autosave: false,
    },
    PostTypeArgs {
        name: "page",
        label: None,
        labels: &[("name_admin_bar", "Page")],
        public: true,
        publicly_queryable: Some(false),
        show_ui: None,
        show_in_nav_menus: None,
        hierarchical: true,
        capability_type: ("page", "pages"),
        capabilities: &[],
        map_meta_cap: true,
        supports: Some(&[
            On("title"),
            Notes("editor"),
            On("author"),
            On("thumbnail"),
            On("page-attributes"),
            On("custom-fields"),
            On("comments"),
            On("revisions"),
        ]),
        remove_autosave: false,
    },
    PostTypeArgs {
        name: "attachment",
        label: None,
        labels: &[
            ("name", "Media"),
            ("name_admin_bar", "Media"),
            ("add_new", "Add Media File"),
            ("add_new_item", "Add Media File"),
            ("edit_item", "Edit Media"),
            ("view_item", ATTACHMENT_VIEW_ITEM),
            ("attributes", "Attachment Attributes"),
        ],
        public: true,
        publicly_queryable: None,
        show_ui: Some(true),
        show_in_nav_menus: Some(false),
        hierarchical: false,
        capability_type: ("post", "posts"),
        capabilities: &[("create_posts", "upload_files")],
        map_meta_cap: true,
        supports: Some(&[On("title"), On("author"), On("comments")]),
        remove_autosave: false,
    },
    PostTypeArgs {
        name: "revision",
        label: None,
        labels: &[("name", "Revisions"), ("singular_name", "Revision")],
        public: false,
        publicly_queryable: None,
        show_ui: None,
        show_in_nav_menus: None,
        hierarchical: false,
        capability_type: ("post", "posts"),
        capabilities: &[],
        map_meta_cap: true,
        supports: Some(&[On("author")]),
        remove_autosave: false,
    },
    PostTypeArgs {
        name: "nav_menu_item",
        label: None,
        labels: &[
            ("name", "Navigation Menu Items"),
            ("singular_name", "Navigation Menu Item"),
        ],
        public: false,
        publicly_queryable: None,
        show_ui: None,
        show_in_nav_menus: None,
        hierarchical: false,
        capability_type: ("edit_theme_options", "edit_theme_options"),
        capabilities: &[
            ("edit_post", "edit_post"),
            ("read_post", "read_post"),
            ("delete_post", "delete_post"),
            ("edit_posts", "edit_theme_options"),
            ("edit_others_posts", "edit_theme_options"),
            ("delete_posts", "edit_theme_options"),
            ("publish_posts", "edit_theme_options"),
            ("read_private_posts", "edit_theme_options"),
            ("read", "read"),
            ("delete_private_posts", "edit_theme_options"),
            ("delete_published_posts", "edit_theme_options"),
            ("delete_others_posts", "edit_theme_options"),
            ("edit_private_posts", "edit_theme_options"),
            ("edit_published_posts", "edit_theme_options"),
        ],
        map_meta_cap: true,
        supports: None,
        remove_autosave: false,
    },
    PostTypeArgs {
        name: "custom_css",
        label: None,
        labels: &[("name", "Custom CSS"), ("singular_name", "Custom CSS")],
        public: false,
        publicly_queryable: None,
        show_ui: None,
        show_in_nav_menus: None,
        hierarchical: false,
        capability_type: ("post", "posts"),
        capabilities: &[
            ("delete_posts", "edit_theme_options"),
            ("delete_post", "edit_theme_options"),
            ("delete_published_posts", "edit_theme_options"),
            ("delete_private_posts", "edit_theme_options"),
            ("delete_others_posts", "edit_theme_options"),
            ("edit_post", "edit_css"),
            ("edit_posts", "edit_css"),
            ("edit_others_posts", "edit_css"),
            ("edit_published_posts", "edit_css"),
            ("read_post", "read"),
            ("read_private_posts", "read"),
            ("publish_posts", "edit_theme_options"),
        ],
        // Non-empty capabilities leave map_meta_cap null, hence false.
        map_meta_cap: false,
        supports: Some(&[On("title"), On("revisions")]),
        remove_autosave: false,
    },
    PostTypeArgs {
        name: "customize_changeset",
        label: None,
        labels: &[
            ("name", "Changesets"),
            ("singular_name", "Changeset"),
            ("add_new", "Add Changeset"),
            ("add_new_item", "Add Changeset"),
            ("new_item", "New Changeset"),
            ("edit_item", "Edit Changeset"),
            ("view_item", "View Changeset"),
            ("all_items", "All Changesets"),
            ("search_items", "Search Changesets"),
            ("not_found", "No changesets found."),
            ("not_found_in_trash", "No changesets found in Trash."),
        ],
        public: false,
        publicly_queryable: None,
        show_ui: None,
        show_in_nav_menus: None,
        hierarchical: false,
        capability_type: ("customize_changeset", "customize_changesets"),
        capabilities: &[
            ("create_posts", "customize"),
            ("delete_others_posts", "customize"),
            ("delete_post", "customize"),
            ("delete_posts", "customize"),
            ("delete_private_posts", "customize"),
            ("delete_published_posts", "customize"),
            ("edit_others_posts", "customize"),
            ("edit_post", "customize"),
            ("edit_posts", "customize"),
            ("edit_private_posts", "customize"),
            ("edit_published_posts", "do_not_allow"),
            ("publish_posts", "customize"),
            ("read", "read"),
            ("read_post", "customize"),
            ("read_private_posts", "customize"),
        ],
        map_meta_cap: true,
        supports: Some(&[On("title"), On("author")]),
        remove_autosave: false,
    },
    PostTypeArgs {
        name: "oembed_cache",
        label: None,
        labels: &[
            ("name", "oEmbed Responses"),
            ("singular_name", "oEmbed Response"),
        ],
        public: false,
        publicly_queryable: None,
        show_ui: None,
        show_in_nav_menus: None,
        hierarchical: false,
        capability_type: ("post", "posts"),
        capabilities: &[],
        map_meta_cap: true,
        // array() is empty, so add_supports() registers the defaults.
        supports: None,
        remove_autosave: false,
    },
    PostTypeArgs {
        name: "user_request",
        label: None,
        labels: &[("name", "User Requests"), ("singular_name", "User Request")],
        public: false,
        publicly_queryable: None,
        show_ui: None,
        show_in_nav_menus: None,
        hierarchical: false,
        capability_type: ("post", "posts"),
        capabilities: &[],
        map_meta_cap: true,
        // array() is empty, so add_supports() registers the defaults.
        supports: None,
        remove_autosave: false,
    },
    PostTypeArgs {
        name: "wp_block",
        label: None,
        labels: &[
            ("name", "Patterns"),
            ("singular_name", "Pattern"),
            ("add_new", "Add Pattern"),
            ("add_new_item", "Add Pattern"),
            ("new_item", "New Pattern"),
            ("edit_item", "Edit Block Pattern"),
            ("view_item", "View Pattern"),
            ("view_items", "View Patterns"),
            ("all_items", "All Patterns"),
            ("search_items", "Search Patterns"),
            ("not_found", "No patterns found."),
            ("not_found_in_trash", "No patterns found in Trash."),
            ("filter_items_list", "Filter patterns list"),
            ("items_list_navigation", "Patterns list navigation"),
            ("items_list", "Patterns list"),
            ("item_published", "Pattern published."),
            ("item_published_privately", "Pattern published privately."),
            ("item_reverted_to_draft", "Pattern reverted to draft."),
            ("item_scheduled", "Pattern scheduled."),
            ("item_updated", "Pattern updated."),
        ],
        public: false,
        publicly_queryable: None,
        show_ui: Some(true),
        show_in_nav_menus: None,
        hierarchical: false,
        capability_type: ("block", "blocks"),
        capabilities: &[
            ("read", "edit_posts"),
            ("create_posts", "publish_posts"),
            ("edit_posts", "edit_posts"),
            ("edit_published_posts", "edit_published_posts"),
            ("delete_published_posts", "delete_published_posts"),
            ("delete_posts", "delete_posts"),
            ("edit_others_posts", "edit_others_posts"),
            ("delete_others_posts", "delete_others_posts"),
        ],
        map_meta_cap: true,
        supports: Some(&[
            On("title"),
            On("excerpt"),
            On("editor"),
            On("revisions"),
            On("custom-fields"),
        ]),
        remove_autosave: false,
    },
    PostTypeArgs {
        name: "wp_template",
        label: None,
        labels: &[
            ("name", "Templates"),
            ("singular_name", "Template"),
            ("add_new", "Add Template"),
            ("add_new_item", "Add Template"),
            ("new_item", "New Template"),
            ("edit_item", "Edit Template"),
            ("view_item", "View Template"),
            ("all_items", "Templates"),
            ("search_items", "Search Templates"),
            ("parent_item_colon", "Parent Template:"),
            ("not_found", "No templates found."),
            ("not_found_in_trash", "No templates found in Trash."),
            ("archives", "Template archives"),
            ("insert_into_item", "Insert into template"),
            ("uploaded_to_this_item", "Uploaded to this template"),
            ("filter_items_list", "Filter templates list"),
            ("items_list_navigation", "Templates list navigation"),
            ("items_list", "Templates list"),
            ("item_updated", "Template updated."),
        ],
        public: false,
        publicly_queryable: None,
        show_ui: Some(false),
        show_in_nav_menus: None,
        hierarchical: false,
        capability_type: ("template", "templates"),
        capabilities: THEME_CAPS_TEMPLATE,
        map_meta_cap: true,
        supports: Some(TEMPLATE_SUPPORTS),
        remove_autosave: false,
    },
    PostTypeArgs {
        name: "wp_template_part",
        label: None,
        labels: &[
            ("name", "Template Parts"),
            ("singular_name", "Template Part"),
            ("add_new", "Add Template Part"),
            ("add_new_item", "Add Template Part"),
            ("new_item", "New Template Part"),
            ("edit_item", "Edit Template Part"),
            ("view_item", "View Template Part"),
            ("all_items", "Template Parts"),
            ("search_items", "Search Template Parts"),
            ("parent_item_colon", "Parent Template Part:"),
            ("not_found", "No template parts found."),
            ("not_found_in_trash", "No template parts found in Trash."),
            ("archives", "Template part archives"),
            ("insert_into_item", "Insert into template part"),
            ("uploaded_to_this_item", "Uploaded to this template part"),
            ("filter_items_list", "Filter template parts list"),
            ("items_list_navigation", "Template parts list navigation"),
            ("items_list", "Template parts list"),
            ("item_updated", "Template part updated."),
        ],
        public: false,
        publicly_queryable: None,
        show_ui: Some(false),
        show_in_nav_menus: None,
        hierarchical: false,
        capability_type: ("post", "posts"),
        capabilities: THEME_CAPS_TEMPLATE,
        map_meta_cap: true,
        supports: Some(TEMPLATE_SUPPORTS),
        remove_autosave: false,
    },
    PostTypeArgs {
        name: "wp_global_styles",
        label: Some("Global Styles"),
        labels: &[],
        public: false,
        publicly_queryable: None,
        show_ui: Some(false),
        show_in_nav_menus: None,
        hierarchical: false,
        capability_type: ("post", "posts"),
        capabilities: &[
            ("read", "edit_posts"),
            ("create_posts", "edit_theme_options"),
            ("edit_posts", "edit_theme_options"),
            ("edit_published_posts", "edit_theme_options"),
            ("delete_published_posts", "edit_theme_options"),
            ("edit_others_posts", "edit_theme_options"),
            ("delete_others_posts", "edit_theme_options"),
        ],
        map_meta_cap: true,
        supports: Some(&[On("title"), On("editor"), On("revisions")]),
        remove_autosave: true,
    },
    PostTypeArgs {
        name: "wp_navigation",
        label: None,
        labels: &[
            ("name", "Navigation Menus"),
            ("singular_name", "Navigation Menu"),
            ("add_new", "Add Navigation Menu"),
            ("add_new_item", "Add Navigation Menu"),
            ("new_item", "New Navigation Menu"),
            ("edit_item", "Edit Navigation Menu"),
            ("view_item", "View Navigation Menu"),
            ("all_items", "Navigation Menus"),
            ("search_items", "Search Navigation Menus"),
            ("parent_item_colon", "Parent Navigation Menu:"),
            ("not_found", "No Navigation Menu found."),
            ("not_found_in_trash", "No Navigation Menu found in Trash."),
            ("archives", "Navigation Menu archives"),
            ("insert_into_item", "Insert into Navigation Menu"),
            ("uploaded_to_this_item", "Uploaded to this Navigation Menu"),
            ("filter_items_list", "Filter Navigation Menu list"),
            ("items_list_navigation", "Navigation Menus list navigation"),
            ("items_list", "Navigation Menus list"),
            ("item_updated", "Navigation Menu updated."),
        ],
        public: false,
        publicly_queryable: None,
        show_ui: Some(true),
        show_in_nav_menus: None,
        hierarchical: false,
        capability_type: ("post", "posts"),
        capabilities: &[
            ("edit_others_posts", "edit_theme_options"),
            ("delete_posts", "edit_theme_options"),
            ("publish_posts", "edit_theme_options"),
            ("create_posts", "edit_theme_options"),
            ("read_private_posts", "edit_theme_options"),
            ("delete_private_posts", "edit_theme_options"),
            ("delete_published_posts", "edit_theme_options"),
            ("delete_others_posts", "edit_theme_options"),
            ("edit_private_posts", "edit_theme_options"),
            ("edit_published_posts", "edit_theme_options"),
            ("edit_posts", "edit_theme_options"),
        ],
        map_meta_cap: true,
        supports: Some(&[On("title"), On("editor"), On("revisions")]),
        remove_autosave: false,
    },
    PostTypeArgs {
        name: "wp_font_family",
        label: None,
        labels: &[("name", "Font Families"), ("singular_name", "Font Family")],
        public: false,
        publicly_queryable: None,
        show_ui: None,
        show_in_nav_menus: None,
        hierarchical: false,
        capability_type: ("post", "posts"),
        capabilities: FONT_CAPS,
        map_meta_cap: true,
        supports: Some(&[On("title")]),
        remove_autosave: false,
    },
    PostTypeArgs {
        name: "wp_font_face",
        label: None,
        labels: &[("name", "Font Faces"), ("singular_name", "Font Face")],
        public: false,
        publicly_queryable: None,
        show_ui: None,
        show_in_nav_menus: None,
        hierarchical: false,
        capability_type: ("post", "posts"),
        capabilities: FONT_CAPS,
        map_meta_cap: true,
        supports: Some(&[On("title")]),
        remove_autosave: false,
    },
];

pub(crate) fn post_type_args(name: &str) -> Option<&'static PostTypeArgs> {
    POST_TYPES.iter().find(|t| t.name == name)
}

/// An ordered label set (PHP array of string|null).
type Labels = Vec<(&'static str, Option<String>)>;

fn set(labels: &mut Labels, key: &'static str, value: Option<String>) {
    match labels.iter_mut().find(|(k, _)| *k == key) {
        Some(slot) => slot.1 = value,
        None => labels.push((key, value)),
    }
}
fn get<'a>(labels: &'a Labels, key: &str) -> Option<&'a String> {
    labels
        .iter()
        .find(|(k, _)| *k == key)
        .and_then(|(_, v)| v.as_ref())
}

/// _get_custom_object_labels: returns (merged labels, the object's own labels).
fn custom_object_labels(
    object_name: &str,
    label: Option<&str>,
    own: Labels,
    defaults: &[(&'static str, Option<&str>, Option<&str>)],
    hierarchical: bool,
) -> (Labels, Labels) {
    let mut own = own;
    if let Some(label) = label
        && get(&own, "name").is_none_or(|n| n.is_empty() || n == "0")
    {
        set(&mut own, "name", Some(label.to_string()));
    }
    if get(&own, "singular_name").is_none()
        && let Some(name) = get(&own, "name").cloned()
    {
        set(&mut own, "singular_name", Some(name));
    }
    if get(&own, "name_admin_bar").is_none() {
        let value = get(&own, "singular_name")
            .cloned()
            .unwrap_or_else(|| object_name.to_string());
        set(&mut own, "name_admin_bar", Some(value));
    }
    if get(&own, "menu_name").is_none()
        && let Some(name) = get(&own, "name").cloned()
    {
        set(&mut own, "menu_name", Some(name));
    }
    if get(&own, "all_items").is_none()
        && let Some(menu) = get(&own, "menu_name").cloned()
    {
        set(&mut own, "all_items", Some(menu));
    }
    if get(&own, "archives").is_none()
        && let Some(all) = get(&own, "all_items").cloned()
    {
        set(&mut own, "archives", Some(all));
    }
    // array_merge( $defaults, $data_object->labels ).
    let mut merged: Labels = defaults
        .iter()
        .map(|(k, flat, hier)| {
            let v = if hierarchical { hier } else { flat };
            (*k, v.map(str::to_string))
        })
        .collect();
    for (k, v) in &own {
        set(&mut merged, k, v.clone());
    }
    (merged, own)
}

/// WP_Post_Type::get_default_labels with get_post_type_labels' menu_name.
const POST_TYPE_DEFAULT_LABELS: &[(&str, Option<&str>, Option<&str>)] = &[
    ("name", Some("Posts"), Some("Pages")),
    ("singular_name", Some("Post"), Some("Page")),
    ("add_new", Some("Add"), Some("Add")),
    ("add_new_item", Some("Add Post"), Some("Add Page")),
    ("edit_item", Some("Edit Post"), Some("Edit Page")),
    ("new_item", Some("New Post"), Some("New Page")),
    ("view_item", Some("View Post"), Some("View Page")),
    ("view_items", Some("View Posts"), Some("View Pages")),
    ("search_items", Some("Search Posts"), Some("Search Pages")),
    (
        "not_found",
        Some("No posts found."),
        Some("No pages found."),
    ),
    (
        "not_found_in_trash",
        Some("No posts found in Trash."),
        Some("No pages found in Trash."),
    ),
    ("parent_item_colon", None, Some("Parent Page:")),
    ("all_items", Some("All Posts"), Some("All Pages")),
    ("archives", Some("Post Archives"), Some("Page Archives")),
    (
        "attributes",
        Some("Post Attributes"),
        Some("Page Attributes"),
    ),
    (
        "insert_into_item",
        Some("Insert into post"),
        Some("Insert into page"),
    ),
    (
        "uploaded_to_this_item",
        Some("Uploaded to this post"),
        Some("Uploaded to this page"),
    ),
    (
        "featured_image",
        Some("Featured image"),
        Some("Featured image"),
    ),
    (
        "set_featured_image",
        Some("Set featured image"),
        Some("Set featured image"),
    ),
    (
        "remove_featured_image",
        Some("Remove featured image"),
        Some("Remove featured image"),
    ),
    (
        "use_featured_image",
        Some("Use as featured image"),
        Some("Use as featured image"),
    ),
    (
        "filter_items_list",
        Some("Filter posts list"),
        Some("Filter pages list"),
    ),
    (
        "filter_by_date",
        Some("Filter by date"),
        Some("Filter by date"),
    ),
    (
        "items_list_navigation",
        Some("Posts list navigation"),
        Some("Pages list navigation"),
    ),
    ("items_list", Some("Posts list"), Some("Pages list")),
    (
        "item_published",
        Some("Post published."),
        Some("Page published."),
    ),
    (
        "item_published_privately",
        Some("Post published privately."),
        Some("Page published privately."),
    ),
    (
        "item_reverted_to_draft",
        Some("Post reverted to draft."),
        Some("Page reverted to draft."),
    ),
    ("item_trashed", Some("Post trashed."), Some("Page trashed.")),
    (
        "item_scheduled",
        Some("Post scheduled."),
        Some("Page scheduled."),
    ),
    ("item_updated", Some("Post updated."), Some("Page updated.")),
    ("item_link", Some("Post Link"), Some("Page Link")),
    (
        "item_link_description",
        Some("A link to a post."),
        Some("A link to a page."),
    ),
    ("menu_name", Some("Posts"), Some("Pages")),
];

/// A `(object)` cast array: a stdClass whose properties are the array.
fn object(value: Value) -> Value {
    match value {
        Value::Array(properties) => Value::Object {
            class: "stdClass".into(),
            properties,
        },
        other => other,
    }
}

fn labels_value(labels: &Labels) -> Value {
    let mut array = PhpArray::new();
    for (k, v) in labels {
        array.insert(
            Key::from_bytes(k.as_bytes().to_vec()),
            v.as_ref().map_or(Value::Null, |s| text(s.as_bytes())),
        );
    }
    object(Value::Array(array))
}

/// get_post_type_labels for a core post type.
fn post_type_labels<C: RestContext>(ctx: &mut C, ty: &PostTypeArgs) -> Result<Labels, RestError> {
    require_unhooked(ctx, &format!("post_type_labels_{}", ty.name))?;
    let mut own = Labels::new();
    for (k, v) in ty.labels {
        let value = if *v == ATTACHMENT_VIEW_ITEM {
            let enabled = wprs_options::get(ctx, "wp_attachment_pages_enabled", None)?;
            if matches!(&enabled, Value::String(s) if s == b"1") {
                "View Attachment Page"
            } else {
                "View Media File"
            }
        } else {
            v
        };
        own.push((k, Some(value.to_string())));
    }
    let (mut labels, own) = custom_object_labels(
        ty.name,
        ty.label,
        own,
        POST_TYPE_DEFAULT_LABELS,
        ty.hierarchical,
    );
    if let Some(singular) = get(&own, "singular_name") {
        let template = format!("Single item: {singular}");
        set(&mut labels, "template_name", Some(template));
    }
    Ok(labels)
}

/// get_post_type_capabilities.
pub(crate) fn post_type_caps(ty: &PostTypeArgs) -> Vec<(&'static str, String)> {
    let (s, p) = ty.capability_type;
    let mut caps: Vec<(&'static str, String)> = vec![
        ("edit_post", format!("edit_{s}")),
        ("read_post", format!("read_{s}")),
        ("delete_post", format!("delete_{s}")),
        ("edit_posts", format!("edit_{p}")),
        ("edit_others_posts", format!("edit_others_{p}")),
        ("delete_posts", format!("delete_{p}")),
        ("publish_posts", format!("publish_{p}")),
        ("read_private_posts", format!("read_private_{p}")),
    ];
    if ty.map_meta_cap {
        caps.extend([
            ("read", "read".to_string()),
            ("delete_private_posts", format!("delete_private_{p}")),
            ("delete_published_posts", format!("delete_published_{p}")),
            ("delete_others_posts", format!("delete_others_{p}")),
            ("edit_private_posts", format!("edit_private_{p}")),
            ("edit_published_posts", format!("edit_published_{p}")),
        ]);
    }
    for (k, v) in ty.capabilities {
        match caps.iter_mut().find(|(n, _)| n == k) {
            Some(slot) => slot.1 = v.to_string(),
            None => caps.push((k, v.to_string())),
        }
    }
    if !caps.iter().any(|(n, _)| *n == "create_posts") {
        let edit = caps
            .iter()
            .find(|(n, _)| *n == "edit_posts")
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        caps.push(("create_posts", edit));
    }
    caps
}

/// The type's `cap->edit_posts`.
pub(crate) fn edit_posts_cap(ty: &PostTypeArgs) -> String {
    post_type_caps(ty)
        .into_iter()
        .find(|(n, _)| *n == "edit_posts")
        .map(|(_, v)| v)
        .unwrap_or_default()
}

/// WP_Post_Type::add_supports and later remove_post_type_support calls.
fn supports(ty: &PostTypeArgs) -> Value {
    let mut out: Vec<(&str, Value)> = Vec::new();
    match ty.supports {
        Some(features) if !features.is_empty() => {
            for feature in features {
                match feature {
                    On(name) => out.push((name, Value::Bool(true))),
                    Notes(name) => {
                        out.push((name, list(vec![assoc(vec![("notes", Value::Bool(true))])])))
                    }
                }
            }
            if out.iter().any(|(n, _)| *n == "editor") && !out.iter().any(|(n, _)| *n == "autosave")
            {
                out.push(("autosave", Value::Bool(true)));
            }
        }
        Some(_) => {}
        None => {
            for name in ["title", "editor", "autosave"] {
                out.push((name, Value::Bool(true)));
            }
        }
    }
    if ty.remove_autosave {
        out.retain(|(n, _)| *n != "autosave");
    }
    if out.is_empty() {
        return list(Vec::new());
    }
    assoc(out)
}

/// The edit-context-only fields of a post type response, keyed by field.
pub(crate) struct PostTypeEdit {
    pub capabilities: Value,
    pub visibility: Value,
    pub viewable: bool,
    pub labels: Value,
    pub supports: Value,
}

pub(crate) fn post_type_edit<C: RestContext>(
    ctx: &mut C,
    ty: &PostTypeArgs,
) -> Result<PostTypeEdit, RestError> {
    let caps = post_type_caps(ty);
    let capabilities = object(assoc(
        caps.iter().map(|(k, v)| (*k, text(v.as_bytes()))).collect(),
    ));
    let show_ui = ty.show_ui.unwrap_or(ty.public);
    let show_in_nav_menus = ty.show_in_nav_menus.unwrap_or(ty.public);
    // is_post_type_viewable: publicly_queryable, or a public built-in type.
    let publicly_queryable = ty.publicly_queryable.unwrap_or(ty.public);
    let viewable = publicly_queryable || ty.public;
    let labels = post_type_labels(ctx, ty)?;
    Ok(PostTypeEdit {
        capabilities,
        visibility: assoc(vec![
            ("show_in_nav_menus", Value::Bool(show_in_nav_menus)),
            ("show_ui", Value::Bool(show_ui)),
        ]),
        viewable,
        labels: labels_value(&labels),
        supports: supports(ty),
    })
}

/// The registration arguments a REST taxonomy response reads.
pub(crate) struct TaxonomyArgs {
    pub name: &'static str,
    pub labels: &'static [(&'static str, &'static str)],
    /// Labels registered as `null` (link_category).
    pub null_labels: &'static [&'static str],
    pub public: bool,
    pub publicly_queryable: Option<bool>,
    pub hierarchical: bool,
    pub show_ui: Option<bool>,
    pub show_in_nav_menus: Option<bool>,
    pub show_admin_column: bool,
    pub show_tagcloud: Option<bool>,
    pub capabilities: &'static [(&'static str, &'static str)],
}

pub(crate) const TAXONOMIES: &[TaxonomyArgs] = &[
    TaxonomyArgs {
        name: "category",
        labels: &[],
        null_labels: &[],
        public: true,
        publicly_queryable: None,
        hierarchical: true,
        show_ui: Some(true),
        show_in_nav_menus: None,
        show_admin_column: true,
        show_tagcloud: None,
        capabilities: &[
            ("manage_terms", "manage_categories"),
            ("edit_terms", "edit_categories"),
            ("delete_terms", "delete_categories"),
            ("assign_terms", "assign_categories"),
        ],
    },
    TaxonomyArgs {
        name: "post_tag",
        labels: &[],
        null_labels: &[],
        public: true,
        publicly_queryable: None,
        hierarchical: false,
        show_ui: Some(true),
        show_in_nav_menus: None,
        show_admin_column: true,
        show_tagcloud: None,
        capabilities: &[
            ("manage_terms", "manage_post_tags"),
            ("edit_terms", "edit_post_tags"),
            ("delete_terms", "delete_post_tags"),
            ("assign_terms", "assign_post_tags"),
        ],
    },
    TaxonomyArgs {
        name: "nav_menu",
        labels: &[
            ("name", "Navigation Menus"),
            ("singular_name", "Navigation Menu"),
        ],
        null_labels: &[],
        public: false,
        publicly_queryable: None,
        hierarchical: false,
        show_ui: Some(false),
        show_in_nav_menus: Some(false),
        show_admin_column: false,
        show_tagcloud: None,
        capabilities: &[
            ("manage_terms", "edit_theme_options"),
            ("edit_terms", "edit_theme_options"),
            ("delete_terms", "edit_theme_options"),
            ("assign_terms", "edit_theme_options"),
        ],
    },
    TaxonomyArgs {
        name: "wp_pattern_category",
        labels: &[
            ("name", "Pattern Categories"),
            ("singular_name", "Pattern Category"),
            ("add_new_item", "Add Category"),
            ("add_or_remove_items", "Add or remove pattern categories"),
            ("back_to_items", "&larr; Go to Pattern Categories"),
            (
                "choose_from_most_used",
                "Choose from the most used pattern categories",
            ),
            ("edit_item", "Edit Pattern Category"),
            ("item_link", "Pattern Category Link"),
            ("item_link_description", "A link to a pattern category."),
            ("items_list", "Pattern Categories list"),
            (
                "items_list_navigation",
                "Pattern Categories list navigation",
            ),
            ("new_item_name", "New Pattern Category Name"),
            ("no_terms", "No pattern categories"),
            ("not_found", "No pattern categories found."),
            ("popular_items", "Popular Pattern Categories"),
            ("search_items", "Search Pattern Categories"),
            (
                "separate_items_with_commas",
                "Separate pattern categories with commas",
            ),
            ("update_item", "Update Pattern Category"),
            ("view_item", "View Pattern Category"),
        ],
        null_labels: &[],
        public: false,
        publicly_queryable: Some(false),
        hierarchical: false,
        show_ui: Some(true),
        show_in_nav_menus: Some(false),
        show_admin_column: true,
        show_tagcloud: Some(false),
        capabilities: &[],
    },
    TaxonomyArgs {
        name: "link_category",
        labels: &[
            ("name", "Link Categories"),
            ("singular_name", "Link Category"),
            ("search_items", "Search Link Categories"),
            ("all_items", "All Link Categories"),
            ("edit_item", "Edit Link Category"),
            ("update_item", "Update Link Category"),
            ("add_new_item", "Add Link Category"),
            ("new_item_name", "New Link Category Name"),
            ("back_to_items", "&larr; Go to Link Categories"),
        ],
        null_labels: &[
            "popular_items",
            "separate_items_with_commas",
            "add_or_remove_items",
            "choose_from_most_used",
        ],
        public: false,
        publicly_queryable: None,
        hierarchical: false,
        show_ui: Some(true),
        show_in_nav_menus: None,
        show_admin_column: false,
        show_tagcloud: None,
        capabilities: &[
            ("manage_terms", "manage_links"),
            ("edit_terms", "manage_links"),
            ("delete_terms", "manage_links"),
            ("assign_terms", "manage_links"),
        ],
    },
    TaxonomyArgs {
        name: "post_format",
        labels: &[("name", "Formats"), ("singular_name", "Format")],
        null_labels: &[],
        public: true,
        publicly_queryable: None,
        hierarchical: false,
        show_ui: Some(false),
        // current_theme_supports( 'post-formats' ); no reader yet.
        show_in_nav_menus: None,
        show_admin_column: false,
        show_tagcloud: None,
        capabilities: &[],
    },
    TaxonomyArgs {
        name: "wp_theme",
        labels: &[("name", "Themes"), ("singular_name", "Theme")],
        null_labels: &[],
        public: false,
        publicly_queryable: None,
        hierarchical: false,
        show_ui: Some(false),
        show_in_nav_menus: Some(false),
        show_admin_column: false,
        show_tagcloud: None,
        capabilities: &[],
    },
    TaxonomyArgs {
        name: "wp_template_part_area",
        labels: &[
            ("name", "Template Part Areas"),
            ("singular_name", "Template Part Area"),
        ],
        null_labels: &[],
        public: false,
        publicly_queryable: None,
        hierarchical: false,
        show_ui: Some(false),
        show_in_nav_menus: Some(false),
        show_admin_column: false,
        show_tagcloud: None,
        capabilities: &[],
    },
];

const NAME_FIELD: &str = "The name is how it appears on your site.";
const SLUG_FIELD: &str = "The &#8220;slug&#8221; is the URL-friendly version of the name. It is usually all lowercase and contains only letters, numbers, and hyphens.";
const PARENT_FIELD: &str = "Assign a parent term to create a hierarchy. The term Jazz, for example, would be the parent of Bebop and Big Band.";
const DESC_FIELD: &str =
    "The description is not prominent by default; however, some themes may show it.";

/// WP_Taxonomy::get_default_labels with get_taxonomy_labels' menu_name.
const TAXONOMY_DEFAULT_LABELS: &[(&str, Option<&str>, Option<&str>)] = &[
    ("name", Some("Tags"), Some("Categories")),
    ("singular_name", Some("Tag"), Some("Category")),
    (
        "search_items",
        Some("Search Tags"),
        Some("Search Categories"),
    ),
    ("popular_items", Some("Popular Tags"), None),
    ("all_items", Some("All Tags"), Some("All Categories")),
    ("parent_item", None, Some("Parent Category")),
    ("parent_item_colon", None, Some("Parent Category:")),
    ("name_field_description", Some(NAME_FIELD), Some(NAME_FIELD)),
    ("slug_field_description", Some(SLUG_FIELD), Some(SLUG_FIELD)),
    ("parent_field_description", None, Some(PARENT_FIELD)),
    ("desc_field_description", Some(DESC_FIELD), Some(DESC_FIELD)),
    ("edit_item", Some("Edit Tag"), Some("Edit Category")),
    ("view_item", Some("View Tag"), Some("View Category")),
    ("update_item", Some("Update Tag"), Some("Update Category")),
    ("add_new_item", Some("Add Tag"), Some("Add Category")),
    (
        "new_item_name",
        Some("New Tag Name"),
        Some("New Category Name"),
    ),
    (
        "separate_items_with_commas",
        Some("Separate tags with commas"),
        None,
    ),
    ("add_or_remove_items", Some("Add or remove tags"), None),
    (
        "choose_from_most_used",
        Some("Choose from the most used tags"),
        None,
    ),
    (
        "not_found",
        Some("No tags found."),
        Some("No categories found."),
    ),
    ("no_terms", Some("No tags"), Some("No categories")),
    ("filter_by_item", None, Some("Filter by category")),
    (
        "items_list_navigation",
        Some("Tags list navigation"),
        Some("Categories list navigation"),
    ),
    ("items_list", Some("Tags list"), Some("Categories list")),
    ("most_used", Some("Most Used"), Some("Most Used")),
    (
        "back_to_items",
        Some("&larr; Go to Tags"),
        Some("&larr; Go to Categories"),
    ),
    ("item_link", Some("Tag Link"), Some("Category Link")),
    (
        "item_link_description",
        Some("A link to a tag."),
        Some("A link to a category."),
    ),
    ("menu_name", Some("Tags"), Some("Categories")),
];

pub(crate) fn taxonomy_args(name: &str) -> Option<&'static TaxonomyArgs> {
    TAXONOMIES.iter().find(|t| t.name == name)
}

/// WP_Taxonomy::set_props: `cap`, merged over the default capabilities.
pub(crate) fn taxonomy_caps(tax: &TaxonomyArgs) -> Vec<(&'static str, &'static str)> {
    let mut caps = vec![
        ("manage_terms", "manage_categories"),
        ("edit_terms", "manage_categories"),
        ("delete_terms", "manage_categories"),
        ("assign_terms", "edit_posts"),
    ];
    for (k, v) in tax.capabilities {
        match caps.iter_mut().find(|(n, _)| n == k) {
            Some(slot) => slot.1 = v,
            None => caps.push((k, v)),
        }
    }
    caps
}

pub(crate) fn assign_terms_cap(tax: &TaxonomyArgs) -> &'static str {
    taxonomy_caps(tax)
        .into_iter()
        .find(|(n, _)| *n == "assign_terms")
        .map_or("", |(_, v)| v)
}

/// The edit-context-only fields of a taxonomy response.
pub(crate) struct TaxonomyEdit {
    pub capabilities: Value,
    pub labels: Value,
    pub show_cloud: bool,
    pub visibility: Value,
}

pub(crate) fn taxonomy_edit<C: RestContext>(
    ctx: &mut C,
    tax: &TaxonomyArgs,
) -> Result<TaxonomyEdit, RestError> {
    require_unhooked(ctx, &format!("taxonomy_labels_{}", tax.name))?;
    let mut own: Labels = tax
        .labels
        .iter()
        .map(|(k, v)| (*k, Some(v.to_string())))
        .collect();
    own.extend(tax.null_labels.iter().map(|k| (*k, None)));
    let (mut labels, _) = custom_object_labels(
        tax.name,
        None,
        own,
        TAXONOMY_DEFAULT_LABELS,
        tax.hierarchical,
    );
    if let Some(singular) = get(&labels, "singular_name").cloned() {
        set(
            &mut labels,
            "template_name",
            Some(format!("{singular} Archives")),
        );
    }
    let show_ui = tax.show_ui.unwrap_or(tax.public);
    Ok(TaxonomyEdit {
        capabilities: object(assoc(
            taxonomy_caps(tax)
                .into_iter()
                .map(|(k, v)| (k, text(v.as_bytes())))
                .collect(),
        )),
        labels: labels_value(&labels),
        show_cloud: tax.show_tagcloud.unwrap_or(show_ui),
        visibility: assoc(vec![
            ("public", Value::Bool(tax.public)),
            (
                "publicly_queryable",
                Value::Bool(tax.publicly_queryable.unwrap_or(tax.public)),
            ),
            ("show_admin_column", Value::Bool(tax.show_admin_column)),
            (
                "show_in_nav_menus",
                Value::Bool(tax.show_in_nav_menus.unwrap_or(tax.public)),
            ),
            ("show_in_quick_edit", Value::Bool(show_ui)),
            ("show_ui", Value::Bool(show_ui)),
        ]),
    })
}

/// get_post_type_object( $name )->labels->singular_name; None for a post
/// type that is not registered.
pub(crate) fn post_type_singular_name<C: RestContext>(
    ctx: &mut C,
    name: &str,
) -> Result<Option<String>, RestError> {
    let Some(ty) = post_type_args(name) else {
        return Ok(None);
    };
    let labels = post_type_labels(ctx, ty)?;
    Ok(Some(
        get(&labels, "singular_name").cloned().unwrap_or_default(),
    ))
}

/// get_post_type_object( $name )->labels->archives; None for a post type
/// that is not registered.
pub(crate) fn post_type_archives_label<C: RestContext>(
    ctx: &mut C,
    name: &str,
) -> Result<Option<String>, RestError> {
    let Some(ty) = post_type_args(name) else {
        return Ok(None);
    };
    let labels = post_type_labels(ctx, ty)?;
    Ok(Some(get(&labels, "archives").cloned().unwrap_or_default()))
}

/// get_taxonomy( $name )->labels->singular_name for a taxonomy whose
/// registration this module carries.
pub(crate) fn taxonomy_singular_name<C: RestContext>(
    ctx: &mut C,
    name: &str,
) -> Result<Option<String>, RestError> {
    let Some(tax) = taxonomy_args(name) else {
        return Ok(None);
    };
    let edit = taxonomy_edit(ctx, tax)?;
    let labels = match &edit.labels {
        Value::Object { properties, .. } | Value::Array(properties) => properties.clone(),
        _ => PhpArray::new(),
    };
    Ok(
        match labels.get(&Key::from_bytes(b"singular_name".to_vec())) {
            Some(Value::String(s)) => Some(String::from_utf8_lossy(s).into_owned()),
            _ => Some(String::new()),
        },
    )
}

/// The WP_Taxonomy properties `wp taxonomy list|get` reads, for a core
/// taxonomy this module carries.
pub struct TaxonomyObject {
    /// `label` (`labels->name`).
    pub label: Value,
    pub labels: Value,
    pub cap: Value,
    pub show_tagcloud: bool,
    pub public: bool,
    pub hierarchical: bool,
}

/// get_taxonomy( $name ) for a core taxonomy; None when this module does
/// not carry its registration.
pub fn taxonomy_object<C: RestContext>(
    ctx: &mut C,
    name: &str,
) -> Result<Option<TaxonomyObject>, RestError> {
    let Some(tax) = taxonomy_args(name) else {
        return Ok(None);
    };
    let edit = taxonomy_edit(ctx, tax)?;
    let label = match &edit.labels {
        Value::Object { properties, .. } => properties
            .get(&Key::from_bytes(b"name".to_vec()))
            .cloned()
            .unwrap_or(Value::Null),
        _ => Value::Null,
    };
    Ok(Some(TaxonomyObject {
        label,
        labels: edit.labels,
        cap: edit.capabilities,
        show_tagcloud: edit.show_cloud,
        public: tax.public,
        hierarchical: tax.hierarchical,
    }))
}

/// The WP_Post_Type properties `wp post-type list|get` reads, for a core
/// post type this module carries.
pub struct PostTypeObject {
    /// `label` (`labels->name`).
    pub label: Value,
    pub labels: Value,
    pub description: &'static str,
    pub public: bool,
    pub hierarchical: bool,
    pub publicly_queryable: bool,
    pub exclude_from_search: bool,
    /// `capability_type` (the singular base when registered as an array).
    pub capability_type: &'static str,
    pub map_meta_cap: bool,
    pub cap: Value,
    /// get_all_post_type_supports( $name ).
    pub supports: Value,
}

/// The `description` create_initial_post_types registers.
fn post_type_description(name: &str) -> &'static str {
    match name {
        "wp_template" => "Templates to include in your theme.",
        "wp_template_part" => "Template parts to include in your templates.",
        "wp_global_styles" => "Global styles to include in themes.",
        "wp_navigation" => "Navigation menus that can be inserted into your site.",
        _ => "",
    }
}

/// get_post_type_object( $name ) for a core post type; None when this
/// module does not carry its registration.
pub fn post_type_object<C: RestContext>(
    ctx: &mut C,
    name: &str,
) -> Result<Option<PostTypeObject>, RestError> {
    let Some(ty) = post_type_args(name) else {
        return Ok(None);
    };
    let edit = post_type_edit(ctx, ty)?;
    let label = match &edit.labels {
        Value::Object { properties, .. } => properties
            .get(&Key::from_bytes(b"name".to_vec()))
            .cloned()
            .unwrap_or(Value::Null),
        _ => Value::Null,
    };
    let publicly_queryable = ty.publicly_queryable.unwrap_or(ty.public);
    Ok(Some(PostTypeObject {
        label,
        labels: edit.labels,
        description: post_type_description(name),
        public: ty.public,
        hierarchical: ty.hierarchical,
        publicly_queryable,
        exclude_from_search: !ty.public,
        capability_type: ty.capability_type.0,
        map_meta_cap: ty.map_meta_cap,
        cap: edit.capabilities,
        supports: edit.supports,
    }))
}
