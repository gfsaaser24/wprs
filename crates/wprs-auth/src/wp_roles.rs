//! wp-includes/class-wp-roles.php and wp-admin/includes/schema.php::populate_roles.
use wprs_hooks::do_action;
use wprs_options::{OptionError, OptionsContext, OptionsWriteContext};
use wprs_php::{Key, PhpArray, Value};

pub struct RoleState {
    data: Option<PhpArray>,
    pub use_db: bool,
}
impl Default for RoleState {
    fn default() -> Self {
        Self {
            data: None,
            use_db: true,
        }
    }
}
pub trait RoleContext: OptionsContext {
    fn role_state(&mut self) -> &mut RoleState;
    fn role_key(&self) -> String;
}
fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

/// class-wp-roles.php::WP_Roles::for_site/get_roles_data/init_roles. Single-site
/// requests load the option once; failed reads remain retryable.
fn load<C: RoleContext>(ctx: &mut C) -> Result<(), OptionError> {
    if ctx.role_state().data.is_some() {
        return Ok(());
    }
    let name = ctx.role_key();
    let value = wprs_options::get(ctx, &name, Some(Value::Array(PhpArray::new())))?;
    let roles = match value {
        Value::Array(roles) => roles,
        value if !value.to_bool() => PhpArray::new(),
        _ => {
            return Err(OptionError::Unsupported(
                "malformed role option diagnostic adapter",
            ));
        }
    };
    let populated = !roles.is_empty();
    let mut event = None;
    if populated {
        let mut properties = PhpArray::new();
        let mut names = PhpArray::new();
        let mut objects = PhpArray::new();
        for (name, role) in roles.iter() {
            let Value::Array(role) = role else {
                return Err(OptionError::Unsupported(
                    "malformed role entry diagnostic adapter",
                ));
            };
            let (Some(display), Some(caps)) =
                (role.get(&key("name")), role.get(&key("capabilities")))
            else {
                return Err(OptionError::Unsupported(
                    "incomplete role entry diagnostic adapter",
                ));
            };
            names.insert(name.clone(), display.clone());
            let mut fields = PhpArray::new();
            fields.insert(
                key("name"),
                match name {
                    Key::Int(n) => Value::Int(*n),
                    Key::String(s) => Value::String(s.clone()),
                },
            );
            fields.insert(key("capabilities"), caps.clone());
            objects.insert(
                name.clone(),
                Value::Object {
                    class: "WP_Role".into(),
                    properties: fields,
                },
            );
        }
        properties.insert(key("roles"), Value::Array(roles.clone()));
        properties.insert(key("role_objects"), Value::Array(objects));
        properties.insert(key("role_names"), Value::Array(names));
        properties.insert(key("role_key"), Value::String(name.into_bytes()));
        properties.insert(key("use_db"), Value::Bool(ctx.role_state().use_db));
        event = Some(Value::Object {
            class: "WP_Roles".into(),
            properties,
        });
    }
    ctx.role_state().data = Some(roles);
    if let Some(event) = event {
        do_action(ctx, "wp_roles_init", &[event]);
    }

    Ok(())
}
/// class-wp-roles.php::WP_Roles::get_role, exposed as the membership check needed
/// by sanitize_option('default_role'). Object-reference SDK adapters remain open.
pub fn exists<C: RoleContext>(ctx: &mut C, name: &Value) -> Result<bool, OptionError> {
    let name = match name {
        Value::String(s) => Key::from_bytes(s.clone()),
        Value::Int(n) => Key::Int(*n),
        Value::Bool(b) => Key::Int(i64::from(*b)),
        Value::Null => key(""),
        Value::Float(n) if n.is_finite() && n.fract() == 0.0 => Key::Int(name.to_int()),
        _ => {
            return Err(OptionError::Unsupported(
                "role array-key diagnostic adapter",
            ));
        }
    };
    load(ctx)?;
    Ok(ctx
        .role_state()
        .data
        .as_ref()
        .expect("loaded roles")
        .get(&name)
        .is_some_and(|v| !matches!(v, Value::Null)))
}
/// class-wp-roles.php::WP_Roles::get_role(...)->capabilities for a string role
/// name, as WP_User::get_role_caps merges them. Unknown roles yield None.
pub fn capabilities<C: RoleContext>(
    ctx: &mut C,
    role: &[u8],
) -> Result<Option<PhpArray>, OptionError> {
    load(ctx)?;
    let roles = ctx.role_state().data.as_ref().expect("loaded roles");
    Ok(match roles.get(&Key::from_bytes(role.to_vec())) {
        Some(Value::Array(entry)) => match entry.get(&key("capabilities")) {
            Some(Value::Array(caps)) => Some(caps.clone()),
            _ => Some(PhpArray::new()),
        },
        _ => None,
    })
}
fn grant(roles: &mut PhpArray, role: &str, caps: &str) -> Result<(), OptionError> {
    let Some(Value::Array(role)) = roles.get_mut(&key(role)) else {
        return Err(OptionError::Unsupported(
            "malformed role entry diagnostic adapter",
        ));
    };
    let Some(Value::Array(capabilities)) = role.get_mut(&key("capabilities")) else {
        return Err(OptionError::Unsupported(
            "malformed role capability diagnostic adapter",
        ));
    };
    for cap in caps.split_ascii_whitespace() {
        capabilities.insert(key(cap), Value::Bool(true));
    }
    Ok(())
}
/// schema.php::populate_roles and populate_roles_160 through _300. All changes
/// stay request-owned until the source's single final update_option call.
pub fn populate<C: RoleContext + OptionsWriteContext>(ctx: &mut C) -> Result<(), OptionError> {
    load(ctx)?;
    let mut roles = ctx.role_state().data.clone().expect("loaded roles");
    for (name, display) in [
        ("administrator", "Administrator"),
        ("editor", "Editor"),
        ("author", "Author"),
        ("contributor", "Contributor"),
        ("subscriber", "Subscriber"),
    ] {
        if roles
            .get(&key(name))
            .is_none_or(|v| matches!(v, Value::Null))
        {
            let mut fields = PhpArray::new();
            fields.insert(key("name"), Value::String(display.as_bytes().to_vec()));
            fields.insert(key("capabilities"), Value::Array(PhpArray::new()));
            roles.insert(key(name), Value::Array(fields));
        }
    }
    grant(
        &mut roles,
        "administrator",
        "switch_themes edit_themes activate_plugins edit_plugins edit_users edit_files manage_options moderate_comments manage_categories manage_links upload_files import unfiltered_html edit_posts edit_others_posts edit_published_posts publish_posts edit_pages read level_10 level_9 level_8 level_7 level_6 level_5 level_4 level_3 level_2 level_1 level_0",
    )?;
    grant(
        &mut roles,
        "editor",
        "moderate_comments manage_categories manage_links upload_files unfiltered_html edit_posts edit_others_posts edit_published_posts publish_posts edit_pages read level_7 level_6 level_5 level_4 level_3 level_2 level_1 level_0",
    )?;
    grant(
        &mut roles,
        "author",
        "upload_files edit_posts edit_published_posts publish_posts read level_2 level_1 level_0",
    )?;
    grant(&mut roles, "contributor", "edit_posts read level_1 level_0")?;
    grant(&mut roles, "subscriber", "read level_0")?;
    for role in ["administrator", "editor"] {
        grant(
            &mut roles,
            role,
            "edit_others_pages edit_published_pages publish_pages delete_pages delete_others_pages delete_published_pages delete_posts delete_others_posts delete_published_posts delete_private_posts edit_private_posts read_private_posts delete_private_pages edit_private_pages read_private_pages",
        )?;
    }
    grant(&mut roles, "administrator", "delete_users create_users")?;
    grant(&mut roles, "author", "delete_posts delete_published_posts")?;
    grant(&mut roles, "contributor", "delete_posts")?;
    grant(
        &mut roles,
        "administrator",
        "unfiltered_upload edit_dashboard update_plugins delete_plugins install_plugins update_themes install_themes update_core list_users remove_users promote_users edit_theme_options delete_themes export",
    )?;
    ctx.role_state().data = Some(roles.clone());
    if ctx.role_state().use_db {
        wprs_options::update(
            ctx,
            &ctx.role_key(),
            Value::Array(roles),
            &Value::Bool(true),
        )?;
    }
    Ok(())
}
/// class-wp-roles.php::WP_Roles::is_role and get_role($role)->capabilities, as
/// WP_User::get_role_caps reads them: Some(capabilities) only when
/// `role_names[$role]` is set (a non-null display name).
pub fn role_capabilities<C: RoleContext>(
    ctx: &mut C,
    role: &Key,
) -> Result<Option<Value>, OptionError> {
    load(ctx)?;
    let roles = ctx.role_state().data.as_ref().expect("loaded roles");
    Ok(match roles.get(role) {
        Some(Value::Array(entry))
            if entry
                .get(&key("name"))
                .is_some_and(|name| !matches!(name, Value::Null)) =>
        {
            Some(
                entry
                    .get(&key("capabilities"))
                    .cloned()
                    .unwrap_or(Value::Null),
            )
        }
        _ => None,
    })
}

