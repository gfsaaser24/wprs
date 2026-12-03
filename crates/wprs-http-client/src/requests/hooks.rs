//! `WpOrg\Requests\Hooks`, `WpOrg\Requests\Auth\Basic` and
//! `WpOrg\Requests\Proxy\Http`. Callables are plain data: an object of class
//! `Wprs_Rq_Cb` (invokable, with a `tag` property), the string
//! `wprs_rq_cb_fn`, or an `[object, 'method']` pair naming a method the class has.
use super::{Thrown, input_validator, invalid_argument, string_of};
use wprs_php::{Key, PhpArray, Value};

const HOOKS: &str = "WpOrg\\Requests\\Hooks";
const BASIC: &str = "WpOrg\\Requests\\Auth\\Basic";
const PROXY: &str = "WpOrg\\Requests\\Proxy\\Http";

fn key_bytes(bytes: &[u8]) -> Key {
    Key::from_bytes(bytes.to_vec())
}

fn argument_count(class: &str, expected: &str, received: usize, kind: &str) -> Thrown {
    let _ = kind;
    Thrown {
        class: "WpOrg\\Requests\\Exception\\ArgumentCount",
        message: format!("{class}::__construct() expects {expected}, {received} given"),
    }
}

/// `is_callable( $callback )` for the callables the programs use.
pub fn is_callable(value: &Value) -> bool {
    match value {
        Value::Object { class, .. } => class == "Wprs_Rq_Cb",
        Value::String(s) => s == b"wprs_rq_cb_fn",
        Value::Array(pair) => {
            let (Some(Value::Object { class, .. }), Some(Value::String(method))) =
                (pair.get(&Key::Int(0)), pair.get(&Key::Int(1)))
            else {
                return false;
            };
            let methods: &[&str] = match class.as_str() {
                BASIC => &[
                    "curl_before_send",
                    "fsockopen_header",
                    "getauthstring",
                    "register",
                ],
                PROXY => &[
                    "curl_before_send",
                    "fsockopen_remote_socket",
                    "fsockopen_remote_host_path",
                    "fsockopen_header",
                    "get_auth_string",
                    "register",
                ],
                "WpOrg\\Requests\\Cookie\\Jar" => {
                    &["before_request", "before_redirect_check", "register"]
                }
                _ => &[],
            };
            let lower = String::from_utf8_lossy(&method.to_ascii_lowercase()).into_owned();
            methods.contains(&lower.as_str())
        }
        _ => false,
    }
}

/// The callbacks one dispatch called, in order, with their parameters.
pub type Called = Vec<(Value, Vec<Value>)>;

#[derive(Clone, Debug, Default)]
pub struct Hooks {
    hooks: PhpArray,
}

impl Hooks {
    /// `register( $hook, $callback, $priority )`.
    pub fn register(
        &mut self,
        hook: &Value,
        callback: &Value,
        priority: &Value,
    ) -> Result<(), Thrown> {
        let Value::String(hook_name) = hook else {
            return Err(invalid_argument(
                HOOKS, "register", 1, "$hook", "string", hook,
            ));
        };
        if !is_callable(callback) {
            return Err(invalid_argument(
                HOOKS,
                "register",
                2,
                "$callback",
                "callable",
                callback,
            ));
        }
        if !input_validator::is_numeric_array_key(priority) {
            return Err(invalid_argument(
                HOOKS,
                "register",
                3,
                "$priority",
                "integer",
                priority,
            ));
        }
        let priority_key = match priority {
            Value::Int(i) => Key::Int(*i),
            other => key_bytes(&string_of(other)),
        };
        let hook_key = key_bytes(hook_name);
        let mut priorities = match self.hooks.get(&hook_key) {
            Some(Value::Array(p)) => p.clone(),
            _ => PhpArray::new(),
        };
        let mut list = match priorities.get(&priority_key) {
            Some(Value::Array(l)) => l.clone(),
            _ => PhpArray::new(),
        };
        let next = list.iter().count() as i64;
        list.insert(Key::Int(next), callback.clone());
        priorities.insert(priority_key, Value::Array(list));
        self.hooks.insert(hook_key, Value::Array(priorities));
        Ok(())
    }

