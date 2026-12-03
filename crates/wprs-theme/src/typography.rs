//! Fluid font sizes used by theme.json CSS variables and declarations.
use serde_json::Value;

fn round(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

fn dimension(raw: &Value, coerce: Option<&str>) -> Option<(f64, String)> {
    let raw = scalar(raw)?;
    let numeric = raw.trim().parse::<f64>().ok();
    let (value, unit) = if let Some(number) = numeric {
        (number, "px")
    } else {
        let end = raw.find(|c: char| !c.is_ascii_digit() && c != '.')?;
        let value = raw[..end].parse::<f64>().ok()?;
        (value, &raw[end..])
    };
    if !matches!(unit, "px" | "em" | "rem") || !value.is_finite() || value < 0.0 {
        return None;
    }
    let (value, unit) = match (unit, coerce) {
        ("em" | "rem", Some("px")) => (value * 16.0, "px"),
        ("px", Some(target @ ("em" | "rem"))) => (value / 16.0, target),
        ("em" | "rem", Some(target @ ("em" | "rem"))) => (value, target),
        _ => (value, unit),
    };
    Some((round(value), unit.to_owned()))
}

fn enabled(value: &Value) -> bool {
    !matches!(value, Value::Null | Value::Bool(false))
        && !value.as_object().is_some_and(|v| v.is_empty())
        && !value.as_array().is_some_and(|v| v.is_empty())
}

fn computed(
    minimum: &Value,
    maximum: &Value,
    min_viewport: &Value,
    max_viewport: &Value,
) -> Option<String> {
    let (min, unit) = dimension(minimum, None)?;
    let (max, _) = dimension(maximum, Some(&unit))?;
    let (min_rem, _) = dimension(minimum, Some("rem"))?;
    let (min_view, _) = dimension(min_viewport, Some(&unit))?;
    let (max_view, _) = dimension(max_viewport, Some(&unit))?;
    if max_view == min_view {
        return None;
    }
    let factor = round(100.0 * (max - min) / (max_view - min_view));
    let factor = if factor == 0.0 { 1.0 } else { factor };
    Some(format!(
        "clamp({}, {min_rem}rem + ((1vw - {}{unit}) * {factor}), {})",
        scalar(minimum)?,
        round(min_view / 100.0),
        scalar(maximum)?
    ))
}

/// wp_get_typography_font_size_value for version 3 theme.json settings.
pub fn font_size(preset: &Value, settings: &Value, global: &Value) -> Option<String> {
    let size = scalar(&preset["size"])?;
    if preset["fluid"] == false || size.is_empty() || size == "0" {
        return Some(size);
    }
    // wp_parse_args merges settings only at the first level.
    let typography = settings.get("typography").unwrap_or(&global["typography"]);
    let layout = settings.get("layout").unwrap_or(&global["layout"]);
    let fluid = &typography["fluid"];
    if !enabled(fluid) && !enabled(&preset["fluid"]) {
        return Some(size);
    }
    let (preferred, unit) = match dimension(&preset["size"], None) {
        Some(value) => value,
        None => return Some(size),
    };
    let default_min_view = Value::String("320px".into());
    let default_max_view = Value::String("1600px".into());
    let default_min_font = Value::String("14px".into());
    let min_view = fluid.get("minViewportWidth").unwrap_or(&default_min_view);
    let max_view = fluid.get("maxViewportWidth").unwrap_or_else(|| {
        if dimension(&layout["wideSize"], None).is_some() {
            &layout["wideSize"]
        } else {
            &default_max_view
        }
    });
    let min_limit = fluid
        .get("minFontSize")
        .filter(|v| dimension(v, None).is_some())
        .unwrap_or(&default_min_font);
    let limit = dimension(min_limit, Some(&unit));
    let explicit_min = preset["fluid"].get("min");
    let explicit_max = preset["fluid"].get("max");
    if explicit_min.is_none()
        && explicit_max.is_none()
        && limit.as_ref().is_some_and(|(limit, _)| preferred <= *limit)
    {
        return Some(size);
    }
    let maximum = explicit_max
        .cloned()
        .unwrap_or_else(|| Value::String(format!("{preferred}{unit}")));
    let minimum = explicit_min.cloned().unwrap_or_else(|| {
        let px = if unit == "px" {
            preferred
        } else {
            preferred * 16.0
        };
        let factor = (1.0 - 0.075 * px.log2()).clamp(0.25, 0.75);
        let calculated = round(preferred * factor);
        let minimum = limit
            .as_ref()
            .map_or(calculated, |(limit, _)| calculated.max(*limit));
        Value::String(format!("{minimum}{unit}"))
    });
    Some(computed(&minimum, &maximum, min_view, max_view).unwrap_or(size))
}
