//! functions.php MIME tables: wp_get_mime_types, get_allowed_mime_types,
//! wp_check_filetype and the extension-type map.

/// wp_get_mime_types() without the `mime_types` filter (callers refuse when
/// it is hooked). Keys are the `|`-separated extension alternations.
pub const MIME_TYPES: &[(&str, &str)] = &[
    ("jpg|jpeg|jpe", "image/jpeg"),
    ("gif", "image/gif"),
    ("png", "image/png"),
    ("bmp", "image/bmp"),
    ("tiff|tif", "image/tiff"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("ico", "image/x-icon"),
    ("heic", "image/heic"),
    ("heif", "image/heif"),
    ("heics", "image/heic-sequence"),
    ("heifs", "image/heif-sequence"),
    ("asf|asx", "video/x-ms-asf"),
    ("wmv", "video/x-ms-wmv"),
    ("wmx", "video/x-ms-wmx"),
    ("wm", "video/x-ms-wm"),
    ("avi", "video/avi"),
    ("divx", "video/divx"),
    ("flv", "video/x-flv"),
    ("mov|qt", "video/quicktime"),
    ("mpeg|mpg|mpe", "video/mpeg"),
    ("mp4|m4v", "video/mp4"),
    ("ogv", "video/ogg"),
    ("webm", "video/webm"),
    ("mkv", "video/x-matroska"),
    ("3gp|3gpp", "video/3gpp"),
    ("3g2|3gp2", "video/3gpp2"),
    ("txt|asc|c|cc|h|srt", "text/plain"),
    ("csv", "text/csv"),
    ("tsv", "text/tab-separated-values"),
    ("ics", "text/calendar"),
    ("rtx", "text/richtext"),
    ("css", "text/css"),
    ("htm|html", "text/html"),
    ("vtt", "text/vtt"),
    ("dfxp", "application/ttaf+xml"),
    ("mp3|m4a|m4b", "audio/mpeg"),
    ("aac", "audio/aac"),
    ("ra|ram", "audio/x-realaudio"),
    ("wav|x-wav", "audio/wav"),
    ("ogg|oga", "audio/ogg"),
    ("flac", "audio/flac"),
    ("mid|midi", "audio/midi"),
    ("wma", "audio/x-ms-wma"),
    ("wax", "audio/x-ms-wax"),
    ("mka", "audio/x-matroska"),
    ("rtf", "application/rtf"),
    ("js", "application/javascript"),
    ("pdf", "application/pdf"),
    ("swf", "application/x-shockwave-flash"),
    ("class", "application/java"),
    ("tar", "application/x-tar"),
    ("zip", "application/zip"),
    ("gz|gzip", "application/x-gzip"),
    ("rar", "application/rar"),
    ("7z", "application/x-7z-compressed"),
    ("exe", "application/x-msdownload"),
    ("psd", "application/octet-stream"),
    ("xcf", "application/octet-stream"),
    ("doc", "application/msword"),
    ("pot|pps|ppt", "application/vnd.ms-powerpoint"),
    ("wri", "application/vnd.ms-write"),
    ("xla|xls|xlt|xlw", "application/vnd.ms-excel"),
    ("mdb", "application/vnd.ms-access"),
    ("mpp", "application/vnd.ms-project"),
    (
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    ),
    ("docm", "application/vnd.ms-word.document.macroEnabled.12"),
    (
        "dotx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.template",
    ),
    ("dotm", "application/vnd.ms-word.template.macroEnabled.12"),
    (
        "xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ),
    ("xlsm", "application/vnd.ms-excel.sheet.macroEnabled.12"),
    (
        "xlsb",
        "application/vnd.ms-excel.sheet.binary.macroEnabled.12",
    ),
    (
        "xltx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.template",
    ),
    ("xltm", "application/vnd.ms-excel.template.macroEnabled.12"),
    ("xlam", "application/vnd.ms-excel.addin.macroEnabled.12"),
    (
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    ),
    (
        "pptm",
        "application/vnd.ms-powerpoint.presentation.macroEnabled.12",
    ),
    (
        "ppsx",
        "application/vnd.openxmlformats-officedocument.presentationml.slideshow",
    ),
    (
        "ppsm",
        "application/vnd.ms-powerpoint.slideshow.macroEnabled.12",
    ),
    (
        "potx",
        "application/vnd.openxmlformats-officedocument.presentationml.template",
    ),
    (
        "potm",
        "application/vnd.ms-powerpoint.template.macroEnabled.12",
    ),
    (
        "ppam",
        "application/vnd.ms-powerpoint.addin.macroEnabled.12",
    ),
    (
        "sldx",
        "application/vnd.openxmlformats-officedocument.presentationml.slide",
    ),
    (
        "sldm",
        "application/vnd.ms-powerpoint.slide.macroEnabled.12",
    ),
    ("onetoc|onetoc2|onetmp|onepkg", "application/onenote"),
    ("oxps", "application/oxps"),
    ("xps", "application/vnd.ms-xpsdocument"),
    ("odt", "application/vnd.oasis.opendocument.text"),
    ("odp", "application/vnd.oasis.opendocument.presentation"),
    ("ods", "application/vnd.oasis.opendocument.spreadsheet"),
    ("odg", "application/vnd.oasis.opendocument.graphics"),
    ("odc", "application/vnd.oasis.opendocument.chart"),
    ("odb", "application/vnd.oasis.opendocument.database"),
    ("odf", "application/vnd.oasis.opendocument.formula"),
    ("wp|wpd", "application/wordperfect"),
    ("key", "application/vnd.apple.keynote"),
    ("numbers", "application/vnd.apple.numbers"),
    ("pages", "application/vnd.apple.pages"),
];

/// get_allowed_mime_types() for a user, without the `upload_mimes` filter:
/// swf and exe are removed, and htm|html and js unless the user has
/// unfiltered_html.
pub fn allowed_mime_types(unfiltered_html: bool) -> Vec<(&'static str, &'static str)> {
    MIME_TYPES
        .iter()
        .copied()
        .filter(|(ext, _)| !matches!(*ext, "swf" | "exe"))
        .filter(|(ext, _)| unfiltered_html || !matches!(*ext, "htm|html" | "js"))
        .collect()
}

/// wp_check_filetype( $filename, $mimes ): the first table entry whose
/// `!\.(alternation)$!i` matches. The alternations contain no dots, so a
/// match always starts at the last dot. Returns ( ext as written, type ).
pub fn check_filetype<'a>(
    filename: &[u8],
    mimes: &[(&'a str, &'a str)],
) -> Option<(Vec<u8>, &'a str)> {
    // PHP's `$` also matches before one final newline.
    let subject = filename.strip_suffix(b"\n").unwrap_or(filename);
    let dot = subject.iter().rposition(|b| *b == b'.')?;
    let ext = &subject[dot + 1..];
    for (alternation, mime) in mimes {
        if alternation
            .split('|')
            .any(|alt| alt.as_bytes().eq_ignore_ascii_case(ext))
        {
            return Some((ext.to_vec(), mime));
        }
    }
    None
}

/// wp_get_default_extension_for_mime_type( $mime_type ) without the
/// `mime_types` filter: the first alternative of the first key whose type
/// is exactly `mime_type`.
pub fn default_extension_for_mime_type(mime_type: &[u8]) -> Option<&'static str> {
    MIME_TYPES
        .iter()
        .find(|(_, mime)| mime.as_bytes() == mime_type)
        .and_then(|(alternation, _)| alternation.split('|').next())
        .filter(|ext| !ext.is_empty() && *ext != "0")
}

