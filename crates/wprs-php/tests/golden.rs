use wprs_php::{Value, absint, wp_validate_boolean};

fn check_vectors(document: &str, function: &str, apply: impl Fn(&Value) -> Value) {
    let vectors: serde_json::Value = serde_json::from_str(document).unwrap();
    assert_eq!(vectors["reference_version"], "7.1.4");
    assert_eq!(vectors["function"], function);
    let cases = vectors["cases"].as_array().unwrap();
    assert_eq!(
        cases.len(),
        if function == "absint" { 2057 } else { 2048 },
        "golden corpus must be complete"
    );
    for (index, vector) in cases.iter().enumerate() {
        assert_eq!(vector["id"], format!("golden:{function}:{index:04}"));
        let actual = apply(&Value::from_json(vector["input"].clone()));
        let expected = Value::from_json(vector["expected"].clone());
        assert_eq!(actual, expected, "{}", vector["id"]);
    }
}

#[test]
fn wordpress_absint_golden_vectors() {
    check_vectors(include_str!("fixtures/absint.json"), "absint", absint);
}

#[test]
fn wordpress_validate_boolean_golden_vectors() {
    check_vectors(
        include_str!("fixtures/wp_validate_boolean.json"),
        "wp_validate_boolean",
        |value| Value::Bool(wp_validate_boolean(value)),
    );
}
