//! Core sitemap providers: `WP_Sitemaps_Posts` (`class-wp-sitemaps-posts.php`)
//! and `WP_Sitemaps_Users` (`class-wp-sitemaps-users.php`).
use super::{
    Entry, entry, filtered_entry, home_url, key, max_urls, option_bytes, post_value, text,
    unsupported, w3c_date,
};
use crate::{FeedContext, FeedError, content};
use wprs_hooks::apply_filters;
use wprs_model::registry::{self, PostType};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::wp_query::WpQuery;

fn post_type_object(pt: &PostType) -> Value {
    let mut props = PhpArray::new();
    props.insert(key("name"), text(pt.name.as_bytes()));
    props.insert(key("public"), Value::Bool(pt.public));
    props.insert(
        key("publicly_queryable"),
        Value::Bool(pt.publicly_queryable),
    );
    props.insert(key("hierarchical"), Value::Bool(pt.hierarchical));
    props.insert(key("has_archive"), Value::Bool(pt.has_archive));
    Value::Object {
        class: "WP_Post_Type".into(),
        properties: props,
    }
}

fn user_value<C: FeedContext>(ctx: &mut C, user_id: i64) -> Result<Value, FeedError> {
    let p = ctx.table_prefix();
    let rows = ctx.query_rows(&format!(
        "SELECT ID, user_login, user_nicename, user_email, user_url, user_registered, display_name FROM {p}users WHERE ID = {user_id} LIMIT 1"
    ))?;
    let mut data = PhpArray::new();
    let mut props = PhpArray::new();
    props.insert(key("ID"), Value::Int(user_id));
    if let Some(row) = rows.first() {
        for col in [
            "ID",
            "user_login",
            "user_nicename",
            "user_email",
            "user_url",
            "user_registered",
            "display_name",
        ] {
            let val = Value::String(content::field(row, col));
            data.insert(key(col), val.clone());
            if col != "ID" {
                props.insert(key(col), val);
            }
        }
    }
    props.insert(
        key("data"),
        Value::Object {
            class: "stdClass".into(),
            properties: data,
        },
    );
    Ok(Value::Object {
        class: "WP_User".into(),
        properties: props,
    })
}

fn entries_from_value(value: Value, hook: &str) -> Result<Vec<Entry>, FeedError> {
    let Value::Array(arr) = value else {
        return unsupported(format!("non-array {hook} result"));
    };
    let mut out = Vec::new();
    for (_, item) in arr.iter() {
        out.push(filtered_entry(item.clone(), hook)?);
    }
    Ok(out)
}

/// `WP_Sitemaps_Posts` (`wp-includes/sitemaps/providers/class-wp-sitemaps-posts.php`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WpSitemapsPosts {
    pub name: &'static str,
    pub object_type: &'static str,
}

impl Default for WpSitemapsPosts {
    fn default() -> Self {
        Self::new()
    }
}

impl WpSitemapsPosts {
    /// `WP_Sitemaps_Posts::__construct()`.
    pub fn new() -> Self {
        Self {
            name: "posts",
            object_type: "post",
        }
    }

    /// `WP_Sitemaps_Posts::get_object_subtypes()`.
    pub fn get_object_subtypes<C: FeedContext>(&self, ctx: &mut C) -> Result<PhpArray, FeedError> {
        let mut post_types = PhpArray::new();
        for pt in registry::POST_TYPES {
            if pt.public && pt.name != "attachment" && registry::is_post_type_viewable(pt) {
                post_types.insert(key(pt.name), post_type_object(pt));
            }
        }
        match apply_filters(ctx, "wp_sitemaps_post_types", Value::Array(post_types), &[]) {
            Value::Array(arr) => Ok(arr),
            _ => unsupported("non-array wp_sitemaps_post_types result"),
        }
    }

