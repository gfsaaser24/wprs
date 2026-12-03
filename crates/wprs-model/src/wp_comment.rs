//! `WP_Comment` from pinned wp-includes/class-wp-comment.php: the hermetic object
//! half (construction, `to_array`, the child tree). `get_instance`, `__get` and
//! `__isset` read the cache or posts and `get_children` may query comments; those
//! database paths report `Unsupported` here.

use std::cell::RefCell;
use std::rc::Rc;
use wprs_formatting::query_arg::wp_parse_args;
use wprs_hooks::HookContext;
use wprs_php::{Key, PhpArray, Value};

pub type CommentRef = Rc<RefCell<WpComment>>;

const POST_FIELDS: [&str; 21] = [
    "post_author",
    "post_date",
    "post_date_gmt",
    "post_content",
    "post_title",
    "post_excerpt",
    "post_status",
    "comment_status",
    "ping_status",
    "post_name",
    "to_ping",
    "pinged",
    "post_modified",
    "post_modified_gmt",
    "post_content_filtered",
    "post_parent",
    "guid",
    "menu_order",
    "post_type",
    "post_mime_type",
    "comment_count",
];

#[derive(Debug, PartialEq, Eq)]
pub enum CommentObjectError {
    /// The pinned code would query comments, the cache or posts.
    Unsupported(&'static str),
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// A `WP_Comment`: `vars` holds the declared public properties and dynamic ones, in
/// `get_object_vars()` order; `children` and `populated_children` are the protected state.
#[derive(Debug)]
pub struct WpComment {
    pub vars: PhpArray,
    /// `None` is PHP `null`; keys are `(int) comment_ID`.
    pub children: Option<Vec<(i64, CommentRef)>>,
    pub populated_children: bool,
}

fn declared_defaults() -> PhpArray {
    let mut out = PhpArray::new();
    out.insert(key("comment_ID"), Value::Null);
    out.insert(key("comment_post_ID"), text("0"));
    out.insert(key("comment_author"), text(""));
    out.insert(key("comment_author_email"), text(""));
    out.insert(key("comment_author_url"), text(""));
    out.insert(key("comment_author_IP"), text(""));
    out.insert(key("comment_date"), text("0000-00-00 00:00:00"));
    out.insert(key("comment_date_gmt"), text("0000-00-00 00:00:00"));
    out.insert(key("comment_content"), Value::Null);
    out.insert(key("comment_karma"), text("0"));
    out.insert(key("comment_approved"), text("1"));
    out.insert(key("comment_agent"), text(""));
    out.insert(key("comment_type"), text("comment"));
    out.insert(key("comment_parent"), text("0"));
    out.insert(key("user_id"), text("0"));
    out
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::String(s) => !(s.is_empty() || s == b"0"),
        Value::Array(a) => a.iter().next().is_some(),
        other => other.to_bool(),
    }
}

fn int_of(value: &Value) -> i64 {
    match value {
        Value::Int(n) => *n,
        Value::Bool(b) => i64::from(*b),
        Value::Null => 0,
        Value::String(s) => {
            let text = String::from_utf8_lossy(s);
            let trimmed = text.trim_start();
            let end = trimmed
                .char_indices()
                .take_while(|(i, c)| c.is_ascii_digit() || (*i == 0 && (*c == '-' || *c == '+')))
                .map(|(i, c)| i + c.len_utf8())
                .last()
                .unwrap_or(0);
            trimmed[..end].parse().unwrap_or(0)
        }
        other => i64::from(other.to_bool()),
    }
}

impl WpComment {
    /// `new WP_Comment( $comment )`: copies every property of `$comment` (an object's
    /// properties, here an ordered array with string keys).
    pub fn new(comment: &PhpArray) -> CommentRef {
        let mut vars = declared_defaults();
        for (k, v) in comment.iter() {
            vars.insert(k.clone(), v.clone());
        }
        Rc::new(RefCell::new(Self {
            vars,
            children: None,
            populated_children: false,
        }))
    }

    pub fn comment_id(&self) -> Value {
        self.vars
            .get_bytes(b"comment_ID")
            .cloned()
            .unwrap_or(Value::Null)
    }

