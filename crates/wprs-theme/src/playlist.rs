//! Server-side rendering of `core/playlist` and `core/playlist-track`
//! (`wp-includes/blocks/playlist.php` and `wp-includes/blocks/playlist-track.php`).
use crate::{ThemeContext, ThemeError};
use serde_json::{Map, Value as J};
use wprs_blocks::Block;
use wprs_feeds::content;
use wprs_html::tag_processor::{AttributeValue, Query, TagProcessor};
use wprs_php::{Key, Value};

pub(crate) fn renderers<C: ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    vec![
        crate::blocks::Renderer::new(b"core/playlist", playlist),
        crate::blocks::Renderer::new(b"core/playlist-track", playlist_track),
    ]
}

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn is_php_truthy(bytes: &[u8]) -> bool {
    !bytes.is_empty() && bytes != b"0"
}

fn attr_to_bytes(block: &Block, name: &str) -> Result<Option<Vec<u8>>, ThemeError> {
    match crate::blocks::attribute(block, &[name]) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(Value::Int(n)) => Ok(Some(n.to_string().into_bytes())),
        Some(Value::Bool(b)) => Ok(Some(if *b { b"1".to_vec() } else { Vec::new() })),
        Some(_) => unsupported(format!("non-scalar playlist attribute `{name}`")),
    }
}

fn attr_non_empty(block: &Block, name: &str) -> Result<Option<Vec<u8>>, ThemeError> {
    match crate::blocks::attribute(block, &[name]) {
        Some(v) if v.to_bool() => match v {
            Value::String(s) => Ok(Some(s.clone())),
            Value::Int(n) => Ok(Some(n.to_string().into_bytes())),
            Value::Bool(true) => Ok(Some(b"1".to_vec())),
            _ => unsupported(format!("non-scalar playlist attribute `{name}`")),
        },
        _ => Ok(None),
    }
}

fn strip_tags(bytes: &[u8]) -> Result<Vec<u8>, ThemeError> {
    wprs_formatting::text::strip_all_tags::<()>(&Value::String(bytes.to_vec()), false)
        .map_err(|_| ThemeError::Unsupported("wp_strip_all_tags in playlist".into()))
}

fn to_utf8(bytes: Vec<u8>, what: &str) -> Result<String, ThemeError> {
    String::from_utf8(bytes)
        .map_err(|_| ThemeError::Unsupported(format!("invalid UTF-8 in playlist {what}")))
}

