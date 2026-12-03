//! general-template.php::wp_get_code_editor_settings(): the CodeMirror,
//! CSSLint, JSHint and HTMLHint settings for a file type.
use crate::Ctx;
use wprs_php::{Key, PhpArray, Value};

type Result<T> = std::result::Result<T, String>;

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

fn text(value: &str) -> Value {
    Value::String(value.as_bytes().to_vec())
}

fn assoc(pairs: Vec<(&str, Value)>) -> PhpArray {
    let mut array = PhpArray::new();
    for (name, value) in pairs {
        array.insert(key(name), value);
    }
    array
}

fn flags(names: &[&str], value: bool) -> Vec<(String, Value)> {
    names
        .iter()
        .map(|n| ((*n).to_string(), Value::Bool(value)))
        .collect()
}

fn array_of(pairs: Vec<(String, Value)>) -> Value {
    let mut array = PhpArray::new();
    for (name, value) in pairs {
        array.insert(Key::String(name.into_bytes()), value);
    }
    Value::Array(array)
}

/// array_merge() of two arrays: string keys of `right` replace, others append.
fn array_merge(left: &PhpArray, right: &PhpArray) -> PhpArray {
    let mut merged = PhpArray::new();
    let mut next = 0;
    for source in [left, right] {
        for (k, v) in source.iter() {
            match k {
                Key::Int(_) => {
                    merged.insert(Key::Int(next), v.clone());
                    next += 1;
                }
                Key::String(_) => merged.insert(k.clone(), v.clone()),
            }
        }
    }
    merged
}

fn string_arg(args: &PhpArray, name: &str) -> Option<Vec<u8>> {
    match args.get(&key(name)) {
        Some(Value::Null) | None => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(other) => Some(other.to_string_bytes()),
    }
}

fn basename(path: &[u8]) -> &[u8] {
    let mut end = path.len();
    while end > 0 && path[end - 1] == b'/' {
        end -= 1;
    }
    let path = &path[..end];
    match path.iter().rposition(|c| *c == b'/') {
        Some(at) => &path[at + 1..],
        None => path,
    }
}

