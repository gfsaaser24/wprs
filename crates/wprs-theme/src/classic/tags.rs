//! general-template.php's template-part tags: get_header(), get_footer(),
//! get_sidebar() and get_template_part().
use super::{active, locate_and_load};
use crate::{ThemeContext, ThemeError};
use wprs_hooks::do_action;
use wprs_php::{PhpArray, Value};

fn name_value(name: Option<&str>) -> Value {
    name.map_or(Value::Null, |name| Value::String(name.as_bytes().to_vec()))
}

/// The active classic theme. `None` when a block theme is active: the
/// bundled block themes ship no PHP template parts, so nothing is located.
fn require_active<C: ThemeContext + 'static>(
    ctx: &mut C,
) -> Result<Option<super::Active<C>>, ThemeError> {
    active(ctx)
}

/// get_header()/get_footer()/get_sidebar(): `{kind}-{name}.php`, then
/// `{kind}.php`, loaded once. `false` when no template was found.
fn part<C: ThemeContext + 'static>(
    ctx: &mut C,
    kind: &str,
    name: Option<&str>,
    args: &PhpArray,
) -> Result<bool, ThemeError> {
    do_action(
        ctx,
        &format!("get_{kind}"),
        &[name_value(name), Value::Array(args.clone())],
    );
    super::take_hook_error(ctx)?;
    let mut templates = Vec::new();
    if let Some(name) = name.filter(|name| !name.is_empty()) {
        templates.push(format!("{kind}-{name}.php").into_bytes());
    }
    templates.push(format!("{kind}.php").into_bytes());
    let Some(active) = require_active(ctx)? else {
        return Ok(false);
    };
    Ok(locate_and_load(ctx, active, &templates, true, true, args)?.is_some())
}

/// get_header( $name, $args ).
pub fn get_header<C: ThemeContext + 'static>(
    ctx: &mut C,
    name: Option<&str>,
    args: &PhpArray,
) -> Result<bool, ThemeError> {
    part(ctx, "header", name, args)
}

/// get_footer( $name, $args ).
pub fn get_footer<C: ThemeContext + 'static>(
    ctx: &mut C,
    name: Option<&str>,
    args: &PhpArray,
) -> Result<bool, ThemeError> {
    part(ctx, "footer", name, args)
}

/// get_sidebar( $name, $args ).
pub fn get_sidebar<C: ThemeContext + 'static>(
    ctx: &mut C,
    name: Option<&str>,
    args: &PhpArray,
) -> Result<bool, ThemeError> {
    part(ctx, "sidebar", name, args)
}

/// get_template_part( $slug, $name, $args ): `{slug}-{name}.php`, then
/// `{slug}.php`, loaded every time. `false` when no template was found.
pub fn get_template_part<C: ThemeContext + 'static>(
    ctx: &mut C,
    slug: &str,
    name: Option<&str>,
    args: &PhpArray,
) -> Result<bool, ThemeError> {
    let slug_value = Value::String(slug.as_bytes().to_vec());
    do_action(
        ctx,
        &format!("get_template_part_{slug}"),
        &[
            slug_value.clone(),
            name_value(name),
            Value::Array(args.clone()),
        ],
    );
    super::take_hook_error(ctx)?;
    let mut templates = Vec::new();
    if let Some(name) = name.filter(|name| !name.is_empty()) {
        templates.push(format!("{slug}-{name}.php").into_bytes());
    }
    templates.push(format!("{slug}.php").into_bytes());
    let mut list = PhpArray::new();
    for (index, template) in templates.iter().enumerate() {
        list.insert(
            wprs_php::Key::Int(index as i64),
            Value::String(template.clone()),
        );
    }
    do_action(
        ctx,
        "get_template_part",
        &[
            slug_value,
            // `$name = (string) $name;`
            Value::String(name.unwrap_or("").as_bytes().to_vec()),
            Value::Array(list),
            Value::Array(args.clone()),
        ],
    );
    super::take_hook_error(ctx)?;
    let Some(active) = require_active(ctx)? else {
        return Ok(false);
    };
    Ok(locate_and_load(ctx, active, &templates, true, false, args)?.is_some())
}
