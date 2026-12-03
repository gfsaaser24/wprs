//! wp-includes/class-wp-meta-query.php: sanitize_query, parse_query_vars,
//! get_cast_for_type and the SQL of get_sql_for_query / get_sql_for_clause,
//! including table alias sharing (find_compatible_table_alias), clause keys
//! (get_clauses) and the key comparison subqueries.
//!
//! Clauses stay PHP arrays: their keys, `isset` and `array_key_exists`
//! tests and the values they compare decide the SQL. Non-scalar values where
//! PHP would raise a TypeError refuse.
use crate::{QueryContext, QueryError, sql_text};
use wprs_php::{Key, PhpArray, Value};

pub struct Sql {
    pub join: String,
    pub where_: String,
}

#[derive(Debug, Clone, Default)]
pub struct MetaQuery {
    /// WP_Meta_Query::$queries (sanitized; keys kept, `relation` last).
    pub queries: PhpArray,
    /// WP_Meta_Query::$relation (None until constructed with a query).
    pub relation: Option<String>,
    has_or_relation: bool,
    table_aliases: Vec<String>,
    /// get_clauses(): clause key => clause with alias and cast.
    pub clauses: Vec<(String, PhpArray)>,
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn get<'a>(array: &'a PhpArray, name: &str) -> Option<&'a Value> {
    array.get(&key(name))
}

/// isset(): present and not null.
fn isset(array: &PhpArray, name: &str) -> bool {
    get(array, name).is_some_and(|v| !matches!(v, Value::Null))
}

/// PHP string conversion of a scalar; arrays and objects refuse.
fn scalar(value: &Value, what: &'static str) -> Result<Vec<u8>, QueryError> {
    match value {
        Value::String(s) => Ok(s.clone()),
        Value::Int(n) => Ok(n.to_string().into_bytes()),
        Value::Bool(true) => Ok(b"1".to_vec()),
        Value::Bool(false) | Value::Null => Ok(Vec::new()),
        _ => Err(QueryError::Unsupported(what)),
    }
}

fn upper(value: &Value, what: &'static str) -> Result<Vec<u8>, QueryError> {
    Ok(scalar(value, what)?.to_ascii_uppercase())
}

/// PHP trim() with the default character list.
fn trim(bytes: &[u8]) -> Vec<u8> {
    let ws = |c: &u8| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
    let start = bytes.iter().position(|c| !ws(c)).unwrap_or(bytes.len());
    let end = bytes.iter().rposition(|c| !ws(c)).map_or(start, |i| i + 1);
    bytes[start..end].to_vec()
}

/// wpdb::esc_like.
fn esc_like(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for c in text {
        if matches!(c, b'_' | b'%' | b'\\') {
            out.push(b'\\');
        }
        out.push(*c);
    }
    out
}

/// wpdb::prepare( '%s', $value ).
fn quote_value(value: &Value) -> Result<String, QueryError> {
    let text = scalar(value, "non-scalar meta query values")?;
    Ok(format!("'{}'", sql_text(&wprs_db::esc_sql(&text))?))
}

fn quote_bytes(text: &[u8]) -> Result<String, QueryError> {
    Ok(format!("'{}'", sql_text(&wprs_db::esc_sql(text))?))
}

/// The values of an array, in order.
fn values(array: &PhpArray) -> Vec<Value> {
    array.iter().map(|(_, v)| v.clone()).collect()
}

const NON_NUMERIC: &[&[u8]] = &[
    b"=",
    b"!=",
    b"LIKE",
    b"NOT LIKE",
    b"IN",
    b"NOT IN",
    b"EXISTS",
    b"NOT EXISTS",
    b"RLIKE",
    b"REGEXP",
    b"NOT REGEXP",
];
const NUMERIC: &[&[u8]] = &[b">", b">=", b"<", b"<=", b"BETWEEN", b"NOT BETWEEN"];

/// WP_Meta_Query::is_first_order_clause.
fn is_first_order(array: &PhpArray) -> bool {
    isset(array, "key") || isset(array, "value")
}

impl MetaQuery {
    /// WP_Meta_Query::__construct.
    pub fn new(meta_query: &Value) -> Result<Self, QueryError> {
        let mut this = Self::default();
        let Value::Array(array) = meta_query else {
            if meta_query.to_bool() {
                return Err(QueryError::Unsupported("non-array meta queries"));
            }
            return Ok(this);
        };
        if array.is_empty() {
            return Ok(this);
        }
        let or = match get(array, "relation") {
            Some(Value::Null) | None => false,
            Some(relation) => upper(relation, "non-scalar meta query relations")? == b"OR",
        };
        this.relation = Some(if or { "OR" } else { "AND" }.into());
        this.queries = this.sanitize_query(array)?;
        Ok(this)
    }

