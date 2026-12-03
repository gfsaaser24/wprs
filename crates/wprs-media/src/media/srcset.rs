//! media.php's responsive-image arithmetic, without filters (callers refuse
//! when the corresponding filters are hooked): image_hwstring,
//! _wp_get_image_size_from_meta, wp_image_file_matches_image_meta,
//! wp_image_src_get_dimensions, wp_image_matches_ratio,
//! _wp_get_attachment_relative_path, wp_calculate_image_srcset and
//! wp_calculate_image_sizes.
use crate::editor::constrain_dimensions;
use crate::filename::basename;

/// One `sizes` entry of the attachment metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizeMeta {
    pub width: i64,
    pub height: i64,
    pub file: Vec<u8>,
    pub mime: Option<Vec<u8>>,
}

/// The parts of wp_get_attachment_metadata() the srcset functions read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImageMeta {
    pub width: i64,
    pub height: i64,
    pub file: Option<Vec<u8>>,
    pub original_image: Option<Vec<u8>>,
    /// ( size name, data ); entries that are not arrays are left out.
    pub sizes: Vec<(Vec<u8>, SizeMeta)>,
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    needle.is_empty() || haystack.windows(needle.len()).any(|w| w == needle)
}

/// image_hwstring( $width, $height ).
pub fn image_hwstring(width: i64, height: i64) -> Vec<u8> {
    let mut out = Vec::new();
    if width != 0 {
        out.extend(format!("width=\"{width}\" ").as_bytes());
    }
    if height != 0 {
        out.extend(format!("height=\"{height}\" ").as_bytes());
    }
    out
}

/// _wp_get_image_size_from_meta( $size_name, $image_meta ).
pub fn get_image_size_from_meta(size_name: &[u8], meta: &ImageMeta) -> Option<(i64, i64)> {
    if size_name == b"full" {
        return Some((meta.width.abs(), meta.height.abs()));
    }
    meta.sizes
        .iter()
        .find(|(name, _)| name == size_name)
        .map(|(_, s)| (s.width.abs(), s.height.abs()))
}

/// wp_image_file_matches_image_meta( $image_location, $image_meta ).
pub fn file_matches_image_meta(image_location: &[u8], meta: &ImageMeta) -> bool {
    let Some(file) = meta.file.as_ref().filter(|f| f.len() > 4) else {
        return false;
    };
    let loc = image_location
        .split(|&b| b == b'?')
        .next()
        .unwrap_or(image_location);
    if loc.ends_with(file) {
        return true;
    }
    let mut dirname = relative_path(file);
    if !dirname.is_empty() && !dirname.ends_with(b"/") {
        dirname.push(b'/');
    }
    if let Some(orig) = meta
        .original_image
        .as_ref()
        .filter(|o| !o.is_empty() && *o != b"0")
    {
        let rel = [dirname.as_slice(), orig].concat();
        if loc.ends_with(&rel) {
            return true;
        }
    }
    for (_, size) in &meta.sizes {
        let rel = [dirname.as_slice(), &size.file].concat();
        if loc.ends_with(&rel) {
            return true;
        }
    }
    false
}

/// wp_image_src_get_dimensions.
pub fn src_get_dimensions(src: &[u8], meta: &ImageMeta) -> Option<(i64, i64)> {
    if let Some(file) = &meta.file
        && contains(src, basename(file))
    {
        return Some((meta.width, meta.height));
    }
    let name = basename(src);
    meta.sizes
        .iter()
        .find(|(_, size)| size.file == name)
        .map(|(_, size)| (size.width, size.height))
}

/// wp_image_matches_ratio.
pub fn matches_ratio(
    source_width: i64,
    source_height: i64,
    target_width: i64,
    target_height: i64,
) -> bool {
    let (constrained, expected) = if source_width > target_width {
        (
            constrain_dimensions(source_width, source_height, target_width, 0),
            (target_width, target_height),
        )
    } else {
        (
            constrain_dimensions(target_width, target_height, source_width, 0),
            (source_width, source_height),
        )
    };
    (constrained.0 - expected.0).abs() <= 1 && (constrained.1 - expected.1).abs() <= 1
}

/// _wp_get_attachment_relative_path.
pub fn relative_path(file: &[u8]) -> Vec<u8> {
    let dirname = match file.iter().rposition(|b| *b == b'/') {
        Some(0) => b"/".to_vec(),
        Some(i) => file[..i].to_vec(),
        None => return Vec::new(),
    };
    const UPLOADS: &[u8] = b"wp-content/uploads";
    if let Some(at) = dirname.windows(UPLOADS.len()).position(|w| w == UPLOADS) {
        let rest = &dirname[at + UPLOADS.len()..];
        let start = rest.iter().position(|b| *b != b'/').unwrap_or(rest.len());
        return rest[start..].to_vec();
    }
    dirname
}

/// preg_match( '/-e[0-9]{13}/', $name ): the edit hash, if any.
pub fn edit_hash(name: &[u8]) -> Option<&[u8]> {
    name.windows(15)
        .find(|w| w[0] == b'-' && w[1] == b'e' && w[2..].iter().all(u8::is_ascii_digit))
}

