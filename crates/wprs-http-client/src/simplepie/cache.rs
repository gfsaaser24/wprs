//! Port of `SimplePie\Cache` and `SimplePie\Cache\{Base, File, CallableNameFilter, NameFilter, BaseDataCache, Psr16, DataCache}`.
use crate::ai_client::model_config::weak_int;
use crate::ai_client::{key, req_array, strict_string, type_error, weak_string};
use crate::requests::Thrown;
use base64::Engine as _;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use wprs_formatting::url_parse::php_parse_url;
use wprs_php::functions::parse_str_arrays;
use wprs_php::storage::{php_serialize, php_unserialize};
use wprs_php::{PhpArray, Value};

pub mod base;
pub mod data_cache;
pub mod name_filter;

use base::Base;
use data_cache::DataCache;
use name_filter::NameFilter;

pub const CACHE_CLASS: &str = "SimplePie\\Cache";
pub const CACHE_BASE_INTERFACE: &str = "SimplePie\\Cache\\Base";
pub const CACHE_FILE_CLASS: &str = "SimplePie\\Cache\\File";
pub const NAME_FILTER_INTERFACE: &str = "SimplePie\\Cache\\NameFilter";
pub const CALLABLE_NAME_FILTER_CLASS: &str = "SimplePie\\Cache\\CallableNameFilter";
pub const DATA_CACHE_INTERFACE: &str = "SimplePie\\Cache\\DataCache";
pub const BASE_DATA_CACHE_CLASS: &str = "SimplePie\\Cache\\BaseDataCache";
pub const PSR16_CLASS: &str = "SimplePie\\Cache\\Psr16";
pub const PSR16_INTERFACE: &str = "Psr\\SimpleCache\\CacheInterface";
pub const DUMMY_PSR16_CLASS: &str = "WprsDummyPsr16Cache";

fn kv(pairs: &[(&str, Value)]) -> PhpArray {
    let mut a = PhpArray::new();
    for (k, v) in pairs {
        a.insert(key(k.as_bytes()), v.clone());
    }
    a
}

fn get<'a>(arr: &'a PhpArray, name: &str) -> Option<&'a Value> {
    arr.get(&key(name.as_bytes()))
}

fn value_to_bytes(v: &Value) -> Vec<u8> {
    match v {
        Value::Null => Vec::new(),
        Value::Bool(b) => {
            if *b {
                b"1".to_vec()
            } else {
                Vec::new()
            }
        }
        Value::Int(i) => i.to_string().into_bytes(),
        Value::Float(f) => format!("{f}").into_bytes(),
        Value::String(s) => s.clone(),
        Value::Array(_) => b"Array".to_vec(),
        Value::Object { .. } => Vec::new(),
    }
}

fn opt_weak_int(func: &str, pos: usize, name: &str, v: &Value) -> Result<Option<i64>, Thrown> {
    if matches!(v, Value::Null) {
        return Ok(None);
    }
    weak_int(func, pos, name, v)
        .map(Some)
        .map_err(|_| type_error(func, pos, name, "?int", v))
}

fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn php_value_strict_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Float(x), Value::Float(y)) => x == y,
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Array(x), Value::Array(y)) => {
            if x.iter().count() != y.iter().count() {
                return false;
            }
            x.iter()
                .zip(y.iter())
                .all(|((kx, vx), (ky, vy))| kx == ky && php_value_strict_eq(vx, vy))
        }
        (
            Value::Object {
                class: cx,
                properties: px,
            },
            Value::Object {
                class: cy,
                properties: py,
            },
        ) => {
            cx == cy
                && px.iter().count() == py.iter().count()
                && px
                    .iter()
                    .zip(py.iter())
                    .all(|((kx, vx), (ky, vy))| kx == ky && php_value_strict_eq(vx, vy))
        }
        _ => false,
    }
}

