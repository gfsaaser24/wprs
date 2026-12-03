//! The core WP_Widget subclasses (wp-includes/widgets/) that classic
//! sidebars display through dynamic_sidebar(). Widgets not listed here
//! refuse.
use super::{echo, take_hook_error};
use crate::{ThemeContext, ThemeError};
use wprs_feeds::content;
use wprs_hooks::{apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(value: &[u8]) -> Value {
    Value::String(value.to_vec())
}

fn arg(args: &PhpArray, name: &str) -> Vec<u8> {
    match args.get(&key(name)) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Int(n)) => n.to_string().into_bytes(),
        _ => Vec::new(),
    }
}

/// `! empty( $instance[ $name ] )`.
fn set(instance: &PhpArray, name: &str) -> bool {
    instance.get(&key(name)).is_some_and(Value::to_bool)
}

/// A core widget class: its id_base and `widget_options['classname']`.
pub(crate) fn classname(id_base: &str) -> Option<&'static str> {
    Some(match id_base {
        "search" => "widget_search",
        "archives" => "widget_archive",
        "meta" => "widget_meta",
        "recent-posts" => "widget_recent_entries",
        "recent-comments" => "widget_recent_comments",
        "tag_cloud" => "widget_tag_cloud",
        "calendar" => "widget_calendar",
        "categories" => "widget_categories",
        "nav_menu" => "widget_nav_menu",
        "pages" => "widget_pages",
        "text" => "widget_text",
        "custom_html" => "widget_custom_html",
        "media_audio" => "widget_media_audio",
        "media_image" => "widget_media_image",
        "media_gallery" => "widget_media_gallery",
        "media_video" => "widget_media_video",
        _ => return None,
    })
}

/// `$this->widget( $args, $instance )` for a ported core widget.
pub(crate) fn widget<C: ThemeContext + 'static>(
    ctx: &mut C,
    id_base: &str,
    number: i64,
    args: &PhpArray,
    instance: &PhpArray,
) -> Result<(), ThemeError> {
    match id_base {
        "search" => search(ctx, args, instance),
        "archives" => archives(ctx, number, args, instance),
        "meta" => meta(ctx, args, instance),
        "recent-posts" => recent_posts(ctx, args, instance),
        "recent-comments" => recent_comments(ctx, number, args, instance),
        "tag_cloud" => tag_cloud(ctx, args, instance),
        "calendar" => calendar(ctx, args, instance),
        "categories" => categories(ctx, number, args, instance),
        "nav_menu" => nav_menu(ctx, args, instance),
        "pages" => pages(ctx, args, instance),
        "text" => text_widget(ctx, args, instance),
        "custom_html" => custom_html(ctx, args, instance),
        base if super::media_widgets::is_media(base) => {
            super::media_widgets::widget(ctx, base, instance)
        }
        _ => unsupported(format!("the {id_base} widget")),
    }
}

/// `apply_filters( 'widget_title', $title, $instance, $this->id_base )`.
fn widget_title<C: ThemeContext>(
    ctx: &mut C,
    title: Vec<u8>,
    instance: &PhpArray,
    id_base: &str,
) -> Result<Vec<u8>, ThemeError> {
    let filtered = apply_filters(
        ctx,
        "widget_title",
        text(&title),
        &[Value::Array(instance.clone()), text(id_base.as_bytes())],
    );
    take_hook_error(ctx)?;
    match filtered {
        Value::String(title) => Ok(title),
        Value::Null | Value::Bool(false) => Ok(Vec::new()),
        _ => unsupported("non-string widget_title results"),
    }
}

/// `! empty( $instance['title'] ) ? $instance['title'] : $default`.
fn instance_title(instance: &PhpArray, default: &[u8]) -> Result<Vec<u8>, ThemeError> {
    match instance.get(&key("title")) {
        Some(value) if value.to_bool() => match value {
            Value::String(title) => Ok(title.clone()),
            _ => unsupported("non-string widget titles"),
        },
        _ => Ok(default.to_vec()),
    }
}

fn title_markup<C: ThemeContext>(ctx: &mut C, args: &PhpArray, title: &[u8]) {
    if !title.is_empty() && title != b"0" {
        echo(
            ctx,
            [
                arg(args, "before_title").as_slice(),
                title,
                &arg(args, "after_title"),
            ]
            .concat(),
        );
    }
}

/// The navigation_widgets_format: html5 when the theme supports
/// `navigation-widgets` html5 markup.
fn navigation_format<C: ThemeContext>(ctx: &mut C) -> Result<bool, ThemeError> {
    let supported =
        super::supports::current_theme_supports(ctx, "html5", &[text(b"navigation-widgets")])?;
    let format: &[u8] = if supported { b"html5" } else { b"xhtml" };
    let filtered = apply_filters(ctx, "navigation_widgets_format", text(format), &[]);
    take_hook_error(ctx)?;
    Ok(matches!(filtered, Value::String(f) if f == b"html5"))
}

