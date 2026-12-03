//! Upload file names: formatting.php::sanitize_file_name and
//! functions.php::wp_unique_filename with its helpers.
use crate::MediaError;
use crate::mime::{MIME_TYPES, check_filetype, is_listed_extension};
use std::path::Path;

/// PHP str_replace( $search, $replace, $subject ) for one pair: every
/// non-overlapping occurrence, left to right.
pub fn str_replace(subject: &[u8], search: &[u8], replace: &[u8]) -> Vec<u8> {
    if search.is_empty() {
        return subject.to_vec();
    }
    let mut out = Vec::with_capacity(subject.len());
    let mut i = 0;
    while i < subject.len() {
        if subject[i..].starts_with(search) {
            out.extend_from_slice(replace);
            i += search.len();
        } else {
            out.push(subject[i]);
            i += 1;
        }
    }
    out
}

/// str_replace( array( $a, $b ), $replace, $subject ): each search in turn.
fn str_replace_pair(subject: &[u8], first: &[u8], second: &[u8], replace: &[u8]) -> Vec<u8> {
    str_replace(&str_replace(subject, first, replace), second, replace)
}

/// wp_basename / pathinfo PATHINFO_BASENAME for a plain file name.
pub fn basename(path: &[u8]) -> &[u8] {
    let path = path.strip_suffix(b"/").unwrap_or(path);
    path.rsplit(|b| *b == b'/').next().unwrap_or(path)
}

/// pathinfo( $path, PATHINFO_EXTENSION ).
pub fn extension(path: &[u8]) -> &[u8] {
    let base = basename(path);
    match base.iter().rposition(|b| *b == b'.') {
        Some(dot) => &base[dot + 1..],
        None => b"",
    }
}

/// pathinfo( $path, PATHINFO_FILENAME ).
pub fn filename_stem(path: &[u8]) -> &[u8] {
    let base = basename(path);
    match base.iter().rposition(|b| *b == b'.') {
        Some(dot) => &base[..dot],
        None => base,
    }
}

/// Unicode general category Zs.
fn is_zs(c: char) -> bool {
    matches!(
        c as u32,
        0x20 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x202f | 0x205f | 0x3000
    )
}

const SPECIAL_CHARS: &[u8] = b"?[]/\\=<>:;,'\"&$#*()|~`!{}%+\0";

