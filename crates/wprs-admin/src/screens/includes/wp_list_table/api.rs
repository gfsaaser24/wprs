//! Ports of `wp-admin/includes/class-wp-list-table.php` (`WP_List_Table` methods).

use wprs_formatting::escaping::{EscapeContext, esc_attr};
use wprs_formatting::query_arg::add_query_arg;
use wprs_formatting::url::{UrlContext, esc_url};
use wprs_hooks::HookContext;
use wprs_php::{Key, PhpArray, Value};

use crate::admin::list_table::number as number_format_i18n;
use crate::admin::plugin_api::php_push;
use crate::admin::template_misc_api::{convert_to_screen, submit_button};

const COMPAT_FIELDS: &[&str] = &[
    "_args",
    "_pagination_args",
    "screen",
    "_actions",
    "_pagination",
];

const COMPAT_METHODS: &[&str] = &[
    "set_pagination_args",
    "get_views",
    "get_bulk_actions",
    "bulk_actions",
    "row_actions",
    "months_dropdown",
    "view_switcher",
    "comments_bubble",
    "get_items_per_page",
    "pagination",
    "get_sortable_columns",
    "get_column_info",
    "get_table_classes",
    "display_tablenav",
    "extra_tablenav",
    "single_row_columns",
];

fn php_string(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn sanitize_key(raw: &str) -> String {
    raw.to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_' || *c == '-')
        .collect()
}

fn esc_attr_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_attr(ctx, s.as_bytes())
        .map(|b| php_string(&b))
        .unwrap_or_else(|_| s.to_owned())
}

fn esc_url_str<C: UrlContext + HookContext>(ctx: &mut C, s: &str) -> String {
    esc_url(
        ctx,
        Value::String(s.as_bytes().to_vec()),
        Value::Null,
        Value::String(b"display".to_vec()),
    )
    .map(|b| php_string(&b))
    .unwrap_or_else(|_| s.to_owned())
}

fn strip_tags_simple(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_owned()
}

fn absint(v: &Value) -> i64 {
    match v {
        Value::Int(n) => n.unsigned_abs() as i64,
        Value::Float(f) => (*f as i64).unsigned_abs() as i64,
        Value::Bool(b) => i64::from(*b),
        Value::String(bytes) => {
            let s = String::from_utf8_lossy(bytes);
            let trimmed = s.trim_start();
            let mut end = 0;
            for (i, b) in trimmed.bytes().enumerate() {
                if i == 0 && (b == b'+' || b == b'-') {
                    end = 1;
                } else if b.is_ascii_digit() {
                    end = i + 1;
                } else {
                    break;
                }
            }
            trimmed[..end].parse::<i64>().unwrap_or(0).unsigned_abs() as i64
        }
        _ => 0,
    }
}

/// Request and environment context for `WP_List_Table` methods.
#[derive(Debug, Default)]
pub(crate) struct ListTableEnv {
    pub request: PhpArray,
    pub get: PhpArray,
    pub http_host: String,
    pub request_uri: String,
    pub user_options: PhpArray,
    pub posts_list_mode: String,
    pub cb_counter: i64,
}

/// Port of `WP_List_Table` state and methods.
#[derive(Debug, Default)]
pub(crate) struct WpListTable {
    pub class_name: String,
    pub items: PhpArray,
    pub args: PhpArray,
    pub pagination_args: PhpArray,
    pub screen_id: String,
    pub screen_base: String,
    pub actions: Option<PhpArray>,
    pub pagination_html: String,
    pub modes: PhpArray,
    pub column_headers: Option<PhpArray>,
    // Testable subclass hooks/data
    pub columns: PhpArray,
    pub hidden_columns: PhpArray,
    pub sortable_columns: PhpArray,
    pub views_data: PhpArray,
    pub bulk_actions_data: PhpArray,
    pub default_primary_override: Option<String>,
    pub primary_aria_label_key: Option<String>,
}

impl WpListTable {
    /// Port of `WP_List_Table::__construct`.
    pub(crate) fn construct(class_name: &str, args: &PhpArray) -> Self {
        let screen_arg = args
            .get(&Key::String(b"screen".to_vec()))
            .map(php_string)
            .unwrap_or_default();
        let (screen_id, screen_base) = convert_to_screen(&screen_arg);

        let raw_plural = args
            .get(&Key::String(b"plural".to_vec()))
            .map(php_string)
            .unwrap_or_default();
        let plural = if raw_plural.is_empty() {
            sanitize_key(&screen_base)
        } else {
            sanitize_key(&raw_plural)
        };
        let singular = sanitize_key(
            &args
                .get(&Key::String(b"singular".to_vec()))
                .map(php_string)
                .unwrap_or_default(),
        );
        let ajax = args
            .get(&Key::String(b"ajax".to_vec()))
            .map(Value::to_bool)
            .unwrap_or(false);

        let mut parsed_args = PhpArray::new();
        parsed_args.insert(
            Key::String(b"plural".to_vec()),
            Value::String(plural.into_bytes()),
        );
        parsed_args.insert(
            Key::String(b"singular".to_vec()),
            Value::String(singular.into_bytes()),
        );
        parsed_args.insert(Key::String(b"ajax".to_vec()), Value::Bool(ajax));
        parsed_args.insert(
            Key::String(b"screen".to_vec()),
            if screen_arg.is_empty() {
                Value::Null
            } else {
                Value::String(screen_arg.into_bytes())
            },
        );

        let mut modes = PhpArray::new();
        modes.insert(
            Key::String(b"list".to_vec()),
            Value::String(b"Compact view".to_vec()),
        );
        modes.insert(
            Key::String(b"excerpt".to_vec()),
            Value::String(b"Extended view".to_vec()),
        );

        Self {
            class_name: class_name.to_owned(),
            args: parsed_args,
            screen_id,
            screen_base,
            modes,
            ..Default::default()
        }
    }