/// Whether a whole string matches one of a table key's alternatives
/// (`!^(alternation)$!i`).
pub fn is_listed_extension(part: &[u8], mimes: &[(&str, &str)]) -> bool {
    mimes.iter().any(|(alternation, _)| {
        alternation
            .split('|')
            .any(|alt| alt.as_bytes().eq_ignore_ascii_case(part))
    })
}

/// wp_get_ext_types() without its filter.
pub const EXT_TYPES: &[(&str, &[&str])] = &[
    (
        "image",
        &[
            "jpg", "jpeg", "jpe", "gif", "png", "bmp", "tif", "tiff", "ico", "heic", "heif",
            "webp", "avif",
        ],
    ),
    (
        "audio",
        &[
            "aac", "ac3", "aif", "aiff", "flac", "m3a", "m4a", "m4b", "mka", "mp1", "mp2", "mp3",
            "ogg", "oga", "ram", "wav", "wma",
        ],
    ),
    (
        "video",
        &[
            "3g2", "3gp", "3gpp", "asf", "avi", "divx", "dv", "flv", "m4v", "mkv", "mov", "mp4",
            "mpeg", "mpg", "mpv", "ogm", "ogv", "qt", "rm", "vob", "wmv",
        ],
    ),
    (
        "document",
        &[
            "doc", "docx", "docm", "dotm", "odt", "pages", "pdf", "xps", "oxps", "rtf", "wp",
            "wpd", "psd", "xcf",
        ],
    ),
    (
        "spreadsheet",
        &["numbers", "ods", "xls", "xlsx", "xlsm", "xlsb"],
    ),
    (
        "interactive",
        &[
            "swf", "key", "ppt", "pptx", "pptm", "pps", "ppsx", "ppsm", "sldx", "sldm", "odp",
        ],
    ),
    ("text", &["asc", "csv", "tsv", "txt"]),
    (
        "archive",
        &[
            "bz2", "cab", "dmg", "gz", "rar", "sea", "sit", "sqx", "tar", "tgz", "zip", "7z",
        ],
    ),
    ("code", &["css", "htm", "html", "php", "js"]),
];

/// wp_ext2type: the type group of a (lower-cased) extension.
pub fn ext2type(ext: &[u8]) -> Option<&'static str> {
    let ext = ext.to_ascii_lowercase();
    EXT_TYPES
        .iter()
        .find(|(_, exts)| exts.iter().any(|e| e.as_bytes() == ext.as_slice()))
        .map(|(group, _)| *group)
}

