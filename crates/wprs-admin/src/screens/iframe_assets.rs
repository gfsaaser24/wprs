//! _wp_get_iframed_editor_assets() (wp-includes/block-editor.php): the
//! styles and scripts the block editor's content iframe loads.
use super::page::{Admin, lossy};
use super::{Result, require_unhooked, text};
use crate::Ctx;
use std::sync::Arc;
use wprs_cache::{SharedGroup, SqlDepMask};
use wprs_hooks::HookContext as _;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext as _;

/// enqueue_block_styles_assets(): register_block_style() inline styles go
/// to wp-block-library (block assets are not loaded on demand in the
/// admin). The style objects are shared with the page's registry, so the
/// page's wp-block-library item receives them too.
/// do_action( $hook ) for the loaded classic theme's callbacks (core's own
/// callbacks are ported by the caller), with the wp_register_*() and
/// wp_enqueue_*() calls they made applied to the given registries.
pub(crate) fn theme_asset_action(
    ctx: &mut Ctx,
    hook: &str,
    scripts: &mut wprs_scripts::Dependencies,
    styles: &mut wprs_scripts::Dependencies,
) -> Result<()> {
    if wprs_theme::classic::loaded(ctx).is_none() {
        require_unhooked(ctx, hook)?;
        // wp_enqueue_block_style() also hooks its callback to
        // enqueue_block_assets: the theme's block stylesheets are
        // registered and enqueued in the editor whatever blocks it holds.
        if hook == "enqueue_block_assets"
            && let (_, Some(theme)) =
                wprs_theme::bundled::current(ctx).map_err(|e| e.to_string())?
        {
            for (_, sheet) in theme.block_stylesheets {
                let uri =
                    wprs_theme::patterns::template_directory_uri(ctx).map_err(|e| e.to_string())?;
                let src = format!("{uri}/{}", sheet.path);
                styles.add(wprs_scripts::Dependency::new(
                    sheet.handle,
                    Some(&src),
                    &[],
                    wprs_scripts::Ver::Text(sheet.ver.into()),
                    false,
                ));
                styles.enqueue(sheet.handle).map_err(|e| e.to_string())?;
            }
        }
        return Ok(());
    }
    wprs_hooks::do_action(ctx, hook, &[]);
    wprs_theme::classic::take_hook_error(ctx).map_err(|e| e.to_string())?;
    let taken = wprs_theme::classic::head::take_assets(ctx);
    for script in taken.scripts {
        if script.strategy.is_some() {
            return super::unsupported("theme scripts with a loading strategy in the admin");
        }
        let src = script.src.as_deref().map(lossy);
        let deps: Vec<&str> = script.deps.iter().map(String::as_str).collect();
        let ver = match script.ver {
            None => wprs_scripts::Ver::Null,
            Some(ver) => wprs_scripts::Ver::Text(ver),
        };
        scripts.add(wprs_scripts::Dependency::new(
            &script.handle,
            src.as_deref(),
            &deps,
            ver,
            script.in_footer,
        ));
    }
    for handle in taken.script_queue {
        scripts.enqueue(&handle).map_err(|e| e.to_string())?;
    }
    for style in taken.styles {
        let src = style.src.as_deref().map(lossy);
        let deps: Vec<&str> = style.deps.iter().map(String::as_str).collect();
        let mut dependency = wprs_scripts::Dependency::new(
            &style.handle,
            src.as_deref(),
            &deps,
            wprs_scripts::Ver::Text(style.ver),
            false,
        );
        dependency.media = style.media;
        styles.add(dependency);
        for css in style.after {
            styles.add_inline_style(&style.handle, &css);
        }
    }
    for handle in taken.style_queue {
        styles.enqueue(&handle).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The enqueue_block_assets callbacks in priority order:
/// wp_enqueue_classic_theme_styles and wp_enqueue_registered_block_scripts_and_styles
/// (10, core), the theme's (10, registered later), enqueue_block_styles_assets (30).
pub(crate) fn enqueue_block_assets(
    ctx: &mut Ctx,
    scripts: &mut wprs_scripts::Dependencies,
    styles: &mut wprs_scripts::Dependencies,
) -> Result<()> {
    // wp_enqueue_classic_theme_styles(): themes without theme.json.
    if wprs_theme::classic::loaded(ctx).is_some() {
        styles.add(wprs_scripts::Dependency::new(
            "classic-theme-styles",
            Some("/wp-includes/css/classic-themes.min.css"),
            &[],
            wprs_scripts::Ver::Default,
            false,
        ));
        styles
            .enqueue("classic-theme-styles")
            .map_err(|e| e.to_string())?;
    }
    // wp_enqueue_registered_block_scripts_and_styles enqueues each block
    // type's style handles (wp-block-library for core blocks in the admin;
    // the legacy comments block's own handles are unregistered there) and
    // no script handles.
    styles
        .enqueue("wp-block-library")
        .map_err(|e| e.to_string())?;
    theme_asset_action(ctx, "enqueue_block_assets", scripts, styles)?;
    enqueue_block_styles_assets(ctx, styles)
}

pub(crate) fn enqueue_block_styles_assets(
    ctx: &mut Ctx,
    styles: &mut wprs_scripts::Dependencies,
) -> Result<()> {
    // The classic themes' register_block_style() calls carry no inline CSS.
    if let (_, Some(theme)) = wprs_theme::bundled::current(ctx).map_err(|e| e.to_string())? {
        for (_, css) in theme.block_styles {
            styles.add_inline_style("wp-block-library", css);
        }
    }
    Ok(())
}

pub(crate) fn iframed_editor_assets(ctx: &mut Ctx, admin: &mut Admin) -> Result<Value> {
    for hook in [
        "wp_print_styles",
        "wp_print_scripts",
        "wp_print_footer_scripts",
        "style_loader_tag",
        "script_loader_tag",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let classic = wprs_theme::classic::loaded(ctx).is_some();
    let settings = wprs_scripts::script_concat_settings(ctx, true).map_err(|e| e.to_string())?;
    let mask = SqlDepMask::single(SharedGroup::Options)
        .with(SharedGroup::Posts)
        .with(SharedGroup::Terms)
        .with(SharedGroup::ObjectTerms);
    let cacheable = !classic
        && ctx.cache.shared_active()
        && !ctx.connection.is_dirty_session()
        && admin.styles.text_direction == "ltr"
        && [
            "enqueue_block_assets",
            "style_loader_src",
            "script_loader_src",
            "print_styles_array",
            "print_scripts_array",
            "print_admin_styles",
            "print_head_scripts",
            "print_footer_scripts",
            "wp_script_attributes",
            "wp_inline_script_attributes",
            "attribute_escape",
            "wp_theme_json_data_default",
            "wp_theme_json_data_blocks",
            "wp_theme_json_data_theme",
            "wp_theme_json_data_user",
            "wp_print_font_faces",
            "theme_file_uri",
            "stylesheet_directory_uri",
            "template_directory_uri",
        ]
        .iter()
        .all(|h| !ctx.hooks().has(h, None, None).to_bool());
    let cache_key = if cacheable {
        let prefix = ctx.table_prefix();
        let host = String::from_utf8_lossy(&ctx.request_host);
        let key = format!(
            "iframed_editor_assets:{prefix}:{host}:{}:{}:{}",
            usize::from(settings.concatenate_scripts),
            usize::from(settings.compress_scripts),
            usize::from(settings.compress_css),
        );
        if let Some(hit) = ctx.cache.get_dep_derived::<Value>(&key, mask) {
            // Preserve the side-effect on admin.styles that iframed_editor_assets applies.
            enqueue_block_styles_assets(ctx, &mut admin.styles)?;
            return Ok((*hit).clone());
        }
        Some(key)
    } else {
        None
    };
    let stamp = cache_key.as_ref().and_then(|_| ctx.cache.dep_stamp(mask));
    // New WP_Styles/WP_Scripts sharing the registered items.
    let mut styles = admin.styles.clone();
    styles.queue.clear();
    // wp_theme_has_theme_json(): classic themes keep the reset styles.
    styles.done = if classic {
        Vec::new()
    } else {
        vec!["wp-reset-editor-styles".into()]
    };
    let mut scripts = admin.scripts.clone();
    scripts.queue.clear();
    scripts.done.clear();
    scripts.enqueue("wp-polyfill").map_err(|e| e.to_string())?;
    styles
        .enqueue("wp-edit-blocks")
        .map_err(|e| e.to_string())?;
    if wprs_theme::theme_info::current_theme_supports(ctx, "wp-block-styles")
        .map_err(|e| e.to_string())?
    {
        styles
            .enqueue("wp-block-library-theme")
            .map_err(|e| e.to_string())?;
    }
    // enqueue_block_assets with block editor scripts disabled.
    enqueue_block_assets(ctx, &mut scripts, &mut styles)?;
    // enqueue_block_styles_assets() adds to the style objects the page's
    // registry shares.
    enqueue_block_styles_assets(ctx, &mut admin.styles)?;
    // Each block type's editor_style_handles: wp-edit-blocks in the admin.
    let plain = wprs_scripts::ConcatSettings {
        concatenate_scripts: false,
        ..settings
    };
    let mut out = Vec::with_capacity(16 * 1024);
    wprs_scripts::print_admin_styles(ctx, &mut styles, &plain, &mut out)
        .map_err(|e| e.to_string())?;
    out.extend(super::page::admin_font_faces_cached(ctx)?);
    let styles_html = out;
    let mut out = Vec::with_capacity(4096);
    wprs_scripts::wp_print_head_scripts(ctx, &mut scripts, &settings, &mut out)
        .map_err(|e| e.to_string())?;
    wprs_scripts::wp_print_footer_scripts(ctx, &mut scripts, &mut styles, &settings, &mut out)
        .map_err(|e| e.to_string())?;
    let mut array = PhpArray::new();
    array.insert(Key::from_bytes(b"styles".to_vec()), text(&styles_html));
    array.insert(Key::from_bytes(b"scripts".to_vec()), text(&out));
    let _ = lossy;
    let value = Value::Array(array);
    if let (Some(key), Some(expected)) = (cache_key, stamp)
        && !ctx.connection.is_dirty_session()
    {
        ctx.cache
            .set_dep_derived(key, Arc::new(value.clone()), expected);
    }
    Ok(value)
}