fn is_writable_path(p: &Path) -> bool {
    fs::metadata(p).is_ok_and(|m| !m.permissions().readonly())
}

// ============================================================================
// SimplePie\Cache\File (implements SimplePie\Cache\Base)
// ============================================================================

#[derive(Clone, Debug)]
pub struct CacheFile {
    pub location: Vec<u8>,
    pub filename: Vec<u8>,
    pub extension: Value,
    pub name: Vec<u8>,
}

impl CacheFile {
    pub const CLASS: &'static str = CACHE_FILE_CLASS;

    pub fn new(args: &[Value], strict: bool) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let null = Value::Null;
        let a = |i: usize| args.get(i).unwrap_or(&null);
        let location = if strict {
            strict_string(&f, 1, "location", a(0))?
        } else {
            weak_string(&f, 1, "location", a(0))?
        };
        let filename = if strict {
            strict_string(&f, 2, "name", a(1))?
        } else {
            weak_string(&f, 2, "name", a(1))?
        };
        let extension = a(2).clone();
        Ok(<Self as Base>::new(location, filename, extension))
    }

    pub fn save(&self, data: &Value) -> bool {
        let name_str = String::from_utf8_lossy(&self.name);
        let loc_str = String::from_utf8_lossy(&self.location);
        let name_path = Path::new(name_str.as_ref());
        let loc_path = Path::new(loc_str.as_ref());
        let ok_target = (name_path.exists() && is_writable_path(name_path))
            || (loc_path.exists() && is_writable_path(loc_path));
        if !ok_target {
            return false;
        }
        let data = match data {
            Value::Object { class, properties } if class == "SimplePie\\SimplePie" => {
                properties.get_bytes(b"data").unwrap_or(&Value::Null)
            }
            _ => data,
        };
        let Ok(bytes) = php_serialize(data) else {
            return false;
        };
        if bytes.is_empty() {
            return false;
        }
        fs::write(name_path, &bytes).is_ok()
    }

    pub fn load(&self) -> Value {
        let name_str = String::from_utf8_lossy(&self.name);
        let name_path = Path::new(name_str.as_ref());
        let Ok(bytes) = fs::read(name_path) else {
            return Value::Bool(false);
        };
        php_unserialize(&bytes).unwrap_or(Value::Bool(false))
    }

    pub fn mtime(&self) -> Value {
        let name_str = String::from_utf8_lossy(&self.name);
        let Ok(meta) = fs::metadata(name_str.as_ref()) else {
            return Value::Bool(false);
        };
        let Ok(mod_time) = meta.modified() else {
            return Value::Bool(false);
        };
        let secs = match mod_time.duration_since(UNIX_EPOCH) {
            Ok(d) => d.as_secs() as i64,
            Err(e) => -(e.duration().as_secs() as i64),
        };
        Value::Int(secs)
    }

    pub fn touch(&self) -> bool {
        let name_str = String::from_utf8_lossy(&self.name);
        let name_path = Path::new(name_str.as_ref());
        if name_path.exists() {
            fs::OpenOptions::new()
                .write(true)
                .open(name_path)
                .and_then(|f| f.set_modified(SystemTime::now()))
                .is_ok()
        } else {
            fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(name_path)
                .is_ok()
        }
    }

    pub fn unlink(&self) -> bool {
        let name_str = String::from_utf8_lossy(&self.name);
        let name_path = Path::new(name_str.as_ref());
        if name_path.exists() {
            fs::remove_file(name_path).is_ok()
        } else {
            false
        }
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[
                ("extension", self.extension.clone()),
                ("filename", Value::String(self.filename.clone())),
                ("location", Value::String(self.location.clone())),
                ("name", Value::String(self.name.clone())),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != Self::CLASS {
            return None;
        }
        let Value::String(location) = get(properties, "location")? else {
            return None;
        };
        let Value::String(filename) = get(properties, "filename")? else {
            return None;
        };
        let extension = get(properties, "extension")?.clone();
        let Value::String(name) = get(properties, "name")? else {
            return None;
        };
        Some(Self {
            location: location.clone(),
            filename: filename.clone(),
            extension,
            name: name.clone(),
        })
    }
}