    /// Port of `WP_List_Table::__get`.
    pub(crate) fn magic_get(&self, name: &str) -> Value {
        if !COMPAT_FIELDS.contains(&name) {
            return Value::Null;
        }
        match name {
            "_args" => Value::Array(self.args.clone()),
            "_pagination_args" => Value::Array(self.pagination_args.clone()),
            "screen" => {
                let mut a = PhpArray::new();
                a.insert(
                    Key::String(b"id".to_vec()),
                    Value::String(self.screen_id.as_bytes().to_vec()),
                );
                a.insert(
                    Key::String(b"base".to_vec()),
                    Value::String(self.screen_base.as_bytes().to_vec()),
                );
                Value::Array(a)
            }
            "_actions" => match &self.actions {
                Some(a) => Value::Array(a.clone()),
                None => Value::Null,
            },
            "_pagination" => Value::String(self.pagination_html.as_bytes().to_vec()),
            _ => Value::Null,
        }
    }

    /// Port of `WP_List_Table::__set`.
    pub(crate) fn magic_set(&mut self, name: &str, value: Value) -> bool {
        if !COMPAT_FIELDS.contains(&name) {
            return false;
        }
        match name {
            "_args" => {
                if let Value::Array(a) = value {
                    self.args = a;
                }
            }
            "_pagination_args" => {
                if let Value::Array(a) = value {
                    self.pagination_args = a;
                }
            }
            "_actions" => {
                self.actions = match value {
                    Value::Array(a) => Some(a),
                    Value::Null => None,
                    _ => Some(PhpArray::new()),
                };
            }
            "_pagination" => {
                self.pagination_html = php_string(&value);
            }
            _ => {}
        }
        true
    }

    /// Port of `WP_List_Table::__isset`.
    pub(crate) fn magic_isset(&self, name: &str) -> bool {
        if !COMPAT_FIELDS.contains(&name) {
            return false;
        }
        match name {
            "_args" | "_pagination_args" | "screen" => true,
            "_actions" => self.actions.is_some(),
            "_pagination" => !self.pagination_html.is_empty(),
            _ => false,
        }
    }

    /// Port of `WP_List_Table::__unset`.
    pub(crate) fn magic_unset(&mut self, name: &str) -> bool {
        if !COMPAT_FIELDS.contains(&name) {
            return false;
        }
        match name {
            "_args" => self.args = PhpArray::new(),
            "_pagination_args" => self.pagination_args = PhpArray::new(),
            "_actions" => self.actions = None,
            "_pagination" => self.pagination_html.clear(),
            _ => {}
        }
        true
    }

    /// Port of `WP_List_Table::__call`.
    pub(crate) fn magic_call<C: EscapeContext>(
        &mut self,
        ctx: &mut C,
        env: &ListTableEnv,
        name: &str,
        arguments: &[Value],
    ) -> Value {
        if !COMPAT_METHODS.contains(&name) {
            return Value::Bool(false);
        }
        match name {
            "get_views" => Value::Array(self.get_views()),
            "get_bulk_actions" => Value::Array(self.get_bulk_actions()),
            "get_sortable_columns" => Value::Array(self.get_sortable_columns()),
            "get_table_classes" => Value::Array(self.get_table_classes(ctx, env)),
            "get_column_info" => Value::Array(self.get_column_info()),
            "get_items_per_page" => {
                let opt = arguments.first().map(php_string).unwrap_or_default();
                let def = arguments.get(1).map(|v| v.to_int()).unwrap_or(20);
                Value::Int(self.get_items_per_page(env, &opt, def))
            }
            "set_pagination_args" => {
                if let Some(Value::Array(a)) = arguments.first() {
                    self.set_pagination_args(a);
                }
                Value::Null
            }
            "row_actions" => {
                let acts = match arguments.first() {
                    Some(Value::Array(a)) => a.clone(),
                    _ => PhpArray::new(),
                };
                let always = arguments.get(1).map(Value::to_bool).unwrap_or(false);
                Value::String(self.row_actions(env, &acts, always).into_bytes())
            }
            "extra_tablenav" => {
                let which = arguments.first().map(php_string).unwrap_or_default();
                self.extra_tablenav(&which);
                Value::Null
            }
            _ => Value::Null,
        }
    }

    /// Port of `WP_List_Table::set_pagination_args`.
    pub(crate) fn set_pagination_args(&mut self, args: &PhpArray) {
        let mut parsed = PhpArray::new();
        parsed.insert(Key::String(b"total_items".to_vec()), Value::Int(0));
        parsed.insert(Key::String(b"total_pages".to_vec()), Value::Int(0));
        parsed.insert(Key::String(b"per_page".to_vec()), Value::Int(0));
        for (k, v) in args.iter() {
            parsed.insert(k.clone(), v.clone());
        }

        let total_items = parsed
            .get(&Key::String(b"total_items".to_vec()))
            .map(|v| v.to_int())
            .unwrap_or(0);
        let mut total_pages = parsed
            .get(&Key::String(b"total_pages".to_vec()))
            .map(|v| v.to_int())
            .unwrap_or(0);
        let per_page = parsed
            .get(&Key::String(b"per_page".to_vec()))
            .map(|v| v.to_int())
            .unwrap_or(0);

        if total_pages == 0 && per_page > 0 {
            total_pages = (total_items as f64 / per_page as f64).ceil() as i64;
            parsed.insert(
                Key::String(b"total_pages".to_vec()),
                Value::Int(total_pages),
            );
        }

        self.pagination_args = parsed;
    }

    /// Port of `WP_List_Table::get_pagination_arg`.
    pub(crate) fn get_pagination_arg(&self, env: &ListTableEnv, key: &str) -> Value {
        if key == "page" {
            return Value::Int(self.get_pagenum(env));
        }
        self.pagination_args
            .get(&Key::String(key.as_bytes().to_vec()))
            .cloned()
            .unwrap_or(Value::Int(0))
    }