/// `$wp_roles->roles` after WP_Roles::for_site: every role entry in option
/// order (`name` and `capabilities` fields), and whether `use_db` is set.
pub fn all<C: RoleContext>(ctx: &mut C) -> Result<(PhpArray, bool), OptionError> {
    load(ctx)?;
    let state = ctx.role_state();
    Ok((state.data.clone().expect("loaded roles"), state.use_db))
}

fn is_set(roles: &PhpArray, role: &Key) -> bool {
    roles.get(role).is_some_and(|v| !matches!(v, Value::Null))
}

/// Writes `$this->roles` back: `if ( $this->use_db ) update_option( $this->role_key, $this->roles[, $autoload] )`.
fn save<C: RoleContext + OptionsWriteContext>(
    ctx: &mut C,
    roles: PhpArray,
    autoload: &Value,
) -> Result<(), OptionError> {
    ctx.role_state().data = Some(roles.clone());
    if ctx.role_state().use_db {
        let name = ctx.role_key();
        wprs_options::update(ctx, &name, Value::Array(roles), autoload)?;
    }
    Ok(())
}

/// class-wp-roles.php::WP_Roles::add_role. Returns false where the source
/// returns null (an empty or existing role key).
pub fn add_role<C: RoleContext + OptionsWriteContext>(
    ctx: &mut C,
    role: &[u8],
    display_name: Value,
    capabilities: PhpArray,
) -> Result<bool, OptionError> {
    load(ctx)?;
    let mut roles = ctx.role_state().data.clone().expect("loaded roles");
    let name = Key::from_bytes(role.to_vec());
    if role.is_empty() || role == b"0" || is_set(&roles, &name) {
        return Ok(false);
    }
    // wp_is_numeric_array( $capabilities ): array_fill_keys( $capabilities, true ).
    let capabilities = if capabilities.iter().all(|(k, _)| matches!(k, Key::Int(_))) {
        let mut filled = PhpArray::new();
        for (_, cap) in capabilities.iter() {
            let cap = match cap {
                Value::Int(n) => Key::Int(*n),
                Value::String(s) => Key::from_bytes(s.clone()),
                _ => {
                    return Err(OptionError::Unsupported(
                        "a non-scalar capability name in add_role",
                    ));
                }
            };
            filled.insert(cap, Value::Bool(true));
        }
        filled
    } else {
        capabilities
    };
    let mut entry = PhpArray::new();
    entry.insert(key("name"), display_name);
    entry.insert(key("capabilities"), Value::Array(capabilities));
    roles.insert(name, Value::Array(entry));
    save(ctx, roles, &Value::Bool(true))?;
    Ok(true)
}