impl Base for CacheFile {
    fn new(location: Vec<u8>, filename: Vec<u8>, extension: Value) -> Self {
        let ext_bytes = value_to_bytes(&extension);
        let mut name =
            Vec::with_capacity(location.len() + 1 + filename.len() + 1 + ext_bytes.len());
        name.extend_from_slice(&location);
        name.push(b'/');
        name.extend_from_slice(&filename);
        name.push(b'.');
        name.extend_from_slice(&ext_bytes);
        Self {
            location,
            filename,
            extension,
            name,
        }
    }

    fn save(&self, data: &Value) -> bool {
        CacheFile::save(self, data)
    }

    fn load(&self) -> Value {
        CacheFile::load(self)
    }

    fn mtime(&self) -> Value {
        CacheFile::mtime(self)
    }

    fn touch(&self) -> bool {
        CacheFile::touch(self)
    }

    fn unlink(&self) -> bool {
        CacheFile::unlink(self)
    }
}

pub fn set_file_mtime(path: &[u8], epoch: i64) -> bool {
    let p_str = String::from_utf8_lossy(path);
    let p = Path::new(p_str.as_ref());
    let t = if epoch >= 0 {
        UNIX_EPOCH + Duration::from_secs(epoch as u64)
    } else {
        UNIX_EPOCH - Duration::from_secs((-epoch) as u64)
    };
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(p)
        .and_then(|f| f.set_modified(t))
        .is_ok()
}

pub fn prep_dir(path: &[u8]) -> bool {
    let p_str = String::from_utf8_lossy(path);
    let p = Path::new(p_str.as_ref());
    p.is_dir() || fs::create_dir_all(p).is_ok()
}

thread_local! {
    static CACHE_REG: RefCell<CacheRegistry> = RefCell::new(CacheRegistry::default());
}

pub fn reset_cache_handlers() -> bool {
    CACHE_REG.with(|r| *r.borrow_mut() = CacheRegistry::default());
    true
}

pub fn cache_register(args: &[Value]) -> Result<(), Thrown> {
    CACHE_REG.with(|r| r.borrow_mut().register(args))
}

pub fn cache_get_handler(args: &[Value], caller: &str) -> Result<Value, Thrown> {
    CACHE_REG.with(|r| r.borrow().get_handler(args, caller))
}

pub fn make_cache_instance() -> Value {
    Value::Object {
        class: CACHE_CLASS.to_owned(),
        properties: PhpArray::new(),
    }
}

// ============================================================================
// SimplePie\Cache
// ============================================================================

#[derive(Clone, Debug)]
pub struct CacheRegistry {
    pub handlers: HashMap<Vec<u8>, Vec<u8>>,
}

impl Default for CacheRegistry {
    fn default() -> Self {
        let mut h = HashMap::new();
        h.insert(b"mysql".to_vec(), b"SimplePie\\Cache\\MySQL".to_vec());
        h.insert(b"memcache".to_vec(), b"SimplePie\\Cache\\Memcache".to_vec());
        h.insert(
            b"memcached".to_vec(),
            b"SimplePie\\Cache\\Memcached".to_vec(),
        );
        h.insert(b"redis".to_vec(), b"SimplePie\\Cache\\Redis".to_vec());
        Self { handlers: h }
    }
}

impl CacheRegistry {
    pub fn register(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{CACHE_CLASS}::register");
        let null = Value::Null;
        let ty = weak_string(&f, 1, "type", args.first().unwrap_or(&null))?;
        let cls = value_to_bytes(args.get(1).unwrap_or(&null));
        self.handlers.insert(ty, cls);
        Ok(())
    }

