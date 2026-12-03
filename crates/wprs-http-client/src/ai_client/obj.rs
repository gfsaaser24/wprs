//! Helpers shared by the php-ai-client object ports: typed-parameter checks, the
//! PHP `<=>`/`===` operators and `sort()` over plain values.
use super::enums::EnumInstance;
use super::{key, type_error};
use crate::requests::Thrown;
use std::cmp::Ordering;
use wprs_php::{Key, PhpArray, Value};

pub(crate) fn kv(pairs: &[(&str, Value)]) -> PhpArray {
    let mut a = PhpArray::new();
    for (k, v) in pairs {
        a.insert(key(k.as_bytes()), v.clone());
    }
    a
}

pub(crate) fn schema(json: &str) -> PhpArray {
    match Value::from_json(serde_json::from_str(json).expect("schema literal")) {
        Value::Array(a) => a,
        _ => unreachable!("schema is an object"),
    }
}

pub(crate) fn get<'a>(arr: &'a PhpArray, name: &str) -> Option<&'a Value> {
    arr.get(&key(name.as_bytes()))
}

/// `isset( $array[$name] )` value.
pub(crate) fn get_set<'a>(arr: &'a PhpArray, name: &str) -> Option<&'a Value> {
    get(arr, name).filter(|v| !matches!(v, Value::Null))
}

pub(crate) fn list(values: Vec<Value>) -> PhpArray {
    let mut a = PhpArray::new();
    for (i, v) in values.into_iter().enumerate() {
        a.insert(Key::Int(i as i64), v);
    }
    a
}

pub(crate) fn array_is_list(arr: &PhpArray) -> bool {
    arr.iter()
        .enumerate()
        .all(|(i, (k, _))| matches!(k, Key::Int(n) if *n == i as i64))
}

/// An enum-typed parameter (`CapabilityEnum $x`): the instance of `class`.
pub(crate) fn enum_arg(
    function: &str,
    pos: usize,
    name: &str,
    class: &str,
    nullable: bool,
    value: &Value,
) -> Result<Option<EnumInstance>, Thrown> {
    match value {
        Value::Object { class: c, .. } if c == class => EnumInstance::from_value(value)
            .map(Some)
            .ok_or_else(|| type_error(function, pos, name, class, value)),
        Value::Null if nullable => Ok(None),
        other => Err(type_error(
            function,
            pos,
            name,
            &if nullable {
                format!("?{class}")
            } else {
                class.to_owned()
            },
            other,
        )),
    }
}

/// An object-typed parameter: the properties of an instance of `class`.
pub(crate) fn object_arg<'a>(
    function: &str,
    pos: usize,
    name: &str,
    class: &str,
    nullable: bool,
    value: &'a Value,
) -> Result<Option<&'a PhpArray>, Thrown> {
    match value {
        Value::Object {
            class: c,
            properties,
        } if c == class => Ok(Some(properties)),
        Value::Null if nullable => Ok(None),
        other => Err(type_error(
            function,
            pos,
            name,
            &if nullable {
                format!("?{class}")
            } else {
                class.to_owned()
            },
            other,
        )),
    }
}

/// `array_map()`'s own argument check when the array is not one.
pub(crate) fn array_map_input(value: &Value) -> Result<PhpArray, Thrown> {
    match value {
        Value::Array(a) => Ok(a.clone()),
        other => Err(type_error("array_map", 2, "array", "array", other)),
    }
}

/// A `{closure}` parameter TypeError: `Class::Namespace\{closure}(): Argument #1 ($name) ...`.
pub(crate) fn closure_type_error(class: &str, name: &str, expected: &str, value: &Value) -> Thrown {
    let ns = class.rsplit_once('\\').map_or("", |(n, _)| n);
    type_error(
        &format!("{class}::{ns}\\{{closure}}"),
        1,
        name,
        expected,
        value,
    )
}

// ---------------------------------------------------------------------------
// PHP comparison operators
// ---------------------------------------------------------------------------

