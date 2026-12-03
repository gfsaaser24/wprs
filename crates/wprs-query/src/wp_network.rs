//! `wp-includes/class-wp-network.php`: `WP_Network`.

use crate::{QueryContext, QueryError, key, text, wp_network_query::NetworkQuery};
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};

fn str_val(v: Option<&Value>) -> String {
    v.map(|x| String::from_utf8_lossy(&x.to_string_bytes()).into_owned())
        .unwrap_or_default()
}

fn ucfirst(s: &str) -> String {
    let mut bytes = s.as_bytes().to_vec();
    if let Some(first) = bytes.first_mut() {
        *first = first.to_ascii_uppercase();
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// `WP_Network`.
#[derive(Debug, Clone)]
pub struct WpNetwork {
    id: i64,
    pub domain: String,
    pub path: String,
    blog_id: String,
    pub cookie_domain: String,
    pub site_name: String,
    pub extra: PhpArray,
}

impl WpNetwork {
    /// `WP_Network::__construct( $network )`.
    pub fn new<C: QueryContext>(ctx: &mut C, network: &PhpArray) -> Result<Self, QueryError> {
        let mut this = Self {
            id: 0,
            domain: String::new(),
            path: String::new(),
            blog_id: "0".to_string(),
            cookie_domain: String::new(),
            site_name: String::new(),
            extra: PhpArray::new(),
        };
        for (k, v) in network.iter() {
            let name = match k {
                Key::Int(i) => i.to_string(),
                Key::String(s) => String::from_utf8_lossy(s).into_owned(),
            };
            this.set_prop(&name, v.clone());
        }
        this.set_site_name(ctx)?;
        this.set_cookie_domain();
        Ok(this)
    }

    /// `WP_Network::get_instance( $network_id )`.
    pub fn get_instance<C: QueryContext>(
        ctx: &mut C,
        network_id: i64,
    ) -> Result<Option<Self>, QueryError> {
        if network_id == 0 {
            return Ok(None);
        }
        let cache_key = Value::Int(network_id);
        if let Ok(lookup) = ctx.cache().get(&cache_key, b"networks", false)
            && lookup.found
        {
            return match lookup.value {
                Value::Int(_) => Ok(None),
                Value::Array(arr) => Ok(Some(Self::new(ctx, &arr)?)),
                _ => Ok(None),
            };
        }
        let site_table = format!("{}site", ctx.base_prefix());
        let rows = ctx.query_rows(&format!(
            "SELECT * FROM {site_table} WHERE id = {network_id} LIMIT 1"
        ))?;
        let Some(row) = rows.first() else {
            let _ = ctx.cache().add(&cache_key, Value::Int(-1), b"networks", 0);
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
            .add(&cache_key, Value::Array(arr.clone()), b"networks", 0);
        Ok(Some(Self::new(ctx, &arr)?))
    }

    /// `WP_Network::__get( $key )`.
    pub fn get_prop<C: QueryContext>(
        &mut self,
        ctx: &mut C,
        prop: &str,
    ) -> Result<Value, QueryError> {
        match prop {
            "id" => Ok(Value::Int(self.id)),
            "blog_id" => {
                let main_id = self.get_main_site_id(ctx)?;
                Ok(text(main_id.to_string().as_bytes()))
            }
            "site_id" => {
                let main_id = self.get_main_site_id(ctx)?;
                Ok(Value::Int(main_id))
            }
            "domain" => Ok(text(self.domain.as_bytes())),
            "path" => Ok(text(self.path.as_bytes())),
            "cookie_domain" => Ok(text(self.cookie_domain.as_bytes())),
            "site_name" => Ok(text(self.site_name.as_bytes())),
            _ => Ok(self.extra.get(&key(prop)).cloned().unwrap_or(Value::Null)),
        }
    }

    /// `WP_Network::__isset( $key )`.
    pub fn isset_prop(&self, prop: &str) -> bool {
        matches!(prop, "id" | "blog_id" | "site_id")
    }

    /// `WP_Network::__set( $key, $value )`.
    pub fn set_prop(&mut self, prop: &str, value: Value) {
        match prop {
            "id" => self.id = value.to_int(),
            "blog_id" | "site_id" => self.blog_id = str_val(Some(&value)),
            "domain" => self.domain = str_val(Some(&value)),
            "path" => self.path = str_val(Some(&value)),
            "cookie_domain" => self.cookie_domain = str_val(Some(&value)),
            "site_name" => self.site_name = str_val(Some(&value)),
            _ => {
                self.extra.insert(key(prop), value);
            }
        }
    }

    /// `WP_Network::get_main_site_id()`.
    pub fn get_main_site_id<C: QueryContext>(&mut self, ctx: &mut C) -> Result<i64, QueryError> {
        let filtered = apply_filters(ctx, "pre_get_main_site_id", Value::Null, &[Value::Null]);
        let pre_id = filtered.to_int();
        if pre_id > 0 {
            return Ok(pre_id);
        }
        let current = Value::String(self.blog_id.as_bytes().to_vec()).to_int();
        if current > 0 {
            return Ok(current);
        }
        let main_site = wprs_options::site::get_network(
            ctx,
            &Value::Int(self.id),
            "main_site",
            Value::Bool(false),
        )?;
        let main_site_id = if matches!(main_site, Value::Bool(false)) {
            let mut qargs = PhpArray::new();
            qargs.insert(key("fields"), text(b"ids"));
            qargs.insert(key("number"), Value::Int(1));
            qargs.insert(key("domain"), text(self.domain.as_bytes()));
            qargs.insert(key("path"), text(self.path.as_bytes()));
            qargs.insert(key("network_id"), Value::Int(self.id));
            let sq = crate::wp_site_query::SiteQuery::new(ctx, Some(&Value::Array(qargs)))?;
            let id = match sq.sites {
                Value::Array(a) => a.iter().next().map(|(_, v)| v.to_int()).unwrap_or(0),
                _ => 0,
            };
            let _ = wprs_options::site::update_network(
                ctx,
                &Value::Int(self.id),
                "main_site",
                Value::Int(id),
            );
            id
        } else {
            main_site.to_int()
        };
        self.blog_id = main_site_id.to_string();
        Ok(main_site_id)
    }

    /// `WP_Network::_set_site_name()`.
    pub fn set_site_name<C: QueryContext>(&mut self, ctx: &mut C) -> Result<(), QueryError> {
        if !self.site_name.is_empty() {
            return Ok(());
        }
        let default = ucfirst(&self.domain);
        let val = wprs_options::site::get_network(
            ctx,
            &Value::Int(self.id),
            "site_name",
            text(default.as_bytes()),
        )?;
        self.site_name = str_val(Some(&val));
        Ok(())
    }

    /// `WP_Network::_set_cookie_domain()`.
    pub fn set_cookie_domain(&mut self) {
        if !self.cookie_domain.is_empty() {
            return;
        }
        // PHP parse_url( $this->domain, PHP_URL_HOST ) returns host when a scheme or // is present, else null.
        let parsed_host = if let Some(idx) = self.domain.find("://") {
            let rest = &self.domain[idx + 3..];
            let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
            let host_port = authority.rsplit('@').next().unwrap_or(authority);
            let host = host_port.split(':').next().unwrap_or("");
            if host.is_empty() {
                None
            } else {
                Some(host.to_string())
            }
        } else if let Some(rest) = self.domain.strip_prefix("//") {
            let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
            let host_port = authority.rsplit('@').next().unwrap_or(authority);
            let host = host_port.split(':').next().unwrap_or("");
            if host.is_empty() {
                None
            } else {
                Some(host.to_string())
            }
        } else {
            None
        };
        let mut cd = parsed_host.unwrap_or_else(|| self.domain.clone());
        if let Some(stripped) = cd.strip_prefix("www.") {
            cd = stripped.to_string();
        }
        self.cookie_domain = cd;
    }

    /// `WP_Network::get_by_path( $domain = '', $path = '', $segments = null )`.
    pub fn get_by_path<C: QueryContext>(
        ctx: &mut C,
        domain: &str,
        path: &str,
        segments: Option<i64>,
    ) -> Result<Value, QueryError> {
        let mut domains = vec![domain.to_string()];
        let mut pieces: Vec<&str> = domain.split('.').collect();
        while !pieces.is_empty() {
            let first = pieces.remove(0);
            if first.is_empty() {
                break;
            }
            if !pieces.is_empty() {
                domains.push(pieces.join("."));
            }
        }

        let mut path_segments: Vec<&str> = path
            .trim_matches('/')
            .split('/')
            .filter(|s| !s.is_empty())
            .collect();
        let seg_val = segments.map(Value::Int).unwrap_or(Value::Null);
        let seg_filtered = apply_filters(
            ctx,
            "network_by_path_segments_count",
            seg_val,
            &[text(domain.as_bytes()), text(path.as_bytes())],
        );
        let eff_segments = match seg_filtered {
            Value::Null => None,
            ref v => Some(v.to_int().max(0) as usize),
        };
        if let Some(limit) = eff_segments
            && path_segments.len() > limit
        {
            path_segments.truncate(limit);
        }

        let mut paths = Vec::new();
        while !path_segments.is_empty() {
            paths.push(format!("/{}/", path_segments.join("/")));
            path_segments.pop();
        }
        paths.push("/".to_string());

        let mut paths_arr = PhpArray::new();
        for (i, p) in paths.iter().enumerate() {
            paths_arr.insert(Key::Int(i as i64), text(p.as_bytes()));
        }
        let pre = apply_filters(
            ctx,
            "pre_get_network_by_path",
            Value::Null,
            &[
                text(domain.as_bytes()),
                text(path.as_bytes()),
                seg_filtered,
                Value::Array(paths_arr.clone()),
            ],
        );
        if !matches!(pre, Value::Null) {
            return Ok(pre);
        }

        let mut domains_arr = PhpArray::new();
        for (i, d) in domains.iter().enumerate() {
            domains_arr.insert(Key::Int(i as i64), text(d.as_bytes()));
        }
        let mut orderby_arr = PhpArray::new();
        orderby_arr.insert(key("domain_length"), text(b"DESC"));
        orderby_arr.insert(key("path_length"), text(b"DESC"));
        let mut qargs = PhpArray::new();
        qargs.insert(key("orderby"), Value::Array(orderby_arr));
        qargs.insert(key("domain__in"), Value::Array(domains_arr));
        qargs.insert(key("path__in"), Value::Array(paths_arr));

        let nq = NetworkQuery::new(ctx, Some(&Value::Array(qargs)))?;
        let Value::Array(networks) = nq.networks else {
            return Ok(Value::Bool(false));
        };
        for (_, item) in networks.iter() {
            let Value::Array(net) = item else { continue };
            let net_domain = str_val(net.get(&key("domain")));
            let net_path = str_val(net.get(&key("path")));
            if (net_domain == domain || format!("www.{net_domain}") == domain)
                && paths.iter().any(|p| p == &net_path)
            {
                let full = Self::new(ctx, net)?;
                return Ok(Value::Array(full.to_summary()));
            }
            if net_path == "/" {
                let full = Self::new(ctx, net)?;
                return Ok(Value::Array(full.to_summary()));
            }
        }
        Ok(Value::Bool(false))
    }

    pub fn to_summary(&self) -> PhpArray {
        let mut out = PhpArray::new();
        out.insert(key("id"), Value::Int(self.id));
        out.insert(key("domain"), text(self.domain.as_bytes()));
        out.insert(key("path"), text(self.path.as_bytes()));
        out.insert(key("cookie_domain"), text(self.cookie_domain.as_bytes()));
        out.insert(key("site_name"), text(self.site_name.as_bytes()));
        out
    }
}