    pub fn get_handler(&self, args: &[Value], caller: &str) -> Result<Value, Thrown> {
        let null = Value::Null;
        let a = |i: usize| args.get(i).unwrap_or(&null);
        let location = weak_string(caller, 1, "location", a(0))?;
        let filename = weak_string(caller, 2, "filename", a(1))?;
        let extension = a(2).clone();
        let scheme = match location.iter().position(|&b| b == b':') {
            Some(pos) => &location[..pos],
            None => &location[..],
        };
        if let Some(cls) = self.handlers.get(scheme)
            && !cls.is_empty()
            && cls.as_slice() != b"0"
        {
            if cls.as_slice() == CACHE_FILE_CLASS.as_bytes() {
                return CacheFile::new(
                    &[Value::String(location), Value::String(filename), extension],
                    true,
                )
                .map(|c| c.to_value());
            }
            return Err(Thrown {
                class: "Error",
                message: format!("Class \"{}\" not found", String::from_utf8_lossy(cls)),
            });
        }
        CacheFile::new(
            &[Value::String(location), Value::String(filename), extension],
            true,
        )
        .map(|c| c.to_value())
    }
}

pub fn cache_parse_url(args: &[Value]) -> Result<PhpArray, Thrown> {
    let f = format!("{CACHE_CLASS}::parse_URL");
    let url = weak_string(&f, 1, "url", args.first().unwrap_or(&Value::Null))?;
    let Value::Array(mut params) = php_parse_url(&url) else {
        return Ok(PhpArray::new());
    };
    let extras = match params.get(&key(b"query")) {
        Some(Value::String(q)) => parse_str_arrays(q),
        _ => PhpArray::new(),
    };
    params.insert(key(b"extras"), Value::Array(extras));
    Ok(params)
}

// ============================================================================
// SimplePie\Cache\CallableNameFilter (implements SimplePie\Cache\NameFilter)
// ============================================================================

#[derive(Clone, Debug)]
pub struct CallableNameFilter {
    pub callable: Vec<u8>,
}

const KNOWN_CALLABLES: &[&str] = &[
    "md5",
    "strtolower",
    "strtoupper",
    "trim",
    "strrev",
    "base64_encode",
    "strlen",
];

impl CallableNameFilter {
    pub const CLASS: &'static str = CALLABLE_NAME_FILTER_CLASS;

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let a0 = args.first().unwrap_or(&Value::Null);
        let Value::String(bytes) = a0 else {
            return Err(type_error(&f, 1, "callable", "callable", a0));
        };
        let name = String::from_utf8_lossy(bytes);
        let lower = name.to_ascii_lowercase();
        if !KNOWN_CALLABLES.contains(&lower.as_str()) {
            return Err(type_error(&f, 1, "callable", "callable", a0));
        }
        Ok(Self {
            callable: bytes.clone(),
        })
    }

    pub fn filter(&self, args: &[Value]) -> Result<Vec<u8>, Thrown> {
        let f = format!("{}::filter", Self::CLASS);
        let name = weak_string(&f, 1, "name", args.first().unwrap_or(&Value::Null))?;
        NameFilter::filter(self, &name)
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[("callable", Value::String(self.callable.clone()))]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != Self::CLASS {
            return None;
        }
        let Value::String(callable) = get(properties, "callable")? else {
            return None;
        };
        Some(Self {
            callable: callable.clone(),
        })
    }
}