    /// `dispatch( $hook, $parameters )`: the callbacks called, in order, with
    /// their parameters (`Wprs_Rq_Cb` tags or the function name).
    pub fn dispatch(&mut self, hook: &Value, parameters: &Value) -> Result<(bool, Called), Thrown> {
        let Value::String(hook_name) = hook else {
            return Err(invalid_argument(
                HOOKS, "dispatch", 1, "$hook", "string", hook,
            ));
        };
        let Value::Array(parameters) = parameters else {
            return Err(invalid_argument(
                HOOKS,
                "dispatch",
                2,
                "$parameters",
                "array",
                parameters,
            ));
        };
        let hook_key = key_bytes(hook_name);
        let Some(Value::Array(priorities)) = self.hooks.get(&hook_key).cloned() else {
            return Ok((false, Vec::new()));
        };
        if priorities.is_empty() {
            return Ok((false, Vec::new()));
        }
        let params: Vec<Value> = parameters.iter().map(|(_, v)| v.clone()).collect();
        // ksort(): integer priorities ascending.
        let mut entries: Vec<(Key, Value)> = priorities
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        entries.sort_by_key(|(k, _)| match k {
            Key::Int(i) => *i,
            Key::String(_) => 0,
        });
        let mut sorted = PhpArray::new();
        let mut called = Vec::new();
        for (priority, list) in entries {
            if let Value::Array(callbacks) = &list {
                for (_, callback) in callbacks.iter() {
                    called.push((callback.clone(), params.clone()));
                }
            }
            sorted.insert(priority, list);
        }
        self.hooks.insert(hook_key, Value::Array(sorted));
        Ok((true, called))
    }

    /// `__wakeup()`.
    pub fn wakeup() -> Thrown {
        Thrown {
            class: "LogicException",
            message: format!("{HOOKS} should never be unserialized"),
        }
    }

    /// The registered callbacks, hook by hook and priority by priority.
    pub fn dump(&self) -> Value {
        Value::Array(self.hooks.clone())
    }
}

fn pair(class: &str, method: &str) -> Value {
    let mut p = PhpArray::new();
    p.insert(
        Key::Int(0),
        Value::Object {
            class: class.to_owned(),
            properties: PhpArray::new(),
        },
    );
    p.insert(Key::Int(1), Value::String(method.as_bytes().to_vec()));
    Value::Array(p)
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// `$user . ':' . $pass`.
fn auth_string(user: &Value, pass: &Value) -> Value {
    let part = |v: &Value| match v {
        Value::Array(_) => b"Array".to_vec(),
        other => other.to_string_bytes(),
    };
    let mut out = part(user);
    out.push(b':');
    out.extend(part(pass));
    Value::String(out)
}

/// `sprintf( "%s: Basic %s\r\n", base64_encode( $auth ) )` appended to `$out`.
fn append_auth_header(out: &Value, header: &str, auth: &Value) -> Value {
    let mut bytes = part_bytes(out);
    bytes.extend(format!("{header}: Basic ").into_bytes());
    bytes.extend(base64(&part_bytes(auth)));
    bytes.extend(b"\r\n");
    Value::String(bytes)
}

fn part_bytes(v: &Value) -> Vec<u8> {
    match v {
        Value::Array(_) => b"Array".to_vec(),
        other => other.to_string_bytes(),
    }
}

fn base64(data: &[u8]) -> Vec<u8> {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    for chunk in data.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63]);
        out.push(T[(n >> 12) as usize & 63]);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63]
        } else {
            b'='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63]
        } else {
            b'='
        });
    }
    out
}

/// `WpOrg\Requests\Auth\Basic`.
#[derive(Clone, Debug)]
pub struct Basic {
    pub user: Value,
    pub pass: Value,
}

impl Basic {
    /// `new Basic( $args )`.
    pub fn new(args: &Value) -> Result<Self, Thrown> {
        match args {
            Value::Array(a) => {
                let count = a.iter().count();
                if count != 2 {
                    return Err(argument_count(
                        BASIC,
                        "an array with exactly two elements",
                        count,
                        "authbasicbadargs",
                    ));
                }
                Ok(Self {
                    user: a.get(&Key::Int(0)).cloned().unwrap_or(Value::Null),
                    pass: a.get(&Key::Int(1)).cloned().unwrap_or(Value::Null),
                })
            }
            Value::Null => Ok(Self {
                user: Value::Null,
                pass: Value::Null,
            }),
            other => Err(invalid_argument(
                BASIC,
                "__construct",
                1,
                "$args",
                "array|null",
                other,
            )),
        }
    }

