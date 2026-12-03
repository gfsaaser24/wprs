//! blocks/tag-cloud.php::render_block_core_tag_cloud with the
//! category-template.php wp_tag_cloud() and wp_generate_tag_cloud() it calls.
//!
//! Tag sort and cloud data filter callbacks and translated locales refuse.
use crate::blocks::{escape_html, escaped, wrapper};
use crate::term_query::{TermArgs, get_terms};
use crate::widgets::{attributes, get, require_unhooked, strval, unsupported};
use crate::{ThemeContext, ThemeError};
use std::cmp::Ordering;
use wprs_blocks::Block;
use wprs_feeds::{content, permalinks};
use wprs_php::Value;
use wprs_query::Row;

/// ext/standard/strnatcmp.c strnatcmp_ex( ..., true ): strnatcasecmp().
fn natcasecmp(a: &[u8], b: &[u8]) -> Ordering {
    if a.is_empty() || b.is_empty() {
        return a.len().cmp(&b.len());
    }
    // Zend strings are NUL-terminated; reads past the end see 0.
    let at = |s: &[u8], i: usize| s.get(i).copied().unwrap_or(0);
    let space = |c: u8| matches!(c, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r');
    let digit = |s: &[u8], i: usize| i < s.len() && s[i].is_ascii_digit();
    let (mut ap, mut bp) = (0usize, 0usize);
    let mut leading = true;
    loop {
        let mut ca = at(a, ap);
        let mut cb = at(b, bp);
        while leading && ca == b'0' && ap + 1 < a.len() && a[ap + 1].is_ascii_digit() {
            ap += 1;
            ca = a[ap];
        }
        while leading && cb == b'0' && bp + 1 < b.len() && b[bp + 1].is_ascii_digit() {
            bp += 1;
            cb = b[bp];
        }
        leading = false;
        while space(ca) {
            ap += 1;
            ca = at(a, ap);
        }
        while space(cb) {
            bp += 1;
            cb = at(b, bp);
        }
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let fractional = ca == b'0' || cb == b'0';
            let mut bias = Ordering::Equal;
            let result = loop {
                let (da, db) = (digit(a, ap), digit(b, bp));
                if !da && !db {
                    break bias;
                } else if !da {
                    break Ordering::Less;
                } else if !db {
                    break Ordering::Greater;
                }
                let order = a[ap].cmp(&b[bp]);
                if fractional && order != Ordering::Equal {
                    break order;
                }
                if bias == Ordering::Equal {
                    bias = order;
                }
                ap += 1;
                bp += 1;
            };
            if result != Ordering::Equal {
                return result;
            } else if ap >= a.len() && bp >= b.len() {
                return Ordering::Equal;
            } else if ap >= a.len() {
                return Ordering::Less;
            } else if bp >= b.len() {
                return Ordering::Greater;
            }
            ca = at(a, ap);
            cb = at(b, bp);
        }
        let order = ca.to_ascii_uppercase().cmp(&cb.to_ascii_uppercase());
        if order != Ordering::Equal {
            return order;
        }
        ap += 1;
        bp += 1;
        if ap >= a.len() && bp >= b.len() {
            return Ordering::Equal;
        } else if ap >= a.len() {
            return Ordering::Less;
        } else if bp >= b.len() {
            return Ordering::Greater;
        }
    }
}

/// PHP `(string)` of a float at the default precision (14).
pub fn php_float(f: f64) -> Result<String, ThemeError> {
    if !f.is_finite() {
        return unsupported("non-finite float string conversion");
    }
    if f == f.trunc() && f.abs() < 1e15 {
        let s = format!("{}", f as i64);
        return Ok(if f.is_sign_negative() && f == 0.0 {
            "-0".into()
        } else {
            s
        });
    }
    let sci = format!("{f:.13e}");
    let (mantissa, exponent) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let negative = mantissa.starts_with('-');
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let digits = digits.trim_end_matches('0');
    if !(-4..14).contains(&exponent) {
        return unsupported("exponent float string conversion");
    }
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if exponent < 0 {
        out.push_str("0.");
        out.push_str(&"0".repeat(usize::try_from(-exponent - 1).unwrap_or(0)));
        out.push_str(digits);
    } else {
        let point = usize::try_from(exponent + 1).unwrap_or(0);
        if digits.len() <= point {
            out.push_str(digits);
            out.push_str(&"0".repeat(point - digits.len()));
        } else {
            out.push_str(&digits[..point]);
            out.push('.');
            out.push_str(&digits[point..]);
        }
    }
    Ok(out)
}