/// The `<nav aria-label>` opening for html5 navigation widgets: the title
/// without tags, or the default title.
fn open_nav<C: ThemeContext>(ctx: &mut C, title: &[u8], default: &[u8]) -> Result<(), ThemeError> {
    let stripped = wprs_php::tags::strip_tags(title);
    let trimmed = wprs_formatting::protocols::trim(&stripped);
    let label = if trimmed.is_empty() || trimmed == b"0" {
        default.to_vec()
    } else {
        trimmed.to_vec()
    };
    let label = super::general::esc_attr(ctx, &label)?;
    echo(
        ctx,
        [b"<nav aria-label=\"".as_slice(), &label, b"\">"].concat(),
    );
    Ok(())
}

/// WP_Widget_Search::widget().
fn search<C: ThemeContext + 'static>(
    ctx: &mut C,
    args: &PhpArray,
    instance: &PhpArray,
) -> Result<(), ThemeError> {
    let title = instance_title(instance, b"")?;
    let title = widget_title(ctx, title, instance, "search")?;
    echo(ctx, arg(args, "before_widget"));
    title_markup(ctx, args, &title);
    super::general::get_search_form(ctx, PhpArray::new())?;
    echo(ctx, arg(args, "after_widget"));
    Ok(())
}

/// WP_Widget_Archives::widget() in list mode.
fn archives<C: ThemeContext>(
    ctx: &mut C,
    number: i64,
    args: &PhpArray,
    instance: &PhpArray,
) -> Result<(), ThemeError> {
    let default_title = b"Archives";
    let title = instance_title(instance, default_title)?;
    let title = widget_title(ctx, title, instance, "archives")?;
    let count = set(instance, "count");
    echo(ctx, arg(args, "before_widget"));
    title_markup(ctx, args, &title);
    if set(instance, "dropdown") {
        if ctx
            .hooks()
            .has("widget_archives_dropdown_args", None, None)
            .to_bool()
        {
            return unsupported("widget_archives_dropdown_args filters");
        }
        let dropdown_id = format!("archives-dropdown-{number}");
        let id = super::general::esc_attr(ctx, dropdown_id.as_bytes())?;
        let mut out = b"\t\t<label class=\"screen-reader-text\" for=\"".to_vec();
        out.extend(&id);
        out.extend(b"\">");
        out.extend(&title);
        out.extend(b"</label>\n\t\t<select id=\"");
        out.extend(&id);
        out.extend(b"\" name=\"archive-dropdown\">\n\t\t\t\n\t\t\t<option value=\"\">");
        out.extend(super::general::esc_html(ctx, b"Select Month")?);
        out.extend(b"</option>\n\t\t\t");
        echo(ctx, out);
        let options = crate::archives::wp_get_archives(ctx, b"monthly", "option", count)?;
        echo(ctx, options);
        echo(ctx, b"\n\t\t</select>\n\n\t\t\t");
        let script = widget_dropdown_script(
            ctx,
            include_str!("archives_widget_dropdown.js"),
            &dropdown_id,
            "WP_Widget_Archives%3A%3Awidget",
        )?;
        echo(ctx, script);
        echo(ctx, arg(args, "after_widget"));
        return Ok(());
    }
    let html5 = navigation_format(ctx)?;
    if html5 {
        open_nav(ctx, &title, default_title)?;
    }
    echo(ctx, b"\n\t\t\t<ul>\n\t\t\t\t");
    if ctx
        .hooks()
        .has("widget_archives_args", None, None)
        .to_bool()
    {
        return unsupported("widget_archives_args filters");
    }
    let list = crate::archives::wp_get_archives(ctx, b"monthly", "html", count)?;
    echo(ctx, list);
    echo(ctx, b"\t\t\t</ul>\n\n\t\t\t");
    if html5 {
        echo(ctx, b"</nav>");
    }
    echo(ctx, arg(args, "after_widget"));
    Ok(())
}