    /// `to_array()`: `get_object_vars( $this )`, protected state included, in declaration order.
    pub fn to_array(&self) -> PhpArray {
        let mut out = PhpArray::new();
        let mut dynamic = Vec::new();
        let declared = declared_defaults();
        for (k, v) in self.vars.iter() {
            if declared.get(k).is_some() {
                out.insert(k.clone(), v.clone());
            } else {
                dynamic.push((k.clone(), v.clone()));
            }
        }
        let children = match &self.children {
            None => Value::Null,
            Some(items) => {
                let mut array = PhpArray::new();
                for (id, child) in items {
                    array.insert(Key::Int(*id), comment_value(child));
                }
                Value::Array(array)
            }
        };
        out.insert(key("children"), children);
        out.insert(
            key("populated_children"),
            Value::Bool(self.populated_children),
        );
        let mut fields = PhpArray::new();
        for (i, field) in POST_FIELDS.iter().enumerate() {
            fields.insert(Key::Int(i as i64), text(field));
        }
        out.insert(key("post_fields"), Value::Array(fields));
        for (k, v) in dynamic {
            out.insert(k, v);
        }
        out
    }

    /// `add_child( $child )`.
    pub fn add_child(&mut self, child: &CommentRef) {
        let id = int_of(&child.borrow().comment_id());
        let children = self.children.get_or_insert_with(Vec::new);
        match children.iter_mut().find(|(k, _)| *k == id) {
            Some(slot) => slot.1 = Rc::clone(child),
            None => children.push((id, Rc::clone(child))),
        }
    }

    /// `get_child( $child_id )`.
    pub fn get_child(&self, child_id: &Value) -> Option<CommentRef> {
        let id = match child_id {
            Value::Int(n) => *n,
            Value::Bool(b) => i64::from(*b),
            Value::String(s) => {
                let as_int = int_of(child_id);
                if as_int.to_string().as_bytes() != s.as_slice() {
                    return None;
                }
                as_int
            }
            _ => return None,
        };
        self.children
            .as_ref()?
            .iter()
            .find(|(k, _)| *k == id)
            .map(|(_, c)| Rc::clone(c))
    }

    /// `populated_children( $set )`.
    pub fn populated_children(&mut self, set: &Value) {
        self.populated_children = set.to_bool();
    }
}

/// The object a PHP `WP_Comment` handle stands for, as a value: its `to_array()`.
pub fn comment_value(comment: &CommentRef) -> Value {
    Value::Object {
        class: "WP_Comment".into(),
        properties: comment.borrow().to_array(),
    }
}

/// `get_children( $args )` for the paths that never query: `Unsupported` otherwise.
pub fn get_children<C: HookContext>(
    ctx: &mut C,
    comment: &CommentRef,
    args: &Value,
) -> Result<Vec<(Key, CommentRef)>, CommentObjectError> {
    let mut defaults = PhpArray::new();
    defaults.insert(key("format"), text("tree"));
    defaults.insert(key("status"), text("all"));
    defaults.insert(key("hierarchical"), text("threaded"));
    defaults.insert(key("orderby"), text(""));
    let mut parsed = wp_parse_args(ctx, args, &Value::Array(defaults));
    parsed.insert(key("parent"), comment.borrow().comment_id());
    let counted = parsed.get_bytes(b"count").is_some_and(truthy);
    let ids = matches!(parsed.get_bytes(b"fields"), Some(Value::String(f)) if f == b"ids");
    if counted || ids {
        return Err(CommentObjectError::Unsupported("get_comments"));
    }
    if comment.borrow().children.is_none() {
        if comment.borrow().populated_children {
            comment.borrow_mut().children = Some(Vec::new());
        } else {
            return Err(CommentObjectError::Unsupported("get_comments"));
        }
    }
    let children: Vec<(i64, CommentRef)> = comment.borrow().children.clone().unwrap_or_default();
    let flat = matches!(parsed.get_bytes(b"format"), Some(Value::String(f)) if f == b"flat");
    if !flat {
        return Ok(children
            .into_iter()
            .map(|(id, c)| (Key::Int(id), c))
            .collect());
    }
    let mut out = Vec::new();
    for (_, child) in children {
        let mut child_args = parsed.clone();
        child_args.insert(key("format"), text("flat"));
        child_args.remove(&key("parent"));
        out.push((Key::Int(out.len() as i64), Rc::clone(&child)));
        for (_, nested) in get_children(ctx, &child, &Value::Array(child_args))? {
            out.push((Key::Int(out.len() as i64), nested));
        }
    }
    Ok(out)
}
