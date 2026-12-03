//! `wp-includes/class-wp-site.php`: `WP_Site`.

use crate::{QueryContext, QueryError, key, text};
use wprs_hooks::apply_filters;
use wprs_options::OptionsContext;
use wprs_php::{Key, PhpArray, Value};

fn get<'a>(arr: &'a PhpArray, name: &str) -> Option<&'a Value> {
    arr.get(&key(name))
}

fn str_val(v: Option<&Value>) -> String {
    v.map(|x| String::from_utf8_lossy(&x.to_string_bytes()).into_owned())
        .unwrap_or_default()
}

/// `WP_Site`.
#[derive(Debug, Clone)]
pub struct WpSite {
    pub props: PhpArray,
}

impl WpSite {
    fn default_props() -> PhpArray {
        let mut p = PhpArray::new();
        p.insert(key("blog_id"), Value::Null);
        p.insert(key("domain"), text(b""));
        p.insert(key("path"), text(b""));
        p.insert(key("site_id"), text(b"0"));
        p.insert(key("registered"), text(b"0000-00-00 00:00:00"));
        p.insert(key("last_updated"), text(b"0000-00-00 00:00:00"));
        p.insert(key("public"), text(b"1"));
        p.insert(key("archived"), text(b"0"));
        p.insert(key("mature"), text(b"0"));
        p.insert(key("spam"), text(b"0"));
        p.insert(key("deleted"), text(b"0"));
        p.insert(key("lang_id"), text(b"0"));
        p
    }

    /// `WP_Site::__construct( $site )`.
    pub fn new(site: &PhpArray) -> Self {
        let mut props = Self::default_props();
        for (k, v) in site.iter() {
            props.insert(k.clone(), v.clone());
        }
        Self { props }
    }

    /// `WP_Site::get_instance( $site_id )`.
    pub fn get_instance<C: QueryContext>(
        ctx: &mut C,
        site_id: i64,
    ) -> Result<Option<Self>, QueryError> {
        if site_id == 0 {
            return Ok(None);
        }
        let cache_key = Value::Int(site_id);
        if let Ok(lookup) = ctx.cache().get(&cache_key, b"sites", false)
            && lookup.found
        {
            return match lookup.value {
                Value::Int(_) => Ok(None),
                Value::Array(arr) => Ok(Some(Self::new(&arr))),
                _ => Ok(None),
            };
        }
        let blogs_table = format!("{}blogs", ctx.base_prefix());
        let rows = ctx.query_rows(&format!(
            "SELECT * FROM {blogs_table} WHERE blog_id = {site_id} LIMIT 1"
        ))?;
        let Some(row) = rows.first() else {
            let _ = ctx.cache().add(&cache_key, Value::Int(-1), b"sites", 0);
            return Ok(None);
        };
        let mut arr = PhpArray::new();
        for (col, val) in row {
            arr.insert(
                Key::from_bytes(col.as_bytes().to_vec()),
                match val {
                    Some(b) => Value::String(b.clone()),
                    None => Value::Null,
                },
            );
        }
        let _ = ctx
            .cache()
            .add(&cache_key, Value::Array(arr.clone()), b"sites", 0);
        Ok(Some(Self::new(&arr)))
    }

    /// `WP_Site::to_array()`.
    pub fn to_array(&self) -> PhpArray {
        self.props.clone()
    }

    /// `WP_Site::__get( $key )`.
    pub fn get_prop<C: QueryContext + OptionsContext>(
        &self,
        ctx: &mut C,
        prop: &str,
    ) -> Result<Value, QueryError> {
        match prop {
            "id" => Ok(Value::Int(
                get(&self.props, "blog_id").map_or(0, Value::to_int),
            )),
            "network_id" => Ok(Value::Int(
                get(&self.props, "site_id").map_or(0, Value::to_int),
            )),
            _ => {
                if ctx.hooks().did_action("ms_loaded") == 0 {
                    return Ok(Value::Null);
                }
                let details = self.get_details(ctx)?;
                Ok(details.get(&key(prop)).cloned().unwrap_or(Value::Null))
            }
        }
    }

    /// `WP_Site::__isset( $key )`.
    pub fn isset_prop<C: QueryContext + OptionsContext>(
        &self,
        ctx: &mut C,
        prop: &str,
    ) -> Result<bool, QueryError> {
        match prop {
            "id" | "network_id" => Ok(true),
            "blogname" | "siteurl" | "post_count" | "home" => {
                Ok(ctx.hooks().did_action("ms_loaded") > 0)
            }
            _ => {
                if ctx.hooks().did_action("ms_loaded") == 0 {
                    return Ok(false);
                }
                let details = self.get_details(ctx)?;
                Ok(details
                    .get(&key(prop))
                    .is_some_and(|v| !matches!(v, Value::Null)))
            }
        }
    }

    /// `WP_Site::__set( $key, $value )`.
    pub fn set_prop(&mut self, prop: &str, value: Value) {
        match prop {
            "id" => {
                let s = str_val(Some(&value));
                self.props.insert(key("blog_id"), text(s.as_bytes()));
            }
            "network_id" => {
                let s = str_val(Some(&value));
                self.props.insert(key("site_id"), text(s.as_bytes()));
            }
            _ => {
                self.props.insert(key(prop), value);
            }
        }
    }

    /// `WP_Site::get_details()`.
    pub fn get_details<C: QueryContext + OptionsContext>(
        &self,
        ctx: &mut C,
    ) -> Result<PhpArray, QueryError> {
        let blog_id_key = text(str_val(get(&self.props, "blog_id")).as_bytes());
        let mut details = if let Ok(lookup) = ctx.cache().get(&blog_id_key, b"site-details", false)
            && lookup.found
            && let Value::Array(cached) = lookup.value
        {
            cached
        } else {
            let mut d = self.props.clone();
            for opt in ["blogname", "siteurl", "post_count", "home"] {
                let v = wprs_options::get(ctx, opt, None).map_err(|_| QueryError::Database)?;
                d.insert(key(opt), v);
            }
            let _ = ctx
                .cache()
                .set(&blog_id_key, Value::Array(d.clone()), b"site-details", 0);
            d
        };

        let after_blog = apply_filters(ctx, "blog_details", Value::Array(details.clone()), &[]);
        if let Value::Array(a) = after_blog {
            details = a;
        }
        let after_site = apply_filters(ctx, "site_details", Value::Array(details.clone()), &[]);
        if let Value::Array(a) = after_site {
            details = a;
        }
        Ok(details)
    }
}