/// WP_Widget_Meta::widget() for an anonymous visitor.
fn meta<C: ThemeContext>(
    ctx: &mut C,
    args: &PhpArray,
    instance: &PhpArray,
) -> Result<(), ThemeError> {
    let default_title = b"Meta";
    let title = instance_title(instance, default_title)?;
    let title = widget_title(ctx, title, instance, "meta")?;
    echo(ctx, arg(args, "before_widget"));
    title_markup(ctx, args, &title);
    let html5 = navigation_format(ctx)?;
    if html5 {
        open_nav(ctx, &title, default_title)?;
    }
    for hook in ["register", "loginout", "login_url", "site_url", "admin_url"] {
        if ctx.hooks().has(hook, None, None).to_bool() {
            return unsupported(format!("{hook} callbacks"));
        }
    }
    let Value::String(site) = wprs_options::get(ctx, "siteurl", None)? else {
        return unsupported("non-string siteurl");
    };
    if !(site.starts_with(b"http://") || site.starts_with(b"https://")) {
        return unsupported("non-HTTP(S) siteurl for the meta widget links");
    }
    let logged_in = ctx.current_user_id() != 0;
    echo(ctx, b"\n\t\t<ul>\n\t\t\t");
    // wp_register( '<li>', '</li>' ): the admin link for users who can read,
    // the registration link for visitors when anyone can register.
    if logged_in {
        if ctx.theme_can("read", &[])? {
            echo(
                ctx,
                [
                    b"<li><a href=\"".as_slice(),
                    &site,
                    b"/wp-admin/\">Site Admin</a></li>",
                ]
                .concat(),
            );
        }
    } else if wprs_options::get(ctx, "users_can_register", None)?.to_bool() {
        return unsupported("the meta widget's registration link");
    }
    echo(ctx, b"\t\t\t<li>");
    // wp_loginout(): the log-out link, or wp_login_url() (site_url(
    // 'wp-login.php', 'login' )).
    if logged_in {
        let logout = crate::admin_bar::logout_url(ctx, b"")?;
        let logout = super::general::esc_url(ctx, &logout)?;
        echo(
            ctx,
            [b"<a href=\"".as_slice(), &logout, b"\">Log out</a>"].concat(),
        );
    } else {
        let login = [site.as_slice(), b"/wp-login.php"].concat();
        let login = super::general::esc_url(ctx, &login)?;
        echo(
            ctx,
            [b"<a href=\"".as_slice(), &login, b"\">Log in</a>"].concat(),
        );
    }
    echo(ctx, b"</li>\n\t\t\t<li><a href=\"");
    let entries = wprs_feeds::permalinks::get_feed_link(ctx, "rss2")?;
    let entries = super::general::esc_url(ctx, &entries)?;
    echo(ctx, entries);
    echo(ctx, b"\">Entries feed</a></li>\n\t\t\t<li><a href=\"");
    let comments = wprs_feeds::permalinks::get_feed_link(ctx, "comments_rss2")?;
    let comments = super::general::esc_url(ctx, &comments)?;
    echo(ctx, comments);
    echo(ctx, b"\">Comments feed</a></li>\n\n\t\t\t");
    let wordpress = super::general::esc_url(ctx, b"https://wordpress.org/")?;
    let powered = [
        b"<li><a href=\"".as_slice(),
        &wordpress,
        b"\">WordPress.org</a></li>",
    ]
    .concat();
    let powered = apply_filters(
        ctx,
        "widget_meta_poweredby",
        text(&powered),
        &[Value::Array(instance.clone())],
    );
    take_hook_error(ctx)?;
    match powered {
        Value::String(html) => echo(ctx, html),
        _ => return unsupported("non-string widget_meta_poweredby results"),
    }
    do_action(ctx, "wp_meta", &[]);
    take_hook_error(ctx)?;
    echo(ctx, b"\n\t\t</ul>\n\n\t\t");
    if html5 {
        echo(ctx, b"</nav>");
    }
    echo(ctx, arg(args, "after_widget"));
    Ok(())
}

