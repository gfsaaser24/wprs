//! link-template.php: the posts-page links of the main query (next_posts,
//! previous_posts, get_next_posts_link, get_posts_nav_link and the echoing
//! wrappers). `$paged` is the main query's `paged` variable.

use crate::{ThemeContext, ThemeError};
use wprs_feeds::content;
use wprs_php::{Key, Value};

fn paged<C: ThemeContext>(ctx: &mut C) -> Result<i64, ThemeError> {
    let main = crate::classic::conditional::main_query(ctx)?;
    Ok(main
        .vars
        .get(&Key::from_bytes(b"paged".to_vec()))
        .map_or(0, Value::to_int))
}

fn is_single<C: ThemeContext>(ctx: &mut C) -> Result<bool, ThemeError> {
    Ok(crate::classic::conditional::main_query(ctx)?
        .flags
        .is_single)
}

/// preg_replace( '/&([^#])(?![a-z]{1,8};)/i', '&#038;$1', $text ).
fn escape_ampersands(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text[i] == b'&' && i + 1 < text.len() && text[i + 1] != b'#' {
            let after = i + 2;
            let letters = text[after..]
                .iter()
                .take_while(|c| c.is_ascii_alphabetic())
                .count();
            let entity = (1..=letters.min(8)).any(|n| text.get(after + n) == Some(&b';'));
            if !entity {
                out.extend_from_slice(b"&#038;");
                out.push(text[i + 1]);
                i += 2;
                continue;
            }
        }
        out.push(text[i]);
        i += 1;
    }
    out
}

/// get_next_posts_page_link( $max_page ): null on single views or past the last page.
pub fn get_next_posts_page_link<C: ThemeContext>(
    ctx: &mut C,
    max_page: i64,
) -> Result<Option<Vec<u8>>, ThemeError> {
    if is_single(ctx)? {
        return Ok(None);
    }
    let current = paged(ctx)?;
    let next_page = (if current != 0 { current } else { 1 }) + 1;
    if max_page == 0 || max_page >= next_page {
        return crate::query_loop::pagenum_link(ctx, next_page).map(Some);
    }
    Ok(None)
}

/// next_posts( $max_page, false ).
pub fn next_posts<C: ThemeContext>(ctx: &mut C, max_page: i64) -> Result<Vec<u8>, ThemeError> {
    match get_next_posts_page_link(ctx, max_page)? {
        Some(link) if !link.is_empty() && link != b"0" => Ok(content::esc_url(ctx, &link)?),
        _ => Ok(Vec::new()),
    }
}

/// get_previous_posts_page_link(): null on single views.
pub fn get_previous_posts_page_link<C: ThemeContext>(
    ctx: &mut C,
) -> Result<Option<Vec<u8>>, ThemeError> {
    if is_single(ctx)? {
        return Ok(None);
    }
    let previous = (paged(ctx)? - 1).max(1);
    crate::query_loop::pagenum_link(ctx, previous).map(Some)
}

/// previous_posts( false ).
pub fn previous_posts<C: ThemeContext>(ctx: &mut C) -> Result<Vec<u8>, ThemeError> {
    match get_previous_posts_page_link(ctx)? {
        Some(link) if !link.is_empty() && link != b"0" => Ok(content::esc_url(ctx, &link)?),
        _ => Ok(Vec::new()),
    }
}

fn link_attributes<C: ThemeContext>(ctx: &mut C, hook: &str) -> Result<Vec<u8>, ThemeError> {
    let filtered = wprs_hooks::apply_filters(ctx, hook, Value::String(Vec::new()), &[]);
    Ok(match filtered {
        Value::String(s) => s,
        Value::Null | Value::Bool(false) => Vec::new(),
        other => other.to_string_bytes(),
    })
}

fn anchor(href: &[u8], attr: &[u8], label: &[u8]) -> Vec<u8> {
    [
        b"<a href=\"".as_slice(),
        href,
        b"\" ",
        attr,
        b">",
        &escape_ampersands(label),
        b"</a>",
    ]
    .concat()
}

/// get_next_posts_link( $label, $max_page ): null when there is no next page.
pub fn get_next_posts_link<C: ThemeContext>(
    ctx: &mut C,
    label: Option<&str>,
    max_page: i64,
) -> Result<Option<Vec<u8>>, ThemeError> {
    let main = crate::classic::conditional::main_query(ctx)?;
    let max_page = if max_page != 0 {
        max_page
    } else {
        main.max_num_pages
    };
    let current = paged(ctx)?;
    let next_page = (if current != 0 { current } else { 1 }) + 1;
    let label = label.unwrap_or("Next Page &raquo;");
    if !is_single(ctx)? && next_page <= max_page {
        let attr = link_attributes(ctx, "next_posts_link_attributes")?;
        let href = next_posts(ctx, max_page)?;
        return Ok(Some(anchor(&href, &attr, label.as_bytes())));
    }
    Ok(None)
}

