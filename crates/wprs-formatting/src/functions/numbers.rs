//! functions.php number_format_i18n() and size_format(). The separators are
//! the en_US WP_Locale ones and the unit symbols are untranslated: locales
//! are deferred to the end of the port.
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::functions_php::number_format;
use wprs_php::{Value, absint};

/// `$wp_locale->number_format` for en_US.
const DECIMAL_POINT: &[u8] = b".";
const THOUSANDS_SEP: &[u8] = b",";

/// `number_format_i18n( $number, $decimals )`, then the
/// 'number_format_i18n' filter with the number and decimals.
pub fn number_format_i18n<C: HookContext>(ctx: &mut C, number: &Value, decimals: &Value) -> Value {
    let formatted = number_format(
        number,
        absint(decimals).to_int(),
        DECIMAL_POINT,
        THOUSANDS_SEP,
    );
    apply_filters(
        ctx,
        "number_format_i18n",
        Value::String(formatted),
        &[number.clone(), decimals.clone()],
    )
}

/// `size_format( $bytes, $decimals )`: the largest binary unit the bytes
/// reach, or false when they reach none (negative, or a float zero).
pub fn size_format<C: HookContext>(ctx: &mut C, bytes: &Value, decimals: &Value) -> Value {
    const KB: i64 = 1024;
    let quant: [(&[u8], Value); 9] = [
        (b"YB", Value::Float((KB as f64).powi(8))),
        (b"ZB", Value::Float((KB as f64).powi(7))),
        (b"EB", Value::Int(KB.pow(6))),
        (b"PB", Value::Int(KB.pow(5))),
        (b"TB", Value::Int(KB.pow(4))),
        (b"GB", Value::Int(KB.pow(3))),
        (b"MB", Value::Int(KB.pow(2))),
        (b"KB", Value::Int(KB)),
        (b"B", Value::Int(1)),
    ];
    let with_unit = |formatted: Value, unit: &[u8]| match formatted {
        Value::String(mut text) => {
            text.push(b' ');
            text.extend_from_slice(unit);
            Value::String(text)
        }
        // A filter that returns a non-string: PHP concatenates its string form.
        other => {
            let mut text = wprs_php::functions_php::strval(&other);
            text.push(b' ');
            text.extend_from_slice(unit);
            Value::String(text)
        }
    };
    if matches!(bytes, Value::Int(0)) {
        let formatted = number_format_i18n(ctx, &Value::Int(0), decimals);
        return with_unit(formatted, b"B");
    }
    for (unit, mag) in quant {
        if bytes.to_float() >= mag.to_float() {
            // $bytes / $mag: an int when both are ints and it divides exactly.
            let quotient = match (bytes.to_number(), &mag) {
                (Value::Int(b), Value::Int(m)) if b % m == 0 => Value::Int(b / m),
                (number, _) => Value::Float(number.to_float() / mag.to_float()),
            };
            let formatted = number_format_i18n(ctx, &quotient, decimals);
            return with_unit(formatted, unit);
        }
    }
    Value::Bool(false)
}
