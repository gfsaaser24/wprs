//! Request-local state from wp-admin/includes/class-wp-screen.php.
use super::page::sanitize_html_class_bytes;
use wprs_php::{Key, PhpArray, Value};

/// The current single-site admin screen and its registered preferences.
#[derive(Default)]
pub(crate) struct Screen {
    pub id: String,
    pub base: String,
    pub post_type: String,
    pub taxonomy: String,
    pub parent_file: String,
    pub parent_base: String,
    /// The rendered screen options form contents.
    pub options: Option<String>,
    is_site_admin: bool,
    block_editor: bool,
    registered_options: PhpArray,
    help_tabs: PhpArray,
    help_sidebar: String,
    screen_reader_content: PhpArray,
}

impl Screen {
    pub fn site_admin() -> Self {
        Self {
            is_site_admin: true,
            ..Self::default()
        }
    }

    pub fn in_admin(&self, admin: Option<&str>) -> bool {
        self.is_site_admin && matches!(admin, None | Some("" | "0" | "site"))
    }

    pub fn is_block_editor(&self) -> bool {
        self.block_editor
    }

    pub fn set_block_editor(&mut self, set: bool) {
        self.block_editor = set;
    }

    pub fn set_parentage(&mut self, parent_file: &str) {
        self.parent_file = parent_file.into();
        let base = parent_file
            .split_once('?')
            .map_or(parent_file, |(base, _)| base);
        self.parent_base = base.replace(".php", "");
    }

    pub fn add_option(&mut self, option: &str, args: Value) {
        self.registered_options.insert(key(option), args);
    }

    pub fn remove_option(&mut self, option: &str) {
        self.registered_options.remove(&key(option));
    }

    pub fn remove_options(&mut self) {
        self.registered_options = PhpArray::new();
    }

    pub fn get_options(&self) -> &PhpArray {
        &self.registered_options
    }

    pub fn get_option(&self, option: &str, field: Option<&str>) -> Option<Value> {
        let value = self.get_options().get_bytes(option.as_bytes())?;
        let result = match field {
            None | Some("" | "0") => Some(value.clone()),
            Some(field) => match value {
                Value::Array(args) => args.get_bytes(field.as_bytes()).cloned(),
                Value::String(bytes) => {
                    let mut index = field.trim().parse::<i64>().ok()?;
                    if index < 0 {
                        index += bytes.len() as i64;
                    }
                    bytes
                        .get(usize::try_from(index).ok()?)
                        .map(|b| Value::String(vec![*b]))
                }
                _ => None,
            },
        };
        result.filter(|v| *v != Value::Null)
    }

    pub fn get_help_tabs(&self) -> Vec<&PhpArray> {
        let mut tabs: Vec<_> = self
            .help_tabs
            .iter()
            .filter_map(|(_, value)| match value {
                Value::Array(args) => Some(args),
                _ => None,
            })
            .collect();
        tabs.sort_by_cached_key(|args| priority(args.get_bytes(b"priority")));
        tabs
    }

    pub fn get_help_tab(&self, id: &str) -> Option<&Value> {
        self.help_tabs.get_bytes(id.as_bytes())
    }

    pub fn add_help_tab(&mut self, args: Value) {
        let mut args = merge_args(
            [
                ("title", Value::Bool(false)),
                ("id", Value::Bool(false)),
                ("content", string("")),
                ("callback", Value::Bool(false)),
                ("priority", Value::Int(10)),
            ],
            args,
        );
        let id = sanitize_html_class_bytes(&args.get_bytes(b"id").unwrap().to_string_bytes());
        if id.is_empty() || id == b"0" || !args.get_bytes(b"title").unwrap().to_bool() {
            return;
        }
        args.insert(key("id"), Value::String(id.clone()));
        self.help_tabs
            .insert(Key::from_bytes(id), Value::Array(args));
    }

    pub fn add_help(&mut self, (id, title, content): (String, String, String)) {
        let mut args = PhpArray::new();
        for (name, value) in [("id", id), ("title", title), ("content", content)] {
            args.insert(key(name), Value::String(value.into_bytes()));
        }
        self.add_help_tab(Value::Array(args));
    }

    pub fn remove_help_tab(&mut self, id: &str) {
        self.help_tabs.remove(&key(id));
    }

    pub fn remove_help_tabs(&mut self) {
        self.help_tabs = PhpArray::new();
    }

    pub fn get_help_sidebar(&self) -> &str {
        &self.help_sidebar
    }

    pub fn set_help_sidebar(&mut self, content: String) {
        self.help_sidebar = content;
    }

    pub fn get_screen_reader_content(&self) -> &PhpArray {
        &self.screen_reader_content
    }

    pub fn get_screen_reader_text(&self, name: &str) -> Option<&Value> {
        self.get_screen_reader_content()
            .get_bytes(name.as_bytes())
            .filter(|value| **value != Value::Null)
    }

    pub fn set_screen_reader_content(&mut self, args: Value) {
        self.screen_reader_content = merge_args(
            [
                ("heading_views", string("Filter items list")),
                ("heading_pagination", string("Items list navigation")),
                ("heading_list", string("Items list")),
            ],
            args,
        );
    }

    pub fn remove_screen_reader_content(&mut self) {
        self.screen_reader_content = PhpArray::new();
    }

    pub fn render_screen_reader_content(&self, name: &str, tag: &str) -> Vec<u8> {
        let Some(text) = self.get_screen_reader_text(name) else {
            return Vec::new();
        };
        let mut output = format!("<{tag} class='screen-reader-text'>").into_bytes();
        output.extend(text.to_string_bytes());
        output.extend_from_slice(format!("</{tag}>").as_bytes());
        output
    }
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn string(value: &str) -> Value {
    Value::String(value.as_bytes().to_vec())
}

fn merge_args(defaults: impl IntoIterator<Item = (&'static str, Value)>, args: Value) -> PhpArray {
    let mut result = PhpArray::new();
    for (name, value) in defaults {
        result.insert(key(name), value);
    }
    let args = match args {
        Value::Array(args)
        | Value::Object {
            properties: args, ..
        } => args,
        other => wprs_php::functions::parse_str_arrays(&other.to_string_bytes()),
    };
    let mut next = 0;
    for (name, value) in args.iter() {
        let name = match name {
            Key::Int(_) => {
                let name = Key::Int(next);
                next += 1;
                name
            }
            name => name.clone(),
        };
        result.insert(name, value.clone());
    }
    result
}

fn priority(value: Option<&Value>) -> i64 {
    value.map_or(10, Value::to_int)
}