    /// Port of `WP_List_Table::has_items`.
    pub(crate) fn has_items(&self) -> bool {
        !self.items.is_empty()
    }

    /// Port of `WP_List_Table::no_items`.
    pub(crate) fn no_items(&self) -> String {
        "No items found.".to_owned()
    }

    /// Port of `WP_List_Table::get_views_links`.
    pub(crate) fn get_views_links<C: UrlContext + HookContext>(
        &self,
        ctx: &mut C,
        link_data: &PhpArray,
    ) -> PhpArray {
        let mut views_links = PhpArray::new();
        for (view_key, link_val) in link_data.iter() {
            let Value::Array(link) = link_val else {
                continue;
            };
            let url = match link.get(&Key::String(b"url".to_vec())) {
                Some(Value::String(b)) => {
                    let s = String::from_utf8_lossy(b).into_owned();
                    if s.trim().is_empty() {
                        continue;
                    }
                    s
                }
                _ => continue,
            };
            let label = match link.get(&Key::String(b"label".to_vec())) {
                Some(Value::String(b)) => {
                    let s = String::from_utf8_lossy(b).into_owned();
                    if s.trim().is_empty() {
                        continue;
                    }
                    s
                }
                _ => continue,
            };
            let is_current = matches!(
                link.get(&Key::String(b"current".to_vec())),
                Some(Value::Bool(true))
            );
            let current_attr = if is_current {
                " class=\"current\" aria-current=\"page\""
            } else {
                ""
            };
            let html = format!(
                "<a href=\"{}\"{}>{}</a>",
                esc_url_str(ctx, &url),
                current_attr,
                label
            );
            views_links.insert(view_key.clone(), Value::String(html.into_bytes()));
        }
        views_links
    }

    /// Port of `WP_List_Table::get_views`.
    pub(crate) fn get_views(&self) -> PhpArray {
        self.views_data.clone()
    }