impl NameFilter for CallableNameFilter {
    fn filter(&self, name: &[u8]) -> Result<Vec<u8>, Thrown> {
        let f = format!("{}::filter", Self::CLASS);
        let lower = String::from_utf8_lossy(&self.callable).to_ascii_lowercase();
        match lower.as_str() {
            "md5" => Ok(wprs_php::functions::md5_hex(name).into_bytes()),
            "strtolower" => Ok(name.iter().map(u8::to_ascii_lowercase).collect()),
            "strtoupper" => Ok(name.iter().map(u8::to_ascii_uppercase).collect()),
            "trim" => Ok(wprs_php::functions::trim_default(name).to_vec()),
            "strrev" => Ok(name.iter().rev().copied().collect()),
            "base64_encode" => Ok(base64::engine::general_purpose::STANDARD
                .encode(name)
                .into_bytes()),
            "strlen" => Err(Thrown {
                class: "TypeError",
                message: format!("{f}(): Return value must be of type string, int returned"),
            }),
            _ => Err(Thrown {
                class: "TypeError",
                message: format!("{f}(): Return value must be of type string, null returned"),
            }),
        }
    }
}

// ============================================================================
// SimplePie\Cache\BaseDataCache (implements SimplePie\Cache\DataCache)
// ============================================================================

#[derive(Clone, Debug)]
pub struct BaseDataCache {
    pub cache: CacheFile,
}

impl BaseDataCache {
    pub const CLASS: &'static str = BASE_DATA_CACHE_CLASS;

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let a0 = args.first().unwrap_or(&Value::Null);
        let cache = CacheFile::from_value(a0)
            .ok_or_else(|| type_error(&f, 1, "cache", CACHE_BASE_INTERFACE, a0))?;
        Ok(Self { cache })
    }

    pub fn get_data(&self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{}::get_data", Self::CLASS);
        let cache_key = weak_string(&f, 1, "key", args.first().unwrap_or(&Value::Null))?;
        let default = args.get(1).cloned().unwrap_or(Value::Null);
        DataCache::get_data(self, &cache_key, default)
    }

    pub fn set_data(&self, args: &[Value]) -> Result<bool, Thrown> {
        let f = format!("{}::set_data", Self::CLASS);
        let null = Value::Null;
        weak_string(&f, 1, "key", args.first().unwrap_or(&null))?;
        let value = req_array(&f, 2, "value", args.get(1).unwrap_or(&null))?;
        let ttl = opt_weak_int(&f, 3, "ttl", args.get(2).unwrap_or(&null))?;
        Ok(self.store_at(value, ttl, now_epoch()))
    }

    pub fn delete_data(&self, args: &[Value]) -> Result<bool, Thrown> {
        let f = format!("{}::delete_data", Self::CLASS);
        weak_string(&f, 1, "key", args.first().unwrap_or(&Value::Null))?;
        Ok(Base::unlink(&self.cache))
    }

    fn store_at(&self, mut value: PhpArray, ttl: Option<i64>, now: i64) -> bool {
        let ttl = ttl.unwrap_or(3600);
        let expiration = now
            .checked_add(ttl)
            .map_or_else(|| Value::Float(now as f64 + ttl as f64), Value::Int);
        value.insert(key(b"__cache_expiration_time"), expiration);
        Base::save(&self.cache, &Value::Array(value))
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[("cache", self.cache.to_value())]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != Self::CLASS {
            return None;
        }
        let cache = CacheFile::from_value(get(properties, "cache")?)?;
        Some(Self { cache })
    }
}

impl DataCache for BaseDataCache {
    fn get_data(&self, _key: &[u8], default: Value) -> Result<Value, Thrown> {
        let Value::Array(mut data) = Base::load(&self.cache) else {
            return Ok(default);
        };
        let exp_key = key(b"__cache_expiration_time");
        let Some(exp_val) = data.get(&exp_key) else {
            return Ok(default);
        };
        let expired = match exp_val {
            Value::Int(t) => *t < now_epoch(),
            Value::Float(t) => (*t as i64) < now_epoch(),
            _ => true,
        };
        if expired {
            return Ok(default);
        }
        data.remove(&exp_key);
        Ok(Value::Array(data))
    }

    fn set_data(&mut self, _key: &[u8], value: PhpArray, ttl: Option<i64>) -> Result<bool, Thrown> {
        Ok(self.store_at(value, ttl, now_epoch()))
    }

