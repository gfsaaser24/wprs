//! Registry-derived block editor data for the active bundled theme,
//! generated from the pinned reference by `harness/php/block-editor-data.php`
//! (the same generated-table approach as the asset registry and REST route
//! data): get_block_editor_server_block_settings(), the registered block
//! bindings sources and get_block_bindings_supported_attributes().
use std::sync::OnceLock;

pub fn get() -> &'static serde_json::Value {
    static DATA: OnceLock<serde_json::Value> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../data/block-editor-data.json"))
            .expect("pinned block editor data")
    })
}