/// get_previous_posts_link( $label ): null on the first page.
pub fn get_previous_posts_link<C: ThemeContext>(
    ctx: &mut C,
    label: Option<&str>,
) -> Result<Option<Vec<u8>>, ThemeError> {
    let label = label.unwrap_or("&laquo; Previous Page");
    if !is_single(ctx)? && paged(ctx)? > 1 {
        let attr = link_attributes(ctx, "previous_posts_link_attributes")?;
        let href = previous_posts(ctx)?;
        return Ok(Some(anchor(&href, &attr, label.as_bytes())));
    }
    Ok(None)
}

/// next_posts_link( $label, $max_page ).
pub fn next_posts_link<C: ThemeContext>(
    ctx: &mut C,
    label: Option<&str>,
    max_page: i64,
) -> Result<(), ThemeError> {
    if let Some(link) = get_next_posts_link(ctx, label, max_page)? {
        crate::classic::echo(ctx, link);
    }
    Ok(())
}

/// previous_posts_link( $label ).
pub fn previous_posts_link<C: ThemeContext>(
    ctx: &mut C,
    label: Option<&str>,
) -> Result<(), ThemeError> {
    if let Some(link) = get_previous_posts_link(ctx, label)? {
        crate::classic::echo(ctx, link);
    }
    Ok(())
}

/// get_posts_nav_link( [ sep, prelabel, nxtlabel ] ); `None` keeps the default.
pub fn get_posts_nav_link<C: ThemeContext>(
    ctx: &mut C,
    sep: Option<&str>,
    prelabel: Option<&str>,
    nxtlabel: Option<&str>,
) -> Result<Vec<u8>, ThemeError> {
    let main = crate::classic::conditional::main_query(ctx)?;
    if main.flags.is_singular {
        return Ok(Vec::new());
    }
    let mut sep = sep.unwrap_or(" &#8212; ").to_string();
    let current = paged(ctx)?;
    if current < 2 || current >= main.max_num_pages {
        sep.clear();
    }
    let mut out = Vec::new();
    if main.max_num_pages > 1 {
        out.extend(get_previous_posts_link(ctx, prelabel)?.unwrap_or_default());
        out.extend(escape_ampersands(sep.as_bytes()));
        out.extend(get_next_posts_link(ctx, nxtlabel, 0)?.unwrap_or_default());
    }
    Ok(out)
}

/// posts_nav_link( $sep, $prelabel, $nxtlabel ): empty arguments keep the defaults.
pub fn posts_nav_link<C: ThemeContext>(
    ctx: &mut C,
    sep: &str,
    prelabel: &str,
    nxtlabel: &str,
) -> Result<(), ThemeError> {
    fn keep(s: &str) -> Option<&str> {
        (!s.is_empty() && s != "0").then_some(s)
    }
    let link = get_posts_nav_link(ctx, keep(sep), keep(prelabel), keep(nxtlabel))?;
    crate::classic::echo(ctx, link);
    Ok(())
}

/// Arguments of get_the_posts_navigation() and get_the_posts_pagination();
/// `None` keeps the default.
#[derive(Default)]
pub struct PostsNavigationArgs<'a> {
    pub prev_text: Option<&'a str>,
    pub next_text: Option<&'a str>,
    pub screen_reader_text: Option<&'a str>,
    pub aria_label: Option<&'a str>,
    pub class: Option<&'a str>,
    pub mid_size: Option<i64>,
    pub before_page_number: Option<&'a str>,
    pub after_page_number: Option<&'a str>,
}

fn filled(s: Option<&str>) -> Option<&str> {
    s.filter(|s| !s.is_empty() && *s != "0")
}

/// The aria label after wp_parse_args: given, else the screen reader text,
/// else `default`.
fn aria<'a>(args: &PostsNavigationArgs<'a>, default: &'a str) -> &'a str {
    match filled(args.aria_label) {
        Some(label) => label,
        None if filled(args.screen_reader_text).is_some() => {
            args.screen_reader_text.unwrap_or_default()
        }
        None => args.aria_label.unwrap_or(default),
    }
}

/// get_the_posts_navigation( $args ).
pub fn get_the_posts_navigation<C: ThemeContext>(
    ctx: &mut C,
    args: &PostsNavigationArgs,
) -> Result<Vec<u8>, ThemeError> {
    let main = crate::classic::conditional::main_query(ctx)?;
    if main.max_num_pages <= 1 {
        return Ok(Vec::new());
    }
    let next_link = get_previous_posts_link(ctx, Some(args.next_text.unwrap_or("Newer posts")))?;
    let prev_link = get_next_posts_link(ctx, Some(args.prev_text.unwrap_or("Older posts")), 0)?;
    let mut navigation = Vec::new();
    let truthy = |b: &Option<Vec<u8>>| b.as_ref().is_some_and(|b| !b.is_empty() && b != b"0");
    if truthy(&prev_link) {
        navigation.extend_from_slice(b"<div class=\"nav-previous\">");
        navigation.extend(prev_link.unwrap_or_default());
        navigation.extend_from_slice(b"</div>");
    }
    if truthy(&next_link) {
        navigation.extend_from_slice(b"<div class=\"nav-next\">");
        navigation.extend(next_link.unwrap_or_default());
        navigation.extend_from_slice(b"</div>");
    }
    crate::adjacent_posts::navigation_markup(
        ctx,
        &navigation,
        args.class.unwrap_or("posts-navigation"),
        filled(args.screen_reader_text).unwrap_or("Posts navigation"),
        aria(args, "Posts"),
    )
}