/// render_block_core_playlist (wp-includes/blocks/playlist.php).
pub(crate) fn playlist<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    inner: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    let playlist_id = crate::wp_unique_id(ctx, b"playlist-");
    let playlist_id_str = to_utf8(playlist_id, "id")?;
    let show_play_button_artwork =
        crate::blocks::attribute(block, &["showPlayButtonArtwork"]).is_some_and(Value::to_bool);

    let mut playlist_tracks: Vec<String> = Vec::new();
    let mut tracks_data: Map<String, J> = Map::new();

    for inner_block in &block.inner_blocks {
        if inner_block.name.as_deref() != Some(b"core/playlist-track") {
            continue;
        }
        if !crate::blocks::attribute(inner_block, &["id"]).is_some_and(Value::to_bool) {
            continue;
        }
        let track_id = format!("track-{}", playlist_tracks.len());
        playlist_tracks.push(track_id.clone());

        let title =
            attr_non_empty(inner_block, "title")?.unwrap_or_else(|| b"Unknown title".to_vec());
        let artist = attr_to_bytes(inner_block, "artist")?.unwrap_or_default();
        let album = attr_to_bytes(inner_block, "album")?.unwrap_or_default();
        let image = attr_to_bytes(inner_block, "image")?.unwrap_or_default();
        let image_alt = attr_to_bytes(inner_block, "imageAlt")?.unwrap_or_default();
        let url = attr_to_bytes(inner_block, "src")?.unwrap_or_default();

        let aria_label = if is_php_truthy(&title) && is_php_truthy(&artist) && is_php_truthy(&album)
        {
            [
                title.as_slice(),
                b" by ",
                artist.as_slice(),
                b" from the album ",
                album.as_slice(),
            ]
            .concat()
        } else {
            title.clone()
        };

        let mut track = Map::new();
        track.insert(
            "url".into(),
            J::String(to_utf8(content::esc_url(ctx, &url)?, "track url")?),
        );
        track.insert(
            "title".into(),
            J::String(to_utf8(strip_tags(&title)?, "track title")?),
        );
        track.insert(
            "artist".into(),
            J::String(to_utf8(strip_tags(&artist)?, "track artist")?),
        );
        track.insert(
            "album".into(),
            J::String(to_utf8(strip_tags(&album)?, "track album")?),
        );
        track.insert(
            "image".into(),
            J::String(to_utf8(content::esc_url(ctx, &image)?, "track image")?),
        );
        track.insert(
            "imageAlt".into(),
            J::String(to_utf8(strip_tags(&image_alt)?, "track imageAlt")?),
        );
        track.insert(
            "ariaLabel".into(),
            J::String(to_utf8(strip_tags(&aria_label)?, "track ariaLabel")?),
        );
        tracks_data.insert(track_id, J::Object(track));
    }

    if playlist_tracks.is_empty() {
        return Ok(Vec::new());
    }

    crate::script_modules::enqueue(ctx, "@wordpress/block-library/playlist/view");

    let mut playlist_entry = Map::new();
    playlist_entry.insert("tracks".into(), J::Object(tracks_data));
    let mut playlists = Map::new();
    playlists.insert(playlist_id_str.clone(), J::Object(playlist_entry));
    let mut state = Map::new();
    state.insert("playlists".into(), J::Object(playlists));
    crate::interactivity::state_merge(ctx, "core/playlist", J::Object(state))?;

    let label_play = content::esc_attr(ctx, b"Play")?;
    let label_pause = content::esc_attr(ctx, b"Pause")?;
    let label_seek = content::esc_attr(ctx, b"Seek")?;
    let label_seek_value = content::esc_attr(ctx, b"%1$s of %2$s")?;

    let mut html = b"<div class=\"wp-block-playlist__waveform-player\"".to_vec();
    for (attr, data_attr) in [
        (
            "waveformColor",
            b" data-waveform-player-color=\"".as_slice(),
        ),
        (
            "waveformGradient",
            b" data-waveform-player-gradient=\"".as_slice(),
        ),
        (
            "waveformBackgroundColor",
            b" data-waveform-player-background-color=\"".as_slice(),
        ),
        (
            "waveformBackgroundGradient",
            b" data-waveform-player-background-gradient=\"".as_slice(),
        ),
    ] {
        if let Some(value) = attr_non_empty(block, attr)? {
            html.extend(data_attr);
            html.extend(content::esc_attr(ctx, &value)?);
            html.push(b'"');
        }
    }
    html.extend(b"\n\t\tdata-wp-watch=\"callbacks.initWaveformPlayer\"\n\t\tdata-label-play=\"");
    html.extend(label_play);
    html.extend(b"\"\n\t\tdata-label-pause=\"");
    html.extend(label_pause);
    html.extend(b"\"\n\t\tdata-label-seek=\"");
    html.extend(label_seek);
    html.extend(b"\"\n\t\tdata-label-seek-value=\"");
    html.extend(label_seek_value);
    html.extend(b"\"\n\t></div>");

    let waveform_style = match attr_to_bytes(block, "waveformStyle")? {
        Some(style) => to_utf8(style, "waveformStyle")?,
        None => "bars".to_string(),
    };

    let mut processor = TagProcessor::new(inner.to_vec());
    let figure = Query {
        tag_name: Some(b"figure".to_vec()),
        ..Query::default()
    };
    if processor.next_tag(Some(&figure)) {
        processor.insert_after_current_token(&html);
        processor.set_attribute(
            b"data-wp-interactive",
            AttributeValue::Text(b"core/playlist".to_vec()),
        );
        let mut context = Map::new();
        context.insert("playlistId".into(), J::String(playlist_id_str));
        context.insert("currentId".into(), J::String(playlist_tracks[0].clone()));
        context.insert("isPlaying".into(), J::Bool(false));
        context.insert(
            "tracks".into(),
            J::Array(playlist_tracks.iter().cloned().map(J::String).collect()),
        );
        context.insert("waveformStyle".into(), J::String(waveform_style));
        context.insert(
            "showPlayButtonArtwork".into(),
            J::Bool(show_play_button_artwork),
        );
        context.insert("labelPauseTrack".into(), J::String("Pause".into()));
        context.insert("labelSelectTrack".into(), J::String("Play".into()));
        let encoded = wprs_php::functions::json_encode_decoded(&J::Object(context))
            .ok_or_else(|| ThemeError::Unsupported("playlist context JSON".into()))?;
        processor.set_attribute(
            b"data-wp-context",
            AttributeValue::Text(encoded.into_bytes()),
        );
    }

    let button = Query {
        class_name: Some(b"wp-block-playlist-track__button".to_vec()),
        ..Query::default()
    };
    let mut track_index = 0usize;
    while processor.next_tag(Some(&button)) {
        let Some(track_id) = playlist_tracks.get(track_index) else {
            break;
        };
        let mut track_context = Map::new();
        track_context.insert("trackId".into(), J::String(track_id.clone()));
        let encoded = wprs_php::functions::json_encode_decoded(&J::Object(track_context))
            .ok_or_else(|| ThemeError::Unsupported("playlist track context JSON".into()))?;
        processor.set_attribute(
            b"data-wp-context",
            AttributeValue::Text(encoded.into_bytes()),
        );
        track_index += 1;
    }

    Ok(processor.get_updated_html())
}