/// class-wp-roles.php::WP_Roles::remove_role, including the reset of a
/// `default_role` that named it.
pub fn remove_role<C: RoleContext + OptionsWriteContext>(
    ctx: &mut C,
    role: &[u8],
) -> Result<(), OptionError> {
    load(ctx)?;
    let mut roles = ctx.role_state().data.clone().expect("loaded roles");
    let name = Key::from_bytes(role.to_vec());
    if !is_set(&roles, &name) {
        return Ok(());
    }
    roles.remove(&name);
    save(ctx, roles, &Value::Null)?;
    if wprs_options::get(ctx, "default_role", None)? == Value::String(role.to_vec()) {
        wprs_options::update(
            ctx,
            "default_role",
            Value::String(b"subscriber".to_vec()),
            &Value::Null,
        )?;
    }
    Ok(())
}

fn role_caps<'a>(
    roles: &'a mut PhpArray,
    role: &Key,
) -> Result<Option<&'a mut PhpArray>, OptionError> {
    match roles.get_mut(role) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(entry)) => match entry.get_mut(&key("capabilities")) {
            Some(Value::Array(caps)) => Ok(Some(caps)),
            _ => Err(OptionError::Unsupported(
                "malformed role capability diagnostic adapter",
            )),
        },
        Some(_) => Err(OptionError::Unsupported(
            "malformed role entry diagnostic adapter",
        )),
    }
}

