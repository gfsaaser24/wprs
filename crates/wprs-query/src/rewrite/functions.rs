//! Global wrappers from pinned `wp-includes/rewrite.php` that edit the
//! `$wp_rewrite` tag and permastruct tables and `$wp->public_query_vars`.

use crate::rewrite::Rewrite;
use wprs_php::Value;

/// `add_rewrite_tag( $tag, $regex, $query = '' )`.
pub fn add_rewrite_tag(
    rw: &mut Rewrite,
    public_query_vars: &mut Vec<String>,
    tag: &str,
    regex: &str,
    query: &str,
) {
    let bytes = tag.as_bytes();
    if bytes.len() < 3 || bytes[0] != b'%' || bytes[bytes.len() - 1] != b'%' {
        return;
    }
    let mut query = query.to_string();
    if query.is_empty() || query == "0" {
        let qv = tag.trim_matches('%').to_string();
        if !public_query_vars.contains(&qv) {
            public_query_vars.push(qv.clone());
        }
        query = format!("{qv}=");
    }
    rw.add_rewrite_tag(tag, regex, &query);
}

/// `remove_rewrite_tag( $tag )`.
pub fn remove_rewrite_tag(rw: &mut Rewrite, tag: &str) {
    rw.remove_rewrite_tag(tag);
}

/// `add_permastruct( $name, $struct, $args = array() )`; only the `with_front` and
/// `ep_mask` arguments reach the Rust permastruct table.
pub fn add_permastruct(rw: &mut Rewrite, name: &str, structure: &str, args: &Value) {
    let (with_front, ep_mask) = match args {
        Value::Array(a) => (
            a.get_bytes(b"with_front").is_none_or(Value::to_bool),
            a.get_bytes(b"ep_mask").map_or(0, Value::to_int),
        ),
        // Back-compat: the old signature passed $with_front as the third argument.
        other => (other.to_bool(), 0),
    };
    rw.add_permastruct_args(name, structure, with_front, ep_mask as u32);
}

/// `remove_permastruct( $name )`.
pub fn remove_permastruct(rw: &mut Rewrite, name: &str) {
    rw.remove_permastruct(name);
}

/// The `$wp_rewrite` tables `add_rewrite_rule()` and `add_rewrite_endpoint()` write.
#[derive(Debug, Default, Clone)]
pub struct RewriteExtras {
    /// `$extra_rules`, in insertion order.
    pub extra_rules: Vec<(String, String)>,
    /// `$extra_rules_top`.
    pub extra_rules_top: Vec<(String, String)>,
    /// `$non_wp_rules`.
    pub non_wp_rules: Vec<(String, String)>,
    /// `$endpoints`: `(places, name, query_var)`.
    pub endpoints: Vec<(i64, String, Value)>,
}

fn set_rule(rules: &mut Vec<(String, String)>, regex: &str, query: &str) {
    match rules.iter_mut().find(|(k, _)| k == regex) {
        Some(slot) => slot.1 = query.to_string(),
        None => rules.push((regex.to_string(), query.to_string())),
    }
}

/// `add_rewrite_rule( $regex, $query, $after = 'bottom' )` for a string `$query`
/// (an array query is turned into one with `add_query_arg()` by the caller).
pub fn add_rewrite_rule(extras: &mut RewriteExtras, regex: &str, query: &str, after: &str) {
    let index = query.find('?').unwrap_or(query.len());
    let external = &query[..index] != "index.php";
    if external {
        set_rule(&mut extras.non_wp_rules, regex, query);
    } else if after == "bottom" {
        set_rule(&mut extras.extra_rules, regex, query);
    } else {
        set_rule(&mut extras.extra_rules_top, regex, query);
    }
}

/// `add_rewrite_endpoint( $name, $places, $query_var = true )`.
pub fn add_rewrite_endpoint(
    extras: &mut RewriteExtras,
    public_query_vars: &mut Vec<String>,
    name: &str,
    places: i64,
    query_var: &Value,
) {
    let query_var = if matches!(query_var, Value::Bool(true) | Value::Null) {
        Value::String(name.as_bytes().to_vec())
    } else {
        query_var.clone()
    };
    extras
        .endpoints
        .push((places, name.to_string(), query_var.clone()));
    if query_var.to_bool() {
        let qv = String::from_utf8_lossy(&query_var.to_string_bytes()).into_owned();
        if !public_query_vars.contains(&qv) {
            public_query_vars.push(qv);
        }
    }
}