/// WP_Widget_Recent_Posts::widget().
fn recent_posts<C: ThemeContext>(
    ctx: &mut C,
    args: &PhpArray,
    instance: &PhpArray,
) -> Result<(), ThemeError> {
    let default_title = b"Recent Posts";
    let title = instance_title(instance, default_title)?;
    let title = widget_title(ctx, title, instance, "recent-posts")?;
    let number = match instance.get(&key("number")) {
        Some(value) if value.to_bool() => value.to_int().abs(),
        _ => 5,
    };
    let number = if number == 0 { 5 } else { number };
    let show_date = instance.get(&key("show_date")).is_some_and(Value::to_bool);
    let mut query_args = PhpArray::new();
    query_args.insert(key("posts_per_page"), Value::Int(number));
    query_args.insert(key("no_found_rows"), Value::Bool(true));
    query_args.insert(key("post_status"), text(b"publish"));
    query_args.insert(key("ignore_sticky_posts"), Value::Bool(true));
    let query_args = apply_filters(
        ctx,
        "widget_posts_args",
        Value::Array(query_args),
        &[Value::Array(instance.clone())],
    );
    take_hook_error(ctx)?;
    let Value::Array(query_args) = query_args else {
        return unsupported("non-array widget_posts_args results");
    };
    let mut query = wprs_query::wp_query::WpQuery::default();
    query.query(ctx, query_args)?;
    if query.posts.is_empty() {
        return Ok(());
    }
    echo(ctx, b"\n\t\t");
    echo(ctx, arg(args, "before_widget"));
    echo(ctx, b"\n\t\t");
    title_markup(ctx, args, &title);
    let html5 = navigation_format(ctx)?;
    if html5 {
        open_nav(ctx, &title, default_title)?;
    }
    echo(ctx, b"\n\t\t<ul>\n\t\t\t");
    let main = super::conditional::main_query(ctx)?;
    let (_, queried) = wprs_query::wp_query::get_queried_object(ctx, &main)?;
    for post in &query.posts {
        let post_title = super::post::get_the_title_of(ctx, post)?;
        let title = if post_title.is_empty() || post_title == b"0" {
            b"(no title)".to_vec()
        } else {
            post_title
        };
        let id = wprs_query::wp_query::post_id(post);
        let aria_current: &[u8] = if queried == id {
            b" aria-current=\"page\""
        } else {
            b""
        };
        // the_permalink( $post ).
        let permalink = super::post::get_permalink_of(ctx, post)?;
        let permalink = apply_filters(
            ctx,
            "the_permalink",
            text(&permalink),
            &[content::post_value(post)],
        );
        take_hook_error(ctx)?;
        let Value::String(permalink) = permalink else {
            return unsupported("non-string the_permalink results");
        };
        let permalink = super::general::esc_url(ctx, &permalink)?;
        echo(
            ctx,
            [
                b"\t\t\t\t\t\t\t\t<li>\n\t\t\t\t\t<a href=\"".as_slice(),
                &permalink,
                b"\"",
                aria_current,
                b">",
                &title,
                b"</a>\n\t\t\t\t\t",
            ]
            .concat(),
        );
        if show_date {
            let date = super::post::get_the_date_of(ctx, "", post)?;
            echo(
                ctx,
                [
                    b"\t\t\t\t\t\t<span class=\"post-date\">".as_slice(),
                    &date,
                    b"</span>\n\t\t\t\t\t",
                ]
                .concat(),
            );
        }
        echo(ctx, b"\t\t\t\t</li>\n\t\t\t");
    }
    echo(ctx, b"\t\t</ul>\n\n\t\t");
    if html5 {
        echo(ctx, b"</nav>");
    }
    echo(ctx, arg(args, "after_widget"));
    Ok(())
}

/// WP_Widget_Recent_Comments::widget().
fn recent_comments<C: ThemeContext>(
    ctx: &mut C,
    number: i64,
    args: &PhpArray,
    instance: &PhpArray,
) -> Result<(), ThemeError> {
    crate::widgets::default_locale(ctx)?;
    crate::widgets::require_unhooked(
        ctx,
        &[
            "widget_comments_args",
            "get_comment",
            "pre_get_comments",
            "comments_pre_query",
            "comments_clauses",
            "the_comments",
            "parse_comment_query",
        ],
    )?;
    let default_title = b"Recent Comments";
    let title = instance_title(instance, default_title)?;
    let title = widget_title(ctx, title, instance, "recent-comments")?;
    let count = match instance.get(&key("number")) {
        Some(value) if value.to_bool() => value.to_int().abs(),
        _ => 5,
    };
    let count = if count == 0 { 5 } else { count };
    let comments = crate::latest_comments::latest_comments(ctx, count)?;
    let mut output = arg(args, "before_widget");
    if !title.is_empty() && title != b"0" {
        output.extend(arg(args, "before_title"));
        output.extend(&title);
        output.extend(arg(args, "after_title"));
    }
    // The class's static $first_instance.
    let first = !ctx.theme_state().classic.widgets.recent_comments_shown;
    ctx.theme_state().classic.widgets.recent_comments_shown = true;
    let list_id = if first {
        b"recentcomments".to_vec()
    } else {
        format!("recentcomments-{number}").into_bytes()
    };
    let html5 = navigation_format(ctx)?;
    if html5 {
        let stripped = wprs_php::tags::strip_tags(&title);
        let trimmed = wprs_formatting::protocols::trim(&stripped).to_vec();
        let label = if trimmed.is_empty() || trimmed == b"0" {
            default_title.to_vec()
        } else {
            trimmed
        };
        let label = super::general::esc_attr(ctx, &label)?;
        output.extend(b"<nav aria-label=\"");
        output.extend(label);
        output.extend(b"\">");
    }
    let list_id = super::general::esc_attr(ctx, &list_id)?;
    output.extend(b"<ul id=\"");
    output.extend(list_id);
    output.extend(b"\">");
    for comment in &comments {
        let author = super::comment_template::comment_author_link(ctx, comment)?;
        let link = crate::comments::comment_link(ctx, comment)?;
        let link = super::general::esc_url(ctx, &link)?;
        let post_id = Value::String(crate::comments::field(comment, "comment_post_ID")).to_int();
        let post_title = match crate::comments::get_post(ctx, post_id)? {
            Some(post) => super::post::get_the_title_of(ctx, &post)?,
            None => Vec::new(),
        };
        output.extend(b"<li class=\"recentcomments\"><span class=\"comment-author-link\">");
        output.extend(author);
        output.extend(b"</span> on <a href=\"");
        output.extend(link);
        output.extend(b"\">");
        output.extend(post_title);
        output.extend(b"</a></li>");
    }
    output.extend(b"</ul>");
    if html5 {
        output.extend(b"</nav>");
    }
    output.extend(arg(args, "after_widget"));
    echo(ctx, output);
    Ok(())
}

