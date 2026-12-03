//! The core/legacy-widget block (blocks/legacy-widget.php,
//! render_block_core_legacy_widget): a widget by id, rendered with its
//! sidebar's arguments, or a widget class by idBase with a signed instance.

use crate::blocks::{Renderer, attribute};
use crate::classic::widgets;
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_php::{Key, PhpArray, Value};

fn unsupported<T>(part: &str) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

pub(crate) fn renderers<C: ThemeContext>() -> Vec<Renderer<C>> {
    vec![Renderer::new(b"core/legacy-widget", |ctx, block, _| {
        render(ctx, block)
    })]
}

/// `isset( $attributes[...] )`: present and not null.
fn isset<'a>(block: &'a Block, path: &[&str]) -> Option<&'a Value> {
    attribute(block, path).filter(|value| !matches!(value, Value::Null))
}

/// wp_find_widgets_sidebar( $widget_id ): the first sidebar whose widget
/// ids include the id (strict comparison).
fn find_widgets_sidebar<C: ThemeContext>(
    ctx: &mut C,
    widget_id: &Value,
) -> Result<Option<Vec<u8>>, ThemeError> {
    for (sidebar, ids) in widgets::wp_get_sidebars_widgets(ctx)?.iter() {
        let Value::Array(ids) = ids else {
            continue;
        };
        if ids.iter().any(|(_, id)| id == widget_id) {
            return Ok(Some(match sidebar {
                Key::Int(n) => n.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            }));
        }
    }
    Ok(None)
}

fn render<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    if let Some(id) = isset(block, &["id"]) {
        let id = match id {
            Value::String(_) => id.clone(),
            // Registered widget ids are strings; scalars of other types
            // never match a sidebar entry or a registered widget.
            Value::Int(_) | Value::Bool(_) | Value::Float(_) => return Ok(Vec::new()),
            _ => return unsupported("non-scalar legacy widget ids"),
        };
        let Some(sidebar) = find_widgets_sidebar(ctx, &id)? else {
            return Ok(Vec::new());
        };
        let Value::String(id) = id else {
            return Ok(Vec::new());
        };
        return widgets::wp_render_widget(ctx, &id, &sidebar);
    }
    let Some(id_base) = isset(block, &["idBase"]) else {
        return Ok(Vec::new());
    };
    // get_widget_key() compares the id_base with ===.
    let Value::String(id_base) = id_base else {
        return match id_base {
            Value::Array(_) => unsupported("array legacy widget idBase"),
            _ => Ok(Vec::new()),
        };
    };
    let Some(base) = widgets::factory_widget_base(id_base)? else {
        return Ok(Vec::new());
    };
    let instance = if let (Some(encoded), Some(hash)) = (
        isset(block, &["instance", "encoded"]),
        isset(block, &["instance", "hash"]),
    ) {
        let Value::String(encoded) = encoded else {
            return unsupported("non-string legacy widget instances");
        };
        let hash = match hash {
            Value::String(hash) => hash.clone(),
            Value::Int(n) => n.to_string().into_bytes(),
            _ => return unsupported("non-string legacy widget instance hashes"),
        };
        let serialized = base64_decode(encoded);
        if !hash_equals(&ctx.theme_hash(&serialized)?, &hash) {
            return Ok(Vec::new());
        }
        match unserialize(&serialized)? {
            // the_widget(): wp_parse_args( false ) is an empty array.
            None => PhpArray::new(),
            Some(Value::Array(instance)) => instance,
            Some(_) => return unsupported("non-array legacy widget instances"),
        }
    } else {
        PhpArray::new()
    };
    crate::classic::ob_start(ctx);
    let result = widgets::the_widget(ctx, base, &instance);
    let output = crate::classic::ob_get_clean(ctx).unwrap_or_default();
    result?;
    Ok(output)
}

/// PHP hash_equals: length check, then a comparison without early exit.
fn hash_equals(known: &[u8], user: &[u8]) -> bool {
    known.len() == user.len() && known.iter().zip(user).fold(0, |acc, (a, b)| acc | (a ^ b)) == 0
}