    /// Port of `WP_List_Table::views`.
    pub(crate) fn views(&self) -> String {
        let views = self.get_views();
        if views.is_empty() {
            return String::new();
        }
        let mut out = String::from("<ul class='subsubsub'>\n");
        let mut items = Vec::with_capacity(views.iter().count());
        for (k, v) in views.iter() {
            let class = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(i) => i.to_string(),
            };
            items.push(format!("\t<li class='{}'>{}", class, php_string(v)));
        }
        out.push_str(&items.join(" |</li>\n"));
        out.push_str("</li>\n</ul>");
        out
    }

    /// Port of `WP_List_Table::get_bulk_actions`.
    pub(crate) fn get_bulk_actions(&self) -> PhpArray {
        self.bulk_actions_data.clone()
    }

    /// Port of `WP_List_Table::bulk_actions`.
    pub(crate) fn bulk_actions<C: EscapeContext>(&mut self, ctx: &mut C, which: &str) -> String {
        let two = if self.actions.is_none() {
            self.actions = Some(self.get_bulk_actions());
            ""
        } else {
            "2"
        };

        let Some(actions) = self.actions.clone() else {
            return String::new();
        };
        if actions.is_empty() {
            return String::new();
        }

        let mut out = String::new();
        let which_esc = esc_attr_str(ctx, which);
        out.push_str(&format!(
            "<label for=\"bulk-action-selector-{which_esc}\" class=\"screen-reader-text\">Select bulk action</label>"
        ));
        out.push_str(&format!(
            "<select name=\"action{two}\" id=\"bulk-action-selector-{which_esc}\">\n"
        ));
        out.push_str("<option value=\"-1\">Bulk actions</option>\n");

        for (k, v) in actions.iter() {
            let key_str = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(i) => i.to_string(),
            };
            if let Value::Array(sub) = v {
                out.push_str(&format!(
                    "\t<optgroup label=\"{}\">\n",
                    esc_attr_str(ctx, &key_str)
                ));
                for (nk, nv) in sub.iter() {
                    let name_str = match nk {
                        Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                        Key::Int(i) => i.to_string(),
                    };
                    let class = if name_str == "edit" {
                        " class=\"hide-if-no-js\""
                    } else {
                        ""
                    };
                    out.push_str(&format!(
                        "\t\t<option value=\"{}\"{}>{}</option>\n",
                        esc_attr_str(ctx, &name_str),
                        class,
                        php_string(nv)
                    ));
                }
                out.push_str("\t</optgroup>\n");
            } else {
                let class = if key_str == "edit" {
                    " class=\"hide-if-no-js\""
                } else {
                    ""
                };
                out.push_str(&format!(
                    "\t<option value=\"{}\"{}>{}</option>\n",
                    esc_attr_str(ctx, &key_str),
                    class,
                    php_string(v)
                ));
            }
        }

        out.push_str("</select>\n");
        let mut btn_attrs = PhpArray::new();
        btn_attrs.insert(
            Key::String(b"id".to_vec()),
            Value::String(format!("doaction{two}").into_bytes()),
        );
        out.push_str(&submit_button(
            ctx,
            "Apply",
            &Value::String(b"action compact".to_vec()),
            "bulk_action",
            false,
            &Value::Array(btn_attrs),
        ));
        out.push('\n');
        out
    }

    /// Port of `WP_List_Table::current_action`.
    pub(crate) fn current_action(&self, env: &ListTableEnv) -> Value {
        if let Some(fa) = env.request.get(&Key::String(b"filter_action".to_vec()))
            && fa.to_bool()
        {
            return Value::Bool(false);
        }
        if let Some(act) = env.request.get(&Key::String(b"action".to_vec()))
            && php_string(act) != "-1"
        {
            return act.clone();
        }
        Value::Bool(false)
    }

    /// Port of `WP_List_Table::row_actions`.
    pub(crate) fn row_actions(
        &self,
        env: &ListTableEnv,
        actions: &PhpArray,
        mut always_visible: bool,
    ) -> String {
        let action_count = actions.iter().count();
        if action_count == 0 {
            return String::new();
        }
        let mode = if env.posts_list_mode.is_empty() {
            "list"
        } else {
            env.posts_list_mode.as_str()
        };
        if mode == "excerpt" {
            always_visible = true;
        }
        let mut output = String::from(if always_visible {
            "<div class=\"row-actions visible\">"
        } else {
            "<div class=\"row-actions\">"
        });
        for (i, (k, v)) in actions.iter().enumerate() {
            let action = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            let sep = if i + 1 < action_count { " | " } else { "" };
            output.push_str(&format!(
                "<span class='{}'>{}{}</span>",
                action,
                php_string(v),
                sep
            ));
        }
        output.push_str(
            "</div><button type=\"button\" class=\"toggle-row\"><span class=\"screen-reader-text\">Show more details</span></button>",
        );
        output
    }

    /// Port of `WP_List_Table::view_switcher`.
    pub(crate) fn view_switcher<C: EscapeContext + UrlContext + HookContext>(
        &self,
        ctx: &mut C,
        env: &ListTableEnv,
        current_mode: &str,
    ) -> String {
        let mut out = format!(
            "\t\t<input type=\"hidden\" name=\"mode\" value=\"{}\" />\n\t\t<div class=\"view-switch\">\n\t\t",
            esc_attr_str(ctx, current_mode)
        );
        for (k, v) in self.modes.iter() {
            let mode = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            let title = php_string(v);
            let mut classes = vec![format!("view-{mode}")];
            let mut aria_current = "";
            if current_mode == mode {
                classes.push("current".to_owned());
                aria_current = " aria-current=\"page\"";
            }
            let with_mode = add_query_arg(
                ctx,
                &[(b"mode".to_vec(), Value::String(mode.as_bytes().to_vec()))],
                env.request_uri.as_bytes(),
            )
            .unwrap_or_else(|_| env.request_uri.as_bytes().to_vec());
            let cleaned = add_query_arg(
                ctx,
                &[(b"attachment-filter".to_vec(), Value::Bool(false))],
                &with_mode,
            )
            .unwrap_or(with_mode);
            let href = esc_url_str(ctx, &String::from_utf8_lossy(&cleaned));
            out.push_str(&format!(
                "<a href='{href}' class='{}' id='view-switch-{mode}'{aria_current}><span class='screen-reader-text'>{title}</span></a>\n",
                classes.join(" ")
            ));
        }
        out.push_str("\t\t</div>\n\t\t");
        out
    }

    /// Port of `WP_List_Table::get_pagenum`.
    pub(crate) fn get_pagenum(&self, env: &ListTableEnv) -> i64 {
        let mut pagenum = env
            .request
            .get(&Key::String(b"paged".to_vec()))
            .map(absint)
            .unwrap_or(0);
        if let Some(tp) = self
            .pagination_args
            .get(&Key::String(b"total_pages".to_vec()))
        {
            let total_pages = tp.to_int();
            if pagenum > total_pages {
                pagenum = total_pages;
            }
        }
        pagenum.max(1)
    }

    /// Port of `WP_List_Table::get_items_per_page`.
    pub(crate) fn get_items_per_page(
        &self,
        env: &ListTableEnv,
        option: &str,
        default_value: i64,
    ) -> i64 {
        let per_page = env
            .user_options
            .get(&Key::String(option.as_bytes().to_vec()))
            .map(|v| v.to_int())
            .unwrap_or(0);
        if per_page < 1 {
            default_value
        } else {
            per_page
        }
    }

    /// Port of `WP_List_Table::get_sortable_columns`.
    pub(crate) fn get_sortable_columns(&self) -> PhpArray {
        self.sortable_columns.clone()
    }

    /// Port of `WP_List_Table::get_default_primary_column_name`.
    pub(crate) fn get_default_primary_column_name(&self) -> String {
        if let Some(ref ov) = self.default_primary_override {
            return ov.clone();
        }
        self.base_default_primary_column_name()
    }

    fn base_default_primary_column_name(&self) -> String {
        for (k, _) in self.columns.iter() {
            let col = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            if col == "cb" {
                continue;
            }
            return col;
        }
        String::new()
    }

    /// Port of `WP_List_Table::get_primary_column`.
    pub(crate) fn get_primary_column(&self) -> String {
        self.get_primary_column_name()
    }

    /// Port of `WP_List_Table::get_primary_column_name`.
    pub(crate) fn get_primary_column_name(&self) -> String {
        let mut default = self.get_default_primary_column_name();
        if self
            .columns
            .get(&Key::String(default.as_bytes().to_vec()))
            .is_none()
        {
            default = self.base_default_primary_column_name();
        }
        default
    }

    /// Port of `WP_List_Table::get_column_info`.
    pub(crate) fn get_column_info(&mut self) -> PhpArray {
        if let Some(ref cached) = self.column_headers {
            if cached.iter().count() == 4 {
                return cached.clone();
            }
            let mut ch = PhpArray::new();
            ch.insert(Key::Int(0), Value::Array(PhpArray::new()));
            ch.insert(Key::Int(1), Value::Array(PhpArray::new()));
            ch.insert(Key::Int(2), Value::Array(PhpArray::new()));
            ch.insert(
                Key::Int(3),
                Value::String(self.get_primary_column_name().into_bytes()),
            );
            for (k, v) in cached.iter() {
                ch.insert(k.clone(), v.clone());
            }
            self.column_headers = Some(ch.clone());
            return ch;
        }

        let columns = self.columns.clone();
        let hidden = self.hidden_columns.clone();
        let raw_sortable = self.get_sortable_columns();
        let mut sortable = PhpArray::new();

        for (id, data) in raw_sortable.iter() {
            if !data.to_bool() {
                continue;
            }
            let mut arr = match data {
                Value::Array(a) => a.clone(),
                other => {
                    let mut a = PhpArray::new();
                    a.insert(Key::Int(0), other.clone());
                    a
                }
            };
            if arr.get(&Key::Int(1)).is_none() {
                arr.insert(Key::Int(1), Value::Bool(false));
            }
            if arr.get(&Key::Int(2)).is_none() {
                arr.insert(Key::Int(2), Value::String(Vec::new()));
            }
            if arr.get(&Key::Int(3)).is_none() {
                arr.insert(Key::Int(3), Value::Bool(false));
            }
            if arr.get(&Key::Int(4)).is_none() {
                arr.insert(Key::Int(4), Value::Bool(false));
            }
            sortable.insert(id.clone(), Value::Array(arr));
        }

        let primary = self.get_primary_column_name();
        let mut res = PhpArray::new();
        res.insert(Key::Int(0), Value::Array(columns));
        res.insert(Key::Int(1), Value::Array(hidden));
        res.insert(Key::Int(2), Value::Array(sortable));
        res.insert(Key::Int(3), Value::String(primary.into_bytes()));
        self.column_headers = Some(res.clone());
        res
    }

    /// Port of `WP_List_Table::get_column_count`.
    pub(crate) fn get_column_count(&mut self) -> i64 {
        let info = self.get_column_info();
        let cols = match info.get(&Key::Int(0)) {
            Some(Value::Array(a)) => a,
            _ => return 0,
        };
        let hidden = match info.get(&Key::Int(1)) {
            Some(Value::Array(a)) => a,
            _ => return cols.iter().count() as i64,
        };
        let hidden_set: Vec<String> = hidden
            .iter()
            .filter(|(_, v)| v.to_bool())
            .map(|(_, v)| php_string(v))
            .collect();
        let hidden_count = cols
            .iter()
            .filter(|(k, _)| {
                let ks = match k {
                    Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                    Key::Int(n) => n.to_string(),
                };
                hidden_set.contains(&ks)
            })
            .count();
        (cols.iter().count() - hidden_count) as i64
    }

    /// Port of `WP_List_Table::print_column_headers`.
    pub(crate) fn print_column_headers<C: EscapeContext + UrlContext + HookContext>(
        &mut self,
        ctx: &mut C,
        env: &mut ListTableEnv,
        with_id: bool,
    ) -> String {
        let info = self.get_column_info();
        let mut columns = match info.get(&Key::Int(0)) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        let hidden: Vec<String> = match info.get(&Key::Int(1)) {
            Some(Value::Array(a)) => a.iter().map(|(_, v)| php_string(v)).collect(),
            _ => Vec::new(),
        };
        let sortable = match info.get(&Key::Int(2)) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        let primary = info.get(&Key::Int(3)).map(php_string).unwrap_or_default();

        let raw_url = format!("http://{}{}", env.http_host, env.request_uri);
        let current_url_bytes = add_query_arg(
            ctx,
            &[(b"paged".to_vec(), Value::Bool(false))],
            raw_url.as_bytes(),
        )
        .unwrap_or_else(|_| raw_url.into_bytes());

        let mut current_orderby = env
            .get
            .get(&Key::String(b"orderby".to_vec()))
            .map(php_string)
            .unwrap_or_default();
        let mut current_order = match env.get.get(&Key::String(b"order".to_vec())) {
            Some(v) if php_string(v) == "desc" => "desc".to_owned(),
            _ => "asc".to_owned(),
        };

        if let Some(cb_val) = columns.get(&Key::String(b"cb".to_vec()))
            && cb_val.to_bool()
        {
            if env.cb_counter < 1 {
                env.cb_counter = 1;
            }
            let c = env.cb_counter;
            let cb_html = format!(
                "<input id=\"cb-select-all-{c}\" type=\"checkbox\" />\n\t\t\t<label for=\"cb-select-all-{c}\"><span class=\"screen-reader-text\">Select All</span></label>"
            );
            columns.insert(
                Key::String(b"cb".to_vec()),
                Value::String(cb_html.into_bytes()),
            );
            env.cb_counter += 1;
        }

        let mut out = String::new();
        for (ck, cv) in columns.iter() {
            let column_key = match ck {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            let mut column_display_name = php_string(cv);
            let mut class = vec!["manage-column".to_owned(), format!("column-{column_key}")];
            let mut aria_sort_attr = String::new();
            let mut abbr_attr = String::new();
            let mut order_text = String::new();

            if hidden.contains(&column_key) {
                class.push("hidden".to_owned());
            }
            if column_key == "cb" {
                class.push("check-column".to_owned());
            } else if matches!(column_key.as_str(), "posts" | "comments" | "links") {
                class.push("num".to_owned());
            }
            if column_key == primary {
                class.push("column-primary".to_owned());
            }

            if let Some(Value::Array(sdata)) =
                sortable.get(&Key::String(column_key.as_bytes().to_vec()))
            {
                let orderby = sdata.get(&Key::Int(0)).map(php_string).unwrap_or_default();
                let desc_first_val = sdata
                    .get(&Key::Int(1))
                    .cloned()
                    .unwrap_or(Value::Bool(false));
                let abbr = sdata.get(&Key::Int(2)).map(php_string).unwrap_or_default();
                let initial_order_val = sdata
                    .get(&Key::Int(4))
                    .cloned()
                    .unwrap_or(Value::String(Vec::new()));
                let initial_order = if initial_order_val.to_bool() {
                    php_string(&initial_order_val)
                } else {
                    String::new()
                };

                if current_orderby.is_empty() && !initial_order.is_empty() {
                    current_orderby = orderby.clone();
                    current_order = initial_order;
                }

                let order: &str;
                if current_orderby == orderby {
                    if current_order == "asc" {
                        order = "desc";
                        aria_sort_attr = " aria-sort=\"ascending\"".to_owned();
                    } else {
                        order = "asc";
                        aria_sort_attr = " aria-sort=\"descending\"".to_owned();
                    }
                    class.push("sorted".to_owned());
                    class.push(current_order.clone());
                } else {
                    let df_lower = php_string(&desc_first_val).to_ascii_lowercase();
                    order = if df_lower == "desc" {
                        "desc"
                    } else if df_lower == "asc" {
                        "asc"
                    } else if desc_first_val.to_bool() {
                        "desc"
                    } else {
                        "asc"
                    };
                    class.push("sortable".to_owned());
                    class.push(if order == "desc" { "asc" } else { "desc" }.to_owned());
                    order_text = if order == "asc" {
                        "Sort ascending.".to_owned()
                    } else {
                        "Sort descending.".to_owned()
                    };
                }

                if !order_text.is_empty() {
                    order_text = format!(" <span class=\"screen-reader-text\">{order_text}</span>");
                }
                if !abbr.is_empty() {
                    abbr_attr = format!(" abbr=\"{}\"", esc_attr_str(ctx, &abbr));
                }

                let link_bytes = add_query_arg(
                    ctx,
                    &[
                        (b"orderby".to_vec(), Value::String(orderby.into_bytes())),
                        (b"order".to_vec(), Value::String(order.as_bytes().to_vec())),
                    ],
                    &current_url_bytes,
                )
                .unwrap_or_else(|_| current_url_bytes.clone());
                let href = esc_url_str(ctx, &String::from_utf8_lossy(&link_bytes));
                column_display_name = format!(
                    "<a href=\"{href}\"><span>{column_display_name}</span><span class=\"sorting-indicators\"><span class=\"sorting-indicator asc\" aria-hidden=\"true\"></span><span class=\"sorting-indicator desc\" aria-hidden=\"true\"></span></span>{order_text}</a>"
                );
            }

            let tag = if column_key == "cb" { "td" } else { "th" };
            let scope = if tag == "th" { "scope=\"col\"" } else { "" };
            let id = if with_id {
                format!("id='{column_key}'")
            } else {
                String::new()
            };
            let class_attr = format!("class='{}'", class.join(" "));
            out.push_str(&format!(
                "<{tag} {scope} {id} {class_attr} {aria_sort_attr} {abbr_attr}>{column_display_name}</{tag}>"
            ));
        }
        out
    }

    /// Port of `WP_List_Table::print_table_description`.
    pub(crate) fn print_table_description(&mut self, env: &ListTableEnv) -> String {
        let info = self.get_column_info();
        let columns = match info.get(&Key::Int(0)) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        let sortable = match info.get(&Key::Int(2)) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        if sortable.is_empty() {
            return String::new();
        }

        let mut current_orderby = env
            .get
            .get(&Key::String(b"orderby".to_vec()))
            .map(php_string)
            .unwrap_or_default();
        let mut current_order = match env.get.get(&Key::String(b"order".to_vec())) {
            Some(v) if php_string(v) == "desc" => "desc".to_owned(),
            _ => "asc".to_owned(),
        };

        for (ck, _) in columns.iter() {
            let column_key = match ck {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            if let Some(Value::Array(sdata)) =
                sortable.get(&Key::String(column_key.as_bytes().to_vec()))
            {
                let orderby = sdata.get(&Key::Int(0)).map(php_string).unwrap_or_default();
                let orderby_text = match sdata.get(&Key::Int(3)) {
                    Some(Value::String(b)) if !b.is_empty() => {
                        String::from_utf8_lossy(b).into_owned()
                    }
                    _ => return String::new(),
                };
                let initial_order = match sdata.get(&Key::Int(4)) {
                    Some(v) if v.to_bool() => php_string(v),
                    _ => String::new(),
                };
                if current_orderby.is_empty() && !initial_order.is_empty() {
                    current_orderby = orderby.clone();
                    current_order = initial_order;
                }
                if current_orderby == orderby {
                    let order_text = if current_order == "asc" {
                        "Ascending."
                    } else {
                        "Descending."
                    };
                    return format!(
                        "<caption class=\"screen-reader-text\">{orderby_text} {order_text}</caption>"
                    );
                }
            }
        }
        String::new()
    }

    /// Port of `WP_List_Table::get_table_classes`.
    pub(crate) fn get_table_classes<C: EscapeContext>(
        &self,
        ctx: &mut C,
        env: &ListTableEnv,
    ) -> PhpArray {
        let mode = if env.posts_list_mode.is_empty() {
            "list"
        } else {
            env.posts_list_mode.as_str()
        };
        let mode_class = esc_attr_str(ctx, &format!("table-view-{mode}"));
        let plural = self
            .args
            .get(&Key::String(b"plural".to_vec()))
            .map(php_string)
            .unwrap_or_default();
        let mut classes = PhpArray::new();
        for c in [
            "widefat".to_owned(),
            "fixed".to_owned(),
            "striped".to_owned(),
            mode_class,
            plural,
        ] {
            php_push(&mut classes, Value::String(c.into_bytes()));
        }
        classes
    }

    /// Port of `WP_List_Table::extra_tablenav`.
    pub(crate) fn extra_tablenav(&self, _which: &str) -> String {
        String::new()
    }

    /// Port of `WP_List_Table::display_tablenav` (for `bottom` or without nonce).
    pub(crate) fn display_tablenav<C: EscapeContext + UrlContext + HookContext>(
        &mut self,
        ctx: &mut C,
        env: &ListTableEnv,
        which: &str,
    ) -> String {
        if which == "bottom" && !self.has_items() {
            return String::new();
        }
        let visibility = if self.has_items() { "" } else { " hidden" };
        let bulk = self.bulk_actions(ctx, which);
        let extra = self.extra_tablenav(which);
        let pag = self.pagination_html_for(ctx, env, which);
        format!(
            "\t<div class=\"tablenav {}\">\n\n\t\t\t\t<div class=\"alignleft actions bulkactions{visibility}\">\n\t\t\t{bulk}\t\t</div>\n\t\t{extra}{pag}\n\t\t<br class=\"clear\" />\n\t</div>\n\t\t",
            esc_attr_str(ctx, which)
        )
    }

    fn pagination_html_for<C: UrlContext + HookContext>(
        &mut self,
        ctx: &mut C,
        env: &ListTableEnv,
        which: &str,
    ) -> String {
        let total_items = self
            .pagination_args
            .get(&Key::String(b"total_items".to_vec()))
            .map(|v| v.to_int())
            .unwrap_or(0);
        if total_items == 0 {
            return "<div class=\"tablenav-pages no-pages\"><span class=\"displaying-num\">0 items</span></div>".to_owned();
        }
        let total_pages = self
            .pagination_args
            .get(&Key::String(b"total_pages".to_vec()))
            .map(|v| v.to_int())
            .unwrap_or(0);
        let infinite_scroll = self
            .pagination_args
            .get(&Key::String(b"infinite_scroll".to_vec()))
            .map(Value::to_bool)
            .unwrap_or(false);

        let item_label = if total_items == 1 { "item" } else { "items" };
        let mut output = format!(
            "<span class=\"displaying-num\">{} {item_label}</span>",
            number_format_i18n(total_items)
        );

        let current = self.get_pagenum(env);
        let current_url = format!("http://{}{}", env.http_host, env.request_uri);

        let disable_first = current == 1;
        let disable_prev = current == 1;
        let disable_last = total_pages == current;
        let disable_next = total_pages == current;

        let mut page_links = Vec::new();
        if disable_first {
            page_links.push(
                "<span class=\"tablenav-pages-navspan button disabled\" aria-hidden=\"true\">&laquo;</span>"
                    .to_owned(),
            );
        } else {
            let u = add_query_arg(
                ctx,
                &[(b"paged".to_vec(), Value::Bool(false))],
                current_url.as_bytes(),
            )
            .unwrap_or_else(|_| current_url.as_bytes().to_vec());
            page_links.push(format!(
                "<a class='first-page button' href='{}'><span class='screen-reader-text'>First page</span><span aria-hidden='true'>&laquo;</span></a>",
                esc_url_str(ctx, &String::from_utf8_lossy(&u))
            ));
        }

        if disable_prev {
            page_links.push(
                "<span class=\"tablenav-pages-navspan button disabled\" aria-hidden=\"true\">&lsaquo;</span>"
                    .to_owned(),
            );
        } else {
            let prev = (current - 1).max(1).to_string();
            let u = add_query_arg(
                ctx,
                &[(b"paged".to_vec(), Value::String(prev.into_bytes()))],
                current_url.as_bytes(),
            )
            .unwrap_or_else(|_| current_url.as_bytes().to_vec());
            page_links.push(format!(
                "<a class='prev-page button' href='{}'><span class='screen-reader-text'>Previous page</span><span aria-hidden='true'>&lsaquo;</span></a>",
                esc_url_str(ctx, &String::from_utf8_lossy(&u))
            ));
        }

        let (total_pages_before, html_current_page) = if which == "bottom" {
            (
                "<span class=\"screen-reader-text\">Current Page</span><span id=\"table-paging\" class=\"paging-input\"><span class=\"tablenav-paging-text\">".to_owned(),
                current.to_string(),
            )
        } else {
            let size = total_pages.to_string().len();
            (
                "<span class=\"paging-input\">".to_owned(),
                format!(
                    "<label for=\"current-page-selector\" class=\"screen-reader-text\">Current Page</label><input class='current-page' id='current-page-selector' type='text'\n\t\t\t\t\tname='paged' value='{current}' size='{size}' aria-describedby='table-paging' /><span class='tablenav-paging-text'>"
                ),
            )
        };
        let html_total_pages = format!(
            "<span class='total-pages'>{}</span>",
            number_format_i18n(total_pages)
        );
        page_links.push(format!(
            "{total_pages_before}{html_current_page} of {html_total_pages}</span></span>"
        ));

        if disable_next {
            page_links.push(
                "<span class=\"tablenav-pages-navspan button disabled\" aria-hidden=\"true\">&rsaquo;</span>"
                    .to_owned(),
            );
        } else {
            let next = (current + 1).min(total_pages).to_string();
            let u = add_query_arg(
                ctx,
                &[(b"paged".to_vec(), Value::String(next.into_bytes()))],
                current_url.as_bytes(),
            )
            .unwrap_or_else(|_| current_url.as_bytes().to_vec());
            page_links.push(format!(
                "<a class='next-page button' href='{}'><span class='screen-reader-text'>Next page</span><span aria-hidden='true'>&rsaquo;</span></a>",
                esc_url_str(ctx, &String::from_utf8_lossy(&u))
            ));
        }

        if disable_last {
            page_links.push(
                "<span class=\"tablenav-pages-navspan button disabled\" aria-hidden=\"true\">&raquo;</span>"
                    .to_owned(),
            );
        } else {
            let last = total_pages.to_string();
            let u = add_query_arg(
                ctx,
                &[(b"paged".to_vec(), Value::String(last.into_bytes()))],
                current_url.as_bytes(),
            )
            .unwrap_or_else(|_| current_url.as_bytes().to_vec());
            page_links.push(format!(
                "<a class='last-page button' href='{}'><span class='screen-reader-text'>Last page</span><span aria-hidden='true'>&raquo;</span></a>",
                esc_url_str(ctx, &String::from_utf8_lossy(&u))
            ));
        }

        let mut pag_cls = "pagination-links".to_owned();
        if infinite_scroll {
            pag_cls.push_str(" hide-if-js");
        }
        output.push_str(&format!(
            "\n<span class='{pag_cls}'>{}</span>",
            page_links.join("\n")
        ));

        let page_class = if total_pages != 0 {
            if total_pages < 2 { " one-page" } else { "" }
        } else {
            " no-pages"
        };
        let html = format!("<div class='tablenav-pages{page_class}'>{output}</div>");
        self.pagination_html = html.clone();
        html
    }

    /// Port of `WP_List_Table::display_rows_or_placeholder`.
    pub(crate) fn display_rows_or_placeholder<C: EscapeContext>(&mut self, ctx: &mut C) -> String {
        if self.has_items() {
            self.display_rows(ctx)
        } else {
            format!(
                "<tr class=\"no-items\"><td class=\"colspanchange\" colspan=\"{}\">{}</td></tr>",
                self.get_column_count(),
                self.no_items()
            )
        }
    }

    /// Port of `WP_List_Table::display_rows`.
    pub(crate) fn display_rows<C: EscapeContext>(&mut self, ctx: &mut C) -> String {
        let items = self.items.clone();
        let mut out = String::new();
        for (_, item) in items.iter() {
            out.push_str(&self.single_row(ctx, item));
        }
        out
    }

    /// Port of `WP_List_Table::single_row`.
    pub(crate) fn single_row<C: EscapeContext>(&mut self, ctx: &mut C, item: &Value) -> String {
        format!("<tr>{}</tr>", self.single_row_columns(ctx, item))
    }

    /// Port of `WP_List_Table::column_default`.
    pub(crate) fn column_default(&self, item: &Value, column_name: &str) -> String {
        if let Value::Array(arr) = item
            && let Some(v) = arr.get(&Key::String(column_name.as_bytes().to_vec()))
        {
            return php_string(v);
        }
        String::new()
    }

    /// Port of `WP_List_Table::column_cb`.
    pub(crate) fn column_cb(&self, item: &Value) -> String {
        if let Value::Array(arr) = item
            && let Some(v) = arr.get(&Key::String(b"cb".to_vec()))
        {
            return php_string(v);
        }
        String::new()
    }

    /// Port of `WP_List_Table::get_primary_column_aria_label`.
    pub(crate) fn get_primary_column_aria_label(&self, item: &Value) -> String {
        if let Some(ref key) = self.primary_aria_label_key
            && let Value::Array(arr) = item
            && let Some(v) = arr.get(&Key::String(key.as_bytes().to_vec()))
        {
            return php_string(v);
        }
        String::new()
    }

    /// Port of `WP_List_Table::single_row_columns`.
    pub(crate) fn single_row_columns<C: EscapeContext>(
        &mut self,
        ctx: &mut C,
        item: &Value,
    ) -> String {
        let info = self.get_column_info();
        let columns = match info.get(&Key::Int(0)) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        let hidden: Vec<String> = match info.get(&Key::Int(1)) {
            Some(Value::Array(a)) => a.iter().map(|(_, v)| php_string(v)).collect(),
            _ => Vec::new(),
        };
        let primary = info.get(&Key::Int(3)).map(php_string).unwrap_or_default();

        let mut out = String::new();
        for (ck, cv) in columns.iter() {
            let column_name = match ck {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            let column_display_name = php_string(cv);
            let mut classes = format!("{column_name} column-{column_name}");
            if primary == column_name {
                classes.push_str(" has-row-actions column-primary");
            }
            if hidden.contains(&column_name) {
                classes.push_str(" hidden");
            }
            let data = format!(
                "data-colname=\"{}\"",
                esc_attr_str(ctx, &strip_tags_simple(&column_display_name))
            );
            let attributes = format!("class='{classes}' {data}");

            if column_name == "cb" {
                out.push_str("<td class=\"check-column\">");
                out.push_str(&self.column_cb(item));
                out.push_str("</td>");
            } else {
                let is_primary = primary == column_name;
                let tag = if is_primary { "th" } else { "td" };
                let scope = if is_primary { " scope=\"row\"" } else { "" };
                let aria_label = if is_primary {
                    let lbl = self.get_primary_column_aria_label(item);
                    if lbl.is_empty() {
                        String::new()
                    } else {
                        format!(" aria-label=\"{}\"", esc_attr_str(ctx, &lbl))
                    }
                } else {
                    String::new()
                };
                out.push_str(&format!("<{tag} {attributes}{scope}{aria_label}>"));
                out.push_str(&self.column_default(item, &column_name));
                out.push_str(&self.handle_row_actions(item, &column_name, &primary));
                out.push_str(&format!("</{tag}>"));
            }
        }
        out
    }

    /// Port of `WP_List_Table::handle_row_actions`.
    pub(crate) fn handle_row_actions(
        &self,
        _item: &Value,
        column_name: &str,
        primary: &str,
    ) -> String {
        if column_name == primary {
            "<button type=\"button\" class=\"toggle-row\"><span class=\"screen-reader-text\">Show more details</span></button>".to_owned()
        } else {
            String::new()
        }
    }

    /// Port of `WP_List_Table::_js_vars`.
    pub(crate) fn js_vars(&self) -> String {
        let json = serde_json::json!({
            "class": self.class_name,
            "screen": {
                "id": self.screen_id,
                "base": self.screen_base,
            }
        });
        let encoded = serde_json::to_string(&json)
            .unwrap_or_default()
            .replace('<', "\\u003C")
            .replace('>', "\\u003E");
        format!("<script>list_args = {encoded};</script>\n")
    }
}