    fn delete_data(&mut self, _key: &[u8]) -> Result<bool, Thrown> {
        Ok(Base::unlink(&self.cache))
    }
}

// ============================================================================
// SimplePie\Cache\Psr16 (implements SimplePie\Cache\DataCache) + DummyPsr16
// ============================================================================

#[derive(Clone, Debug, Default)]
pub struct DummyPsr16 {
    pub store: PhpArray,
}

impl DummyPsr16 {
    pub const CLASS: &'static str = DUMMY_PSR16_CLASS;

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let store = match args.first() {
            None => PhpArray::new(),
            Some(v) => req_array(&f, 1, "store", v)?,
        };
        Ok(Self { store })
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[("store", Value::Array(self.store.clone()))]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != Self::CLASS {
            return None;
        }
        let Value::Array(store) = get(properties, "store")? else {
            return None;
        };
        Some(Self {
            store: store.clone(),
        })
    }
}

#[derive(Clone, Debug)]
pub struct Psr16Cache {
    pub cache: DummyPsr16,
}

impl Psr16Cache {
    pub const CLASS: &'static str = PSR16_CLASS;

    pub fn new(args: &[Value]) -> Result<Self, Thrown> {
        let f = format!("{}::__construct", Self::CLASS);
        let a0 = args.first().unwrap_or(&Value::Null);
        let cache = DummyPsr16::from_value(a0)
            .ok_or_else(|| type_error(&f, 1, "cache", PSR16_INTERFACE, a0))?;
        Ok(Self { cache })
    }

    pub fn get_data(&self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{}::get_data", Self::CLASS);
        let cache_key = weak_string(&f, 1, "key", args.first().unwrap_or(&Value::Null))?;
        let default = args.get(1).cloned().unwrap_or(Value::Null);
        DataCache::get_data(self, &cache_key, default)
    }

    pub fn set_data(&mut self, args: &[Value]) -> Result<bool, Thrown> {
        let f = format!("{}::set_data", Self::CLASS);
        let null = Value::Null;
        let cache_key = weak_string(&f, 1, "key", args.first().unwrap_or(&null))?;
        let value = req_array(&f, 2, "value", args.get(1).unwrap_or(&null))?;
        let ttl = opt_weak_int(&f, 3, "ttl", args.get(2).unwrap_or(&null))?;
        DataCache::set_data(self, &cache_key, value, ttl)
    }

    pub fn delete_data(&mut self, args: &[Value]) -> Result<bool, Thrown> {
        let f = format!("{}::delete_data", Self::CLASS);
        let cache_key = weak_string(&f, 1, "key", args.first().unwrap_or(&Value::Null))?;
        DataCache::delete_data(self, &cache_key)
    }

    pub fn to_value(&self) -> Value {
        Value::Object {
            class: Self::CLASS.to_owned(),
            properties: kv(&[("cache", self.cache.to_value())]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != Self::CLASS {
            return None;
        }
        let cache = DummyPsr16::from_value(get(properties, "cache")?)?;
        Some(Self { cache })
    }
}

impl DataCache for Psr16Cache {
    fn get_data(&self, cache_key: &[u8], default: Value) -> Result<Value, Thrown> {
        let data = self
            .cache
            .store
            .get(&key(cache_key))
            .cloned()
            .unwrap_or_else(|| default.clone());
        if !matches!(data, Value::Array(_)) || php_value_strict_eq(&data, &default) {
            return Ok(default);
        }
        Ok(data)
    }

    fn set_data(
        &mut self,
        cache_key: &[u8],
        value: PhpArray,
        _ttl: Option<i64>,
    ) -> Result<bool, Thrown> {
        self.cache.store.insert(key(cache_key), Value::Array(value));
        Ok(true)
    }

    fn delete_data(&mut self, cache_key: &[u8]) -> Result<bool, Thrown> {
        self.cache.store.remove(&key(cache_key));
        Ok(true)
    }
}