/// WP_Widget_Tag_Cloud::widget() for the post_tag taxonomy.
fn tag_cloud<C: ThemeContext>(
    ctx: &mut C,
    args: &PhpArray,
    instance: &PhpArray,
) -> Result<(), ThemeError> {
    crate::widgets::default_locale(ctx)?;
    crate::widgets::require_unhooked(
        ctx,
        &[
            "widget_tag_cloud_args",
            "tag_cloud_sort",
            "wp_generate_tag_cloud_data",
            "wp_generate_tag_cloud",
            "wp_tag_cloud",
        ],
    )?;
    // _get_current_taxonomy(): the instance's taxonomy when it allows tag
    // clouds, else post_tag.
    match instance.get(&key("taxonomy")) {
        None => {}
        Some(Value::String(taxonomy)) if taxonomy == b"post_tag" => {}
        Some(_) => return unsupported("tag cloud widgets for other taxonomies"),
    }
    let title = instance_title(instance, b"Tags")?;
    let default_title = title.clone();
    let cloud = crate::tag_cloud::Cloud {
        smallest: 8.0,
        largest: 22.0,
        unit: b"pt".to_vec(),
        number: 45,
        show_count: set(instance, "count"),
    };
    let tag_cloud = crate::tag_cloud::wp_tag_cloud(ctx, "post_tag", &cloud)?;
    if tag_cloud.is_empty() {
        return Ok(());
    }
    let title = widget_title(ctx, title, instance, "tag_cloud")?;
    echo(ctx, arg(args, "before_widget"));
    title_markup(ctx, args, &title);
    let html5 = navigation_format(ctx)?;
    if html5 {
        open_nav(ctx, &title, &default_title)?;
    }
    echo(ctx, b"<div class=\"tagcloud\">");
    echo(ctx, tag_cloud);
    echo(ctx, b"</div>\n");
    if html5 {
        echo(ctx, b"</nav>");
    }
    echo(ctx, arg(args, "after_widget"));
    Ok(())
}

/// WP_Widget_Calendar::widget().
fn calendar<C: ThemeContext>(
    ctx: &mut C,
    args: &PhpArray,
    instance: &PhpArray,
) -> Result<(), ThemeError> {
    crate::widgets::default_locale(ctx)?;
    crate::widgets::require_unhooked(ctx, &["get_calendar_args"])?;
    let title = instance_title(instance, b"")?;
    let title = widget_title(ctx, title, instance, "calendar")?;
    echo(ctx, arg(args, "before_widget"));
    title_markup(ctx, args, &title);
    // The class's static $instance counter.
    let first = ctx.theme_state().classic.widgets.calendars_shown == 0;
    ctx.theme_state().classic.widgets.calendars_shown += 1;
    if first {
        echo(ctx, b"<div id=\"calendar_wrap\" class=\"calendar_wrap\">");
    } else {
        echo(ctx, b"<div class=\"calendar_wrap\">");
    }
    // get_calendar() reads the $monthnum and $year globals.
    let monthnum = crate::widgets::query_var(ctx, "monthnum");
    let year = crate::widgets::query_var(ctx, "year");
    let html = crate::calendar::get_calendar(ctx, &monthnum, &year)?;
    echo(ctx, html);
    echo(ctx, b"</div>");
    echo(ctx, arg(args, "after_widget"));
    Ok(())
}