    /// Subtype names from `get_object_subtypes()`.
    pub fn get_object_subtype_names<C: FeedContext>(
        &self,
        ctx: &mut C,
    ) -> Result<Vec<String>, FeedError> {
        let map = self.get_object_subtypes(ctx)?;
        Ok(map
            .iter()
            .map(|(k, _)| match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            })
            .collect())
    }

    /// `WP_Sitemaps_Posts::get_posts_query_args( $post_type )`.
    pub fn get_posts_query_args<C: FeedContext>(
        &self,
        ctx: &mut C,
        post_type: &str,
    ) -> Result<PhpArray, FeedError> {
        let max = max_urls(ctx, self.object_type)?;
        let mut args = PhpArray::new();
        let mut status = PhpArray::new();
        status.insert(Key::Int(0), text(b"publish"));
        for (name, value) in [
            ("orderby", text(b"ID")),
            ("order", text(b"ASC")),
            ("post_type", text(post_type.as_bytes())),
            ("posts_per_page", Value::Int(max)),
            ("post_status", Value::Array(status)),
            ("no_found_rows", Value::Bool(true)),
            ("update_post_term_cache", Value::Bool(false)),
            ("update_post_meta_cache", Value::Bool(false)),
            ("ignore_sticky_posts", Value::Bool(true)),
        ] {
            args.insert(key(name), value);
        }
        match apply_filters(
            ctx,
            "wp_sitemaps_posts_query_args",
            Value::Array(args),
            &[text(post_type.as_bytes())],
        ) {
            Value::Array(arr) => Ok(arr),
            _ => unsupported("non-array wp_sitemaps_posts_query_args result"),
        }
    }

    /// `WP_Sitemaps_Posts::get_url_list( $page_num, $object_subtype = '' )`.
    pub fn get_url_list<C: FeedContext>(
        &self,
        ctx: &mut C,
        page_num: i64,
        object_subtype: &str,
    ) -> Result<Vec<Entry>, FeedError> {
        let supported_types = self.get_object_subtypes(ctx)?;
        if supported_types.get(&key(object_subtype)).is_none() {
            return Ok(Vec::new());
        }

        let pre = apply_filters(
            ctx,
            "wp_sitemaps_posts_pre_url_list",
            Value::Null,
            &[text(object_subtype.as_bytes()), Value::Int(page_num)],
        );
        if !matches!(pre, Value::Null) {
            return entries_from_value(pre, "wp_sitemaps_posts_pre_url_list");
        }

        let mut args = self.get_posts_query_args(ctx, object_subtype)?;
        args.insert(key("paged"), Value::Int(page_num));
        let mut query = WpQuery::default();
        query.query(ctx, args)?;

        let mut list = Vec::new();
        if object_subtype == "page"
            && page_num == 1
            && option_bytes(ctx, "show_on_front")? == b"posts"
        {
            let mut home = entry(home_url(ctx, b"/")?);
            let mut latest_args = PhpArray::new();
            for (name, value) in [
                ("post_type", text(b"post")),
                ("post_status", text(b"publish")),
                ("orderby", text(b"date")),
                ("order", text(b"DESC")),
                ("no_found_rows", Value::Bool(true)),
                ("update_post_meta_cache", Value::Bool(false)),
                ("update_post_term_cache", Value::Bool(false)),
            ] {
                latest_args.insert(key(name), value);
            }
            let mut latest = WpQuery::default();
            latest.query(ctx, latest_args)?;
            if let Some(modified) = latest
                .posts
                .iter()
                .map(|post| content::field(post, "post_modified_gmt"))
                .max()
            {
                let lastmod = w3c_date(ctx, &modified)?;
                home.insert(key("lastmod"), Value::String(lastmod));
            }
            let home = apply_filters(
                ctx,
                "wp_sitemaps_posts_show_on_front_entry",
                Value::Array(home),
                &[],
            );
            list.push(filtered_entry(
                home,
                "wp_sitemaps_posts_show_on_front_entry",
            )?);
        }

        for post in &query.posts {
            let mut item = entry(content::get_permalink(ctx, post)?);
            let lastmod = w3c_date(ctx, &content::field(post, "post_modified_gmt"))?;
            item.insert(key("lastmod"), Value::String(lastmod));
            let item = apply_filters(
                ctx,
                "wp_sitemaps_posts_entry",
                Value::Array(item),
                &[post_value(post), text(object_subtype.as_bytes())],
            );
            list.push(filtered_entry(item, "wp_sitemaps_posts_entry")?);
        }

        Ok(list)
    }

    /// `WP_Sitemaps_Posts::get_max_num_pages( $object_subtype = '' )`.
    pub fn get_max_num_pages<C: FeedContext>(
        &self,
        ctx: &mut C,
        object_subtype: &str,
    ) -> Result<i64, FeedError> {
        if object_subtype.is_empty() || object_subtype == "0" {
            return Ok(0);
        }

        let pre = apply_filters(
            ctx,
            "wp_sitemaps_posts_pre_max_num_pages",
            Value::Null,
            &[text(object_subtype.as_bytes())],
        );
        if !matches!(pre, Value::Null) {
            return Ok(pre.to_int());
        }

        let mut args = self.get_posts_query_args(ctx, object_subtype)?;
        args.insert(key("fields"), text(b"ids"));
        args.insert(key("no_found_rows"), Value::Bool(false));
        let mut query = WpQuery::default();
        query.query(ctx, args)?;

        let min_num_pages =
            i64::from(object_subtype == "page" && option_bytes(ctx, "show_on_front")? == b"posts");
        Ok(min_num_pages.max(query.max_num_pages))
    }
}