/// wp_get_audio_extensions() default list without the `wp_audio_extensions` filter.
pub const AUDIO_EXTENSIONS: &[&str] = &["mp3", "ogg", "flac", "m4a", "wav"];

/// wp_get_audio_extensions() without filters.
pub fn audio_extensions() -> &'static [&'static str] {
    AUDIO_EXTENSIONS
}

/// wp_get_video_extensions() default list without the `wp_video_extensions` filter.
pub const VIDEO_EXTENSIONS: &[&str] = &["mp4", "m4v", "webm", "ogv", "flv"];

/// wp_get_video_extensions() without filters.
pub fn video_extensions() -> &'static [&'static str] {
    VIDEO_EXTENSIONS
}

/// wp_convert_hr_to_bytes( $value ) from wp-includes/load.php.
pub fn convert_hr_to_bytes(value: &str) -> i64 {
    let value = value.trim().to_ascii_lowercase();
    let mut digits = value.as_str();
    let negative = if let Some(rest) = digits.strip_prefix('-') {
        digits = rest;
        true
    } else if let Some(rest) = digits.strip_prefix('+') {
        digits = rest;
        false
    } else {
        false
    };
    let end = digits.bytes().take_while(|b| b.is_ascii_digit()).count();
    let mut bytes: i128 = if end == 0 {
        0
    } else {
        digits[..end].parse::<i128>().unwrap_or(i64::MAX as i128)
    };
    if negative {
        bytes = -bytes;
    }
    if value.contains('g') {
        bytes = bytes.saturating_mul(1 << 30);
    } else if value.contains('m') {
        bytes = bytes.saturating_mul(1 << 20);
    } else if value.contains('k') {
        bytes = bytes.saturating_mul(1 << 10);
    }
    bytes.min(i64::MAX as i128) as i64
}

/// Default wp_max_upload_size(): min(2M, 8M) matching the reference PHP defaults.
pub const DEFAULT_MAX_UPLOAD_SIZE: i64 = 2 * 1024 * 1024;

/// wp_max_upload_size() from upload_max_filesize and post_max_size ini strings.
pub fn max_upload_size(upload_max_filesize: &str, post_max_size: &str) -> i64 {
    convert_hr_to_bytes(upload_max_filesize).min(convert_hr_to_bytes(post_max_size))
}

/// Object type keys queried by wp-includes/media.php::get_attachment_taxonomies.
pub fn attachment_taxonomy_object_types(file: &str, mime_type: &str) -> Vec<String> {
    let mut objects = vec!["attachment".to_string()];
    let trimmed = file.trim_end_matches('/');
    let filename = trimmed.rsplit('/').next().unwrap_or(trimmed);
    if let Some(dot) = filename.rfind('.') {
        objects.push(format!("attachment:{}", &filename[dot + 1..]));
    }
    if !mime_type.is_empty() && mime_type != "0" {
        objects.push(format!("attachment:{mime_type}"));
        if mime_type.contains('/') {
            for token in mime_type.split('/') {
                if !token.is_empty() && token != "0" {
                    objects.push(format!("attachment:{token}"));
                }
            }
        }
    }
    objects
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filetype() {
        let all = allowed_mime_types(true);
        assert_eq!(
            check_filetype(b"a.JPG", &all),
            Some((b"JPG".to_vec(), "image/jpeg"))
        );
        assert_eq!(check_filetype(b"a.x-wav", &all).unwrap().1, "audio/wav");
        assert_eq!(check_filetype(b"noext", &all), None);
        assert!(check_filetype(b"a.exe", &all).is_none());
        assert!(check_filetype(b"a.html", &allowed_mime_types(false)).is_none());
    }

    #[test]
    fn extensions_and_upload_size() {
        assert_eq!(audio_extensions(), &["mp3", "ogg", "flac", "m4a", "wav"]);
        assert_eq!(video_extensions(), &["mp4", "m4v", "webm", "ogv", "flv"]);
        assert_eq!(convert_hr_to_bytes("2M"), 2 * 1024 * 1024);
        assert_eq!(convert_hr_to_bytes("8M"), 8 * 1024 * 1024);
        assert_eq!(convert_hr_to_bytes("1G"), 1 << 30);
        assert_eq!(convert_hr_to_bytes("512k"), 512 * 1024);
        assert_eq!(convert_hr_to_bytes("1234"), 1234);
        assert_eq!(max_upload_size("2M", "8M"), DEFAULT_MAX_UPLOAD_SIZE);
        assert_eq!(max_upload_size("16M", "8M"), 8 * 1024 * 1024);
    }

    #[test]
    fn attachment_taxonomy_objects() {
        assert_eq!(
            attachment_taxonomy_object_types("/uploads/2020/01/photo.jpg", "image/jpeg"),
            vec![
                "attachment",
                "attachment:jpg",
                "attachment:image/jpeg",
                "attachment:image",
                "attachment:jpeg",
            ]
        );
        assert_eq!(attachment_taxonomy_object_types("", ""), vec!["attachment"]);
    }
}