/// render_block_core_playlist_track (wp-includes/blocks/playlist-track.php).
pub(crate) fn playlist_track<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    _inner: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    if !crate::blocks::attribute(block, &["id"]).is_some_and(Value::to_bool) {
        return Ok(Vec::new());
    }

    let wrapper_attributes = crate::blocks::wrapper(ctx, block, b"")?;
    let show_images = match ctx
        .render_state()
        .context
        .get(&Key::from_bytes(b"showImages".to_vec()))
    {
        None | Some(Value::Null) => true,
        Some(v) => v.to_bool(),
    };

    let artist = attr_to_bytes(block, "artist")?.unwrap_or_default();
    let image = attr_to_bytes(block, "image")?.unwrap_or_default();
    let alt = attr_to_bytes(block, "imageAlt")?.unwrap_or_default();
    let length = attr_to_bytes(block, "length")?.unwrap_or_default();
    let title = attr_non_empty(block, "title")?.unwrap_or_else(|| b"Unknown title".to_vec());

    let mut html = Vec::new();
    html.extend(b"<li ");
    html.extend(wrapper_attributes);
    html.extend(
        b"><button data-wp-on--click=\"actions.changeTrack\" data-wp-bind--aria-current=\"state.isCurrentTrack\" class=\"wp-block-playlist-track__button\">",
    );

    if show_images && is_php_truthy(&image) {
        html.extend(b"<img class=\"wp-block-playlist-track__image\" src=\"");
        html.extend(content::esc_url(ctx, &image)?);
        html.extend(b"\" alt=\"");
        html.extend(content::esc_attr(ctx, &alt)?);
        html.extend(b"\" />");
    }

    html.extend(b"<span class=\"wp-block-playlist-track__content\">");
    if is_php_truthy(&title) {
        html.extend(b"<span class=\"wp-block-playlist-track__title\">");
        html.extend(crate::comments::esc_html(ctx, &title)?);
        html.extend(b"</span>");
    }
    if is_php_truthy(&artist) {
        html.extend(b"<span class=\"wp-block-playlist-track__artist\">");
        html.extend(crate::comments::esc_html(ctx, &artist)?);
        html.extend(b"</span>");
    }
    html.extend(b"</span>");

    if is_php_truthy(&length) {
        html.extend(
            b"<span class=\"wp-block-playlist-track__length\"><span class=\"screen-reader-text\">",
        );
        html.extend(crate::comments::esc_html(ctx, b"Duration:")?);
        html.extend(b" </span>");
        html.extend(crate::comments::esc_html(ctx, &length)?);
        html.extend(b"</span>");
    }

    html.extend(
        b"<span class=\"screen-reader-text\" data-wp-text=\"state.trackButtonActionLabel\">",
    );
    html.extend(crate::comments::esc_html(ctx, b"Play")?);
    html.extend(b"</span></button></li>");

    Ok(html)
}
