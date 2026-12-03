use wprs_cache::ObjectCache;
use wprs_php::{Key, PhpArray, Value};

#[test]
fn cache_owns_values_and_never_shares_entries_or_suspension_between_requests() {
    let key = Value::String(b"key".to_vec());
    let mut first = ObjectCache::new(false, 1);
    let mut second = ObjectCache::new(false, 1);
    let mut data = PhpArray::new();
    data.insert(Key::Int(0), Value::Int(1));
    first.set(&key, Value::Array(data), b"default", 0).unwrap();
    let mut returned = first.get(&key, b"default", false).unwrap();
    let Value::Array(array) = &mut returned.value else {
        panic!("expected array")
    };
    array.insert(Key::Int(0), Value::Int(99));
    assert_ne!(first.get(&key, b"default", false).unwrap(), returned);
    assert!(!second.get(&key, b"default", false).unwrap().found);
    first.suspend_additions(&Value::Bool(true));
    assert!(
        !first
            .add(&Value::Int(2), Value::Null, b"default", 0)
            .unwrap()
    );
    assert!(
        second
            .add(&Value::Int(2), Value::Null, b"default", 0)
            .unwrap()
    );
    assert_eq!((first.hits, first.misses), (2, 0));
    assert_eq!((second.hits, second.misses), (0, 1));
}

#[test]
fn invalid_keys_are_explicit_errors_and_do_not_pollute_stats_or_contents() {
    let mut cache = ObjectCache::default();
    for key in [
        Value::Null,
        Value::Bool(false),
        Value::Float(1.0),
        Value::String(vec![]),
        Value::String(b" \t\n\r\x0b\0".to_vec()),
        Value::Array(PhpArray::new()),
    ] {
        assert!(cache.set(&key, Value::Int(1), b"default", 0).is_err());
        assert!(cache.get(&key, b"default", false).is_err());
        assert!(cache.delete(&key, b"default").is_err());
    }
    assert_eq!((cache.hits, cache.misses), (0, 0));
    // PHP trim does not remove formfeed.
    let formfeed = Value::String(vec![12]);
    assert!(cache.set(&formfeed, Value::Null, b"default", 0).unwrap());
    assert!(cache.get(&formfeed, b"default", false).unwrap().found);
}