/// WP_Widget_Categories::widget() in list mode.
fn categories<C: ThemeContext>(
    ctx: &mut C,
    number: i64,
    args: &PhpArray,
    instance: &PhpArray,
) -> Result<(), ThemeError> {
    crate::widgets::default_locale(ctx)?;
    crate::widgets::require_unhooked(
        ctx,
        &[
            "widget_categories_args",
            "get_categories_taxonomy",
            "category_list_link_attributes",
            "category_css_class",
            "wp_list_categories",
        ],
    )?;
    let default_title = b"Categories";
    let title = instance_title(instance, default_title)?;
    let title = widget_title(ctx, title, instance, "categories")?;
    let count = set(instance, "count");
    let hierarchical = set(instance, "hierarchical");
    echo(ctx, arg(args, "before_widget"));
    title_markup(ctx, args, &title);
    if set(instance, "dropdown") {
        crate::widgets::require_unhooked(
            ctx,
            &["widget_categories_dropdown_args", "wp_dropdown_cats"],
        )?;
        let home = wprs_feeds::content::home_url(ctx, b"")?;
        let home = super::general::esc_url(ctx, &home)?;
        echo(
            ctx,
            [b"<form action=\"".as_slice(), &home, b"\" method=\"get\">"].concat(),
        );
        // The class's static $first_dropdown.
        let first = !ctx.theme_state().classic.widgets.categories_dropdown_shown;
        ctx.theme_state().classic.widgets.categories_dropdown_shown = true;
        let dropdown_id = if first {
            "cat".to_string()
        } else {
            format!("categories-dropdown-{number}")
        };
        let id = super::general::esc_attr(ctx, dropdown_id.as_bytes())?;
        echo(
            ctx,
            [
                b"<label class=\"screen-reader-text\" for=\"".as_slice(),
                &id,
                b"\">",
                &title,
                b"</label>",
            ]
            .concat(),
        );
        // wp_dropdown_categories(): 'selected' defaults to the cat query
        // var on category archives.
        let main = super::conditional::main_query(ctx)?;
        let selected = if main.flags.is_category {
            crate::widgets::strval(&crate::widgets::query_var(ctx, "cat"))?
        } else {
            b"0".to_vec()
        };
        let dropdown = crate::categories::dropdown_categories_by(
            ctx,
            "category",
            &dropdown_id,
            "cat",
            hierarchical,
            count,
            true,
            false,
            "Select Category",
            &selected,
            "term_id",
        )?;
        echo(ctx, dropdown);
        echo(ctx, b"</form>");
        let script = widget_dropdown_script(
            ctx,
            include_str!("categories_widget_dropdown.js"),
            &dropdown_id,
            "WP_Widget_Categories%3A%3Awidget",
        )?;
        echo(ctx, script);
        echo(ctx, arg(args, "after_widget"));
        return Ok(());
    }
    let html5 = navigation_format(ctx)?;
    if html5 {
        open_nav(ctx, &title, default_title)?;
    }
    echo(ctx, b"\n\t\t\t<ul>\n\t\t\t\t");
    // wp_list_categories( array( 'orderby' => 'name', 'show_count' => ...,
    // 'hierarchical' => ..., 'title_li' => '' ) ).
    let list = crate::categories::list_categories(
        ctx,
        "category",
        hierarchical,
        count,
        true,
        false,
        "No categories",
    )?;
    echo(ctx, list);
    echo(ctx, b"\t\t\t</ul>\n\n\t\t\t");
    if html5 {
        echo(ctx, b"</nav>");
    }
    echo(ctx, arg(args, "after_widget"));
    Ok(())
}

/// WP_Nav_Menu_Widget::widget().
fn nav_menu<C: ThemeContext>(
    ctx: &mut C,
    args: &PhpArray,
    instance: &PhpArray,
) -> Result<(), ThemeError> {
    let menu_id = match instance.get(&key("nav_menu")) {
        Some(value) if value.to_bool() => value.to_int(),
        _ => return Ok(()),
    };
    if super::nav_menu::wp_get_nav_menu_object(ctx, menu_id)?.is_none() {
        return Ok(());
    }
    let default_title = b"Menu";
    let title = instance_title(instance, b"")?;
    let title = widget_title(ctx, title, instance, "nav_menu")?;
    echo(ctx, arg(args, "before_widget"));
    title_markup(ctx, args, &title);
    if ctx
        .hooks()
        .has("widget_nav_menu_args", None, None)
        .to_bool()
    {
        return unsupported("widget_nav_menu_args filters");
    }
    let mut nav_args = super::nav_menu::NavMenuArgs {
        menu: Some(menu_id),
        fallback: false,
        ..Default::default()
    };
    if navigation_format(ctx)? {
        let stripped = wprs_php::tags::strip_tags(&title);
        let trimmed = wprs_formatting::protocols::trim(&stripped).to_vec();
        nav_args.container = Some(b"nav".to_vec());
        nav_args.container_aria_label = if trimmed.is_empty() || trimmed == b"0" {
            default_title.to_vec()
        } else {
            trimmed
        };
    }
    super::nav_menu::wp_nav_menu(ctx, nav_args)?;
    echo(ctx, arg(args, "after_widget"));
    Ok(())
}