/// PHP floatval() of a leading numeric string.
fn floatval(value: &Value) -> f64 {
    match value {
        Value::Int(i) => *i as f64,
        Value::Float(f) => *f,
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::String(s) => {
            let text = String::from_utf8_lossy(s);
            let text = text.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
            let mut end = 0;
            let bytes = text.as_bytes();
            let mut seen_digit = false;
            let mut seen_point = false;
            if matches!(bytes.first(), Some(b'+' | b'-')) {
                end = 1;
            }
            while end < bytes.len() {
                match bytes[end] {
                    b'0'..=b'9' => seen_digit = true,
                    b'.' if !seen_point => seen_point = true,
                    _ => break,
                }
                end += 1;
            }
            if !seen_digit {
                return 0.0;
            }
            text[..end].parse().unwrap_or(0.0)
        }
        _ => 0.0,
    }
}

/// `preg_match( '/^[0-9.]+(?P<unit>[a-z%]+)$/i', ... )`'s unit, or 'pt'.
fn unit(size: &[u8]) -> Vec<u8> {
    let digits = size
        .iter()
        .take_while(|c| c.is_ascii_digit() || **c == b'.')
        .count();
    let rest = &size[digits..];
    let rest = rest.strip_suffix(b"\n").unwrap_or(rest);
    if digits > 0 && !rest.is_empty() && rest.iter().all(|c| c.is_ascii_alphabetic() || *c == b'%')
    {
        rest.to_vec()
    } else {
        b"pt".to_vec()
    }
}

pub(crate) struct Cloud {
    pub(crate) smallest: f64,
    pub(crate) largest: f64,
    pub(crate) unit: Vec<u8>,
    pub(crate) number: i64,
    pub(crate) show_count: bool,
}

/// wp_tag_cloud( $args ) with `echo => false` and the flat format.
pub(crate) fn wp_tag_cloud<C: ThemeContext>(
    ctx: &mut C,
    taxonomy: &str,
    cloud: &Cloud,
) -> Result<Vec<u8>, ThemeError> {
    let tags = get_terms(
        ctx,
        &TermArgs {
            taxonomy,
            orderby: "count",
            order: "DESC",
            hide_empty: true,
            hierarchical: true,
            parent: None,
            number: cloud.number.abs(),
            pad_counts: false,
        },
    )?;
    if tags.is_empty() {
        return Ok(Vec::new());
    }
    let mut linked: Vec<(Row, Vec<u8>)> = Vec::new();
    for tag in tags {
        let link = permalinks::get_term_link(ctx, &tag)?;
        linked.push((tag, link));
    }
    let cloud_html = generate(ctx, linked, cloud)?;
    // apply_filters( 'wp_tag_cloud', $return, $args ) is refused when hooked.
    Ok(cloud_html)
}

