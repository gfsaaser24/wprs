//! wp-includes/class-wp-walker.php (7.1.4): the Walker tree engine. A
//! walker supplies the four output callbacks and its `db_fields`; walk(),
//! paged_walk(), display_element(), get_number_of_root_elements() and
//! unset_children() are the base class's, over elements that are PHP objects.
use crate::Ctx;
use wprs_php::{Key, PhpArray, Value};

pub(crate) type Result<T> = std::result::Result<T, String>;

/// A Walker subclass: its `db_fields` and the callbacks it overrides (the
/// base class's are empty).
pub(crate) trait Walker {
    /// `$db_fields['id']`
    fn id_field(&self) -> &str;
    /// `$db_fields['parent']`
    fn parent_field(&self) -> &str;
    /// `$this->has_children`, set by display_element().
    fn set_has_children(&mut self, has_children: bool);
    fn start_lvl(
        &mut self,
        _ctx: &mut Ctx,
        _output: &mut Vec<u8>,
        _depth: i64,
        _args: &[Value],
    ) -> Result<()> {
        Ok(())
    }
    fn end_lvl(
        &mut self,
        _ctx: &mut Ctx,
        _output: &mut Vec<u8>,
        _depth: i64,
        _args: &[Value],
    ) -> Result<()> {
        Ok(())
    }
    fn start_el(
        &mut self,
        _ctx: &mut Ctx,
        _output: &mut Vec<u8>,
        _element: &Value,
        _depth: i64,
        _args: &[Value],
    ) -> Result<()> {
        Ok(())
    }
    fn end_el(
        &mut self,
        _ctx: &mut Ctx,
        _output: &mut Vec<u8>,
        _element: &Value,
        _depth: i64,
        _args: &[Value],
    ) -> Result<()> {
        Ok(())
    }
}