/// wp_calculate_image_srcset with the default 2048px maximum width, over
/// a plain-HTTP upload base URL (is_ssl() is false).
pub fn calculate_srcset(
    size: (i64, i64),
    src: &[u8],
    meta: &ImageMeta,
    baseurl: &[u8],
) -> Option<Vec<u8>> {
    let file = meta.file.as_ref().filter(|f| f.len() >= 4)?;
    if meta.sizes.is_empty() {
        return None;
    }
    let (image_width, image_height) = size;
    if image_width < 1 {
        return None;
    }
    let mut candidates: Vec<(i64, i64, Vec<u8>)> = meta
        .sizes
        .iter()
        .map(|(_, s)| (s.width, s.height, s.file.clone()))
        .collect();
    let thumbnail_gif = meta
        .sizes
        .iter()
        .find(|(name, _)| name == b"thumbnail")
        .and_then(|(_, s)| s.mime.as_deref())
        == Some(b"image/gif".as_slice());
    if !thumbnail_gif {
        candidates.push((meta.width, meta.height, basename(file).to_vec()));
    } else if contains(src, file) {
        return None;
    }
    let mut dirname = relative_path(file);
    if !dirname.is_empty() && !dirname.ends_with(b"/") {
        dirname.push(b'/');
    }
    let mut base = baseurl.to_vec();
    if !base.ends_with(b"/") {
        base.push(b'/');
    }
    base.extend(&dirname);
    let src_hash = edit_hash(basename(src)).map(<[u8]>::to_vec);
    let max_width = 2048;
    let mut sources: Vec<(i64, Vec<u8>)> = Vec::new();
    let mut src_matched = false;
    for (width, height, file) in candidates {
        let mut is_src = false;
        if !src_matched && contains(src, &[dirname.as_slice(), &file].concat()) {
            src_matched = true;
            is_src = true;
        }
        if let Some(hash) = &src_hash {
            // ! strpos( $image['file'], $hash ): also skips a match at 0.
            let found = file.windows(hash.len()).position(|w| w == hash.as_slice());
            if !matches!(found, Some(at) if at > 0) {
                continue;
            }
        }
        if width > max_width && !is_src {
            continue;
        }
        if matches_ratio(image_width, image_height, width, height) {
            let url = [base.as_slice(), &file].concat();
            if is_src {
                sources.retain(|(w, _)| *w != width);
                sources.insert(0, (width, url));
            } else if let Some(existing) = sources.iter_mut().find(|(w, _)| *w == width) {
                existing.1 = url;
            } else {
                sources.push((width, url));
            }
        }
    }
    if !src_matched || sources.len() < 2 {
        return None;
    }
    let mut srcset = Vec::new();
    for (width, url) in sources {
        srcset.extend(crate::filename::str_replace(&url, b" ", b"%20"));
        srcset.extend(format!(" {width}w, ").as_bytes());
    }
    while srcset.last().is_some_and(|b| *b == b' ' || *b == b',') {
        srcset.pop();
    }
    Some(srcset)
}

/// wp_calculate_image_sizes for a ( width, height ) size.
pub fn calculate_sizes(size: (i64, i64)) -> Option<Vec<u8>> {
    let width = size.0.abs();
    (width != 0).then(|| format!("(max-width: {width}px) 100vw, {width}px").into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> ImageMeta {
        let size = |w, h, f: &str| SizeMeta {
            width: w,
            height: h,
            file: f.as_bytes().to_vec(),
            mime: Some(b"image/jpeg".to_vec()),
        };
        ImageMeta {
            width: 1600,
            height: 1200,
            file: Some(b"2020/01/sized.jpg".to_vec()),
            original_image: Some(b"sized-orig.jpg".to_vec()),
            sizes: vec![
                (b"medium".to_vec(), size(300, 225, "sized-300x225.jpg")),
                (b"thumbnail".to_vec(), size(150, 150, "sized-150x150.jpg")),
                (b"large".to_vec(), size(1024, 768, "sized-1024x768.jpg")),
            ],
        }
    }

    #[test]
    fn srcset() {
        let m = meta();
        let src = b"http://x/wp-content/uploads/2020/01/sized-1024x768.jpg";
        assert_eq!(src_get_dimensions(src, &m), Some((1024, 768)));
        let set = calculate_srcset((1024, 768), src, &m, b"http://x/wp-content/uploads").unwrap();
        assert_eq!(
            String::from_utf8(set).unwrap(),
            "http://x/wp-content/uploads/2020/01/sized-1024x768.jpg 1024w, http://x/wp-content/uploads/2020/01/sized-300x225.jpg 300w, http://x/wp-content/uploads/2020/01/sized.jpg 1600w"
        );
        assert_eq!(relative_path(b"sized.jpg"), b"");
        assert_eq!(get_image_size_from_meta(b"full", &m), Some((1600, 1200)));
        assert_eq!(get_image_size_from_meta(b"medium", &m), Some((300, 225)));
        assert_eq!(get_image_size_from_meta(b"missing", &m), None);
        assert!(file_matches_image_meta(src, &m));
        assert!(file_matches_image_meta(
            b"http://x/wp-content/uploads/2020/01/sized-orig.jpg?v=1",
            &m
        ));
        assert!(!file_matches_image_meta(
            b"http://x/wp-content/uploads/2020/01/other.jpg",
            &m
        ));
        assert_eq!(image_hwstring(800, 600), b"width=\"800\" height=\"600\" ");
    }
}