/// WP_Widget_Pages::widget().
fn pages<C: ThemeContext>(
    ctx: &mut C,
    args: &PhpArray,
    instance: &PhpArray,
) -> Result<(), ThemeError> {
    if ctx.hooks().has("widget_pages_args", None, None).to_bool() {
        return unsupported("widget_pages_args filters");
    }
    let default_title = b"Pages";
    let title = instance_title(instance, default_title)?;
    let title = widget_title(ctx, title, instance, "pages")?;
    let string_of = |name: &str| -> Result<Vec<u8>, ThemeError> {
        match instance.get(&key(name)) {
            Some(value) if value.to_bool() => match value {
                Value::String(s) => Ok(s.clone()),
                Value::Int(n) => Ok(n.to_string().into_bytes()),
                _ => unsupported(format!("non-string pages widget {name}")),
            },
            _ => Ok(Vec::new()),
        }
    };
    let mut sortby = string_of("sortby")?;
    if sortby.is_empty() || sortby == b"menu_order" {
        sortby = b"menu_order, post_title".to_vec();
    }
    let exclude = string_of("exclude")?;
    let output = super::pages::wp_list_pages(ctx, &sortby, &exclude)?;
    if output.is_empty() {
        return Ok(());
    }
    echo(ctx, arg(args, "before_widget"));
    title_markup(ctx, args, &title);
    let html5 = navigation_format(ctx)?;
    if html5 {
        open_nav(ctx, &title, default_title)?;
    }
    echo(ctx, b"\n\t\t\t<ul>\n\t\t\t\t");
    echo(ctx, output);
    echo(ctx, b"\t\t\t</ul>\n\n\t\t\t");
    if html5 {
        echo(ctx, b"</nav>");
    }
    echo(ctx, arg(args, "after_widget"));
    Ok(())
}

/// The `$post` override of the Text and Custom HTML widgets: the queried
/// post on singular requests, else null. Returns the previous global.
fn override_post<C: ThemeContext>(ctx: &mut C) -> Result<Option<wprs_query::Row>, ThemeError> {
    let main = super::conditional::main_query(ctx)?;
    let post = if main.flags.is_singular {
        match wprs_query::wp_query::get_queried_object(ctx, &main)?.0 {
            Some(wprs_query::wp_query::QueriedObject::Post(post)) => Some(post),
            _ => None,
        }
    } else {
        None
    };
    Ok(std::mem::replace(&mut ctx.feed_state().post, post))
}

/// Shortcodes and embeds whose output the widgets would rewrite
/// (the gallery attribute filter, inject_video_max_width_style()).
fn require_plain_widget_text(text: &[u8]) -> Result<(), ThemeError> {
    if wprs_php::pcre::preg_match(b"#<(video|iframe|object|embed)\\s[^>]*>#i", text)
        .map_err(|e| ThemeError::Unsupported(format!("regular expression failure: {e:?}")))?
        .is_some()
    {
        return unsupported("text widgets with video, iframe, object or embed tags");
    }
    if text.windows(8).any(|w| w.eq_ignore_ascii_case(b"[gallery")) {
        return unsupported("gallery shortcodes in text widgets");
    }
    Ok(())
}

fn filter_string<C: ThemeContext>(
    ctx: &mut C,
    hook: &str,
    value: Vec<u8>,
    extra: &[Value],
) -> Result<Vec<u8>, ThemeError> {
    let filtered = apply_filters(ctx, hook, text(&value), extra);
    take_hook_error(ctx)?;
    match filtered {
        Value::String(s) => Ok(s),
        _ => unsupported(format!("non-string {hook} results")),
    }
}

/// WP_Widget_Text::widget().
fn text_widget<C: ThemeContext>(
    ctx: &mut C,
    args: &PhpArray,
    instance: &PhpArray,
) -> Result<(), ThemeError> {
    let title = instance_title(instance, b"")?;
    let title = widget_title(ctx, title, instance, "text")?;
    let body = match instance.get(&key("text")) {
        Some(value) if value.to_bool() => match value {
            Value::String(s) => s.clone(),
            _ => return unsupported("non-string text widget text"),
        },
        _ => Vec::new(),
    };
    require_plain_widget_text(&body)?;
    let mut instance = instance.clone();
    let mut visual = set(&instance, "visual") && set(&instance, "filter");
    if !visual {
        visual = matches!(instance.get(&key("filter")), Some(Value::String(f)) if f == b"content");
    }
    if visual {
        instance.insert(key("filter"), Value::Bool(true));
        instance.insert(key("visual"), Value::Bool(true));
    }
    let legacy_shortcodes = ctx.hooks().has("widget_text", Some("do_shortcode"), None);
    if legacy_shortcodes.to_bool() {
        return unsupported("do_shortcode on widget_text");
    }
    if ctx
        .hooks()
        .has("shortcode_atts_gallery", None, None)
        .to_bool()
    {
        return unsupported("shortcode_atts_gallery callbacks");
    }
    let original = override_post(ctx)?;
    let instance_value = Value::Array(instance.clone());
    let result = (|| -> Result<Vec<u8>, ThemeError> {
        let mut body = filter_string(
            ctx,
            "widget_text",
            body,
            std::slice::from_ref(&instance_value),
        )?;
        if visual {
            body = filter_string(
                ctx,
                "widget_text_content",
                body,
                std::slice::from_ref(&instance_value),
            )?;
        } else {
            let filter = set(&instance, "filter");
            if filter {
                body = wprs_formatting::autop::wpautop(&body, true)
                    .map_err(|e| ThemeError::Unsupported(format!("wpautop: {e:?}")))?;
            }
            // Legacy mode runs widget_text_content's do_shortcode itself.
            if ctx
                .hooks()
                .has("widget_text_content", Some("do_shortcode"), None)
                .to_bool()
            {
                if filter {
                    body = wprs_formatting::autop::shortcode_unautop(ctx, &body).map_err(|e| {
                        ThemeError::Unsupported(format!("shortcode_unautop: {e:?}"))
                    })?;
                }
                let mut state = std::mem::take(&mut ctx.feed_state().shortcodes);
                let done = wprs_feeds::content::shortcodes::do_shortcode_with_state(
                    ctx, &body, false, &mut state,
                );
                ctx.feed_state().shortcodes = state;
                body = done?;
            }
        }
        Ok(body)
    })();
    ctx.feed_state().post = original;
    let body = result?;
    echo(ctx, arg(args, "before_widget"));
    if !title.is_empty() && title != b"0" {
        echo(
            ctx,
            [
                arg(args, "before_title").as_slice(),
                &title,
                &arg(args, "after_title"),
            ]
            .concat(),
        );
    }
    require_plain_widget_text(&body)?;
    echo(ctx, b"\t\t\t<div class=\"textwidget\">");
    echo(ctx, body);
    echo(ctx, b"</div>\n\t\t");
    echo(ctx, arg(args, "after_widget"));
    Ok(())
}

