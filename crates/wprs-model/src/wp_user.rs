//! `WP_User` object model (`wp-includes/class-wp-user.php`).
//!
//! Covers `__construct`, `init`, `__set`, `__unset`, `__call`, `_init_caps`,
//! `for_blog`, `for_site`, `get_caps_data`, `get_site_id`, `get_role_caps`,
//! and `level_reduction`.

use std::collections::BTreeMap;
use wprs_hooks::{HookContext, deprecated_argument, deprecated_function};
use wprs_php::{Key, PhpArray, Value, pcre::preg_match};

/// Data lookup and user-meta provider for `WP_User`.
pub trait UserObjectStore {
    /// `wpdb::get_blog_prefix( $site_id )`.
    fn blog_prefix(&self, site_id: i64) -> String;
    /// `get_current_blog_id()`.
    fn current_blog_id(&self) -> i64;
    /// `WP_User::get_data_by( $field, $value )` returning user row fields.
    fn get_data_by(&self, field: &str, value: &Value) -> Option<PhpArray>;
    /// `get_user_meta( $user_id, $key, true )`.
    fn get_user_meta_single(&self, user_id: i64, key: &str) -> Value;
    /// `wp_roles()->is_role( $role )` and `wp_roles()->get_role( $role )->capabilities`.
    fn role_capabilities(&self, role: &str) -> Option<BTreeMap<String, bool>>;
}

/// `WP_User` object state (`wp-includes/class-wp-user.php`).
#[derive(Debug, Clone, Default)]
pub struct WpUserObject {
    pub data: PhpArray,
    pub id: i64,
    pub caps: PhpArray,
    pub cap_key: String,
    pub roles: Vec<String>,
    pub allcaps: PhpArray,
    pub filter: Option<String>,
    pub site_id: i64,
}

/// Input accepted by `WP_User::__construct( $id = 0, $name = '', $site_id = 0 )`.
#[derive(Debug, Clone)]
pub enum UserConstructArg {
    /// A numeric or string `$id` (or `0` when omitted).
    Scalar(Value),
    /// An existing `WP_User` instance or raw `stdClass` row object.
    Object(PhpArray),
}

fn php_is_numeric(v: &Value) -> bool {
    match v {
        Value::Int(_) | Value::Float(_) => true,
        Value::String(bytes) => {
            let Ok(s) = std::str::from_utf8(bytes) else {
                return false;
            };
            let t = s.trim();
            !t.is_empty() && t.parse::<f64>().is_ok()
        }
        _ => false,
    }
}

impl WpUserObject {
    /// `WP_User::__construct( $id = 0, $name = '', $site_id = 0 )`.
    pub fn construct<S: UserObjectStore>(
        store: &S,
        id: UserConstructArg,
        mut name: Value,
        site_id: i64,
    ) -> Self {
        let mut user = Self::default();
        match id {
            UserConstructArg::Object(data) => {
                user.init(store, data, site_id);
                return user;
            }
            UserConstructArg::Scalar(mut id_val) => {
                if id_val.to_bool() && !php_is_numeric(&id_val) {
                    name = id_val;
                    id_val = Value::Int(0);
                }
                let data = if id_val.to_bool() {
                    store.get_data_by("id", &id_val)
                } else {
                    store.get_data_by("login", &name)
                };
                if let Some(row) = data {
                    user.init(store, row, site_id);
                }
            }
        }
        user
    }

    /// `WP_User::init( $data, $site_id = 0 )`.
    pub fn init<S: UserObjectStore>(&mut self, store: &S, mut data: PhpArray, site_id: i64) {
        let id_key = Key::String(b"ID".to_vec());
        if data.get(&id_key).is_none() || matches!(data.get(&id_key), Some(Value::Null)) {
            data.insert(id_key.clone(), Value::Int(0));
        }
        self.id = data.get(&id_key).map(Value::to_int).unwrap_or(0);
        self.data = data;
        self.for_site(store, site_id);
    }

    /// `WP_User::__set( $key, $value )`.
    pub fn magic_set<C: HookContext>(&mut self, ctx: &mut C, key: &str, value: Value) {
        if key == "id" {
            deprecated_argument(
                ctx,
                b"WP_User->id",
                b"2.1.0",
                b"Use <code>WP_User->ID</code> instead.",
                false,
            );
            self.id = value.to_int();
            return;
        }
        self.data
            .insert(Key::from_bytes(key.as_bytes().to_vec()), value);
    }