/// The type for a file: the core MIME table first, then the fallbacks.
fn type_for_file(file: &[u8]) -> Vec<u8> {
    let base = basename(file);
    let extension = match base.iter().rposition(|c| *c == b'.') {
        Some(at) => base[at + 1..].to_ascii_lowercase(),
        None => Vec::new(),
    };
    for (exts, mime) in wprs_media::mime::MIME_TYPES {
        if exts
            .split('|')
            .any(|candidate| candidate.as_bytes().eq_ignore_ascii_case(&extension))
        {
            return mime.as_bytes().to_vec();
        }
    }
    let fallback = match extension.as_slice() {
        b"conf" => "text/nginx",
        b"css" => "text/css",
        b"diff" | b"patch" => "text/x-diff",
        b"html" | b"htm" => "text/html",
        b"http" => "message/http",
        b"js" | b"mjs" => "text/javascript",
        b"json" => "application/json",
        b"jsx" => "text/jsx",
        b"less" => "text/x-less",
        b"md" => "text/x-gfm",
        b"php" | b"phtml" | b"php3" | b"php4" | b"php5" | b"php7" | b"phps" => {
            "application/x-httpd-php"
        }
        b"scss" => "text/x-scss",
        b"sass" => "text/x-sass",
        b"sh" | b"bash" => "text/x-sh",
        b"sql" => "text/x-sql",
        b"svg" => "application/svg+xml",
        b"xml" => "text/xml",
        b"yml" | b"yaml" => "text/x-yaml",
        _ => "text/plain",
    };
    fallback.as_bytes().to_vec()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// wp_get_code_editor_settings( $args )
pub(crate) fn wp_get_code_editor_settings(ctx: &mut Ctx, args: &PhpArray) -> Result<Value> {
    let file = string_arg(args, "file");
    let extra_keys = assoc(vec![
        ("Ctrl-Space", text("autocomplete")),
        ("Ctrl-/", text("toggleComment")),
        ("Cmd-/", text("toggleComment")),
        ("Alt-F", text("findPersistent")),
        ("Ctrl-F", text("findPersistent")),
        ("Cmd-F", text("findPersistent")),
    ]);
    let mut codemirror = assoc(vec![
        ("indentUnit", Value::Int(4)),
        ("indentWithTabs", Value::Bool(true)),
        ("inputStyle", text("contenteditable")),
        ("lineNumbers", Value::Bool(true)),
        ("lineWrapping", Value::Bool(true)),
        ("styleActiveLine", Value::Bool(true)),
        ("continueComments", Value::Bool(true)),
        ("extraKeys", Value::Array(extra_keys)),
        ("direction", text("ltr")),
        ("gutters", Value::Array(PhpArray::new())),
    ]);
    let csslint = array_of(flags(
        &[
            "errors",
            "box-model",
            "display-property-grouping",
            "duplicate-properties",
            "known-properties",
            "outline-none",
        ],
        true,
    ));
    let espree = {
        let url = crate::login::includes_url(ctx, "js/codemirror/espree.min.js")?;
        crate::login::add_query_arg(ctx, &[("ver", text("9.6.1"))], &url)?
    };
    let mut jshint = vec![
        ("esversion".to_string(), Value::Int(11)),
        (
            "module".to_string(),
            Value::Bool(file.as_deref().is_some_and(|f| f.ends_with(b".mjs"))),
        ),
        ("espreeModuleUrl".to_string(), Value::String(espree)),
    ];
    for name in [
        "boss", "curly", "eqeqeq", "eqnull", "expr", "immed", "noarg", "nonbsp",
    ] {
        jshint.push((name.to_string(), Value::Bool(true)));
    }
    jshint.push(("quotmark".to_string(), text("single")));
    for name in ["undef", "unused", "browser"] {
        jshint.push((name.to_string(), Value::Bool(true)));
    }
    jshint.push((
        "globals".to_string(),
        array_of(flags(
            &[
                "_",
                "Backbone",
                "jQuery",
                "JSON",
                "wp",
                "export",
                "module",
                "require",
                "WorkerGlobalScope",
                "self",
                "OffscreenCanvas",
                "Promise",
            ],
            false,
        )),
    ));
    let mut htmlhint = vec![
        ("tagname-lowercase".to_string(), Value::Bool(true)),
        ("attr-lowercase".to_string(), Value::Bool(true)),
        ("attr-value-double-quotes".to_string(), Value::Bool(false)),
        ("doctype-first".to_string(), Value::Bool(false)),
        ("tag-pair".to_string(), Value::Bool(true)),
        ("spec-char-escape".to_string(), Value::Bool(true)),
        ("id-unique".to_string(), Value::Bool(true)),
        ("src-not-empty".to_string(), Value::Bool(true)),
        ("attr-no-duplication".to_string(), Value::Bool(true)),
        ("alt-require".to_string(), Value::Bool(true)),
        ("space-tab-mixed-disabled".to_string(), text("tab")),
        ("attr-unsafe-chars".to_string(), Value::Bool(true)),
    ];

    let mut kind: Vec<u8> = Vec::new();
    if let Some(set) = args.get(&key("type")).filter(|v| **v != Value::Null) {
        kind = set.to_string_bytes();
        if kind == b"application/x-patch" || kind == b"text/x-patch" {
            kind = b"text/x-diff".to_vec();
        }
    } else if let Some(file) = &file
        && basename(file).contains(&b'.')
    {
        kind = type_for_file(file);
    }

    let merge = |codemirror: &mut PhpArray, pairs: Vec<(&str, Value)>| {
        *codemirror = array_merge(codemirror, &assoc(pairs));
    };
    let match_tags = || Value::Array(assoc(vec![("bothTags", Value::Bool(true))]));
    let t = Value::Bool(true);
    let k = kind.as_slice();
    if [
        b"text/css".as_slice(),
        b"text/x-scss",
        b"text/x-less",
        b"text/x-sass",
    ]
    .contains(&k)
    {
        merge(
            &mut codemirror,
            vec![
                ("mode", Value::String(kind.clone())),
                ("lint", Value::Bool(false)),
                ("autoCloseBrackets", t),
                ("matchBrackets", Value::Bool(true)),
            ],
        );
    } else if k == b"text/x-diff" {
        merge(&mut codemirror, vec![("mode", text("diff"))]);
    } else if k == b"text/html" {
        merge(
            &mut codemirror,
            vec![
                ("mode", text("htmlmixed")),
                ("lint", Value::Bool(true)),
                ("autoCloseBrackets", Value::Bool(true)),
                ("autoCloseTags", Value::Bool(true)),
                ("matchTags", match_tags()),
            ],
        );
        let can = wprs_auth::capabilities::current_user_can(ctx, b"unfiltered_html", &[])
            .map_err(|e| e.to_string())?;
        if !can {
            let allowed =
                wprs_formatting::kses::allowed_html_post(ctx).map_err(|e| e.to_string())?;
            htmlhint.push(("kses".to_string(), Value::Array(allowed)));
        }
    } else if k == b"text/x-gfm" {
        merge(
            &mut codemirror,
            vec![
                ("mode", text("gfm")),
                ("highlightFormatting", Value::Bool(true)),
            ],
        );
    } else if k == b"application/javascript" || k == b"text/javascript" {
        merge(
            &mut codemirror,
            vec![
                ("mode", text("javascript")),
                ("lint", Value::Bool(true)),
                ("autoCloseBrackets", Value::Bool(true)),
                ("matchBrackets", Value::Bool(true)),
            ],
        );
    } else if contains(k, b"json") {
        let mut mode = assoc(vec![("name", text("javascript"))]);
        mode.insert(
            key(if k == b"application/ld+json" {
                "jsonld"
            } else {
                "json"
            }),
            Value::Bool(true),
        );
        merge(
            &mut codemirror,
            vec![
                ("mode", Value::Array(mode)),
                ("lint", Value::Bool(true)),
                ("autoCloseBrackets", Value::Bool(true)),
                ("matchBrackets", Value::Bool(true)),
            ],
        );
    } else if contains(k, b"jsx") {
        merge(
            &mut codemirror,
            vec![
                ("mode", text("jsx")),
                ("autoCloseBrackets", Value::Bool(true)),
                ("matchBrackets", Value::Bool(true)),
            ],
        );
    } else if k == b"text/x-markdown" {
        merge(
            &mut codemirror,
            vec![
                ("mode", text("markdown")),
                ("highlightFormatting", Value::Bool(true)),
            ],
        );
    } else if k == b"text/nginx" {
        merge(&mut codemirror, vec![("mode", text("nginx"))]);
    } else if k == b"application/x-httpd-php" {
        merge(
            &mut codemirror,
            vec![
                ("mode", text("php")),
                ("autoCloseBrackets", Value::Bool(true)),
                ("autoCloseTags", Value::Bool(true)),
                ("matchBrackets", Value::Bool(true)),
                ("matchTags", match_tags()),
            ],
        );
    } else if k == b"text/x-sql" || k == b"text/x-mysql" {
        merge(
            &mut codemirror,
            vec![
                ("mode", text("sql")),
                ("autoCloseBrackets", Value::Bool(true)),
                ("matchBrackets", Value::Bool(true)),
            ],
        );
    } else if contains(k, b"xml") {
        merge(
            &mut codemirror,
            vec![
                ("mode", text("xml")),
                ("autoCloseBrackets", Value::Bool(true)),
                ("autoCloseTags", Value::Bool(true)),
                ("matchTags", match_tags()),
            ],
        );
    } else if k == b"text/x-yaml" {
        merge(&mut codemirror, vec![("mode", text("yaml"))]);
    } else {
        codemirror.insert(key("mode"), Value::String(kind.clone()));
    }

    if codemirror.get(&key("lint")).is_some_and(Value::to_bool) {
        let mut gutters = match codemirror.get(&key("gutters")) {
            Some(Value::Array(g)) => g.clone(),
            _ => PhpArray::new(),
        };
        let next = gutters.iter().count() as i64;
        gutters.insert(Key::Int(next), text("CodeMirror-lint-markers"));
        codemirror.insert(key("gutters"), Value::Array(gutters));
    }

    let mut settings = assoc(vec![
        ("codemirror", Value::Array(codemirror)),
        ("csslint", csslint),
        ("jshint", array_of(jshint)),
        ("htmlhint", array_of(std::mem::take(&mut htmlhint))),
    ]);
    // wp_array_slice_assoc( $args, [ codemirror, csslint, jshint, htmlhint ] ).
    for name in ["codemirror", "csslint", "jshint", "htmlhint"] {
        let Some(value) = args.get(&key(name)).filter(|v| **v != Value::Null) else {
            continue;
        };
        let Value::Array(value) = value else {
            return Err("array_merge() of a non-array code editor override".into());
        };
        let Some(Value::Array(current)) = settings.get(&key(name)).cloned() else {
            continue;
        };
        settings.insert(key(name), Value::Array(array_merge(&current, value)));
    }
    Ok(wprs_hooks::apply_filters(
        ctx,
        "wp_code_editor_settings",
        Value::Array(settings),
        &[Value::Array(args.clone())],
    ))
}