    /// WP_Meta_Query::sanitize_query.
    fn sanitize_query(&mut self, queries: &PhpArray) -> Result<PhpArray, QueryError> {
        let mut clean = PhpArray::new();
        let mut relation: Option<&Value> = None;
        for (k, query) in queries.iter() {
            if matches!(k, Key::String(name) if name == b"relation") {
                relation = Some(query);
                continue;
            }
            let Value::Array(array) = query else { continue };
            if is_first_order(array) {
                let mut clause = array.clone();
                if matches!(get(&clause, "value"), Some(Value::Array(v)) if v.is_empty()) {
                    clause.remove(&key("value"));
                }
                clean.insert(k.clone(), Value::Array(clause));
            } else {
                let nested = self.sanitize_query(array)?;
                if !nested.is_empty() {
                    clean.insert(k.clone(), Value::Array(nested));
                }
            }
        }
        if clean.is_empty() {
            return Ok(clean);
        }
        let or = match relation {
            Some(Value::Null) | None => false,
            Some(relation) => upper(relation, "non-scalar meta query relations")? == b"OR",
        };
        let relation = if or {
            self.has_or_relation = true;
            "OR"
        } else if clean.iter().count() == 1 {
            // A single clause gets OR so it can share joins.
            "OR"
        } else {
            "AND"
        };
        clean.insert(key("relation"), Value::String(relation.as_bytes().to_vec()));
        Ok(clean)
    }

