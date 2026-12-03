//! Port of `wp-includes/class-wp-list-util.php` (`WP_List_Util`).

use std::cmp::Ordering;

use crate::{Key, PhpArray, Value};

/// WordPress `WP_List_Util` class.
#[derive(Debug, Clone)]
pub struct WpListUtil {
    input: PhpArray,
    output: PhpArray,
    orderby: Vec<(String, &'static str)>,
}

impl WpListUtil {
    /// `WP_List_Util::__construct( $input )`.
    pub fn new(input: PhpArray) -> Self {
        Self {
            output: input.clone(),
            input,
            orderby: Vec::new(),
        }
    }

    /// `WP_List_Util::get_input()`.
    pub fn get_input(&self) -> &PhpArray {
        &self.input
    }

    /// `WP_List_Util::get_output()`.
    pub fn get_output(&self) -> &PhpArray {
        &self.output
    }

    /// `WP_List_Util::filter( $args = array(), $operator = 'AND' )`.
    pub fn filter(&mut self, args: &[(String, Value)], operator: &str) -> &PhpArray {
        if args.is_empty() {
            return &self.output;
        }
        let op = operator.to_ascii_uppercase();
        if !matches!(op.as_str(), "AND" | "OR" | "NOT") {
            self.output = PhpArray::new();
            return &self.output;
        }

        let count = args.len();
        let mut filtered = PhpArray::new();
        for (key, obj) in self.output.iter() {
            let mut matched = 0usize;
            if let Value::Array(map) = obj {
                for (m_key, m_val) in args {
                    if let Some(found) = map.get_bytes(m_key.as_bytes())
                        && php_loose_eq(m_val, found)
                    {
                        matched += 1;
                    }
                }
            }
            let keep = match op.as_str() {
                "AND" => matched == count,
                "OR" => matched > 0,
                "NOT" => matched == 0,
                _ => false,
            };
            if keep {
                filtered.insert(key.clone(), obj.clone());
            }
        }
        self.output = filtered;
        &self.output
    }

    /// `WP_List_Util::pluck( $field, $index_key = null )`.
    pub fn pluck(&mut self, field: &str, index_key: Option<&str>) -> &PhpArray {
        let mut newlist = PhpArray::new();
        let use_index = index_key.filter(|k| !k.is_empty());
        if let Some(idx_key) = use_index {
            let mut next_int: i64 = 0;
            for (_, val) in self.output.iter() {
                if let Value::Array(map) = val {
                    let plucked = map
                        .get_bytes(field.as_bytes())
                        .cloned()
                        .unwrap_or(Value::Null);
                    if let Some(kval) = map
                        .get_bytes(idx_key.as_bytes())
                        .filter(|v| !matches!(v, Value::Null))
                    {
                        let k = match kval {
                            Value::Int(i) => {
                                if *i >= next_int {
                                    next_int = *i + 1;
                                }
                                Key::Int(*i)
                            }
                            other => {
                                let k = Key::from_bytes(other.to_string_bytes());
                                if let Key::Int(i) = k
                                    && i >= next_int
                                {
                                    next_int = i + 1;
                                }
                                k
                            }
                        };
                        newlist.insert(k, plucked);
                    } else {
                        newlist.insert(Key::Int(next_int), plucked);
                        next_int += 1;
                    }
                }
            }
        } else {
            for (key, val) in self.output.iter() {
                if let Value::Array(map) = val {
                    let plucked = map
                        .get_bytes(field.as_bytes())
                        .cloned()
                        .unwrap_or(Value::Null);
                    newlist.insert(key.clone(), plucked);
                }
            }
        }
        self.output = newlist;
        &self.output
    }

    /// `WP_List_Util::sort( $orderby = array(), $order = 'ASC', $preserve_keys = false )`.
    pub fn sort(&mut self, orderby: &[(&str, &str)], preserve_keys: bool) -> &PhpArray {
        if orderby.is_empty() {
            return &self.output;
        }
        self.orderby = orderby
            .iter()
            .map(|(field, dir)| {
                let norm = if dir.eq_ignore_ascii_case("DESC") {
                    "DESC"
                } else {
                    "ASC"
                };
                ((*field).to_string(), norm)
            })
            .collect();

        let mut items: Vec<(Key, Value)> = self
            .output
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        items.sort_by(|(_, a), (_, b)| self.sort_callback(a, b));

        let mut sorted = PhpArray::new();
        if preserve_keys {
            for (k, v) in items {
                sorted.insert(k, v);
            }
        } else {
            for (i, (_, v)) in items.into_iter().enumerate() {
                sorted.insert(Key::Int(i as i64), v);
            }
        }
        self.output = sorted;
        self.orderby.clear();
        &self.output
    }

    /// `WP_List_Util::sort_callback( $a, $b )`.
    pub fn sort_callback(&self, a: &Value, b: &Value) -> Ordering {
        if self.orderby.is_empty() {
            return Ordering::Equal;
        }
        let (Value::Array(am), Value::Array(bm)) = (a, b) else {
            return Ordering::Equal;
        };
        for (field, dir) in &self.orderby {
            let Some(av) = am
                .get_bytes(field.as_bytes())
                .filter(|v| !matches!(v, Value::Null))
            else {
                continue;
            };
            let Some(bv) = bm
                .get_bytes(field.as_bytes())
                .filter(|v| !matches!(v, Value::Null))
            else {
                continue;
            };
            if php_loose_eq(av, bv) {
                continue;
            }
            let (lt, gt) = if *dir == "DESC" {
                (Ordering::Greater, Ordering::Less)
            } else {
                (Ordering::Less, Ordering::Greater)
            };
            if let (Some(an), Some(bn)) = (php_numeric(av), php_numeric(bv)) {
                return if an < bn { lt } else { gt };
            }
            return if av.to_string_bytes() < bv.to_string_bytes() {
                lt
            } else {
                gt
            };
        }
        Ordering::Equal
    }
}

fn php_numeric(v: &Value) -> Option<f64> {
    match v {
        Value::Int(i) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        Value::String(bytes) => {
            let s = std::str::from_utf8(bytes).ok()?.trim();
            if s.is_empty() {
                return None;
            }
            s.parse::<f64>().ok().filter(|f| f.is_finite())
        }
        _ => None,
    }
}

fn php_loose_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(x), _) => *x == b.to_bool(),
        (_, Value::Bool(y)) => a.to_bool() == *y,
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::String(x), Value::String(y)) => {
            if let (Some(xn), Some(yn)) = (php_numeric(a), php_numeric(b)) {
                xn == yn
            } else {
                x == y
            }
        }
        _ => {
            if let (Some(xn), Some(yn)) = (php_numeric(a), php_numeric(b)) {
                xn == yn
            } else {
                a == b
            }
        }
    }
}