/// get_the_posts_pagination( $args ) for the plain list type.
pub fn get_the_posts_pagination<C: ThemeContext>(
    ctx: &mut C,
    args: &PostsNavigationArgs,
) -> Result<Vec<u8>, ThemeError> {
    let main = crate::classic::conditional::main_query(ctx)?;
    if main.max_num_pages <= 1 {
        return Ok(Vec::new());
    }
    let mut args_arr = wprs_php::PhpArray::new();
    let put = |arr: &mut wprs_php::PhpArray, k: &str, v: Value| {
        arr.insert(wprs_php::Key::from_bytes(k.as_bytes().to_vec()), v);
    };
    let default_sr = filled(args.screen_reader_text).unwrap_or("Posts pagination");
    let default_aria = aria(args, "Posts pagination");
    put(
        &mut args_arr,
        "mid_size",
        Value::Int(args.mid_size.unwrap_or(1)),
    );
    put(
        &mut args_arr,
        "prev_text",
        Value::String(args.prev_text.unwrap_or("Previous").as_bytes().to_vec()),
    );
    put(
        &mut args_arr,
        "next_text",
        Value::String(args.next_text.unwrap_or("Next").as_bytes().to_vec()),
    );
    put(
        &mut args_arr,
        "screen_reader_text",
        Value::String(default_sr.as_bytes().to_vec()),
    );
    put(
        &mut args_arr,
        "aria_label",
        Value::String(default_aria.as_bytes().to_vec()),
    );
    put(
        &mut args_arr,
        "class",
        Value::String(args.class.unwrap_or("pagination").as_bytes().to_vec()),
    );
    if let Some(v) = args.before_page_number {
        put(
            &mut args_arr,
            "before_page_number",
            Value::String(v.as_bytes().to_vec()),
        );
    }
    if let Some(v) = args.after_page_number {
        put(
            &mut args_arr,
            "after_page_number",
            Value::String(v.as_bytes().to_vec()),
        );
    }
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "the_posts_pagination_args",
        Value::Array(args_arr.clone()),
        &[],
    );
    let filtered_arr = match filtered {
        Value::Array(a) => a,
        _ => args_arr,
    };
    let get_str = |k: &str, fallback: &str| -> String {
        filtered_arr
            .get_bytes(k.as_bytes())
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_else(|| fallback.to_string())
    };
    let mid_size = filtered_arr.get_bytes(b"mid_size").map_or(1, Value::to_int);
    let prev = get_str("prev_text", "Previous");
    let next = get_str("next_text", "Next");
    let sr = get_str("screen_reader_text", default_sr);
    let aria_label = get_str("aria_label", default_aria);
    let class = get_str("class", "pagination");
    let before_page_number = get_str("before_page_number", "");
    let after_page_number = get_str("after_page_number", "");

    let current = paged(ctx)?;
    let current = if current != 0 { current } else { 1 };
    let (base, format) = crate::query_loop::default_base_format(ctx)?;
    let links = crate::query_loop::paginate_links(
        ctx,
        &base,
        &format,
        main.max_num_pages,
        current,
        Some(mid_size),
        Vec::new(),
        &crate::query_loop::Paginate {
            prev_next: Some((prev.as_bytes(), next.as_bytes())),
            before_page_number: before_page_number.as_bytes(),
            after_page_number: after_page_number.as_bytes(),
            add_fragment: b"",
        },
    )?;
    let Some(links) = links.filter(|l| !l.is_empty() && l != b"0") else {
        return Ok(Vec::new());
    };
    crate::adjacent_posts::navigation_markup(ctx, &links, &class, &sr, &aria_label)
}

/// the_posts_navigation().
pub fn the_posts_navigation<C: ThemeContext>(
    ctx: &mut C,
    args: &PostsNavigationArgs,
) -> Result<(), ThemeError> {
    let out = get_the_posts_navigation(ctx, args)?;
    crate::classic::echo(ctx, out);
    Ok(())
}

/// the_posts_pagination().
pub fn the_posts_pagination<C: ThemeContext>(
    ctx: &mut C,
    args: &PostsNavigationArgs,
) -> Result<(), ThemeError> {
    let out = get_the_posts_pagination(ctx, args)?;
    crate::classic::echo(ctx, out);
    Ok(())
}