/// class-wp-roles.php::WP_Roles::add_cap (WP_Role::add_cap delegates here).
pub fn add_cap<C: RoleContext + OptionsWriteContext>(
    ctx: &mut C,
    role: &[u8],
    cap: &[u8],
    grant: Value,
) -> Result<(), OptionError> {
    load(ctx)?;
    let mut roles = ctx.role_state().data.clone().expect("loaded roles");
    let Some(caps) = role_caps(&mut roles, &Key::from_bytes(role.to_vec()))? else {
        return Ok(());
    };
    caps.insert(Key::from_bytes(cap.to_vec()), grant);
    save(ctx, roles, &Value::Null)
}

/// class-wp-roles.php::WP_Roles::remove_cap (WP_Role::remove_cap delegates here).
pub fn remove_cap<C: RoleContext + OptionsWriteContext>(
    ctx: &mut C,
    role: &[u8],
    cap: &[u8],
) -> Result<(), OptionError> {
    load(ctx)?;
    let mut roles = ctx.role_state().data.clone().expect("loaded roles");
    let Some(caps) = role_caps(&mut roles, &Key::from_bytes(role.to_vec()))? else {
        return Ok(());
    };
    caps.remove(&Key::from_bytes(cap.to_vec()));
    save(ctx, roles, &Value::Null)
}

/// `WP_Role` (`wp-includes/class-wp-role.php`).
#[derive(Debug, Clone)]
pub struct WpRole {
    pub name: Vec<u8>,
    pub capabilities: PhpArray,
}

impl WpRole {
    /// `WP_Role::__construct( $role, $capabilities )`.
    pub fn new(role: Vec<u8>, capabilities: PhpArray) -> Self {
        Self {
            name: role,
            capabilities,
        }
    }

    /// `WP_Role::has_cap( $cap )` with `role_has_cap` filter.
    pub fn has_cap<C: wprs_hooks::HookContext>(&self, ctx: &mut C, cap: &[u8]) -> Value {
        let filtered = wprs_hooks::apply_filters(
            ctx,
            "role_has_cap",
            Value::Array(self.capabilities.clone()),
            &[
                Value::String(cap.to_vec()),
                Value::String(self.name.clone()),
            ],
        );
        if let Value::Array(caps) = filtered
            && let Some(v) = caps.get(&Key::from_bytes(cap.to_vec()))
            && v.to_bool()
        {
            return v.clone();
        }
        Value::Bool(false)
    }

    /// Converts to a `PhpArray` representation (`name`, `capabilities`).
    pub fn to_array(&self) -> PhpArray {
        let mut out = PhpArray::new();
        out.insert(key("name"), Value::String(self.name.clone()));
        out.insert(key("capabilities"), Value::Array(self.capabilities.clone()));
        out
    }
}

/// `WP_Roles` (`wp-includes/class-wp-roles.php`).
#[derive(Debug, Clone)]
pub struct WpRoles {
    pub roles: PhpArray,
    pub role_objects: Vec<(Vec<u8>, WpRole)>,
    pub role_names: PhpArray,
    pub role_key: String,
    pub use_db: bool,
    site_id: i64,
}

impl WpRoles {
    /// `WP_Roles::__construct( $site_id = null )`.
    pub fn new<C: RoleContext>(ctx: &mut C, site_id: Option<i64>) -> Result<Self, OptionError> {
        let mut this = Self {
            roles: PhpArray::new(),
            role_objects: Vec::new(),
            role_names: PhpArray::new(),
            role_key: String::new(),
            use_db: ctx.role_state().use_db,
            site_id: 0,
        };
        this.for_site(ctx, site_id)?;
        Ok(this)
    }