/// `$element->$field` (null when unset or not an object).
pub(crate) fn property(element: &Value, field: &str) -> Value {
    match element {
        Value::Object { properties, .. } => properties
            .get(&Key::from_bytes(field.as_bytes().to_vec()))
            .cloned()
            .unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

/// The array key PHP makes of a value (`$children[ $value ]`).
pub(crate) fn array_key(value: &Value) -> Key {
    match value {
        Value::Int(n) => Key::Int(*n),
        Value::Bool(b) => Key::Int(i64::from(*b)),
        Value::Float(f) => Key::Int(*f as i64),
        Value::Null => Key::String(Vec::new()),
        other => Key::from_bytes(other.to_string_bytes()),
    }
}

/// PHP empty()
pub(crate) fn empty(value: &Value) -> bool {
    match value {
        Value::Array(a) => a.is_empty(),
        Value::Object { .. } => false,
        other => !other.to_bool(),
    }
}

/// `$children_elements`: parent key => children, in insertion order.
#[derive(Default, Clone)]
pub(crate) struct Children(Vec<(Key, Vec<Value>)>);

impl Children {
    fn push(&mut self, key: Key, element: Value) {
        match self.0.iter_mut().find(|(k, _)| *k == key) {
            Some((_, list)) => list.push(element),
            None => self.0.push((key, vec![element])),
        }
    }
    fn get(&self, key: &Key) -> Option<&Vec<Value>> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    fn remove(&mut self, key: &Key) {
        self.0.retain(|(k, _)| k != key);
    }
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Walker::display_element(), with PHP's parameter list.
#[allow(clippy::too_many_arguments)]
pub(crate) fn display_element<W: Walker>(
    walker: &mut W,
    ctx: &mut Ctx,
    element: &Value,
    children: &mut Children,
    max_depth: i64,
    depth: i64,
    args: &[Value],
    output: &mut Vec<u8>,
) -> Result<()> {
    if empty(element) {
        return Ok(());
    }
    let id = array_key(&property(element, walker.id_field()));
    let has_children = children.get(&id).is_some_and(|c| !c.is_empty());
    walker.set_has_children(has_children);
    let mut args = args.to_vec();
    if let Some(Value::Array(first)) = args.first_mut() {
        first.insert(
            Key::from_bytes(b"has_children".to_vec()),
            Value::Bool(has_children),
        );
    }
    walker.start_el(ctx, output, element, depth, &args)?;
    let mut newlevel = false;
    if (max_depth == 0 || max_depth > depth + 1)
        && let Some(list) = children.get(&id).cloned()
    {
        for child in &list {
            if !newlevel {
                newlevel = true;
                walker.start_lvl(ctx, output, depth, &args)?;
            }
            display_element(
                walker,
                ctx,
                child,
                children,
                max_depth,
                depth + 1,
                &args,
                output,
            )?;
        }
        children.remove(&id);
    }
    if newlevel {
        walker.end_lvl(ctx, output, depth, &args)?;
    }
    walker.end_el(ctx, output, element, depth, &args)
}

/// Walker::walk( $elements, $max_depth, ...$args )
pub(crate) fn walk<W: Walker>(
    walker: &mut W,
    ctx: &mut Ctx,
    elements: &[Value],
    max_depth: i64,
    args: &[Value],
) -> Result<Vec<u8>> {
    let mut output = Vec::new();
    if max_depth < -1 || elements.is_empty() {
        return Ok(output);
    }
    let parent_field = walker.parent_field().to_string();
    if max_depth == -1 {
        let mut none = Children::default();
        for e in elements {
            display_element(walker, ctx, e, &mut none, 1, 0, args, &mut output)?;
        }
        return Ok(output);
    }
    let mut top: Vec<Value> = Vec::new();
    let mut children = Children::default();
    for e in elements {
        let parent = property(e, &parent_field);
        if empty(&parent) {
            top.push(e.clone());
        } else {
            children.push(array_key(&parent), e.clone());
        }
    }
    if top.is_empty() {
        let root_parent = property(&elements[0], &parent_field);
        top.clear();
        children = Children::default();
        for e in elements {
            let parent = property(e, &parent_field);
            if parent == root_parent {
                top.push(e.clone());
            } else {
                children.push(array_key(&parent), e.clone());
            }
        }
    }
    for e in &top {
        display_element(
            walker,
            ctx,
            e,
            &mut children,
            max_depth,
            0,
            args,
            &mut output,
        )?;
    }
    if max_depth == 0 && !children.is_empty() {
        let mut none = Children::default();
        for (_, orphans) in children.0.clone() {
            for op in &orphans {
                display_element(walker, ctx, op, &mut none, 1, 0, args, &mut output)?;
            }
        }
    }
    Ok(output)
}

/// Walker::unset_children()
fn unset_children<W: Walker>(walker: &W, element: &Value, children: &mut Children) {
    if children.is_empty() {
        return;
    }
    let id = array_key(&property(element, walker.id_field()));
    if let Some(list) = children.get(&id).filter(|l| !l.is_empty()).cloned() {
        for child in &list {
            unset_children(walker, child, children);
        }
    }
    children.remove(&id);
}

/// Walker::paged_walk(): the output and `$this->max_pages`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paged_walk<W: Walker>(
    walker: &mut W,
    ctx: &mut Ctx,
    elements: &[Value],
    max_depth: i64,
    page_num: i64,
    per_page: i64,
    args: &[Value],
    max_pages: &mut i64,
) -> Result<Vec<u8>> {
    let mut output = Vec::new();
    if elements.is_empty() || max_depth < -1 {
        return Ok(output);
    }
    let parent_field = walker.parent_field().to_string();
    let mut count: i64 = -1;
    let flag = |name: &str| match args.first() {
        Some(Value::Array(a)) => a
            .get(&Key::from_bytes(name.as_bytes().to_vec()))
            .is_some_and(|v| !empty(v)),
        _ => false,
    };
    let total_flat = elements.len() as i64;
    let paging;
    let mut start;
    let mut end: i64 = 0;
    if page_num < 1 || per_page < 0 {
        paging = false;
        start = 0;
        if max_depth == -1 {
            end = total_flat;
        }
        *max_pages = 1;
    } else {
        paging = true;
        start = (page_num - 1) * per_page;
        end = start + per_page;
        if max_depth == -1 {
            *max_pages = if per_page == 0 {
                return Err("paged_walk: division by zero".into());
            } else {
                (total_flat as f64 / per_page as f64).ceil() as i64
            };
        }
    }
    if max_depth == -1 {
        let mut elements = elements.to_vec();
        if flag("reverse_top_level") {
            elements.reverse();
            let oldstart = start;
            start = total_flat - end;
            end = total_flat - oldstart;
        }
        let mut none = Children::default();
        for e in &elements {
            count += 1;
            if count < start {
                continue;
            }
            if count >= end {
                break;
            }
            display_element(walker, ctx, e, &mut none, 1, 0, args, &mut output)?;
        }
        return Ok(output);
    }
    let mut top: Vec<Value> = Vec::new();
    let mut children = Children::default();
    for e in elements {
        let parent = property(e, &parent_field);
        if empty(&parent) {
            top.push(e.clone());
        } else {
            children.push(array_key(&parent), e.clone());
        }
    }
    let total_top = top.len() as i64;
    if paging {
        if per_page == 0 {
            return Err("paged_walk: division by zero".into());
        }
        *max_pages = (total_top as f64 / per_page as f64).ceil() as i64;
    } else {
        end = total_top;
    }
    if flag("reverse_top_level") {
        top.reverse();
        let oldstart = start;
        start = total_top - end;
        end = total_top - oldstart;
    }
    if flag("reverse_children") {
        for (_, list) in children.0.iter_mut() {
            list.reverse();
        }
    }
    for e in &top {
        count += 1;
        if end >= total_top && count < start {
            unset_children(walker, e, &mut children);
        }
        if count < start {
            continue;
        }
        if count >= end {
            break;
        }
        display_element(
            walker,
            ctx,
            e,
            &mut children,
            max_depth,
            0,
            args,
            &mut output,
        )?;
    }
    if end >= total_top && !children.is_empty() {
        let mut none = Children::default();
        for (_, orphans) in children.0.clone() {
            for op in &orphans {
                display_element(walker, ctx, op, &mut none, 1, 0, args, &mut output)?;
            }
        }
    }
    Ok(output)
}

/// Walker::get_number_of_root_elements()
pub(crate) fn get_number_of_root_elements<W: Walker>(walker: &W, elements: &[Value]) -> i64 {
    elements
        .iter()
        .filter(|e| empty(&property(e, walker.parent_field())))
        .count() as i64
}

/// `$args[0]` as an array (the walker's options), or an empty one.
pub(crate) fn options(args: &[Value]) -> PhpArray {
    match args.first() {
        Some(Value::Array(a)) => a.clone(),
        _ => PhpArray::new(),
    }
}
