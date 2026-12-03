//! `wp media fix-orientation` (wp-cli/media-command Media_Command::fix_orientation,
//! WP-CLI 2.11.0), single site.

use super::media_regenerate::{
    UNHOOKED, att_desc, attached_file, flag, get_images_with_mimes, post_row,
};
use super::{Assoc, Cli, Halt, unsupported};
use std::path::Path;
use wprs_php::{Key, Value};

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

/// Media_Command::calculate_transformation( $orientation ).
fn calculate_transformation(orientation: u64) -> (bool, i64, Option<(bool, bool)>) {
    match orientation {
        2 => (false, 0, Some((false, true))),
        3 => (false, 0, Some((true, true))),
        4 => (false, 0, Some((true, false))),
        5 => (true, -90, Some((false, true))),
        6 => (true, -90, None),
        7 => (true, 90, Some((false, true))),
        8 => (true, 90, None),
        _ => (true, 0, None),
    }
}

/// Extract `absint( $metadata['image_meta']['orientation'] )` when `orientation` is set.
fn metadata_orientation(metadata: &wprs_php::PhpArray) -> Option<u64> {
    let Value::Array(image_meta) = metadata.get(&key("image_meta"))? else {
        return None;
    };
    image_meta
        .get(&key("orientation"))
        .map(|v| v.to_int().unsigned_abs())
}

/// Media_Command::fix_orientation().
pub(super) fn fix_orientation(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let _ = crate::login::INSTALL_ROOT.set(cli.root.clone());
    for hook in UNHOOKED {
        crate::admin::require_unhooked(&mut cli.ctx, hook).map_err(unsupported)?;
    }

    let images = get_images_with_mimes(cli, args, &[])?;
    let count = images.len();
    let dry_run = flag(assoc, "dry-run");

    if count == 0 {
        return Err(cli.error("No images found."));
    }

    let core_sizes = wprs_rest::media_writes::registered_subsizes(&mut cli.ctx)
        .map_err(super::term::rest_error)?;
    if super::media::registered_subsizes(cli)? != core_sizes {
        return Err(unsupported(
            "media fix-orientation with theme-registered image sizes",
        ));
    }
    let Some(basedir) = wprs_rest::RestContext::uploads_basedir(&cli.ctx) else {
        return Err(unsupported(
            "uploads without a configured content directory",
        ));
    };

    let mut successes = 0usize;
    let mut errors = 0usize;

    for (index, id) in images.into_iter().enumerate() {
        let progress = format!("{}/{count}", index + 1);
        process_orientation_fix(
            cli,
            id,
            &progress,
            &basedir,
            dry_run,
            &mut successes,
            &mut errors,
        )?;
    }

    if dry_run {
        let noun = if count == 1 { "image" } else { "images" };
        cli.success(&format!("{successes} of {count} {noun} will be affected."));
        Ok(())
    } else {
        super::report_batch(cli, "image", "fix", count, successes, errors, None)
    }
}

/// Media_Command::process_orientation_fix().
fn process_orientation_fix(
    cli: &mut Cli,
    id: i64,
    progress: &str,
    basedir: &Path,
    dry_run: bool,
    successes: &mut usize,
    errors: &mut usize,
) -> Result<(), Halt> {
    let post = post_row(cli, id)?;
    let desc = att_desc(cli, &post, id)?;

    let full_size_path = match attached_file(cli, &post, id)? {
        Some(path) if path.exists() => path,
        _ => {
            cli.warning(&format!("Can't find {desc}."));
            *errors += 1;
            return Ok(());
        }
    };

    let mime = String::from_utf8_lossy(super::post::row_text(&post, "post_mime_type")).into_owned();
    let metadata = wprs_rest::media_writes::generate_attachment_metadata(
        &mut cli.ctx,
        id,
        &full_size_path,
        &mime,
        basedir,
    )
    .map_err(super::term::rest_error)?;

    if let Some(orientation) = metadata_orientation(&metadata)
        && orientation > 1
    {
        if !dry_run {
            cli.log(format!("{progress} Fixing orientation for {desc}.").as_bytes());
            if flip_rotate_image(cli, id, orientation, &full_size_path, &mime, basedir)? {
                *successes += 1;
            } else {
                *errors += 1;
                cli.log(format!("Couldn't fix orientation for {desc}.").as_bytes());
            }
        } else {
            cli.log(format!("{progress} {desc} will be affected.").as_bytes());
            *successes += 1;
        }
    } else {
        cli.log(format!("{progress} No orientation fix required for {desc}.").as_bytes());
    }
    Ok(())
}

/// Media_Command::flip_rotate_image().
fn flip_rotate_image(
    cli: &mut Cli,
    id: i64,
    orientation: u64,
    full_size_path: &Path,
    mime: &str,
    basedir: &Path,
) -> Result<bool, Halt> {
    let Ok(mut editor) = wprs_media::editor::open(full_size_path) else {
        return Ok(false);
    };
    let (rotate, degree, flip) = calculate_transformation(orientation);
    if rotate && editor.rotate(degree).is_err() {
        return Ok(false);
    }
    if let Some((horz, vert)) = flip {
        editor.flip(horz, vert);
    }
    let _ = editor.save_in_place(full_size_path);
    let metadata = wprs_rest::media_writes::generate_attachment_metadata(
        &mut cli.ctx,
        id,
        full_size_path,
        mime,
        basedir,
    )
    .map_err(super::term::rest_error)?;
    let new_orientation = metadata_orientation(&metadata);
    wprs_rest::media_writes::update_attachment_metadata(&mut cli.ctx, id, metadata)
        .map_err(super::term::rest_error)?;
    Ok(new_orientation == Some(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orientation_transformations() {
        assert_eq!(calculate_transformation(2), (false, 0, Some((false, true))));
        assert_eq!(calculate_transformation(3), (false, 0, Some((true, true))));
        assert_eq!(calculate_transformation(4), (false, 0, Some((true, false))));
        assert_eq!(
            calculate_transformation(5),
            (true, -90, Some((false, true)))
        );
        assert_eq!(calculate_transformation(6), (true, -90, None));
        assert_eq!(calculate_transformation(7), (true, 90, Some((false, true))));
        assert_eq!(calculate_transformation(8), (true, 90, None));
        assert_eq!(calculate_transformation(9), (true, 0, None));
    }
}