    /// `WP_Roles::__call( $name, $arguments )`.
    pub fn call<C: RoleContext>(&mut self, ctx: &mut C, name: &str) -> Result<Value, OptionError> {
        if name == "_init" {
            self._init(ctx)?;
            return Ok(Value::Null);
        }
        Ok(Value::Bool(false))
    }

    /// `WP_Roles::_init()` (deprecated alias for `for_site()`).
    pub fn _init<C: RoleContext>(&mut self, ctx: &mut C) -> Result<(), OptionError> {
        self.for_site(ctx, None)
    }

    /// `WP_Roles::reinit()` (deprecated alias for `for_site()`).
    pub fn reinit<C: RoleContext>(&mut self, ctx: &mut C) -> Result<(), OptionError> {
        self.for_site(ctx, None)
    }

    /// `WP_Roles::for_site( $site_id = null )`.
    pub fn for_site<C: RoleContext>(
        &mut self,
        ctx: &mut C,
        site_id: Option<i64>,
    ) -> Result<(), OptionError> {
        self.site_id = match site_id {
            Some(id) if id != 0 => id.abs(),
            _ => 1,
        };
        self.role_key = ctx.role_key();
        if !self.roles.is_empty() && !self.use_db {
            return Ok(());
        }
        self.roles = self.get_roles_data(ctx)?;
        self.init_roles(ctx);
        Ok(())
    }

    /// `WP_Roles::get_site_id()`.
    pub fn get_site_id(&self) -> i64 {
        self.site_id
    }

    /// `WP_Roles::get_roles_data()`.
    pub fn get_roles_data<C: RoleContext>(&self, ctx: &mut C) -> Result<PhpArray, OptionError> {
        let value = wprs_options::get(ctx, &self.role_key, Some(Value::Array(PhpArray::new())))?;
        match value {
            Value::Array(arr) => Ok(arr),
            _ => Ok(PhpArray::new()),
        }
    }

    /// `WP_Roles::init_roles()`.
    pub fn init_roles<C: RoleContext>(&mut self, ctx: &mut C) {
        if self.roles.is_empty() {
            return;
        }
        self.role_objects.clear();
        self.role_names = PhpArray::new();
        for (k, entry) in self.roles.iter() {
            let role_bytes = match k {
                Key::Int(n) => n.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            };
            if let Value::Array(arr) = entry {
                let caps = match arr.get(&key("capabilities")) {
                    Some(Value::Array(c)) => c.clone(),
                    _ => PhpArray::new(),
                };
                let display = arr.get(&key("name")).cloned().unwrap_or(Value::Null);
                self.role_objects.push((
                    role_bytes,
                    WpRole::new(
                        match k {
                            Key::Int(n) => n.to_string().into_bytes(),
                            Key::String(s) => s.clone(),
                        },
                        caps,
                    ),
                ));
                self.role_names.insert(k.clone(), display);
            }
        }
        do_action(ctx, "wp_roles_init", &[Value::Null]);
    }

    /// `WP_Roles::get_role( $role )`.
    pub fn get_role(&self, role: &[u8]) -> Option<&WpRole> {
        self.role_objects
            .iter()
            .find(|(name, _)| name.as_slice() == role)
            .map(|(_, obj)| obj)
    }

    /// `WP_Roles::get_names()`.
    pub fn get_names(&self) -> &PhpArray {
        &self.role_names
    }
}

/// `capabilities.php::get_role( $role )` -> `wp_roles()->get_role( $role )`.
pub fn get_role<C: RoleContext>(ctx: &mut C, role: &[u8]) -> Result<Option<WpRole>, OptionError> {
    load(ctx)?;
    let roles = ctx.role_state().data.as_ref().expect("loaded roles");
    let Some(Value::Array(entry)) = roles.get(&Key::from_bytes(role.to_vec())) else {
        return Ok(None);
    };
    let caps = match entry.get(&key("capabilities")) {
        Some(Value::Array(c)) => c.clone(),
        _ => PhpArray::new(),
    };
    Ok(Some(WpRole::new(role.to_vec(), caps)))
}