    /// `register( Hooks $hooks )`.
    pub fn register(&self, hooks: &mut Hooks) -> Result<(), Thrown> {
        hooks.register(
            &text("curl.before_send"),
            &pair(BASIC, "curl_before_send"),
            &Value::Int(0),
        )?;
        hooks.register(
            &text("fsockopen.after_headers"),
            &pair(BASIC, "fsockopen_header"),
            &Value::Int(0),
        )
    }

    /// `fsockopen_header( &$out )`.
    pub fn fsockopen_header(&self, out: &Value) -> Value {
        append_auth_header(out, "Authorization", &self.get_auth_string())
    }

    /// `getAuthString()`.
    pub fn get_auth_string(&self) -> Value {
        auth_string(&self.user, &self.pass)
    }

    /// The object's public properties.
    pub fn properties(&self) -> Value {
        let mut out = PhpArray::new();
        out.insert(key_bytes(b"user"), self.user.clone());
        out.insert(key_bytes(b"pass"), self.pass.clone());
        Value::Array(out)
    }
}

/// `WpOrg\Requests\Proxy\Http`.
#[derive(Clone, Debug)]
pub struct Proxy {
    pub proxy: Value,
    pub user: Value,
    pub pass: Value,
    pub use_authentication: Value,
}

impl Proxy {
    /// `new Http( $args )`.
    pub fn new(args: &Value) -> Result<Self, Thrown> {
        let mut this = Self {
            proxy: Value::Null,
            user: Value::Null,
            pass: Value::Null,
            use_authentication: Value::Null,
        };
        match args {
            Value::String(_) => this.proxy = args.clone(),
            Value::Array(a) => {
                let count = a.iter().count();
                let get = |i: i64| a.get(&Key::Int(i)).cloned().unwrap_or(Value::Null);
                if count == 1 {
                    this.proxy = get(0);
                } else if count == 3 {
                    this.proxy = get(0);
                    this.user = get(1);
                    this.pass = get(2);
                    this.use_authentication = Value::Bool(true);
                } else {
                    return Err(argument_count(
                        PROXY,
                        "an array with exactly one element or exactly three elements",
                        count,
                        "proxyhttpbadargs",
                    ));
                }
            }
            Value::Null => {}
            other => {
                return Err(invalid_argument(
                    PROXY,
                    "__construct",
                    1,
                    "$args",
                    "array|string|null",
                    other,
                ));
            }
        }
        Ok(this)
    }

    /// `register( Hooks $hooks )`.
    pub fn register(&self, hooks: &mut Hooks) -> Result<(), Thrown> {
        hooks.register(
            &text("curl.before_send"),
            &pair(PROXY, "curl_before_send"),
            &Value::Int(0),
        )?;
        hooks.register(
            &text("fsockopen.remote_socket"),
            &pair(PROXY, "fsockopen_remote_socket"),
            &Value::Int(0),
        )?;
        hooks.register(
            &text("fsockopen.remote_host_path"),
            &pair(PROXY, "fsockopen_remote_host_path"),
            &Value::Int(0),
        )?;
        if self.use_authentication.to_bool() {
            hooks.register(
                &text("fsockopen.after_headers"),
                &pair(PROXY, "fsockopen_header"),
                &Value::Int(0),
            )?;
        }
        Ok(())
    }

    /// `fsockopen_remote_socket( &$remote_socket )`.
    pub fn fsockopen_remote_socket(&self) -> Value {
        self.proxy.clone()
    }

    /// `fsockopen_header( &$out )`.
    pub fn fsockopen_header(&self, out: &Value) -> Value {
        append_auth_header(out, "Proxy-Authorization", &self.get_auth_string())
    }

    /// `get_auth_string()`.
    pub fn get_auth_string(&self) -> Value {
        auth_string(&self.user, &self.pass)
    }

    /// The object's public properties.
    pub fn properties(&self) -> Value {
        let mut out = PhpArray::new();
        out.insert(key_bytes(b"proxy"), self.proxy.clone());
        out.insert(key_bytes(b"user"), self.user.clone());
        out.insert(key_bytes(b"pass"), self.pass.clone());
        out.insert(
            key_bytes(b"use_authentication"),
            self.use_authentication.clone(),
        );
        Value::Array(out)
    }
}