    /// WP_Meta_Query::parse_query_vars.
    pub fn parse_query_vars(qv: &PhpArray) -> Result<Self, QueryError> {
        let mut primary = PhpArray::new();
        for name in ["key", "compare", "type", "compare_key", "type_key"] {
            if let Some(v) = get(qv, &format!("meta_{name}"))
                && v.to_bool()
            {
                primary.insert(key(name), v.clone());
            }
        }
        if let Some(v) = get(qv, "meta_value") {
            let empty_string = matches!(v, Value::String(s) if s.is_empty());
            let empty_array = matches!(v, Value::Array(a) if a.is_empty());
            if !matches!(v, Value::Null) && !empty_string && !empty_array {
                primary.insert(key("value"), v.clone());
            }
        }
        let existing = match get(qv, "meta_query") {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        let mut meta_query = PhpArray::new();
        if !primary.is_empty() && !existing.is_empty() {
            meta_query.insert(key("relation"), Value::String(b"AND".to_vec()));
            meta_query.insert(Key::Int(0), Value::Array(primary));
            meta_query.insert(Key::Int(1), Value::Array(existing));
        } else if !primary.is_empty() {
            meta_query.insert(Key::Int(0), Value::Array(primary));
        } else if !existing.is_empty() {
            meta_query = existing;
        }
        Self::new(&Value::Array(meta_query))
    }

    /// Refuse ordering by a clause's text `meta_value` when its rows hold
    /// codec-sensitive text (SPEC 5.3).
    pub fn guard_text_order<C: QueryContext>(
        &self,
        ctx: &mut C,
        clause: &PhpArray,
    ) -> Result<(), QueryError> {
        let cast = get(clause, "cast")
            .and_then(|v| scalar(v, "").ok())
            .unwrap_or_default();
        if cast != b"CHAR" && cast != b"BINARY" {
            return Ok(());
        }
        let prefix = ctx.table_prefix();
        guard_stored_rows_for(ctx, &format!("{prefix}postmeta"), clause)
    }

    pub fn has_or_relation(&self) -> bool {
        self.has_or_relation
    }

    /// `WP_Meta_Query::get_clauses()`.
    pub fn get_clauses(&self) -> PhpArray {
        let mut out = PhpArray::new();
        for (k, clause) in &self.clauses {
            out.insert(key(k), Value::Array(clause.clone()));
        }
        out
    }

    /// WP_Meta_Query::get_cast_for_type.
    pub fn get_cast_for_type(ty: &Value) -> Result<String, QueryError> {
        if !ty.to_bool() {
            return Ok("CHAR".into());
        }
        let meta_type = String::from_utf8_lossy(&upper(ty, "non-scalar meta types")?).into_owned();
        let precision = |rest: &str| -> bool {
            // (\d+(?:,\s?\d+)?)
            let Some(inner) = rest.strip_prefix('(').and_then(|r| r.strip_suffix(')')) else {
                return false;
            };
            let (a, b) = match inner.split_once(',') {
                Some((a, b)) => (a, Some(b)),
                None => (inner, None),
            };
            let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
            digits(a)
                && b.is_none_or(|b| {
                    let b = b
                        .strip_prefix(|c: char| c.is_ascii_whitespace())
                        .unwrap_or(b);
                    digits(b)
                })
        };
        let valid = matches!(
            meta_type.as_str(),
            "BINARY"
                | "CHAR"
                | "DATE"
                | "DATETIME"
                | "SIGNED"
                | "UNSIGNED"
                | "TIME"
                | "NUMERIC"
                | "DECIMAL"
        ) || ["NUMERIC", "DECIMAL"].iter().any(|base| {
            meta_type
                .strip_prefix(base)
                .is_some_and(|rest| !rest.is_empty() && precision(rest))
        });
        if !valid {
            return Ok("CHAR".into());
        }
        Ok(if meta_type == "NUMERIC" {
            "SIGNED".into()
        } else {
            meta_type
        })
    }

    /// `WP_Meta_Query::get_sql_clauses()` (after `meta_type`, `primary_table`, `primary_id_column` are bound).
    pub fn get_sql_clauses<C: QueryContext>(
        &mut self,
        ctx: &mut C,
        meta_type: &str,
        primary_table: &str,
        primary_id_column: &str,
    ) -> Result<Sql, QueryError> {
        let prefix = ctx.table_prefix();
        let table = match meta_type {
            "post" => format!("{prefix}postmeta"),
            "user" => format!("{prefix}usermeta"),
            "comment" => format!("{prefix}commentmeta"),
            "term" => format!("{prefix}termmeta"),
            "blog" => format!("{prefix}blogmeta"),
            _ => {
                return Err(QueryError::Unsupported(
                    "meta queries of other object types",
                ));
            }
        };
        self.table_aliases.clear();
        let ctxt = Tables {
            meta_table: table,
            meta_id_column: format!("{meta_type}_id"),
            postmeta: format!("{prefix}postmeta"),
            primary_table: primary_table.into(),
            primary_id_column: primary_id_column.into(),
        };
        let mut queries = self.queries.clone();
        let (mut join, where_) = self.sql_for_query(ctx, &ctxt, &mut queries, 0)?;
        // A LEFT JOIN anywhere makes every join LEFT.
        if join.contains("LEFT JOIN") {
            join = join.replace("INNER JOIN", "LEFT JOIN");
        }
        Ok(Sql {
            join,
            where_: if where_.is_empty() {
                where_
            } else {
                format!(" AND {where_}")
            },
        })
    }

    /// WP_Meta_Query::get_sql( $type, $primary_table, $primary_id_column ).
    pub fn get_sql<C: QueryContext>(
        &mut self,
        ctx: &mut C,
        meta_type: &str,
        primary_table: &str,
        primary_id_column: &str,
    ) -> Result<Sql, QueryError> {
        let sql = self.get_sql_clauses(ctx, meta_type, primary_table, primary_id_column)?;
        let mut arr = PhpArray::new();
        arr.insert(key("join"), Value::String(sql.join.into_bytes()));
        arr.insert(key("where"), Value::String(sql.where_.into_bytes()));
        let filtered = wprs_hooks::apply_filters(
            ctx,
            "get_meta_sql",
            Value::Array(arr),
            &[
                Value::Array(self.queries.clone()),
                Value::String(meta_type.as_bytes().to_vec()),
                Value::String(primary_table.as_bytes().to_vec()),
                Value::String(primary_id_column.as_bytes().to_vec()),
                Value::Null,
            ],
        );
        match filtered {
            Value::Array(a) => Ok(Sql {
                join: a
                    .get(&key("join"))
                    .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                    .unwrap_or_default(),
                where_: a
                    .get(&key("where"))
                    .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                    .unwrap_or_default(),
            }),
            _ => Err(QueryError::Unsupported("non-array get_meta_sql result")),
        }
    }

    /// WP_Meta_Query::get_sql_for_query.
    fn sql_for_query<C: QueryContext>(
        &mut self,
        ctx: &mut C,
        t: &Tables,
        query: &mut PhpArray,
        depth: usize,
    ) -> Result<(String, String), QueryError> {
        let indent = "  ".repeat(depth);
        let mut joins: Vec<String> = Vec::new();
        let mut wheres: Vec<String> = Vec::new();
        let mut relation = String::new();
        let keys: Vec<Key> = query.iter().map(|(k, _)| k.clone()).collect();
        for k in keys {
            if matches!(&k, Key::String(name) if name == b"relation") {
                relation = String::from_utf8_lossy(&scalar(
                    query.get(&k).unwrap_or(&Value::Null),
                    "non-scalar meta query relations",
                )?)
                .into_owned();
                continue;
            }
            let Some(Value::Array(clause)) = query.get(&k).cloned() else {
                continue;
            };
            if is_first_order(&clause) {
                let parent = query.clone();
                let mut clause = clause;
                let (clause_joins, clause_wheres) =
                    self.sql_for_clause(ctx, t, &mut clause, &parent, &k)?;
                query.insert(k.clone(), Value::Array(clause));
                wheres.push(match clause_wheres.len() {
                    0 => String::new(),
                    1 => clause_wheres[0].clone(),
                    _ => format!("( {} )", clause_wheres.join(" AND ")),
                });
                joins.extend(clause_joins);
            } else {
                let mut nested = clause;
                let (join, where_) = self.sql_for_query(ctx, t, &mut nested, depth + 1)?;
                query.insert(k.clone(), Value::Array(nested));
                wheres.push(where_);
                joins.push(join);
            }
        }
        let keep = |s: &String| !s.is_empty() && s != "0";
        let joins: Vec<String> = joins.into_iter().filter(keep).collect();
        let wheres: Vec<String> = wheres.into_iter().filter(keep).collect();
        if relation.is_empty() || relation == "0" {
            relation = "AND".into();
        }
        let mut unique: Vec<String> = Vec::new();
        for join in joins {
            if !unique.contains(&join) {
                unique.push(join);
            }
        }
        let where_ = if wheres.is_empty() {
            String::new()
        } else {
            format!(
                "( \n  {indent}{}\n{indent})",
                wheres.join(&format!(" \n  {indent}{relation} \n  {indent}"))
            )
        };
        Ok((unique.join(" "), where_))
    }

    /// WP_Meta_Query::find_compatible_table_alias.
    fn find_compatible_table_alias<C: QueryContext>(
        ctx: &mut C,
        clause: &PhpArray,
        parent: &PhpArray,
    ) -> Result<Option<String>, QueryError> {
        let mut found: Option<String> = None;
        let parent_or = matches!(get(parent, "relation"), Some(Value::String(r)) if r == b"OR");
        for (_, sibling) in parent.iter() {
            let Value::Array(sibling) = sibling else {
                continue;
            };
            let Some(alias) = get(sibling, "alias").filter(|a| a.to_bool()) else {
                continue;
            };
            if !is_first_order(sibling) {
                continue;
            }
            let compatible: &[&[u8]] = if parent_or {
                &[
                    b"=", b"IN", b"BETWEEN", b"LIKE", b"REGEXP", b"RLIKE", b">", b">=", b"<", b"<=",
                ]
            } else if isset(sibling, "key")
                && isset(clause, "key")
                && strict_same(get(sibling, "key"), get(clause, "key"))
            {
                &[b"!=", b"NOT IN", b"NOT LIKE"]
            } else {
                &[]
            };
            let clause_compare = upper(
                get(clause, "compare").unwrap_or(&Value::Null),
                "non-scalar meta compares",
            )?;
            let sibling_compare = upper(
                get(sibling, "compare").unwrap_or(&Value::Null),
                "non-scalar meta compares",
            )?;
            if compatible.contains(&clause_compare.as_slice())
                && compatible.contains(&sibling_compare.as_slice())
            {
                let alias = String::from_utf8_lossy(&scalar(alias, "non-scalar meta aliases")?)
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || c == '_' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                found = Some(alias);
                break;
            }
        }
        let filtered = wprs_hooks::apply_filters(
            ctx,
            "meta_query_find_compatible_table_alias",
            found
                .map(|s| Value::String(s.into_bytes()))
                .unwrap_or(Value::Bool(false)),
            &[
                Value::Array(clause.clone()),
                Value::Array(parent.clone()),
                Value::Null,
            ],
        );
        if filtered.to_bool() {
            let s = String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned();
            Ok(Some(s))
        } else {
            Ok(None)
        }
    }

    /// WP_Meta_Query::get_sql_for_clause: (joins, wheres).
    fn sql_for_clause<C: QueryContext>(
        &mut self,
        ctx: &mut C,
        t: &Tables,
        clause: &mut PhpArray,
        parent: &PhpArray,
        clause_key: &Key,
    ) -> Result<(Vec<String>, Vec<String>), QueryError> {
        let mut joins = Vec::new();
        let mut wheres = Vec::new();
        let is_array = |name: &str, c: &PhpArray| matches!(get(c, name), Some(Value::Array(_)));
        let mut compare = match get(clause, "compare") {
            Some(v) if !matches!(v, Value::Null) => upper(v, "non-scalar meta compares")?,
            _ if isset(clause, "value") && is_array("value", clause) => b"IN".to_vec(),
            _ => b"=".to_vec(),
        };
        if !NON_NUMERIC.contains(&compare.as_slice()) && !NUMERIC.contains(&compare.as_slice()) {
            compare = b"=".to_vec();
        }
        clause.insert(key("compare"), Value::String(compare.clone()));
        let mut compare_key = match get(clause, "compare_key") {
            Some(v) if !matches!(v, Value::Null) => upper(v, "non-scalar meta key compares")?,
            _ if isset(clause, "key") && is_array("key", clause) => b"IN".to_vec(),
            _ => b"=".to_vec(),
        };
        if !NON_NUMERIC.contains(&compare_key.as_slice()) {
            compare_key = b"=".to_vec();
        }
        clause.insert(key("compare_key"), Value::String(compare_key.clone()));
        let meta_table = &t.meta_table;
        let id_column = &t.meta_id_column;
        let (pt, pid) = (&t.primary_table, &t.primary_id_column);
        let alias = match Self::find_compatible_table_alias(ctx, clause, parent)? {
            Some(alias) => alias,
            None => {
                let i = self.table_aliases.len();
                let alias = if i > 0 {
                    format!("mt{i}")
                } else {
                    meta_table.clone()
                };
                let mut join = String::new();
                if compare == b"NOT EXISTS" {
                    join += &format!(" LEFT JOIN {meta_table}");
                    if i > 0 {
                        join += &format!(" AS {alias}");
                    }
                    let key_value = meta_key_of(clause)?;
                    if compare_key == b"LIKE" {
                        let like = [b"%".as_slice(), &esc_like(&key_value), b"%"].concat();
                        join += &format!(
                            " ON ( {pt}.{pid} = {alias}.{id_column} AND {alias}.meta_key LIKE {} )",
                            quote_bytes(&like)?
                        );
                    } else {
                        join += &format!(
                            " ON ( {pt}.{pid} = {alias}.{id_column} AND {alias}.meta_key = {} )",
                            quote_bytes(&key_value)?
                        );
                    }
                } else {
                    join += &format!(" INNER JOIN {meta_table}");
                    if i > 0 {
                        join += &format!(" AS {alias}");
                    }
                    join += &format!(" ON ( {pt}.{pid} = {alias}.{id_column} )");
                }
                self.table_aliases.push(alias.clone());
                joins.push(join);
                alias
            }
        };
        clause.insert(key("alias"), Value::String(alias.as_bytes().to_vec()));
        let cast = Self::get_cast_for_type(get(clause, "type").unwrap_or(&Value::Null))?;
        clause.insert(key("cast"), Value::String(cast.as_bytes().to_vec()));
        // Clause keys: string keys, else the alias; made unique.
        let base = match clause_key {
            Key::String(s) if !s.is_empty() && s != b"0" => String::from_utf8_lossy(s).into_owned(),
            _ => alias.clone(),
        };
        let mut name = base.clone();
        let mut iterator = 1;
        while self.clauses.iter().any(|(k, _)| *k == name) {
            name = format!("{base}-{iterator}");
            iterator += 1;
        }
        let stored = self.clauses.len();
        self.clauses.push((name, PhpArray::new()));

        // meta_key.
        if get(clause, "key").is_some() {
            if compare == b"NOT EXISTS" {
                wheres.push(format!("{alias}.{id_column} IS NULL"));
            } else {
                let negative = matches!(
                    compare_key.as_slice(),
                    b"!=" | b"NOT IN" | b"NOT LIKE" | b"NOT EXISTS" | b"NOT REGEXP"
                );
                let (start, sub) = if negative {
                    let i = self.table_aliases.len();
                    let sub = if i > 0 {
                        format!("mt{i}")
                    } else {
                        meta_table.clone()
                    };
                    self.table_aliases.push(sub.clone());
                    (
                        format!(
                            "NOT EXISTS (SELECT 1 FROM {} {sub} WHERE {sub}.post_ID = {alias}.post_ID ",
                            t.postmeta
                        ),
                        sub,
                    )
                } else {
                    (String::new(), String::new())
                };
                let end = "LIMIT 1)";
                let key_list = || -> Result<String, QueryError> {
                    match get(clause, "key") {
                        Some(Value::Array(keys)) => Ok(values(keys)
                            .iter()
                            .map(quote_value)
                            .collect::<Result<Vec<_>, _>>()?
                            .join(",")),
                        _ => Err(QueryError::Unsupported("count() of a scalar meta key")),
                    }
                };
                let binary = matches!(get(clause, "type_key"), Some(v) if !matches!(v, Value::Null) && upper(v, "non-scalar meta key types").is_ok_and(|t| t == b"BINARY"));
                let where_ = match compare_key.as_slice() {
                    b"=" | b"EXISTS" => {
                        format!(
                            "{alias}.meta_key = {}",
                            quote_bytes(&trim(&meta_key_of(clause)?))?
                        )
                    }
                    b"LIKE" => {
                        let like = [
                            b"%".as_slice(),
                            &esc_like(&trim(&meta_key_of(clause)?)),
                            b"%",
                        ]
                        .concat();
                        format!("{alias}.meta_key LIKE {}", quote_bytes(&like)?)
                    }
                    b"IN" => format!("{alias}.meta_key IN ({})", key_list()?),
                    op @ (b"RLIKE" | b"REGEXP") => {
                        let op = String::from_utf8_lossy(op);
                        let (cast, meta_key) = if binary {
                            ("BINARY", format!("CAST({alias}.meta_key AS BINARY)"))
                        } else {
                            ("", format!("{alias}.meta_key"))
                        };
                        format!(
                            "{meta_key} {op} {cast} {}",
                            quote_bytes(&trim(&meta_key_of(clause)?))?
                        )
                    }
                    b"!=" | b"NOT EXISTS" => format!(
                        "{start}AND {sub}.meta_key = {} {end}",
                        quote_bytes(&meta_key_of(clause)?)?
                    ),
                    b"NOT LIKE" => {
                        let like = [
                            b"%".as_slice(),
                            &esc_like(&trim(&meta_key_of(clause)?)),
                            b"%",
                        ]
                        .concat();
                        format!(
                            "{start}AND {sub}.meta_key LIKE {} {end}",
                            quote_bytes(&like)?
                        )
                    }
                    b"NOT IN" => format!("{start}AND {sub}.meta_key IN ({}) {end}", key_list()?),
                    _ => {
                        // NOT REGEXP
                        let (cast, meta_key) = if binary {
                            ("BINARY", format!("CAST({sub}.meta_key AS BINARY)"))
                        } else {
                            ("", format!("{sub}.meta_key"))
                        };
                        format!(
                            "{start}AND {meta_key} REGEXP {cast} {} {end}",
                            quote_bytes(&meta_key_of(clause)?)?
                        )
                    }
                };
                wheres.push(where_);
            }
        }

        // meta_value.
        if let Some(meta_value) = get(clause, "value").cloned() {
            guard_value_comparison(ctx, t, clause, &compare, &cast, &meta_value)?;
            let mut compare = compare.clone();
            let list_compare = matches!(
                compare.as_slice(),
                b"IN" | b"NOT IN" | b"BETWEEN" | b"NOT BETWEEN"
            );
            let meta_value = if list_compare {
                match meta_value {
                    Value::Array(a) => Value::Array(a),
                    other => {
                        // preg_split( '/[,\s]+/', $meta_value ).
                        Value::Array(split_list(&scalar(&other, "non-scalar meta values")?))
                    }
                }
            } else if let Value::String(s) = &meta_value {
                Value::String(trim(s))
            } else {
                meta_value
            };
            let where_ = match compare.as_slice() {
                b"IN" | b"NOT IN" => {
                    let Value::Array(list) = &meta_value else {
                        unreachable!()
                    };
                    format!(
                        "({})",
                        values(list)
                            .iter()
                            .map(quote_value)
                            .collect::<Result<Vec<_>, _>>()?
                            .join(",")
                    )
                }
                b"BETWEEN" | b"NOT BETWEEN" => {
                    let Value::Array(list) = &meta_value else {
                        unreachable!()
                    };
                    let first = list.get(&Key::Int(0)).cloned().unwrap_or(Value::Null);
                    let second = list.get(&Key::Int(1)).cloned().unwrap_or(Value::Null);
                    format!("{} AND {}", quote_value(&first)?, quote_value(&second)?)
                }
                b"LIKE" | b"NOT LIKE" => {
                    let text = scalar(&meta_value, "non-scalar meta values")?;
                    let like = [b"%".as_slice(), &esc_like(&text), b"%"].concat();
                    quote_bytes(&like)?
                }
                b"EXISTS" => {
                    compare = b"=".to_vec();
                    quote_value(&meta_value)?
                }
                b"NOT EXISTS" => String::new(),
                _ => quote_value(&meta_value)?,
            };
            if !where_.is_empty() {
                let compare = String::from_utf8_lossy(&compare);
                if cast == "CHAR" {
                    wheres.push(format!("{alias}.meta_value {compare} {where_}"));
                } else {
                    wheres.push(format!(
                        "CAST({alias}.meta_value AS {cast}) {compare} {where_}"
                    ));
                }
            }
        }
        if wheres.len() > 1 {
            wheres = vec![format!("( {} )", wheres.join(" AND "))];
        }
        self.clauses[stored].1 = clause.clone();
        Ok((joins, wheres))
    }
}

/// SPEC 5.3 stores structured values as JSON and guards strings the reader
/// would decode; WordPress stores PHP-serialized text and double-serializes
/// serialized-looking strings. Such rows have different `meta_value` text
/// on the two sides. Comparisons that cannot differ run as in PHP; the rest
/// refuse when the compared rows include such text.
fn codec_sensitive(text: &[u8]) -> bool {
    matches!(text.first(), Some(b'{' | b'[' | b'"'))
        || text == b"N;"
        || (text.len() >= 2
            && text[1] == b':'
            && matches!(
                text[0],
                b'a' | b'O' | b's' | b'S' | b'i' | b'd' | b'b' | b'E' | b'C'
            ))
}

/// WP_User_Query's role and capability clauses: `<prefix>capabilities`
/// LIKE / NOT LIKE `"<name>"`. The stored value is a map of names to
/// booleans; PHP serializes a string key as `s:<n>:"<name>"` and the JSON
/// codec as `"<name>"`, so for a name that stays a string key and needs
/// no JSON escaping both texts contain `"<name>"` exactly when the key is
/// present, and the comparison cannot differ between the codecs.
fn role_like_clause(
    t: &Tables,
    clause: &PhpArray,
    compare: &[u8],
    cast: &str,
    meta_value: &Value,
) -> bool {
    let Some(prefix) = t.meta_table.strip_suffix("usermeta") else {
        return false;
    };
    if !matches!(compare, b"LIKE" | b"NOT LIKE") || cast != "CHAR" {
        return false;
    }
    if !matches!(get(clause, "key"), Some(Value::String(k)) if *k == format!("{prefix}capabilities").as_bytes())
    {
        return false;
    }
    let Value::String(value) = meta_value else {
        return false;
    };
    let Some(name) = value
        .strip_prefix(b"\"")
        .and_then(|v| v.strip_suffix(b"\""))
    else {
        return false;
    };
    !name.is_empty()
        && name
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b' '))
        && matches!(Key::from_bytes(name.to_vec()), Key::String(_))
}

