//! `WpOrg\Requests\Utility\InputValidator`. Objects are plain data here: the
//! class name carries what the PHP object would answer (`Stringable`,
//! `ArrayAccess`, `Traversable`, `CurlHandle`).
use wprs_php::Value;

const DICTIONARY: &str = "WpOrg\\Requests\\Utility\\CaseInsensitiveDictionary";
const HEADERS: &str = "WpOrg\\Requests\\Response\\Headers";
const JAR: &str = "WpOrg\\Requests\\Cookie\\Jar";

fn is_object_of(value: &Value, kinds: &[&str]) -> bool {
    matches!(value, Value::Object { class, .. } if kinds.contains(&class.as_str()))
}

/// `is_string_or_stringable( $input )`.
pub fn is_string_or_stringable(input: &Value) -> bool {
    matches!(input, Value::String(_)) || is_stringable_object(input)
}

/// `is_numeric_array_key( $input )`.
pub fn is_numeric_array_key(input: &Value) -> bool {
    match input {
        Value::Int(_) => true,
        Value::String(s) => matches!(wprs_php::pcre::preg_match(b"`^-?[0-9]+$`", s), Ok(Some(_))),
        _ => false,
    }
}

/// `is_stringable_object( $input )`.
pub fn is_stringable_object(input: &Value) -> bool {
    is_object_of(input, &["Wprs_Rq_Stringable"])
}

/// `has_array_access( $input )`.
pub fn has_array_access(input: &Value) -> bool {
    matches!(input, Value::Array(_))
        || is_object_of(input, &["Wprs_Rq_ArrayAccess", DICTIONARY, HEADERS, JAR])
}

/// `is_iterable( $input )`.
pub fn is_iterable(input: &Value) -> bool {
    matches!(input, Value::Array(_))
        || is_object_of(input, &["Wprs_Rq_Traversable", DICTIONARY, HEADERS, JAR])
}

/// `is_curl_handle( $input )` (resources are not modelled).
pub fn is_curl_handle(input: &Value) -> bool {
    is_object_of(input, &["CurlHandle"])
}
