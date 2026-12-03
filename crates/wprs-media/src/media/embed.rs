//! HTML embedded-media extraction (`wp-includes/media.php::get_media_embedded_in_content`).

/// Default media tag names searched by `get_media_embedded_in_content()`.
pub const DEFAULT_EMBEDDED_MEDIA_TYPES: &[&str] = &["audio", "video", "object", "embed", "iframe"];

/// `wp-includes/media.php::get_media_embedded_in_content( $content, $types = null )`
/// using the default allowed media types.
pub fn get_media_embedded_in_content(content: &[u8], types: Option<&[&str]>) -> Vec<Vec<u8>> {
    get_media_embedded_in_content_allowed(content, DEFAULT_EMBEDDED_MEDIA_TYPES, types)
}

/// `get_media_embedded_in_content()` with an explicit allowed-types list (the
/// result of the `media_embedded_in_content_allowed_types` filter).
pub fn get_media_embedded_in_content_allowed(
    content: &[u8],
    allowed_media_types: &[&str],
    types: Option<&[&str]>,
) -> Vec<Vec<u8>> {
    let filtered: Vec<&str> = match types {
        Some(requested) if !requested.is_empty() => allowed_media_types
            .iter()
            .copied()
            .filter(|t| requested.contains(t))
            .collect(),
        _ => allowed_media_types.to_vec(),
    };

    // Match PHP's exact PCRE pattern:
    //   '#<(?P<tag>' . implode( '|', $allowed_media_types ) . ')[^<]*?(?:>[\s\S]*?<\/(?P=tag)>|\s*\/>)#'
    // When `$allowed_media_types` is empty, `$tags` is `""`, so `(?P<tag>)`
    // matches an empty tag name.
    let tags: &[&str] = if filtered.is_empty() {
        &[""]
    } else {
        &filtered
    };

    let mut html = Vec::new();
    let mut pos = 0;
    while pos < content.len() {
        if content[pos] != b'<' {
            pos += 1;
            continue;
        }
        let mut matched_end = None;
        'tag_loop: for &tag in tags {
            let tag_bytes = tag.as_bytes();
            let after_lt = pos + 1;
            if !content[after_lt..].starts_with(tag_bytes) {
                continue;
            }
            let after_tag = after_lt + tag_bytes.len();
            let limit = content[after_tag..]
                .iter()
                .position(|&b| b == b'<')
                .map_or(content.len(), |off| after_tag + off);

            let mut closing = Vec::with_capacity(tag_bytes.len() + 3);
            closing.extend_from_slice(b"</");
            closing.extend_from_slice(tag_bytes);
            closing.push(b'>');

            for i in after_tag..=limit {
                if i < content.len()
                    && content[i] == b'>'
                    && let Some(off) = find_subslice(&content[i + 1..], &closing)
                {
                    matched_end = Some(i + 1 + off + closing.len());
                    break 'tag_loop;
                }
                let mut ws = i;
                while ws < content.len() && is_pcre_space(content[ws]) {
                    ws += 1;
                }
                if content[ws..].starts_with(b"/>") {
                    matched_end = Some(ws + 2);
                    break 'tag_loop;
                }
            }
        }
        if let Some(end) = matched_end {
            html.push(content[pos..end].to_vec());
            pos = end;
        } else {
            pos += 1;
        }
    }
    html
}

fn is_pcre_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn as_strings(items: Vec<Vec<u8>>) -> Vec<String> {
        items
            .into_iter()
            .map(|b| String::from_utf8(b).unwrap())
            .collect()
    }

    #[test]
    fn extracts_default_media_tags_in_order() {
        let html = br#"<p>Intro</p><audio src="a.mp3"></audio><video controls><source src="b.mp4" /></video><embed src="c.swf" /><iframe src="https://example.com">fallback</iframe><object data="d.pdf"></object><img src="e.jpg" />"#;
        let got = as_strings(get_media_embedded_in_content(html, None));
        assert_eq!(
            got,
            vec![
                r#"<audio src="a.mp3"></audio>"#,
                r#"<video controls><source src="b.mp4" /></video>"#,
                r#"<embed src="c.swf" />"#,
                r#"<iframe src="https://example.com">fallback</iframe>"#,
                r#"<object data="d.pdf"></object>"#,
            ]
        );
    }

    #[test]
    fn filters_by_requested_types() {
        let html =
            br#"<audio src="a.mp3"></audio><video src="b.mp4"></video><iframe src="c"></iframe>"#;
        assert_eq!(
            as_strings(get_media_embedded_in_content(html, Some(&["video"]))),
            vec![r#"<video src="b.mp4"></video>"#]
        );
        assert_eq!(
            as_strings(get_media_embedded_in_content(
                html,
                Some(&["iframe", "audio"])
            )),
            vec![
                r#"<audio src="a.mp3"></audio>"#,
                r#"<iframe src="c"></iframe>"#,
            ]
        );
    }

    #[test]
    fn handles_unclosed_case_sensitivity_and_empty_intersect() {
        let html = br#"<audio src="unclosed"><IFRAME src="upper"></IFRAME><iframe src="ok">
line2
</iframe><img src="x.jpg" />"#;
        assert_eq!(
            as_strings(get_media_embedded_in_content(html, None)),
            vec!["<iframe src=\"ok\">\nline2\n</iframe>"]
        );
        // Unknown type empties allowed_media_types -> empty tag regex matches self-closing tags.
        assert_eq!(
            as_strings(get_media_embedded_in_content(html, Some(&["unknown"]))),
            vec![r#"<img src="x.jpg" />"#]
        );
    }
}