    /// `WP_User::__unset( $key )`.
    pub fn magic_unset<C: HookContext>(&mut self, ctx: &mut C, key: &str) {
        if key == "id" {
            deprecated_argument(
                ctx,
                b"WP_User->id",
                b"2.1.0",
                b"Use <code>WP_User->ID</code> instead.",
                false,
            );
        }
        let k = Key::from_bytes(key.as_bytes().to_vec());
        if self.data.get(&k).is_some_and(|v| !matches!(v, Value::Null)) {
            self.data.remove(&k);
        }
    }

    /// `WP_User::__call( $name, $arguments )`.
    pub fn magic_call<C: HookContext, S: UserObjectStore>(
        &mut self,
        ctx: &mut C,
        store: &S,
        name: &str,
        arguments: &[Value],
    ) -> Value {
        if name == "_init_caps" {
            let cap_key = arguments
                .first()
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            self.init_caps(ctx, store, &cap_key);
            return Value::Null;
        }
        Value::Bool(false)
    }

    /// `WP_User::_init_caps( $cap_key = '' )`.
    pub fn init_caps<C: HookContext, S: UserObjectStore>(
        &mut self,
        ctx: &mut C,
        store: &S,
        cap_key: &str,
    ) {
        deprecated_function(
            ctx,
            b"WP_User::_init_caps",
            b"4.9.0",
            b"WP_User::for_site()",
            false,
        );
        if cap_key.is_empty() || cap_key == "0" {
            self.cap_key = format!("{}capabilities", store.blog_prefix(self.site_id));
        } else {
            self.cap_key = cap_key.to_string();
        }
        self.caps = self.get_caps_data(store);
        self.get_role_caps(store);
    }

    /// `WP_User::for_blog( $blog_id = 0 )`.
    pub fn for_blog<C: HookContext, S: UserObjectStore>(
        &mut self,
        ctx: &mut C,
        store: &S,
        blog_id: i64,
    ) {
        deprecated_function(
            ctx,
            b"WP_User::for_blog",
            b"4.9.0",
            b"WP_User::for_site()",
            false,
        );
        self.for_site(store, blog_id);
    }

    /// `WP_User::for_site( $site_id = 0 )`.
    pub fn for_site<S: UserObjectStore>(&mut self, store: &S, site_id: i64) {
        if site_id != 0 {
            self.site_id = site_id.unsigned_abs() as i64;
        } else {
            self.site_id = store.current_blog_id();
        }
        self.cap_key = format!("{}capabilities", store.blog_prefix(self.site_id));
        self.caps = self.get_caps_data(store);
        self.get_role_caps(store);
    }

    /// `WP_User::get_site_id()`.
    pub fn get_site_id(&self) -> i64 {
        self.site_id
    }

    /// `WP_User::get_caps_data()`.
    pub fn get_caps_data<S: UserObjectStore>(&self, store: &S) -> PhpArray {
        match store.get_user_meta_single(self.id, &self.cap_key) {
            Value::Array(arr) => arr,
            _ => PhpArray::new(),
        }
    }

    /// `WP_User::get_role_caps()`.
    pub fn get_role_caps<S: UserObjectStore>(&mut self, store: &S) -> PhpArray {
        self.roles.clear();
        for (k, _) in self.caps.iter() {
            let role_name = match k {
                Key::Int(i) => i.to_string(),
                Key::String(s) => String::from_utf8_lossy(s).into_owned(),
            };
            if store.role_capabilities(&role_name).is_some() {
                self.roles.push(role_name);
            }
        }
        let mut allcaps = PhpArray::new();
        for role in &self.roles {
            if let Some(rcaps) = store.role_capabilities(role) {
                for (cap, grant) in rcaps {
                    allcaps.insert(Key::from_bytes(cap.into_bytes()), Value::Bool(grant));
                }
            }
        }
        for (k, v) in self.caps.iter() {
            allcaps.insert(k.clone(), v.clone());
        }
        self.allcaps = allcaps.clone();
        allcaps
    }

    /// `WP_User::level_reduction( $max, $item )`.
    pub fn level_reduction(max_level: i64, item: &[u8]) -> i64 {
        if let Ok(Some(groups)) = preg_match(b"/^level_(10|[0-9])$/i", item)
            && let Some(Some((s, e))) = groups.get(1)
            && let Ok(text) = std::str::from_utf8(&item[*s..*e])
            && let Ok(level) = text.parse::<i64>()
        {
            return max_level.max(level);
        }
        max_level
    }
}