fn ord(o: Ordering) -> i32 {
    match o {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

fn cmp_f(a: f64, b: f64) -> i32 {
    if a < b {
        -1
    } else if a > b {
        1
    } else if a == b {
        0
    } else {
        1
    }
}

fn str_cmp(a: &[u8], b: &[u8]) -> i32 {
    ord(a.cmp(b))
}

fn num(v: &Value) -> Option<Value> {
    match v {
        Value::Int(_) | Value::Float(_) => Some(v.clone()),
        Value::String(_) => v.numeric_value(),
        _ => None,
    }
}

fn cmp_nums(a: &Value, b: &Value) -> i32 {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => ord(x.cmp(y)),
        _ => cmp_f(a.to_float(), b.to_float()),
    }
}

/// `$a <=> $b` (PHP 8 rules) for scalars and arrays.
pub(crate) fn php_compare(a: &Value, b: &Value) -> i32 {
    use Value::*;
    match (a, b) {
        (Int(_) | Float(_), Int(_) | Float(_)) => cmp_nums(a, b),
        (String(x), String(y)) => match (a.numeric_value(), b.numeric_value()) {
            (Some(p), Some(q)) => cmp_nums(&p, &q),
            _ => str_cmp(x, y),
        },
        (Int(_) | Float(_), String(t)) => match num(b) {
            Some(q) => cmp_nums(a, &q),
            None => str_cmp(&a.to_string_bytes(), t),
        },
        (String(t), Int(_) | Float(_)) => match num(a) {
            Some(p) => cmp_nums(&p, b),
            None => str_cmp(t, &b.to_string_bytes()),
        },
        (Null, Null) => 0,
        (Null, String(t)) => str_cmp(&[], t),
        (String(t), Null) => str_cmp(t, &[]),
        (Bool(_) | Null, _) | (_, Bool(_) | Null) => ord(a.to_bool().cmp(&b.to_bool())),
        (Array(x), Array(y)) => {
            let (cx, cy) = (x.iter().count(), y.iter().count());
            if cx != cy {
                return if cx < cy { -1 } else { 1 };
            }
            for (k, v) in x.iter() {
                match y.get(k) {
                    None => return 1,
                    Some(w) => {
                        let c = php_compare(v, w);
                        if c != 0 {
                            return c;
                        }
                    }
                }
            }
            0
        }
        (Array(_), _) => 1,
        (_, Array(_)) => -1,
        _ => 1,
    }
}

/// `$a === $b`.
pub(crate) fn php_identical(a: &Value, b: &Value) -> bool {
    use Value::*;
    match (a, b) {
        (Null, Null) => true,
        (Bool(x), Bool(y)) => x == y,
        (Int(x), Int(y)) => x == y,
        (Float(x), Float(y)) => x == y,
        (String(x), String(y)) => x == y,
        (Array(x), Array(y)) => {
            let xs: Vec<_> = x.iter().collect();
            let ys: Vec<_> = y.iter().collect();
            xs.len() == ys.len()
                && xs
                    .iter()
                    .zip(ys.iter())
                    .all(|((kx, vx), (ky, vy))| kx == ky && php_identical(vx, vy))
        }
        (
            Object {
                class: cx,
                properties: px,
            },
            Object {
                class: cy,
                properties: py,
            },
        ) => cx == cy && px == py,
        _ => false,
    }
}

/// `sort( $values )`: ascending by `<=>`, stable, reindexed.
pub(crate) fn php_sort(arr: &PhpArray) -> PhpArray {
    let mut items: Vec<Value> = arr.iter().map(|(_, v)| v.clone()).collect();
    // Insertion sort, like zend_insert_sort for small arrays: it never calls the
    // comparison on a pair twice and stays stable.
    for i in 1..items.len() {
        let mut j = i;
        while j > 0 && php_compare(&items[j - 1], &items[j]) > 0 {
            items.swap(j - 1, j);
            j -= 1;
        }
    }
    list(items)
}
