//! Port of `wp-includes/class-wp-classic-to-block-menu-converter.php`
//! (`WP_Classic_To_Block_Menu_Converter`).

use std::collections::BTreeMap;

use serde_json::{Map, Value as Json};

/// A classic navigation menu item passed to [`WpClassicToBlockMenuConverter::convert`].
#[derive(Debug, Clone)]
pub struct ClassicMenuItem {
    pub id: i64,
    pub menu_item_parent: i64,
    pub title: String,
    pub url: String,
    pub object: String,
    pub object_id: Option<i64>,
    pub kind_type: Option<String>,
    pub description: String,
    pub attr_title: String,
    pub target: Option<String>,
    pub xfn: Option<String>,
    pub classes: Vec<String>,
}

/// WordPress `WP_Classic_To_Block_Menu_Converter`.
pub struct WpClassicToBlockMenuConverter;

impl WpClassicToBlockMenuConverter {
    /// `WP_Classic_To_Block_Menu_Converter::convert( $menu )`.
    pub fn convert(
        valid_menu: bool,
        menu_items: &[ClassicMenuItem],
    ) -> Result<String, &'static str> {
        if !valid_menu {
            return Err("invalid_menu");
        }
        if menu_items.is_empty() {
            return Ok(String::new());
        }
        let grouped = Self::group_by_parent_id(menu_items);
        let root_items = grouped.get(&0).map(Vec::as_slice).unwrap_or(&[]);
        let blocks = Self::to_blocks(root_items, &grouped);
        Ok(blocks
            .into_iter()
            .map(serialize_nav_block)
            .collect::<Vec<_>>()
            .join(""))
    }

    fn group_by_parent_id(menu_items: &[ClassicMenuItem]) -> BTreeMap<i64, Vec<ClassicMenuItem>> {
        let mut by_parent: BTreeMap<i64, Vec<ClassicMenuItem>> = BTreeMap::new();
        for item in menu_items {
            by_parent
                .entry(item.menu_item_parent)
                .or_default()
                .push(item.clone());
        }
        by_parent
    }

    fn to_blocks(
        menu_items: &[ClassicMenuItem],
        by_parent: &BTreeMap<i64, Vec<ClassicMenuItem>>,
    ) -> Vec<NavBlock> {
        let mut out = Vec::new();
        for item in menu_items {
            let class_name = if item.classes.is_empty() {
                Json::Null
            } else {
                Json::String(item.classes.join(" "))
            };
            let id = match item.object_id {
                Some(oid) if item.object != "custom" => Json::Number(oid.into()),
                _ => Json::Null,
            };
            let opens_in_new_tab = item.target.as_deref() == Some("_blank");
            let rel = match item.xfn.as_deref() {
                Some(x) if !x.is_empty() => Json::String(x.to_string()),
                _ => Json::Null,
            };
            let kind = item
                .kind_type
                .as_deref()
                .map(|t| t.replace('_', "-"))
                .unwrap_or_else(|| "custom".to_string());

            let has_children = by_parent.contains_key(&item.id);
            let block_name = if has_children {
                "core/navigation-submenu"
            } else {
                "core/navigation-link"
            };

            let mut attrs = Map::new();
            attrs.insert("className".into(), class_name);
            attrs.insert("description".into(), Json::String(item.description.clone()));
            attrs.insert("id".into(), id);
            attrs.insert("kind".into(), Json::String(kind));
            attrs.insert("label".into(), Json::String(item.title.clone()));
            attrs.insert("opensInNewTab".into(), Json::Bool(opens_in_new_tab));
            attrs.insert("rel".into(), rel);
            attrs.insert("title".into(), Json::String(item.attr_title.clone()));
            attrs.insert("type".into(), Json::String(item.object.clone()));
            attrs.insert("url".into(), Json::String(item.url.clone()));

            let inner_blocks = if let Some(children) = by_parent.get(&item.id) {
                Self::to_blocks(children, by_parent)
            } else {
                Vec::new()
            };

            out.push(NavBlock {
                block_name,
                attrs,
                inner_blocks,
            });
        }
        out
    }
}

struct NavBlock {
    block_name: &'static str,
    attrs: Map<String, Json>,
    inner_blocks: Vec<NavBlock>,
}

fn serialize_nav_block(block: NavBlock) -> String {
    let short_name = block
        .block_name
        .strip_prefix("core/")
        .unwrap_or(block.block_name);
    // Filter out null values matching serialize_block_attributes() behavior?
    // Wait: PHP serialize_block preserves null values in JSON! Let's encode as-is.
    let attrs_json = serde_json::to_string(&block.attrs).unwrap_or_default();
    if block.inner_blocks.is_empty() {
        format!("<!-- wp:{short_name} {attrs_json} /-->")
    } else {
        let inner: String = block
            .inner_blocks
            .into_iter()
            .map(serialize_nav_block)
            .collect();
        format!("<!-- wp:{short_name} {attrs_json} -->{inner}<!-- /wp:{short_name} -->")
    }
}
