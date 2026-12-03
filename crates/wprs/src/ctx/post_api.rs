use crate::*;
use wprs_php::{Key, PhpArray, Value, decode_stored};
use wprs_query::QueryContext as _;

impl wprs_model::post_read::PostApiContext for Ctx {
    fn user_can_richedit(&mut self) -> bool {
        // vars.php sets `$is_gecko`, `$is_chrome`, ... from the request's user
        // agent; outside an HTTP request none is set, so `$wp_rich_edit` stays
        // false whoever the user is. Only the filter can change it.
        wprs_hooks::apply_filters(self, "user_can_richedit", Value::Bool(false), &[]).to_bool()
    }

    fn get_post_instance(&mut self, id: i64) -> Option<Value> {
        if id <= 0 {
            return None;
        }
        let row = wprs_query::cache::get_post(self, id).ok()??;
        Some(wprs_query::post_functions::wp_post_value(&row))
    }

    fn get_post_meta_single(&mut self, id: i64, key: &[u8]) -> Value {
        let prefix = self.database.prefix().to_string();
        let escaped = String::from_utf8_lossy(&wprs_db::esc_sql(key)).into_owned();
        let rows = self
            .query_column(&format!(
                "SELECT meta_value FROM {prefix}postmeta WHERE post_id = {id} AND meta_key = '{escaped}' ORDER BY meta_id LIMIT 1"
            ))
            .unwrap_or_default();
        rows.first()
            .map_or(Value::String(Vec::new()), |raw| decode_stored(raw))
    }

    fn get_post_meta_all(&mut self, id: i64) -> PhpArray {
        let prefix = self.database.prefix().to_string();
        let rows = self
            .query_rows(&format!(
                "SELECT meta_key, meta_value FROM {prefix}postmeta WHERE post_id = {id} ORDER BY meta_id"
            ))
            .unwrap_or_default();
        let mut all = PhpArray::new();
        for row in rows {
            let cell = |name: &str| {
                row.iter()
                    .find(|(column, _)| column == name)
                    .and_then(|(_, value)| value.clone())
                    .unwrap_or_default()
            };
            let slot = Key::from_bytes(cell("meta_key"));
            let mut list = match all.get(&slot) {
                Some(Value::Array(list)) => list.clone(),
                _ => PhpArray::new(),
            };
            let next = list.iter().count() as i64;
            list.insert(Key::Int(next), Value::String(cell("meta_value")));
            all.insert(slot, Value::Array(list));
        }
        all
    }

    fn global_post(&mut self) -> Option<Value> {
        None
    }
}