/// base64_decode( $data ) without strict mode: characters outside the
/// alphabet are skipped and decoding stops at the first `=`.
fn base64_decode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &byte in data {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => continue,
        };
        acc = (acc << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

/// unserialize() for arrays of scalars. None when PHP would return false for
/// malformed data; objects and references refuse.
fn unserialize(data: &[u8]) -> Result<Option<Value>, ThemeError> {
    let mut pos = 0;
    match value(data, &mut pos) {
        Parsed::Ok(value) => Ok(Some(value)),
        Parsed::Malformed => Ok(None),
        Parsed::Unsupported => unsupported("serialized objects in legacy widget instances"),
    }
}

enum Parsed {
    Ok(Value),
    Malformed,
    Unsupported,
}

fn until(data: &[u8], pos: &mut usize, end: u8) -> Option<Vec<u8>> {
    let start = *pos;
    let len = data[start..].iter().position(|&b| b == end)?;
    *pos = start + len + 1;
    Some(data[start..start + len].to_vec())
}

fn expect(data: &[u8], pos: &mut usize, byte: u8) -> bool {
    if data.get(*pos) == Some(&byte) {
        *pos += 1;
        true
    } else {
        false
    }
}

fn number(data: &[u8], pos: &mut usize, end: u8) -> Option<i64> {
    let digits = until(data, pos, end)?;
    std::str::from_utf8(&digits).ok()?.parse().ok()
}

fn value(data: &[u8], pos: &mut usize) -> Parsed {
    let Some(&tag) = data.get(*pos) else {
        return Parsed::Malformed;
    };
    if matches!(tag, b'O' | b'C' | b'E' | b'r' | b'R' | b'S') {
        return Parsed::Unsupported;
    }
    *pos += 1;
    if tag == b'N' {
        return if expect(data, pos, b';') {
            Parsed::Ok(Value::Null)
        } else {
            Parsed::Malformed
        };
    }
    if !expect(data, pos, b':') {
        return Parsed::Malformed;
    }
    match tag {
        b'b' => match number(data, pos, b';') {
            Some(n @ (0 | 1)) => Parsed::Ok(Value::Bool(n == 1)),
            _ => Parsed::Malformed,
        },
        b'i' => number(data, pos, b';').map_or(Parsed::Malformed, |n| Parsed::Ok(Value::Int(n))),
        b'd' => {
            let Some(text) = until(data, pos, b';') else {
                return Parsed::Malformed;
            };
            match std::str::from_utf8(&text).ok().and_then(|t| match t {
                "NAN" => Some(f64::NAN),
                "INF" => Some(f64::INFINITY),
                "-INF" => Some(f64::NEG_INFINITY),
                t => t.parse().ok(),
            }) {
                Some(f) => Parsed::Ok(Value::Float(f)),
                None => Parsed::Malformed,
            }
        }
        b's' => {
            let Some(len) = number(data, pos, b':').and_then(|n| usize::try_from(n).ok()) else {
                return Parsed::Malformed;
            };
            if !expect(data, pos, b'"') || data.len() < *pos + len {
                return Parsed::Malformed;
            }
            let text = data[*pos..*pos + len].to_vec();
            *pos += len;
            if expect(data, pos, b'"') && expect(data, pos, b';') {
                Parsed::Ok(Value::String(text))
            } else {
                Parsed::Malformed
            }
        }
        b'a' => {
            let Some(count) = number(data, pos, b':').and_then(|n| usize::try_from(n).ok()) else {
                return Parsed::Malformed;
            };
            if !expect(data, pos, b'{') {
                return Parsed::Malformed;
            }
            let mut array = PhpArray::new();
            for _ in 0..count {
                let key = match value(data, pos) {
                    Parsed::Ok(Value::Int(n)) => Key::Int(n),
                    Parsed::Ok(Value::String(s)) => Key::from_bytes(s),
                    Parsed::Unsupported => return Parsed::Unsupported,
                    _ => return Parsed::Malformed,
                };
                match value(data, pos) {
                    Parsed::Ok(item) => array.insert(key, item),
                    other => return other,
                };
            }
            if expect(data, pos, b'}') {
                Parsed::Ok(Value::Array(array))
            } else {
                Parsed::Malformed
            }
        }
        _ => Parsed::Malformed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_skips_invalid_characters_and_stops_at_padding() {
        assert_eq!(base64_decode(b"aGVs bG8="), b"hello");
        assert_eq!(base64_decode(b"aGk=bG8="), b"hi");
        assert_eq!(base64_decode(b""), b"");
    }

    #[test]
    fn unserializes_scalar_arrays() {
        let Some(Value::Array(array)) =
            unserialize(br#"a:3:{s:5:"title";s:3:"Hey";i:0;b:1;s:1:"n";N;}"#).unwrap()
        else {
            panic!("array expected");
        };
        assert_eq!(array.iter().count(), 3);
        assert_eq!(
            array.get(&Key::from_bytes(b"title".to_vec())),
            Some(&Value::String(b"Hey".to_vec()))
        );
        assert_eq!(array.get(&Key::Int(0)), Some(&Value::Bool(true)));
    }

    #[test]
    fn malformed_data_is_false_and_objects_refuse() {
        assert!(unserialize(b"a:1:{s:3:\"ab\";i:1;}").unwrap().is_none());
        assert!(unserialize(b"").unwrap().is_none());
        assert!(unserialize(b"O:8:\"stdClass\":0:{}").is_err());
    }
}