/// sanitize_file_name( $filename ) with no `sanitize_file_name_chars` or
/// `sanitize_file_name` callbacks. Non-ASCII names go through
/// normalizer_normalize() (they must already be NFC here),
/// remove_accents( $filename ) for the site `locale`, the \p{Zs} to space
/// replacement and the multibyte special characters; names that are still
/// not ASCII afterwards refuse.
pub fn sanitize_file_name(
    filename: &[u8],
    allowed: &[(&str, &str)],
    locale: &str,
) -> Result<Vec<u8>, MediaError> {
    let unsupported = |what: &str| Err(MediaError::Unsupported(what.into()));
    let folded;
    let filename = if filename.is_ascii() {
        filename
    } else {
        let Ok(text) = std::str::from_utf8(filename) else {
            return unsupported("non-UTF-8 file names (sanitize_title_with_dashes)");
        };
        let normalized = crate::accents::normalize_nfc(text);
        let Some(text) = crate::accents::remove_accents(&normalized, locale) else {
            return unsupported("the Catalan remove_accents rule");
        };
        let spaced: String = text
            .chars()
            .map(|c| if is_zs(c) { ' ' } else { c })
            .filter(|c| {
                !matches!(
                    c,
                    '\u{2019}' | '\u{ab}' | '\u{bb}' | '\u{201d}' | '\u{201c}'
                )
            })
            .collect();
        folded = spaced.into_bytes();
        &folded
    };
    let mut name: Vec<u8> = filename
        .iter()
        .copied()
        .filter(|b| !SPECIAL_CHARS.contains(b))
        .collect();
    // str_replace( array( '%20', '+' ), '-' ) finds nothing: both characters
    // were removed above.
    // preg_replace( '/\.{2,}/', '.' ).
    let mut collapsed = Vec::with_capacity(name.len());
    for b in name {
        if b == b'.' && collapsed.last() == Some(&b'.') {
            continue;
        }
        collapsed.push(b);
    }
    // preg_replace( '/[\r\n\t -]+/', '-' ).
    name = Vec::with_capacity(collapsed.len());
    let mut in_run = false;
    for b in collapsed {
        if matches!(b, b'\r' | b'\n' | b'\t' | b' ' | b'-') {
            if !in_run {
                name.push(b'-');
            }
            in_run = true;
        } else {
            name.push(b);
            in_run = false;
        }
    }
    // trim( $filename, '.-_' ).
    let start = name
        .iter()
        .position(|b| !matches!(b, b'.' | b'-' | b'_'))
        .unwrap_or(name.len());
    let end = name
        .iter()
        .rposition(|b| !matches!(b, b'.' | b'-' | b'_'))
        .map_or(start, |i| i + 1);
    let mut name = name[start..end.max(start)].to_vec();
    if !name.contains(&b'.') {
        let test = [b"test.".as_slice(), &name].concat();
        if let Some((ext, _)) = check_filetype(&test, MIME_TYPES)
            && ext == name
        {
            name = [b"unnamed-file.".as_slice(), &ext].concat();
        }
    }
    let parts: Vec<&[u8]> = name.split(|b| *b == b'.').collect();
    if parts.len() <= 2 {
        return Ok(name);
    }
    let mut out = parts[0].to_vec();
    for part in &parts[1..parts.len() - 1] {
        out.push(b'.');
        out.extend_from_slice(part);
        // preg_match( '/^[a-zA-Z]{2,5}\d?$/', $part ).
        let letters = part.iter().take_while(|b| b.is_ascii_alphabetic()).count();
        let rest = &part[letters..];
        let shaped = (2..=5).contains(&letters)
            && (rest.is_empty() || (rest.len() == 1 && rest[0].is_ascii_digit()));
        if shaped && !is_listed_extension(part, allowed) {
            out.push(b'_');
        }
    }
    out.push(b'.');
    out.extend_from_slice(parts[parts.len() - 1]);
    Ok(out)
}

/// preg_match( '/-(?:\d+x\d+|scaled|rotated)$/', $name ).
fn has_size_suffix(name: &[u8]) -> bool {
    if name.ends_with(b"-scaled") || name.ends_with(b"-rotated") {
        return true;
    }
    let Some(dash) = name.iter().rposition(|b| *b == b'-') else {
        return false;
    };
    let tail = &name[dash + 1..];
    let Some(x) = tail.iter().position(|b| *b == b'x') else {
        return false;
    };
    let (w, h) = (&tail[..x], &tail[x + 1..]);
    !w.is_empty()
        && !h.is_empty()
        && w.iter().all(u8::is_ascii_digit)
        && h.iter().all(u8::is_ascii_digit)
}

/// _wp_check_existing_file_names: does a listed file look like a sub-size of
/// this name (`/^name-(?:\d+x\d+|scaled|rotated)ext$/i`)?
fn existing_sub_size(filename: &[u8], files: &[Vec<u8>]) -> bool {
    let stem = filename_stem(filename);
    if stem.is_empty() {
        return false;
    }
    let ext = extension(filename);
    let ext = if ext.is_empty() {
        Vec::new()
    } else {
        [b".".as_slice(), ext].concat()
    };
    files.iter().any(|file| {
        let lower = file.to_ascii_lowercase();
        let prefix = [stem, b"-"].concat().to_ascii_lowercase();
        let ext = ext.to_ascii_lowercase();
        lower.len() >= prefix.len() + ext.len()
            && lower.starts_with(&prefix)
            && lower.ends_with(&ext)
            && {
                let middle = &lower[prefix.len()..lower.len() - ext.len()];
                middle == b"scaled" || middle == b"rotated" || {
                    let joined = [b"-".as_slice(), middle].concat();
                    has_size_suffix(&joined) && !middle.contains(&b'-')
                }
            }
    })
}