/// Refuse a `meta_value` comparison whose result could depend on the
/// storage codec (see codec_sensitive).
fn guard_value_comparison<C: QueryContext>(
    ctx: &mut C,
    t: &Tables,
    clause: &PhpArray,
    compare: &[u8],
    cast: &str,
    meta_value: &Value,
) -> Result<(), QueryError> {
    if role_like_clause(t, clause, compare, cast, meta_value) {
        return Ok(());
    }
    let exact_operator = matches!(
        compare,
        b"=" | b"!=" | b"IN" | b"NOT IN" | b"EXISTS" | b"NOT EXISTS"
    );
    let numeric_cast = !matches!(cast, "CHAR" | "BINARY");
    if exact_operator
        || (numeric_cast
            && !matches!(
                compare,
                b"LIKE" | b"NOT LIKE" | b"RLIKE" | b"REGEXP" | b"NOT REGEXP"
            ))
    {
        // Equality never matches codec-sensitive rows unless the compared
        // value itself is codec-sensitive.
        let compared: Vec<Value> = match meta_value {
            Value::Array(list) => values(list),
            other => vec![other.clone()],
        };
        for value in &compared {
            if let Ok(text) = scalar(value, "non-scalar meta values")
                && codec_sensitive(&trim(&text))
            {
                return Err(QueryError::Unsupported(
                    "meta_value comparisons with JSON- or serialization-like values (SPEC 5.3)",
                ));
            }
        }
        if exact_operator || numeric_cast {
            return Ok(());
        }
    }
    guard_stored_rows(ctx, t, clause)
}