/// `WP_Sitemaps_Users` (`wp-includes/sitemaps/providers/class-wp-sitemaps-users.php`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WpSitemapsUsers {
    pub name: &'static str,
    pub object_type: &'static str,
}

impl Default for WpSitemapsUsers {
    fn default() -> Self {
        Self::new()
    }
}

impl WpSitemapsUsers {
    /// `WP_Sitemaps_Users::__construct()`.
    pub fn new() -> Self {
        Self {
            name: "users",
            object_type: "user",
        }
    }

    /// `WP_Sitemaps_Users::get_users_query_args()`.
    pub fn get_users_query_args<C: FeedContext>(&self, ctx: &mut C) -> Result<PhpArray, FeedError> {
        let mut public_post_types = PhpArray::new();
        let mut idx = 0i64;
        for pt in registry::POST_TYPES {
            if pt.public && pt.name != "attachment" && pt.name != "page" {
                public_post_types.insert(Key::Int(idx), text(pt.name.as_bytes()));
                idx += 1;
            }
        }
        let max = max_urls(ctx, self.object_type)?;
        let mut args = PhpArray::new();
        args.insert(key("has_published_posts"), Value::Array(public_post_types));
        args.insert(key("number"), Value::Int(max));

        match apply_filters(ctx, "wp_sitemaps_users_query_args", Value::Array(args), &[]) {
            Value::Array(arr) => Ok(arr),
            _ => unsupported("non-array wp_sitemaps_users_query_args result"),
        }
    }

    /// `WP_Sitemaps_Users::get_url_list( $page_num, $object_subtype = '' )`.
    pub fn get_url_list<C: FeedContext>(
        &self,
        ctx: &mut C,
        page_num: i64,
        _object_subtype: &str,
    ) -> Result<Vec<Entry>, FeedError> {
        let pre = apply_filters(
            ctx,
            "wp_sitemaps_users_pre_url_list",
            Value::Null,
            &[Value::Int(page_num)],
        );
        if !matches!(pre, Value::Null) {
            return entries_from_value(pre, "wp_sitemaps_users_pre_url_list");
        }

        let mut args = self.get_users_query_args(ctx)?;
        args.insert(key("paged"), Value::Int(page_num));
        let res = wprs_query::user_query::query(ctx, &args)?;

        let mut list = Vec::with_capacity(res.ids.len());
        for uid in res.ids {
            let link = crate::permalinks::get_author_posts_url(ctx, uid, b"")?;
            let user_obj = user_value(ctx, uid)?;
            let item = apply_filters(
                ctx,
                "wp_sitemaps_users_entry",
                Value::Array(entry(link)),
                &[user_obj],
            );
            list.push(filtered_entry(item, "wp_sitemaps_users_entry")?);
        }
        Ok(list)
    }

    /// `WP_Sitemaps_Users::get_max_num_pages( $object_subtype = '' )`.
    pub fn get_max_num_pages<C: FeedContext>(
        &self,
        ctx: &mut C,
        _object_subtype: &str,
    ) -> Result<i64, FeedError> {
        let pre = apply_filters(ctx, "wp_sitemaps_users_pre_max_num_pages", Value::Null, &[]);
        if !matches!(pre, Value::Null) {
            return Ok(pre.to_int());
        }

        let args = self.get_users_query_args(ctx)?;
        let res = wprs_query::user_query::query(ctx, &args)?;
        let max = max_urls(ctx, self.object_type)?;
        Ok((res.total as f64 / max as f64).ceil() as i64)
    }
}