fn exists(dir: &Path, name: &[u8]) -> bool {
    std::str::from_utf8(name).is_ok_and(|name| dir.join(name).exists())
}

/// wp_unique_filename( $dir, $filename ) with no callback and no
/// `wp_unique_filename` / `pre_wp_unique_filename_file_list` /
/// `image_editor_output_format` callbacks. `basedir` is
/// wp_get_upload_dir()['basedir']. The name is sanitized first.
pub fn unique_filename(
    dir: &Path,
    filename: &[u8],
    basedir: &Path,
    allowed: &[(&str, &str)],
    locale: &str,
) -> Result<Vec<u8>, MediaError> {
    Ok(unique_filename_numbered(dir, filename, basedir, allowed, locale)?.0)
}

/// wp_unique_filename, with the `$number` it passes to the
/// `wp_unique_filename` filter: None when no number was used.
pub fn unique_filename_numbered(
    dir: &Path,
    filename: &[u8],
    basedir: &Path,
    allowed: &[(&str, &str)],
    locale: &str,
) -> Result<(Vec<u8>, Option<i64>), MediaError> {
    let mut filename = sanitize_file_name(filename, allowed, locale)?;
    let mut number = String::new();
    let raw_ext = extension(&filename).to_vec();
    let ext = if raw_ext.is_empty() {
        Vec::new()
    } else {
        [b".".as_slice(), &raw_ext].concat()
    };
    let mut name = basename(&filename).to_vec();
    if name == ext {
        name.clear();
    }
    let fname = filename_stem(&filename).to_vec();
    if !fname.is_empty() && has_size_suffix(&fname) {
        number = "1".into();
        filename = str_replace(
            &filename,
            &[fname.as_slice(), &ext].concat(),
            &[fname.as_slice(), b"-1", &ext].concat(),
        );
    }
    let mime_type = check_filetype(&filename, allowed).map(|(_, m)| m);
    let is_image = mime_type.is_some_and(|m| m.starts_with("image/"));
    let lc_ext = ext.to_ascii_lowercase();
    let mut lc_filename: Option<Vec<u8>> = None;
    if !ext.is_empty() && lc_ext != ext {
        // preg_replace( '|' . preg_quote( $ext ) . '$|', $lc_ext, $filename ).
        let mut lc = filename.clone();
        if lc.ends_with(&ext) {
            let at = lc.len() - ext.len();
            lc.truncate(at);
            lc.extend_from_slice(&lc_ext);
        }
        lc_filename = Some(lc);
    }
    while exists(dir, &filename) || lc_filename.as_ref().is_some_and(|lc| exists(dir, lc)) {
        let new_number = number.parse::<i64>().unwrap_or(0) + 1;
        let replacement = format!("-{new_number}");
        if let Some(lc) = &lc_filename {
            lc_filename = Some(str_replace_pair(
                lc,
                &[format!("-{number}").as_bytes(), &lc_ext].concat(),
                &[number.as_bytes(), &lc_ext].concat(),
                &[replacement.as_bytes(), &lc_ext].concat(),
            ));
        }
        if number.is_empty() && ext.is_empty() {
            filename = [filename.as_slice(), replacement.as_bytes()].concat();
        } else {
            filename = str_replace_pair(
                &filename,
                &[format!("-{number}").as_bytes(), &ext].concat(),
                &[number.as_bytes(), &ext].concat(),
                &[replacement.as_bytes(), &ext].concat(),
            );
        }
        number = new_number.to_string();
    }
    if let Some(lc) = lc_filename {
        filename = lc;
    }
    let dir_text = dir.to_string_lossy();
    let base_text = basedir.to_string_lossy();
    let mut files: Vec<Vec<u8>> = Vec::new();
    let mut count = 10000usize;
    if !name.is_empty() && !ext.is_empty() && dir.is_dir() && dir_text.contains(&*base_text) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                files.push(entry.file_name().to_string_lossy().as_bytes().to_vec());
            }
        }
        if !files.is_empty() {
            count = files.len();
            let mut i = 0;
            while i <= count && existing_sub_size(&filename, &files) {
                let new_number = number.parse::<i64>().unwrap_or(0) + 1;
                let replacement = format!("-{new_number}");
                filename = str_replace_pair(
                    &filename,
                    &[format!("-{number}").as_bytes(), &lc_ext].concat(),
                    &[number.as_bytes(), &lc_ext].concat(),
                    &[replacement.as_bytes(), &lc_ext].concat(),
                );
                number = new_number.to_string();
                i += 1;
            }
        }
    }
    if is_image && let Some(mime) = mime_type {
        let output_formats = crate::editor::wp_get_image_editor_output_format(None, Some(mime));
        let mut alt_types: Vec<&str> = Vec::new();
        if let Some((_, alt_mime)) = output_formats.iter().find(|(k, _)| *k == mime) {
            for (k, v) in output_formats {
                if *v == mime || *v == *alt_mime {
                    alt_types.push(k);
                }
            }
            alt_types.push(alt_mime);
        } else {
            for (k, v) in output_formats {
                if *v == mime {
                    alt_types.push(k);
                }
            }
        }
        let mut unique_alt_types: Vec<&str> = Vec::new();
        for t in alt_types {
            if t != mime && !unique_alt_types.contains(&t) {
                unique_alt_types.push(t);
            }
        }
        let mut alt_filenames: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        for alt_type in unique_alt_types {
            let Some(alt_ext_name) =
                crate::mime::default_extension_for_mime_type(alt_type.as_bytes())
            else {
                continue;
            };
            let alt_ext = format!(".{alt_ext_name}").into_bytes();
            let mut alt_filename = filename.clone();
            if !lc_ext.is_empty() && alt_filename.ends_with(&lc_ext) {
                let at = alt_filename.len() - lc_ext.len();
                alt_filename.truncate(at);
                alt_filename.extend_from_slice(&alt_ext);
            } else if lc_ext.is_empty() {
                alt_filename.extend_from_slice(&alt_ext);
            }
            if let Some(slot) = alt_filenames.iter_mut().find(|(k, _)| *k == alt_ext) {
                slot.1 = alt_filename;
            } else {
                alt_filenames.push((alt_ext, alt_filename));
            }
        }
        if !alt_filenames.is_empty() {
            if let Some(slot) = alt_filenames.iter_mut().find(|(k, _)| *k == lc_ext) {
                slot.1 = filename.clone();
            } else {
                alt_filenames.push((lc_ext.clone(), filename.clone()));
            }
            let mut i = 0;
            while i <= count && check_alternate_file_names(&alt_filenames, dir, &files) {
                let new_number = number.parse::<i64>().unwrap_or(0) + 1;
                let replacement = format!("-{new_number}");
                for (alt_ext, alt_filename) in &mut alt_filenames {
                    *alt_filename = str_replace_pair(
                        alt_filename,
                        &[format!("-{number}").as_bytes(), alt_ext.as_slice()].concat(),
                        &[number.as_bytes(), alt_ext.as_slice()].concat(),
                        &[replacement.as_bytes(), alt_ext.as_slice()].concat(),
                    );
                }
                filename = str_replace_pair(
                    &filename,
                    &[format!("-{number}").as_bytes(), &lc_ext].concat(),
                    &[number.as_bytes(), &lc_ext].concat(),
                    &[replacement.as_bytes(), &lc_ext].concat(),
                );
                number = new_number.to_string();
                i += 1;
            }
        }
    }
    Ok((filename, number.parse::<i64>().ok()))
}

