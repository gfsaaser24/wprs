use wprs_php::{Key, PhpArray, StorageError, Value, decode_stored, encode_stored};

#[test]
fn php_backed_storage_vectors() {
    let document: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/storage.json")).unwrap();
    assert_eq!(document["reference_version"], "7.1.4");
    assert_eq!(document["contract"], "SPEC.md §5.3");
    let cases = document["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 2048);
    for (index, case) in cases.iter().enumerate() {
        assert_eq!(case["id"], format!("storage:{index:04}"));
        let input = Value::from_json(case["input"].clone());
        let stored = encode_stored(&input).unwrap();
        let expected = Value::from_json(case["decoded"].clone());
        assert_eq!(decode_stored(&stored), expected, "{}", case["id"]);
        if !matches!(input, Value::Array(_) | Value::String(_)) {
            assert_eq!(
                stored,
                case["stored"].as_str().unwrap().as_bytes(),
                "{}",
                case["id"]
            );
        }
    }
}

#[test]
fn generated_string_round_trips_preserve_arbitrary_bytes_and_json_guards() {
    let guards: &[&[u8]] = &[
        b"[]",
        b"{}",
        b"\"quoted\"",
        b"[true,null,1.0]",
        b"{\"0\":1}",
        b" [1]",
        b"[1] ",
        b"[1] trailing",
        b"true",
        b"null",
        b"123",
        b"",
        b"\xff\x80",
        b"\"\\u0000\"",
        b"\"\\ud800\"",
        b"\0",
        b"a:0:{}",
    ];
    for sample in guards {
        let value = Value::String(sample.to_vec());
        assert_eq!(decode_stored(&encode_stored(&value).unwrap()), value);
    }
    // Deterministic property corpus: binary strings plus valid JSON wrappers.
    let mut state = 0x2026_1115_u64;
    for length in 0..1024 {
        let bytes: Vec<u8> = (0..length % 97)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state as u8
            })
            .collect();
        let value = Value::String(bytes);
        assert_eq!(decode_stored(&encode_stored(&value).unwrap()), value);
        let json = serde_json::to_vec(&format!("{{\"{length}\":[true,null]}}")).unwrap();
        let value = Value::String(json);
        assert_eq!(decode_stored(&encode_stored(&value).unwrap()), value);
    }
}

#[test]
fn ordered_arrays_round_trip_including_integer_and_noncanonical_string_keys() {
    for seed in 0..1024i64 {
        let mut map = PhpArray::new();
        map.insert(Key::Int(seed - 512), Value::Int(seed));
        map.insert(Key::String(b"01".to_vec()), Value::String(b"[1]".to_vec()));
        map.insert(Key::String(b"-0".to_vec()), Value::Float(-0.5));
        map.insert(
            Key::String(b"nested".to_vec()),
            Value::from_json(serde_json::json!([true, null, seed])),
        );
        let value = Value::Array(map);
        assert_eq!(decode_stored(&encode_stored(&value).unwrap()), value);
    }
    let ordered = decode_stored(br#"{"2":"two","0":"zero","01":"leading","-1":"negative"}"#);
    let Value::Array(array) = ordered else {
        panic!("array expected")
    };
    let keys: Vec<_> = array.iter().map(|(key, _)| key.clone()).collect();
    assert_eq!(
        keys,
        vec![
            Key::Int(2),
            Key::Int(0),
            Key::String(b"01".to_vec()),
            Key::Int(-1)
        ]
    );
    assert_eq!(encode_stored(&decode_stored(b"{}")).unwrap(), b"[]");
}

#[test]
fn objects_become_plain_class_maps_without_construction() {
    let mut properties = PhpArray::new();
    properties.insert(
        Key::String(b"name".to_vec()),
        Value::String(b"test".to_vec()),
    );
    let object = Value::Object {
        class: "Example".into(),
        properties,
    };
    let stored = encode_stored(&object).unwrap();
    assert_eq!(
        stored,
        br#"{"__php_class":"Example","__php_properties":{"name":"test"}}"#
    );
    assert!(matches!(decode_stored(&stored), Value::Array(_)));
}

#[test]
fn structured_invalid_utf8_and_nonfinite_numbers_are_explicit_errors() {
    for value in [Value::String(vec![0xff]), Value::Float(f64::INFINITY)] {
        let mut array = PhpArray::new();
        array.insert(Key::Int(0), value);
        assert!(encode_stored(&Value::Array(array)).is_err());
    }
    assert_eq!(encode_stored(&Value::Float(f64::INFINITY)).unwrap(), b"INF");
    assert_eq!(encode_stored(&Value::Float(f64::NAN)).unwrap(), b"NAN");
}

#[test]
fn depth_limit_matches_php_json_decode_and_does_not_ignore_trailing_data() {
    let nested = |depth| format!("{}0{}", "[".repeat(depth), "]".repeat(depth)).into_bytes();
    let accepted = nested(511);
    let decoded = decode_stored(&accepted);
    assert!(matches!(decoded, Value::Array(_)));
    assert_eq!(encode_stored(&decoded).unwrap(), accepted);
    let rejected = nested(512);
    assert_eq!(decode_stored(&rejected), Value::String(rejected));
    let mut deeper = PhpArray::new();
    deeper.insert(Key::Int(0), decoded);
    assert!(matches!(
        encode_stored(&Value::Array(deeper)),
        Err(StorageError::TooDeep)
    ));
    assert_eq!(decode_stored(b"[] []"), Value::String(b"[] []".to_vec()));
}

#[test]
fn json_number_overflow_matches_php_and_is_guarded_as_a_literal_string() {
    let Value::Array(array) = decode_stored(b"[1e400]") else {
        panic!("a complete JSON document must decode");
    };
    assert_eq!(array.iter().next().unwrap().1, &Value::Float(f64::INFINITY));
    let string = Value::String(b"[1e400]".to_vec());
    assert_eq!(encode_stored(&string).unwrap(), br#""[1e400]""#);
    assert_eq!(decode_stored(b"[NaN]"), Value::String(b"[NaN]".to_vec()));
}