/// WP_Widget_Custom_HTML::widget().
fn custom_html<C: ThemeContext>(
    ctx: &mut C,
    args: &PhpArray,
    instance: &PhpArray,
) -> Result<(), ThemeError> {
    if ctx
        .hooks()
        .has("shortcode_atts_gallery", None, None)
        .to_bool()
    {
        return unsupported("shortcode_atts_gallery callbacks");
    }
    // array_merge( $this->default_instance, $instance ).
    let mut merged = PhpArray::new();
    merged.insert(key("title"), text(b""));
    merged.insert(key("content"), text(b""));
    for (k, v) in instance.iter() {
        merged.insert(k.clone(), v.clone());
    }
    let title = match merged.get(&key("title")) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => Vec::new(),
        _ => return unsupported("non-string custom HTML widget titles"),
    };
    let original = override_post(ctx)?;
    let result = (|| -> Result<(Vec<u8>, Vec<u8>), ThemeError> {
        let title = widget_title(ctx, title, &merged, "custom_html")?;
        let content = match merged.get(&key("content")) {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Null) | None => Vec::new(),
            _ => return unsupported("non-string custom HTML widget content"),
        };
        let mut simulated = merged.clone();
        simulated.insert(key("text"), text(&content));
        simulated.insert(key("filter"), Value::Bool(false));
        simulated.insert(key("visual"), Value::Bool(false));
        simulated.remove(&key("content"));
        let content = filter_string(ctx, "widget_text", content, &[Value::Array(simulated)])?;
        let content = filter_string(
            ctx,
            "widget_custom_html_content",
            content,
            &[Value::Array(merged.clone())],
        )?;
        Ok((title, content))
    })();
    ctx.feed_state().post = original;
    let (title, content) = result?;
    // preg_replace( '/(?<=\\sclass=["\'])/', 'widget_text ', $before_widget ).
    let before = wprs_php::pcre::preg_replace(
        b"/(?<=\\sclass=[\"'])/",
        b"widget_text ",
        &arg(args, "before_widget"),
        None,
    )
    .map_err(|e| ThemeError::Unsupported(format!("regular expression failure: {e:?}")))?
    .0;
    echo(ctx, before);
    if !title.is_empty() && title != b"0" {
        echo(
            ctx,
            [
                arg(args, "before_title").as_slice(),
                &title,
                &arg(args, "after_title"),
            ]
            .concat(),
        );
    }
    echo(ctx, b"<div class=\"textwidget custom-html-widget\">");
    echo(ctx, content);
    echo(ctx, b"</div>");
    echo(ctx, arg(args, "after_widget"));
    Ok(())
}

/// The widgets' dropdown scripts: wp_print_inline_script_tag(
/// wp_remove_surrounding_empty_script_tags( $script ) . "\n//# sourceURL=" .
/// rawurlencode( __METHOD__ ) ), with the dropdown ID JSON-encoded.
fn widget_dropdown_script<C: ThemeContext>(
    ctx: &mut C,
    js: &str,
    dropdown_id: &str,
    method: &str,
) -> Result<Vec<u8>, ThemeError> {
    let id = crate::page::json_string(dropdown_id.as_bytes())?;
    let script = format!("{js}{id} );\n\n//# sourceURL={method}");
    wprs_scripts::wp_get_inline_script_tag(ctx, &script, Vec::new())
        .map_err(|e| ThemeError::Unsupported(e.to_string()))
}