/// wp_generate_tag_cloud() for the flat format, name/ASC order.
fn generate<C: ThemeContext>(
    ctx: &mut C,
    mut tags: Vec<(Row, Vec<u8>)>,
    cloud: &Cloud,
) -> Result<Vec<u8>, ThemeError> {
    tags.sort_by(|(a, _), (b, _)| {
        natcasecmp(&content::field(a, "name"), &content::field(b, "name"))
    });
    if cloud.number > 0 {
        tags.truncate(usize::try_from(cloud.number).unwrap_or(usize::MAX));
    }
    let real: Vec<i64> = tags
        .iter()
        .map(|(t, _)| Value::String(content::field(t, "count")).to_int())
        .collect();
    let counts: Vec<i64> = real
        .iter()
        .map(|c| ((*c as f64 + 1.0).log10() * 100.0).round() as i64)
        .collect();
    let min = counts.iter().copied().min().unwrap_or(0);
    let mut spread = counts.iter().copied().max().unwrap_or(0) - min;
    if spread <= 0 {
        spread = 1;
    }
    let mut font_spread = cloud.largest - cloud.smallest;
    if font_spread < 0.0 {
        font_spread = 1.0;
    }
    let font_step = font_spread / spread as f64;
    let mut links = Vec::new();
    for (index, ((tag, url), (count, real_count))) in
        tags.iter().zip(counts.iter().zip(real.iter())).enumerate()
    {
        let id = content::field(tag, "term_id");
        let name = content::field(tag, "name");
        let num_str = crate::comments::number_format_i18n(*real_count);
        let plural_tpl =
            wprs_feeds::i18n::translate_plural(ctx, "%s item", "%s items", *real_count)?;
        let formatted = wprs_feeds::i18n::sprintf_str(&plural_tpl, &[&num_str]);
        let role: &[u8] = if url == b"#" {
            b" role=\"button\""
        } else {
            b""
        };
        let class = [
            b"tag-cloud-link tag-link-".as_slice(),
            &id,
            format!(" tag-link-position-{}", index + 1).as_bytes(),
        ]
        .concat();
        let font_size = cloud.smallest + (count - min) as f64 * font_step;
        let size = [
            php_float(font_size)?.replace(',', ".").as_bytes(),
            &cloud.unit,
        ]
        .concat();
        let mut link = b"<a href=\"".to_vec();
        link.extend(content::esc_url(ctx, url)?);
        link.extend(b"\"");
        link.extend(role);
        link.extend(b" class=\"");
        link.extend(escaped(ctx, &class)?);
        link.extend(b"\" style=\"font-size: ");
        link.extend(escaped(ctx, &size)?);
        link.extend(b";\" aria-label=\"");
        link.extend(escaped(ctx, &name)?);
        link.extend(b" (");
        link.extend(escaped(ctx, formatted.as_bytes())?);
        link.extend(b")\">");
        link.extend(escape_html(ctx, &name)?);
        if cloud.show_count {
            link.extend(
                format!("<span class=\"tag-link-count\"> ({real_count})</span>").as_bytes(),
            );
        }
        link.extend(b"</a>");
        links.push(link);
    }
    Ok(links.join(&b'\n'))
}

pub fn render<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    require_unhooked(
        ctx,
        &[
            "tag_cloud_sort",
            "wp_generate_tag_cloud_data",
            "wp_generate_tag_cloud",
            "wp_tag_cloud",
        ],
    )?;
    let attrs = attributes(block)?;
    let smallest = get(&attrs, "smallestFontSize");
    let taxonomy = match get(&attrs, "taxonomy") {
        Value::String(s) => String::from_utf8_lossy(&s).into_owned(),
        _ => return unsupported("non-string tag cloud taxonomy"),
    };
    let show_count = get(&attrs, "showTagCounts");
    let number = get(&attrs, "numberOfTags");
    if !matches!(number, Value::Int(_) | Value::Float(_) | Value::String(_)) {
        return unsupported("non-scalar tag cloud numberOfTags");
    }
    if matches!(number, Value::Float(f) if f.fract() != 0.0 && f.abs() < 1.0) {
        return unsupported("fractional tag cloud numberOfTags below one");
    }
    let cloud = Cloud {
        unit: unit(&strval(&smallest)?),
        smallest: floatval(&smallest),
        largest: floatval(&get(&attrs, "largestFontSize")),
        // get_terms() absint()s the number; wp_generate_tag_cloud slices
        // only when it is positive.
        number: number.to_int(),
        show_count: show_count.to_bool(),
    };
    let tag_cloud = wp_tag_cloud(ctx, &taxonomy, &cloud)?;
    if tag_cloud.is_empty() {
        return Ok(Vec::new());
    }
    let wrapper_attributes = wrapper(ctx, block, b"")?;
    Ok(crate::blocks::wrap("p", &wrapper_attributes, &tag_cloud))
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![Renderer::new(b"core/tag-cloud", |ctx, block, _| {
        render(ctx, block)
    })]
}

#[cfg(test)]
mod tests {
    use super::php_float;

    #[test]
    fn floats_print_at_precision_14() {
        assert_eq!(php_float(8.0).unwrap(), "8");
        assert_eq!(php_float(15.5).unwrap(), "15.5");
        assert_eq!(php_float(8.0 + 14.0 / 3.0).unwrap(), "12.666666666667");
        assert_eq!(php_float(0.1 + 0.2).unwrap(), "0.3");
    }

    #[test]
    fn natural_case_insensitive_order() {
        use super::natcasecmp;
        use std::cmp::Ordering::*;
        assert_eq!(natcasecmp(b"img12", b"img10"), Greater);
        assert_eq!(natcasecmp(b"img2", b"IMG10"), Less);
        assert_eq!(natcasecmp(b"a  b", b"a b"), Equal);
        assert_eq!(natcasecmp(b"x01", b"x1"), Less);
        assert_eq!(natcasecmp(b"Harness category", b"Uncategorized"), Less);
    }
}
