//! post-template.php's wp_list_pages() and Walker_Page, for the arguments
//! the Pages widget passes (`title_li` empty, no date, the default walker).
use super::take_hook_error;
use crate::{ThemeContext, ThemeError};
use wprs_feeds::content;
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;
use wprs_query::wp_query::{WpQuery, post_id};

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn parent_of(page: &Row) -> i64 {
    Value::String(content::field(page, "post_parent")).to_int()
}

/// get_pages( array( 'sort_column' => $sort_column, 'exclude' => $exclude,
/// 'hierarchical' => 0 ) ): published pages ordered by the sort columns.
fn get_pages<C: ThemeContext>(
    ctx: &mut C,
    sort_column: &[u8],
    exclude: &[i64],
) -> Result<Vec<Row>, ThemeError> {
    crate::comments::require_unhooked(ctx, &["get_pages_query_args", "get_pages"])?;
    // wp_parse_list( $sort_column ), with *_gmt modified columns renamed.
    let mut columns = Vec::new();
    for part in sort_column.split(|c| matches!(c, b',' | b' ' | b'\t' | b'\n' | b'\r')) {
        if part.is_empty() {
            continue;
        }
        let column = match part {
            b"post_modified_gmt" => b"post_modified".as_slice(),
            b"modified_gmt" => b"modified".as_slice(),
            other => other,
        };
        if !columns.contains(&column) {
            columns.push(column);
        }
    }
    let mut args = PhpArray::new();
    // array_fill_keys( $orderby, 'ASC' ) orders each column ascending, the
    // same clause as the space-separated form with order ASC.
    args.insert(key("orderby"), Value::String(columns.join(&b' ')));
    args.insert(key("order"), Value::String(b"ASC".to_vec()));
    let mut not_in = PhpArray::new();
    for (i, id) in exclude.iter().enumerate() {
        not_in.insert(Key::Int(i as i64), Value::Int(*id));
    }
    args.insert(key("post__not_in"), Value::Array(not_in));
    args.insert(key("posts_per_page"), Value::Int(-1));
    args.insert(key("post_type"), Value::String(b"page".to_vec()));
    args.insert(key("post_status"), Value::String(b"publish".to_vec()));
    args.insert(key("update_post_term_cache"), Value::Bool(false));
    args.insert(key("update_post_meta_cache"), Value::Bool(false));
    args.insert(key("ignore_sticky_posts"), Value::Bool(true));
    args.insert(key("no_found_rows"), Value::Bool(true));
    let mut query = WpQuery::default();
    query.query(ctx, args)?;
    Ok(query.posts)
}

/// wp_list_pages( array( 'title_li' => '', 'echo' => 0, 'sort_column' =>
/// $sort_column, 'exclude' => $exclude ) ).
pub fn wp_list_pages<C: ThemeContext>(
    ctx: &mut C,
    sort_column: &[u8],
    exclude: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    crate::comments::require_unhooked(
        ctx,
        &[
            "wp_list_pages_excludes",
            "wp_list_pages",
            "page_css_class",
            "page_menu_link_attributes",
        ],
    )?;
    // preg_replace( '/[^0-9,]/', '', $exclude ), then explode( ',', ... ).
    let exclude: Vec<u8> = exclude
        .iter()
        .copied()
        .filter(|c| c.is_ascii_digit() || *c == b',')
        .collect();
    let exclude: Vec<i64> = exclude
        .split(|c| *c == b',')
        .map(|id| Value::String(id.to_vec()).to_int().abs())
        .filter(|id| *id != 0)
        .collect();
    let pages = get_pages(ctx, sort_column, &exclude)?;
    if pages.is_empty() {
        return Ok(Vec::new());
    }
    let main = super::conditional::main_query(ctx)?;
    let flags = main.flags;
    let (queried, queried_id) = wprs_query::wp_query::get_queried_object(ctx, &main)?;
    let current_page = if flags.is_page || flags.is_attachment || flags.is_posts_page {
        queried_id
    } else if flags.is_singular {
        match &queried {
            Some(wprs_query::wp_query::QueriedObject::Post(post))
                if content::field(post, "post_type") == b"page" =>
            {
                post_id(post)
            }
            Some(wprs_query::wp_query::QueriedObject::Post(post))
                if content::field(post, "post_type") == b"post"
                    || content::field(post, "post_type") == b"attachment" =>
            {
                0
            }
            Some(wprs_query::wp_query::QueriedObject::Post(_)) => {
                return unsupported("wp_list_pages() on other singular post types");
            }
            _ => 0,
        }
    } else {
        0
    };
    // walk_page_tree(): $args['pages_with_children'].
    let with_children: Vec<i64> = pages
        .iter()
        .map(parent_of)
        .filter(|parent| *parent != 0)
        .collect();
    // The current page's ancestors and parent.
    let mut ancestors = Vec::new();
    let mut current_parent = 0;
    if current_page != 0
        && let Some(current) = crate::comments::get_post(ctx, current_page)?
    {
        current_parent = parent_of(&current);
        let mut parent = current_parent;
        while parent != 0 && !ancestors.contains(&parent) && parent != current_page {
            ancestors.push(parent);
            parent = match crate::comments::get_post(ctx, parent)? {
                Some(row) => parent_of(&row),
                None => 0,
            };
        }
    }
    let page_for_posts = wprs_options::get(ctx, "page_for_posts", None)?.to_int();
    let mut walk = PageWalk {
        out: Vec::new(),
        children: Vec::new(),
        current_page,
        current_parent,
        ancestors,
        page_for_posts,
        with_children,
    };
    // Walker::walk( $pages, 0, ... ).
    let mut top: Vec<&Row> = Vec::new();
    for page in &pages {
        let parent = parent_of(page);
        if parent == 0 {
            top.push(page);
        } else {
            walk.push_child(parent, page);
        }
    }
    if top.is_empty() {
        let root = parent_of(&pages[0]);
        walk.children.clear();
        for page in &pages {
            let parent = parent_of(page);
            if parent == root {
                top.push(page);
            } else {
                walk.push_child(parent, page);
            }
        }
    }
    for page in top {
        walk.display(ctx, page, 0, 0)?;
    }
    let orphans: Vec<&Row> = std::mem::take(&mut walk.children)
        .into_iter()
        .flat_map(|(_, kids)| kids)
        .collect();
    for orphan in orphans {
        walk.display(ctx, orphan, 1, 0)?;
    }
    Ok(walk.out)
}