/// Refuse when rows the clause can compare hold codec-sensitive text.
pub(crate) fn guard_stored_rows_for<C: QueryContext>(
    ctx: &mut C,
    meta_table: &str,
    clause: &PhpArray,
) -> Result<(), QueryError> {
    let compare_key = get(clause, "compare_key")
        .and_then(|v| scalar(v, "").ok())
        .unwrap_or_else(|| b"=".to_vec());
    let key_condition = match (get(clause, "key"), compare_key.as_slice()) {
        (Some(Value::Array(keys)), b"IN") => format!(
            " AND meta_key IN ({})",
            values(keys)
                .iter()
                .map(quote_value)
                .collect::<Result<Vec<_>, _>>()?
                .join(",")
        ),
        (Some(k), b"=" | b"EXISTS") if !matches!(k, Value::Array(_) | Value::Null) => {
            format!(" AND meta_key = {}", quote_bytes(&trim(&scalar(k, "")?))?)
        }
        _ => String::new(),
    };
    let rows = ctx.query_column(&format!(
        "SELECT meta_value FROM {meta_table} WHERE (meta_value LIKE '{{%' OR meta_value LIKE '[%' OR meta_value LIKE '\"%' OR meta_value = 'N;' OR meta_value LIKE '_:%'){key_condition} LIMIT 1"
    ))?;
    if rows.iter().any(|v| codec_sensitive(v)) {
        return Err(QueryError::Unsupported(
            "meta_value text comparisons over JSON-stored values (SPEC 5.3)",
        ));
    }
    Ok(())
}