fn check_alternate_file_names(
    filenames: &[(Vec<u8>, Vec<u8>)],
    dir: &Path,
    files: &[Vec<u8>],
) -> bool {
    filenames
        .iter()
        .any(|(_, name)| exists(dir, name) || (!files.is_empty() && existing_sub_size(name, files)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mime::allowed_mime_types;

    fn clean(name: &str) -> String {
        String::from_utf8(
            sanitize_file_name(name.as_bytes(), &allowed_mime_types(true), "en_US").unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn sanitize() {
        assert_eq!(clean("My File (1).PNG"), "My-File-1.PNG");
        assert_eq!(clean("..a..b..png"), "a.b.png");
        assert_eq!(clean("png"), "unnamed-file.png");
        assert_eq!(clean("Café crème.jpg"), "Cafe-creme.jpg");
        assert_eq!(clean("“Quoted” Ånd.png"), "Quoted-And.png");
        assert_eq!(clean("archive.tar.gz"), "archive.tar.gz");
        assert_eq!(clean("evil.php.png"), "evil.php_.png");
        assert_eq!(clean("a.b.c.txt"), "a.b.c.txt");
        assert_eq!(clean(" -_x_- "), "x");
    }

    #[test]
    fn suffixes() {
        assert!(has_size_suffix(b"photo-150x150"));
        assert!(has_size_suffix(b"photo-scaled"));
        assert!(!has_size_suffix(b"photo-150x"));
        assert!(existing_sub_size(
            b"photo.png",
            &[b"photo-300x200.png".to_vec()]
        ));
        assert!(!existing_sub_size(
            b"photo.png",
            &[b"photo-a-300x200.png".to_vec()]
        ));
    }

    #[test]
    fn unique_filename_checks_heic_jpeg_output_collisions() {
        let dir = std::env::temp_dir().join(format!("wprs-unique-heic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let allowed = allowed_mime_types(true);

        // Fresh directory: HEIC file succeeds without colliding.
        let name = unique_filename(&dir, b"IMG_1982.heic", &dir, &allowed, "en_US").unwrap();
        assert_eq!(name, b"IMG_1982.heic");

        // Existing JPG with same stem collides with HEIC output conversion target.
        std::fs::write(dir.join("IMG_1982.jpg"), b"x").unwrap();
        let name = unique_filename(&dir, b"IMG_1982.heic", &dir, &allowed, "en_US").unwrap();
        assert_eq!(name, b"IMG_1982-1.heic");

        // Existing HEIC with same stem collides with a new JPG upload too.
        std::fs::write(dir.join("photo.heic"), b"x").unwrap();
        let name = unique_filename(&dir, b"photo.jpg", &dir, &allowed, "en_US").unwrap();
        assert_eq!(name, b"photo-1.jpg");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sanitize_macos_screenshot_and_nfd_filenames() {
        let allowed = allowed_mime_types(true);
        // macOS screenshots contain U+202F (Narrow No-Break Space) before AM/PM.
        let mac = "Screenshot 2026-12-02 at 3.31.46\u{202f}PM.png";
        assert_eq!(
            sanitize_file_name(mac.as_bytes(), &allowed, "en_US").unwrap(),
            b"Screenshot-2026-12-02-at-3.31.46-PM.png"
        );
        // macOS NFD accented filenames normalize to NFC before remove_accents.
        let nfd = "cafe\u{0301} photo.jpg";
        assert_eq!(
            sanitize_file_name(nfd.as_bytes(), &allowed, "en_US").unwrap(),
            b"cafe-photo.jpg"
        );
        // Non-ASCII UTF-8 filenames (e.g. CJK) are preserved verbatim.
        assert_eq!(
            sanitize_file_name("照片.png".as_bytes(), &allowed, "en_US").unwrap(),
            "照片.png".as_bytes()
        );
    }
}