struct PageWalk<'a> {
    out: Vec<u8>,
    children: Vec<(i64, Vec<&'a Row>)>,
    current_page: i64,
    current_parent: i64,
    ancestors: Vec<i64>,
    page_for_posts: i64,
    with_children: Vec<i64>,
}

impl<'a> PageWalk<'a> {
    fn push_child(&mut self, parent: i64, page: &'a Row) {
        match self.children.iter_mut().find(|(id, _)| *id == parent) {
            Some((_, kids)) => kids.push(page),
            None => self.children.push((parent, vec![page])),
        }
    }

    /// Walker::display_element().
    fn display<C: ThemeContext>(
        &mut self,
        ctx: &mut C,
        page: &'a Row,
        max_depth: i64,
        depth: i64,
    ) -> Result<(), ThemeError> {
        self.start_el(ctx, page, depth)?;
        let id = post_id(page);
        let mut new_level = false;
        if (max_depth == 0 || max_depth > depth + 1)
            && let Some(at) = self.children.iter().position(|(parent, _)| *parent == id)
        {
            let (_, kids) = self.children.remove(at);
            for child in kids {
                if !new_level {
                    new_level = true;
                    let indent = "\t".repeat(usize::try_from(depth).unwrap_or(0));
                    self.out
                        .extend(format!("\n{indent}<ul class='children'>\n").as_bytes());
                }
                self.display(ctx, child, max_depth, depth + 1)?;
            }
        }
        if new_level {
            let indent = "\t".repeat(usize::try_from(depth).unwrap_or(0));
            self.out.extend(format!("{indent}</ul>\n").as_bytes());
        }
        self.out.extend(b"</li>\n");
        Ok(())
    }

    /// Walker_Page::start_el() with item_spacing 'preserve'.
    fn start_el<C: ThemeContext>(
        &mut self,
        ctx: &mut C,
        page: &Row,
        depth: i64,
    ) -> Result<(), ThemeError> {
        let id = post_id(page);
        let indent = "\t".repeat(usize::try_from(depth).unwrap_or(0));
        let mut classes = vec!["page_item".to_string(), format!("page-item-{id}")];
        if self.with_children.contains(&id) {
            classes.push("page_item_has_children".into());
        }
        if self.current_page != 0 {
            if self.ancestors.contains(&id) {
                classes.push("current_page_ancestor".into());
            }
            if id == self.current_page {
                classes.push("current_page_item".into());
            } else if id == self.current_parent {
                classes.push("current_page_parent".into());
            }
        } else if self.page_for_posts == id {
            classes.push("current_page_parent".into());
        }
        let class = content::esc_attr(ctx, classes.join(" ").as_bytes())?;
        let mut title = content::field(page, "post_title");
        if title.is_empty() {
            title = format!("#{id} (no title)").into_bytes();
        }
        let href = super::post::get_permalink_of(ctx, page)?;
        let href = content::esc_url(ctx, &href)?;
        let aria: &[u8] = if id == self.current_page {
            b" aria-current=\"page\""
        } else {
            b""
        };
        let title = apply_filters(ctx, "the_title", Value::String(title), &[Value::Int(id)]);
        take_hook_error(ctx)?;
        let Value::String(title) = title else {
            return unsupported("non-string the_title results");
        };
        self.out.extend(indent.as_bytes());
        self.out.extend(b"<li class=\"");
        self.out.extend(class);
        self.out.extend(b"\"><a");
        if !href.is_empty() {
            self.out.extend(b" href=\"");
            self.out.extend(href);
            self.out.extend(b"\"");
        }
        self.out.extend(aria);
        self.out.extend(b">");
        self.out.extend(title);
        self.out.extend(b"</a>");
        Ok(())
    }
}