fn guard_stored_rows<C: QueryContext>(
    ctx: &mut C,
    t: &Tables,
    clause: &PhpArray,
) -> Result<(), QueryError> {
    guard_stored_rows_for(ctx, &t.meta_table, clause)
}

/// `$clause['key']` as a string (trim() and prepare() of an array refuse).
fn meta_key_of(clause: &PhpArray) -> Result<Vec<u8>, QueryError> {
    scalar(
        get(clause, "key").unwrap_or(&Value::Null),
        "array meta keys",
    )
}

/// preg_split( '/[,\s]+/', $text ) without PREG_SPLIT_NO_EMPTY.
fn split_list(text: &[u8]) -> PhpArray {
    let sep = |c: &u8| matches!(c, b',' | b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c);
    let mut list = PhpArray::new();
    let mut current = Vec::new();
    let mut i = 0;
    let mut n = 0i64;
    while i < text.len() {
        if sep(&text[i]) {
            list.insert(Key::Int(n), Value::String(std::mem::take(&mut current)));
            n += 1;
            while i < text.len() && sep(&text[i]) {
                i += 1;
            }
            continue;
        }
        current.push(text[i]);
        i += 1;
    }
    list.insert(Key::Int(n), Value::String(current));
    list
}

/// `$sibling['key'] === $clause['key']` for the scalar and array cases.
fn strict_same(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (Some(Value::String(x)), Some(Value::String(y))) => x == y,
        (Some(Value::Int(x)), Some(Value::Int(y))) => x == y,
        (Some(Value::Array(x)), Some(Value::Array(y))) => x == y,
        _ => false,
    }
}

struct Tables {
    meta_table: String,
    meta_id_column: String,
    postmeta: String,
    primary_table: String,
    primary_id_column: String,
}

/// `wp-includes/meta.php::get_meta_sql`.
///
/// Generates `JOIN` and `WHERE` SQL clauses for a meta query, or returns
/// `Ok(None)` when no meta table exists for `meta_type` (matching PHP `false`).
pub fn get_meta_sql<C: QueryContext>(
    ctx: &mut C,
    meta_query: &Value,
    meta_type: &str,
    primary_table: &str,
    primary_id_column: &str,
) -> Result<Option<Sql>, QueryError> {
    if !matches!(meta_type, "post" | "user" | "comment" | "term") {
        return Ok(None);
    }
    let mut mq = MetaQuery::new(meta_query)?;
    mq.get_sql(ctx, meta_type, primary_table, primary_id_column)
        .map(Some)
}
