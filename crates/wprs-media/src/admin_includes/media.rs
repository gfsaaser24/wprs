//! wp-admin/includes/media.php::wp_read_audio_metadata over getID3 1.9
//! (wp-includes/ID3) for the one shape this port reads: a constant-bitrate
//! MPEG-1 Layer III stream whose frames all carry the same header, have no
//! padding or CRC, and tile the rest of the file, after an optional ID3v2
//! tag of common text frames (id3v2()), or one led by a Xing/Info header
//! (with or without a LAME tag, lame_tag()) whose frames may differ in
//! bitrate. A trailing plain-ASCII ID3v1 tag is read after CBR and Xing/Info
//! streams (id3v1()); Fraunhofer VBRI headers read like Xing ones
//! (vbri_header()). Anything else (other ID3v2 frames, APE/Lyrics tags,
//! LAME tags older than 3.90, free format, other layers or versions,
//! variable frames) refuses; so does the minimal MP4 shape
//! read_video_metadata() reads.
use crate::MediaError;

/// One value of the audio metadata array.
#[derive(Clone, Debug, PartialEq)]
pub enum AudioValue {
    Int(i64),
    Float(f64),
    Bool(bool),
    Text(String),
    /// A nested array, such as the `audio` entry of video metadata.
    Array(Vec<(&'static str, AudioValue)>),
}

/// wp-includes/media.php::wp_get_attachment_id3_keys( $attachment, $context )
/// without the `wp_get_attachment_id3_keys` filter.
pub fn attachment_id3_keys(context: &str) -> Vec<(&'static str, &'static str)> {
    let mut fields = vec![("artist", "Artist"), ("album", "Album")];
    if context == "display" {
        fields.push(("genre", "Genre"));
        fields.push(("year", "Year"));
        fields.push(("length_formatted", "Length"));
    } else if context == "js" {
        fields.push(("bitrate", "Bitrate"));
        fields.push(("bitrate_mode", "Bitrate Mode"));
    }
    fields
}

fn unsupported<T>(what: &str) -> Result<T, MediaError> {
    Err(MediaError::Unsupported(format!(
        "getID3 analysis of {what}"
    )))
}

/// MPEG-1 Layer III bitrates (kbps) by index; 0 is free format.
const BITRATES: [i64; 15] = [
    0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
];
/// MPEG-1 sample rates by index.
const SAMPLE_RATES: [i64; 3] = [44100, 48000, 32000];

/// The decoded header of the stream's frames.
struct Frame {
    bitrate: i64,
    sample_rate: i64,
    channels: i64,
    channelmode: &'static str,
    length: usize,
}

/// Whether `data` starts like the frames read_audio_metadata accepts, for
/// fileinfo's "MPEG ADTS, layer III, v1" (audio/mpeg).
pub fn is_mpeg1_layer3(data: &[u8]) -> bool {
    data.len() >= 4 && data[0] == 0xff && data[1] == 0xfb
}

/// Whether `data` starts with a RIFF WAVE header, for fileinfo's
/// "RIFF (little-endian) data, WAVE audio" (audio/x-wav).
pub fn is_riff_wav(data: &[u8]) -> bool {
    data.len() >= 12 && data.starts_with(b"RIFF") && &data[8..12] == b"WAVE"
}

/// wp_read_audio_metadata( $file ) over getID3's RIFF module for a PCM WAV
/// containing only `fmt ` and `data` chunks (no LIST/INFO/id3/fact/bext
/// chunks and no trailing ID3v1/APE/Lyrics3 tags), in getID3's key order.
pub fn read_wav_metadata(data: &[u8]) -> Result<Vec<(&'static str, AudioValue)>, MediaError> {
    if !is_riff_wav(data) {
        return unsupported("non-RIFF WAVE audio");
    }
    // getID3 probes up to 170 bytes before EOF for trailing tags and throws
    // an fseek exception on shorter files.
    if data.len() < 170 {
        return unsupported("WAV files shorter than 170 bytes");
    }
    let len = data.len();
    if &data[len - 128..len - 125] == b"TAG"
        || &data[len - 32..len - 24] == b"APETAGEX"
        || &data[len - 160..len - 152] == b"APETAGEX"
        || matches!(&data[len - 9..], b"LYRICSEND" | b"LYRICS200")
        || matches!(&data[len - 137..len - 128], b"LYRICSEND" | b"LYRICS200")
    {
        return unsupported("WAV files with trailing ID3v1, APE or Lyrics3 tags");
    }
    let riff_size = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
    if 8usize.checked_add(riff_size) != Some(len) {
        return unsupported("WAV files with mismatched RIFF size");
    }
    let mut fmt: Option<&[u8]> = None;
    let mut data_size: Option<usize> = None;
    let mut at = 12usize;
    while at < len {
        if at + 8 > len {
            return unsupported("truncated WAV chunks");
        }
        let chunk_id = &data[at..at + 4];
        let chunk_size =
            u32::from_le_bytes([data[at + 4], data[at + 5], data[at + 6], data[at + 7]]) as usize;
        let payload_start = at + 8;
        let Some(payload_end) = payload_start.checked_add(chunk_size) else {
            return unsupported("overflowing WAV chunk size");
        };
        let padded_end = payload_end + (chunk_size & 1);
        if padded_end > len {
            return unsupported("truncated WAV chunk payload");
        }
        match chunk_id {
            b"fmt " => {
                if fmt.is_some() {
                    return unsupported("multiple WAV fmt chunks");
                }
                fmt = Some(&data[payload_start..payload_end]);
            }
            b"data" => {
                if data_size.is_some() {
                    return unsupported("multiple WAV data chunks");
                }
                data_size = Some(chunk_size);
            }
            _ => return unsupported("WAV files with chunks other than fmt and data"),
        }
        at = padded_end;
    }
    let Some(fmt) = fmt else {
        return unsupported("WAV files without a fmt chunk");
    };
    let Some(data_size) = data_size else {
        return unsupported("WAV files without a data chunk");
    };
    if fmt.len() != 16 && !(fmt.len() == 18 && u16::from_le_bytes([fmt[16], fmt[17]]) == 0) {
        return unsupported("extended WAV fmt chunks");
    }
    let w_format_tag = u16::from_le_bytes([fmt[0], fmt[1]]);
    if w_format_tag != 1 {
        return unsupported("non-PCM WAV formats");
    }
    let channels = i64::from(u16::from_le_bytes([fmt[2], fmt[3]]));
    let sample_rate = i64::from(u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]));
    let avg_bytes_per_sec = i64::from(u32::from_le_bytes([fmt[8], fmt[9], fmt[10], fmt[11]]));
    let bits_per_sample = i64::from(u16::from_le_bytes([fmt[14], fmt[15]]));
    let bitrate = avg_bytes_per_sec
        .checked_mul(8)
        .filter(|&b| b > 0)
        .ok_or_else(|| MediaError::Unsupported("getID3 analysis of zero-bitrate WAV".into()))?;
    if channels <= 0 || sample_rate <= 0 {
        return unsupported("invalid WAV channel count or sample rate");
    }
    let playtime_seconds = (data_size as f64) * 8.0 / (bitrate as f64);
    let mut out = vec![
        ("dataformat", AudioValue::Text("wav".into())),
        ("bitrate_mode", AudioValue::Text("cbr".into())),
        ("wformattag", AudioValue::Int(i64::from(w_format_tag))),
        (
            "codec",
            AudioValue::Text("Pulse Code Modulation (PCM)".into()),
        ),
        ("channels", AudioValue::Int(channels)),
        ("sample_rate", AudioValue::Int(sample_rate)),
        ("bitrate", AudioValue::Int(bitrate)),
        ("bits_per_sample", AudioValue::Int(bits_per_sample)),
        ("lossless", AudioValue::Bool(true)),
    ];
    match channels {
        1 => out.push(("channelmode", AudioValue::Text("mono".into()))),
        2 => out.push(("channelmode", AudioValue::Text("stereo".into()))),
        _ => {}
    }
    let bits = if bits_per_sample > 0 {
        bits_per_sample
    } else {
        16
    };
    if let Some(denom) = channels
        .checked_mul(sample_rate)
        .and_then(|v| v.checked_mul(bits))
        .filter(|&d| d > 0)
    {
        let ratio = if bitrate % denom == 0 {
            AudioValue::Int(bitrate / denom)
        } else {
            AudioValue::Float(bitrate as f64 / denom as f64)
        };
        out.push(("compression_ratio", ratio));
    }
    out.push(("fileformat", AudioValue::Text("wav".into())));
    out.push(("filesize", AudioValue::Int(len as i64)));
    out.push(("mime_type", AudioValue::Text("audio/wav".into())));
    if playtime_seconds != 0.0 {
        out.push(("length", AudioValue::Int(playtime_seconds.round() as i64)));
        let formatted = playtime_string(playtime_seconds);
        if !formatted.is_empty() {
            out.push(("length_formatted", AudioValue::Text(formatted)));
        }
    }
    Ok(out)
}

fn frame(header: &[u8]) -> Result<Frame, MediaError> {
    if !is_mpeg1_layer3(header) {
        return unsupported("streams other than MPEG-1 Layer III without CRC");
    }
    let bitrate_index = usize::from(header[2] >> 4);
    let rate_index = usize::from((header[2] >> 2) & 0x03);
    let padding = (header[2] >> 1) & 0x01;
    if bitrate_index == 0 || bitrate_index == 15 || rate_index == 3 {
        return unsupported("free-format or invalid MPEG headers");
    }
    if padding != 0 {
        return unsupported("padded MPEG frames");
    }
    let (channels, channelmode) = match header[3] >> 6 {
        0 => (2, "stereo"),
        1 => (2, "joint stereo"),
        2 => (2, "dual channel"),
        _ => (1, "mono"),
    };
    let bitrate = BITRATES[bitrate_index] * 1000;
    let sample_rate = SAMPLE_RATES[rate_index];
    // Layer III: 144 * bitrate / sample_rate (+ padding).
    let length = (144 * bitrate / sample_rate) as usize;
    Ok(Frame {
        bitrate,
        sample_rate,
        channels,
        channelmode,
        length,
    })
}

/// getid3_lib::PlaytimeString.
fn playtime_string(seconds: f64) -> String {
    let sign = if seconds < 0.0 { "-" } else { "" };
    let seconds = seconds.abs().round();
    let h = (seconds / 3600.0).floor() as i64;
    let m = ((seconds - 3600.0 * h as f64) / 60.0).floor() as i64;
    let s = (seconds - 3600.0 * h as f64 - 60.0 * m as f64).round() as i64;
    if h != 0 {
        format!("{sign}{h}:{m:02}:{s:02}")
    } else {
        format!("{sign}{m}:{s:02}")
    }
}

/// wp_read_audio_metadata( $file ) without the `wp_read_audio_metadata`
/// filter (callers refuse when it is hooked), in getID3's key order.
/// The text frames this port reads from an ID3v2 tag, with getID3's
/// comment names.
const TEXT_FRAMES: &[(&[u8; 4], &str)] = &[
    (b"TALB", "album"),
    (b"TBPM", "bpm"),
    (b"TCMP", "part_of_a_compilation"),
    (b"TCOM", "composer"),
    (b"TCON", "genre"),
    (b"TCOP", "copyright_message"),
    (b"TDAT", "date"),
    (b"TDEN", "encoding_time"),
    (b"TDLY", "playlist_delay"),
    (b"TDOR", "original_release_time"),
    (b"TDRC", "recording_time"),
    (b"TDRL", "release_time"),
    (b"TDTG", "tagging_time"),
    (b"TENC", "encoded_by"),
    (b"TEXT", "lyricist"),
    (b"TFLT", "file_type"),
    (b"TIME", "time"),
    (b"TIPL", "involved_people_list"),
    (b"TIT1", "content_group_description"),
    (b"TIT2", "title"),
    (b"TIT3", "subtitle"),
    (b"TKEY", "initial_key"),
    (b"TLAN", "language"),
    (b"TLEN", "length"),
    (b"TMCL", "musician_credits_list"),
    (b"TMED", "media_type"),
    (b"TMOO", "mood"),
    (b"TOAL", "original_album"),
    (b"TOFN", "original_filename"),
    (b"TOLY", "original_lyricist"),
    (b"TOPE", "original_artist"),
    (b"TORY", "original_year"),
    (b"TOWN", "file_owner"),
    (b"TPE1", "artist"),
    (b"TPE2", "band"),
    (b"TPE3", "conductor"),
    (b"TPE4", "remixer"),
    (b"TPOS", "part_of_a_set"),
    (b"TPRO", "produced_notice"),
    (b"TPUB", "publisher"),
    (b"TRCK", "track_number"),
    (b"TRDA", "recording_dates"),
    (b"TRSN", "internet_radio_station_name"),
    (b"TRSO", "internet_radio_station_owner"),
    (b"TSIZ", "size"),
    (b"TSO2", "album_artist_sort_order"),
    (b"TSOA", "album_sort_order"),
    (b"TSOC", "composer_sort_order"),
    (b"TSOP", "performer_sort_order"),
    (b"TSOT", "title_sort_order"),
    (b"TSRC", "isrc"),
    (b"TSSE", "encoder_settings"),
    (b"TSST", "set_subtitle"),
    (b"TYER", "year"),
    (b"TFEA", "featured_artist"),
    (b"TSTU", "recording_studio"),
];

/// Whether an RVA2, EQU2, RVAD, EQUA or RVRB frame is one getID3 parses
/// without a warning or PHP error (or one it ignores in this tag version).
fn volume_frame_ok(version: u8, id: &[u8], frame: &[u8]) -> bool {
    match (id, version) {
        (b"RVA2" | b"EQU2", 4) | (b"RVAD" | b"EQUA", 3) | (b"RVRB", _) => {}
        _ => return !frame.is_empty(),
    }
    // Bytes of one value of `bits` bits, when getID3 reads sensible widths.
    let width = |bits: u8| Some(usize::from(bits).div_ceil(8)).filter(|n| (1..=8).contains(n));
    match id {
        b"RVA2" => {
            // Identification text, NUL, then 5 byte channels (type, 16-bit
            // adjustment, 1-4 peak bits, one peak byte).
            let Some(nul) = frame.iter().position(|b| *b == 0) else {
                return false;
            };
            let rest = &frame[nul + 1..];
            rest.len().is_multiple_of(5) && rest.chunks(5).all(|c| (1..=4).contains(&c[3]))
        }
        b"EQU2" => {
            // Interpolation method, identification text, NUL and no points.
            frame.len() >= 2 && frame[1..].iter().position(|b| *b == 0) == Some(frame.len() - 2)
        }
        b"RVAD" => {
            let Some(bytes) = frame.get(1).copied().and_then(width) else {
                return false;
            };
            // Right/left volume change and peak, then optionally the rear
            // pair, centre and bass (each a change and a peak).
            let tail = frame.len() - 2;
            frame.len() >= 2 && [4, 8, 10, 12].iter().any(|n| tail == n * bytes)
        }
        b"EQUA" => {
            let Some(bytes) = frame.first().copied().and_then(width) else {
                return false;
            };
            (frame.len() - 1).is_multiple_of(2 + bytes)
        }
        // RVRB.
        _ => frame.len() >= 12,
    }
}

/// Whether a GEOB, SYLT or CHAP frame is one getID3 parses without a PHP
/// error or a text conversion (the frames add no comment either way).
fn object_frame_ok(version: u8, id: &[u8], frame: &[u8]) -> bool {
    let Some(&encoding) = frame.first() else {
        return false;
    };
    match id {
        b"CHAP" => {
            // Element ID, then four 4-byte times and offsets. Embedded
            // sub-frames (text conversions) refuse.
            let element = frame.iter().position(|b| *b == 0).unwrap_or(frame.len());
            element + 1 + 16 >= frame.len()
        }
        b"SYLT" => encoding <= if version == 4 { 3 } else { 1 },
        _ => {
            // GEOB: MIME type, file name and description, each ended by the
            // encoding's terminator. A missing terminator makes getID3
            // increment a boolean (a PHP deprecation), so it refuses.
            if encoding > if version == 4 { 3 } else { 1 } {
                return false;
            }
            let width = if matches!(encoding, 1 | 2) { 2 } else { 1 };
            let find = |from: usize| -> Option<usize> {
                let rest = frame.get(from..)?;
                (0..rest.len())
                    .find(|i| {
                        rest[*i..].len() >= width && rest[*i..*i + width].iter().all(|b| *b == 0)
                    })
                    .map(|i| from + i)
            };
            let Some(mime) = frame.get(1..).and_then(|r| r.iter().position(|b| *b == 0)) else {
                return false;
            };
            let Some(mut end) = find(mime + 2) else {
                return false;
            };
            // strpos() is fooled by the second byte of a Unicode character.
            if frame.get(end + width) == Some(&0) {
                end += 1;
            }
            find(end + width).is_some()
        }
    }
}

/// Whether an AENC, OWNE, COMR, SIGN or ASPI frame holds every fixed field
/// getID3 reads (so that it reads nothing past the end of the frame).
fn registration_frame_ok(version: u8, id: &[u8], frame: &[u8]) -> bool {
    // The offset past the next NUL at or after `from`.
    let after_nul = |from: usize| -> Option<usize> {
        frame
            .get(from..)?
            .iter()
            .position(|b| *b == 0)
            .map(|n| from + n + 1)
    };
    let max_encoding = if version == 4 { 3 } else { 1 };
    match id {
        b"AENC" => after_nul(0).is_some_and(|at| at + 4 <= frame.len()),
        b"SIGN" => !frame.is_empty(),
        b"ASPI" => {
            let (Some(&bits), Some(points)) = (frame.get(10), frame.get(8..10)) else {
                return false;
            };
            let points = usize::from(u16::from_be_bytes([points[0], points[1]]));
            let bytes = usize::from(bits).div_ceil(8);
            (1..=8).contains(&bytes) && 11 + points * bytes <= frame.len()
        }
        b"OWNE" => {
            let Some(&encoding) = frame.first() else {
                return false;
            };
            encoding <= max_encoding && after_nul(1).is_some_and(|at| at + 8 <= frame.len())
        }
        _ => {
            // COMR: price, 8 byte date, contact URL, received-as byte, seller,
            // description and picture MIME type, each NUL-terminated (single
            // byte encodings only).
            let Some(&encoding) = frame.first() else {
                return false;
            };
            if !matches!(encoding, 0 | 3) || encoding > max_encoding {
                return false;
            }
            let Some(at) = after_nul(1).map(|at| at + 8) else {
                return false;
            };
            let Some(at) = after_nul(at).map(|at| at + 1) else {
                return false;
            };
            after_nul(at)
                .and_then(after_nul)
                .and_then(after_nul)
                .is_some()
        }
    }
}

/// getID3's module.tag.id3v2 for an ID3v2.3/2.4 tag without flags or an
/// extended header and with only the text frames above (any of the four
/// text encodings, see text_values()): the tag length and the first value
/// of each $info['id3v2']['comments'] list in frame order, TCON through
/// ParseID3v2GenreString, a TRCK "n/total" split into track_number and a
/// trailing totaltracks. Anything else refuses.
/// ID3v2 comments: (getID3 name, first value).
pub type Tags = Vec<(&'static str, String)>;

fn id3v2(data: &[u8]) -> Result<(usize, Tags), MediaError> {
    id3v2_with_cover(data).map(|(offset, comments, _)| (offset, comments))
}

/// The first attached picture of an ID3v2 tag (`$info['id3v2']['APIC']`,
/// reset()) with a displayable GIF, JPEG or PNG: wp_read_audio_metadata()'s
/// `$metadata['image']`.
pub struct Cover {
    pub mime: &'static str,
    pub width: i64,
    pub height: i64,
    pub data: Vec<u8>,
}

/// getID3's APIC frame (ID3v2.3/2.4): `Ok(None)` for a frame with no picture
/// data, which sets no image. Pictures the port cannot describe like getID3
/// (no description terminator, no data, an unknown image type) refuse.
fn apic_frame(version: u8, frame: &[u8]) -> Result<Option<Cover>, MediaError> {
    let Some(&encoding) = frame.first() else {
        return unsupported("empty ID3v2 APIC frames");
    };
    if (version == 3 && encoding > 1) || encoding > 3 {
        return unsupported("ID3v2 APIC frames with invalid text encodings");
    }
    let terminator: &[u8] = if matches!(encoding, 1 | 2) {
        b"\0\0"
    } else {
        b"\0"
    };
    let find = |from: usize, needle: &[u8]| {
        frame
            .get(from..)
            .and_then(|rest| rest.windows(needle.len()).position(|w| w == needle))
            .map(|p| p + from)
    };
    let Some(mime_end) = find(1, b"\0") else {
        return unsupported("ID3v2 APIC frames without a MIME type terminator");
    };
    // The picture type byte, then the description.
    let offset = mime_end + 2;
    if offset >= frame.len() {
        return unsupported("ID3v2 APIC frames without picture data");
    }
    let Some(mut end) = find(offset, terminator) else {
        return unsupported("ID3v2 APIC frames without a description terminator");
    };
    if frame.get(end + terminator.len()) == Some(&0) {
        // strpos() fooled by the second byte of a Unicode character.
        end += 1;
    }
    let picture = frame.get(end + terminator.len()..).unwrap_or_default();
    if picture.is_empty() {
        return Ok(None);
    }
    let Some(size) = crate::image::getimagesize(picture)? else {
        return unsupported("ID3v2 APIC pictures that are not GIF, JPEG or PNG");
    };
    if !(1..=3).contains(&size.image_type) || size.width == 0 || size.height == 0 {
        return unsupported("ID3v2 APIC pictures that are not GIF, JPEG or PNG");
    }
    Ok(Some(Cover {
        mime: size.mime,
        width: size.width,
        height: size.height,
        data: picture.to_vec(),
    }))
}

/// The embedded picture wp_read_audio_metadata() attaches as the cover of an
/// MP3 (the same files read_audio_metadata() accepts). Files under 170 bytes
/// keep only their size, so they have none.
pub fn audio_cover(data: &[u8]) -> Result<Option<Cover>, MediaError> {
    if data.len() < 170 {
        return Ok(None);
    }
    Ok(id3v2_with_cover(data)?.2)
}

fn id3v2_with_cover(data: &[u8]) -> Result<(usize, Tags, Option<Cover>), MediaError> {
    if !data.starts_with(b"ID3") {
        return Ok((0, Vec::new(), None));
    }
    let header = data.get(..10).unwrap_or_default();
    if header.len() < 10 || !matches!(header[3], 3 | 4) || header[4] != 0 || header[5] != 0 {
        return unsupported("ID3v2 tags other than flagless 2.3 and 2.4");
    }
    if header[6..10].iter().any(|b| b & 0x80 != 0) {
        return unsupported("invalid ID3v2 sizes");
    }
    let size = header[6..10]
        .iter()
        .fold(0usize, |acc, b| (acc << 7) | usize::from(*b));
    let Some(body) = data.get(10..10 + size) else {
        return unsupported("truncated ID3v2 tags");
    };
    let version = header[3];
    let mut comments: Tags = Vec::new();
    let mut total = None;
    let mut genres: Vec<String> = Vec::new();
    let mut cover = None;
    let mut first_picture = true;
    let mut at = 0;
    while at + 10 <= body.len() {
        let id = &body[at..at + 4];
        if id == [0, 0, 0, 0] {
            // Padding.
            if body[at..].iter().any(|b| *b != 0) {
                return unsupported("data after ID3v2 padding");
            }
            break;
        }
        let raw = [body[at + 4], body[at + 5], body[at + 6], body[at + 7]];
        let length = if version == 4 {
            if raw.iter().any(|b| b & 0x80 != 0) {
                return unsupported("invalid ID3v2.4 frame sizes");
            }
            raw.iter()
                .fold(0usize, |acc, b| (acc << 7) | usize::from(*b))
        } else {
            u32::from_be_bytes(raw) as usize
        };
        if body[at + 8] != 0 || body[at + 9] != 0 {
            return unsupported("ID3v2 frame flags");
        }
        let Some(frame) = body.get(at + 10..at + 10 + length) else {
            return unsupported("truncated ID3v2 frames");
        };
        if id == b"COMM" {
            if let Some(text) = comment_text(version, frame)?
                && !comments.iter().any(|(n, _)| *n == "comment")
            {
                if text.contains(['<', '&', '>']) {
                    return unsupported("ID3v2 comments with markup");
                }
                comments.push(("comment", text));
            }
            at += 10 + length;
            continue;
        }
        if id == b"APIC" {
            // Only the first picture counts; the others are parsed (and refuse
            // when malformed) but never read.
            let picture = apic_frame(version, frame)?;
            if first_picture {
                first_picture = false;
                cover = picture;
            }
            at += 10 + length;
            continue;
        }
        if let Some((name, value)) = link_or_user_text(version, id, frame)? {
            if value.contains(['<', '&', '>']) {
                return unsupported("ID3v2 text with markup");
            }
            if !comments.iter().any(|(n, _)| *n == name) {
                comments.push((name, value));
            }
            at += 10 + length;
            continue;
        }
        if let Some((name, value)) = lyric_terms_or_link(version, id, frame)? {
            if value.contains(['<', '&', '>']) {
                return unsupported("ID3v2 text with markup");
            }
            if !comments.iter().any(|(n, _)| *n == name) {
                comments.push((name, value));
            }
            at += 10 + length;
            continue;
        }
        if matches!(id, b"USLT" | b"USER" | b"MCDI" | b"LINK") {
            // A frame of these types that adds no comment (empty or "0"
            // text, no URL) has been parsed without a warning.
            at += 10 + length;
            continue;
        }
        if matches!(id, b"PRIV" | b"TXXX" | b"WXXX") || id[0] == b'W' {
            // PRIV and unnamed URL frames add no comment; a TXXX/WXXX/URL
            // frame with no value (link_or_user_text() None) adds none.
            at += 10 + length;
            continue;
        }
        if matches!(id, b"UFID" | b"PCNT" | b"POPM") {
            // Unique file identifier, play counter and popularimeter keep
            // their values in the frame array and add no comment. Empty
            // frames and a POPM with no owner terminator and rating (which
            // getID3 reads past the end of) refuse.
            let well_formed = match id {
                b"POPM" => frame
                    .iter()
                    .position(|b| *b == 0)
                    .is_some_and(|nul| nul + 1 < frame.len()),
                _ => !frame.is_empty(),
            };
            if !well_formed {
                return unsupported("malformed ID3v2 UFID, PCNT or POPM frames");
            }
            at += 10 + length;
            continue;
        }
        if matches!(id, b"RBUF" | b"POSS" | b"ENCR" | b"GRID") || (id == b"SEEK" && version == 4) {
            // Recommended buffer size, position synchronisation, encryption
            // and group registrations and the seek frame keep their values in
            // the frame array and add no comment. Frames shorter than their
            // fixed fields (or with no owner terminator and symbol byte) refuse.
            let well_formed = match id {
                b"RBUF" => frame.len() >= 8,
                b"POSS" => frame.len() >= 2,
                b"SEEK" => frame.len() >= 4,
                _ => frame
                    .iter()
                    .position(|b| *b == 0)
                    .is_some_and(|nul| nul + 1 < frame.len()),
            };
            if !well_formed {
                return unsupported("malformed ID3v2 RBUF, POSS, ENCR, GRID or SEEK frames");
            }
            at += 10 + length;
            continue;
        }
        if matches!(id, b"AENC" | b"OWNE" | b"COMR")
            || (matches!(id, b"SIGN" | b"ASPI") && version == 4)
        {
            // Audio encryption, ownership, commercial, signature and audio
            // seek point index frames keep their values in the frame array
            // and add no comment. A frame that stops before one of its fixed
            // fields (or an OWNE/COMR text encoding getID3 warns about, or a
            // COMR in a UTF-16 encoding) refuses.
            if !registration_frame_ok(version, id, frame) {
                return unsupported("malformed ID3v2 AENC, OWNE, COMR, SIGN or ASPI frames");
            }
            at += 10 + length;
            continue;
        }
        if matches!(id, b"ETCO" | b"SYTC" | b"MLLT" | b"RGAD")
            || (matches!(id, b"SEEK" | b"SIGN" | b"ASPI") && version == 3)
        {
            // Event timing codes, synchronised tempo codes, the MPEG location
            // lookup table and replay gain frames (and, in 2.3, the 2.4-only
            // seek, signature and audio seek point frames, which getID3 does
            // not parse) keep their values in the frame array and add no
            // comment. Empty frames (a getID3 warning) and an MLLT that stops
            // inside its ten byte header, or has deviation data but no bit
            // widths for it, refuse.
            let well_formed = match id {
                b"MLLT" => {
                    frame.len() >= 10 && (frame.len() == 10 || frame[8] != 0 || frame[9] != 0)
                }
                _ => !frame.is_empty(),
            };
            if !well_formed {
                return unsupported(
                    "malformed ID3v2 ETCO, SYTC, MLLT, RGAD, SEEK, SIGN or ASPI frames",
                );
            }
            at += 10 + length;
            continue;
        }
        if matches!(id, b"GEOB" | b"SYLT" | b"CHAP") {
            // General encapsulated object, synchronised lyrics and chapter
            // frames (without embedded sub-frames) keep their values in the
            // frame array and add no comment. A frame getID3 parses with a
            // PHP deprecation, a warning, or a sub-frame conversion refuses.
            if !object_frame_ok(version, id, frame) {
                return unsupported("malformed ID3v2 GEOB, SYLT or CHAP frames");
            }
            at += 10 + length;
            continue;
        }
        if matches!(id, b"RVA2" | b"EQU2" | b"RVAD" | b"EQUA" | b"RVRB") {
            // Volume adjustment, equalisation and reverb frames keep their
            // values in the frame array and add no comment. getID3 parses
            // RVA2/EQU2 only in 2.4 and RVAD/EQUA only in 2.3 (elsewhere they
            // are ignored). A frame that does not hold exactly the fields the
            // pinned parser reads refuses, as does an EQU2 with adjustment
            // points (PHP 8 raises an error assigning into the frame string).
            if !volume_frame_ok(version, id, frame) {
                return unsupported("malformed ID3v2 RVA2, EQU2, RVAD, EQUA or RVRB frames");
            }
            at += 10 + length;
            continue;
        }
        let Some((_, name)) = TEXT_FRAMES.iter().find(|(fid, _)| fid.as_slice() == id) else {
            if id[0] == b'T'
                && id != b"TXXX"
                && id[1..]
                    .iter()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            {
                // A text frame without a FrameNameShortLookup() name adds
                // no comment.
                at += 10 + length;
                continue;
            }
            return unsupported("ID3v2 frames other than text frames");
        };
        let Some((&encoding, text)) = frame.split_first() else {
            return unsupported("empty ID3v2 text frames");
        };
        for value in text_values(encoding, text)? {
            // wp_kses_post() leaves other text as it is.
            if value.contains(['<', '&', '>']) {
                return unsupported("ID3v2 text with markup");
            }
            if *name == "genre" {
                genres.extend(parse_genre(version, &value)?);
            }
            if *name == "track_number"
                && let Some((track, of)) = value.split_once('/')
            {
                // explode('/') into list(track_number, totaltracks).
                let of = of.split('/').next().unwrap_or_default().to_string();
                if !comments.iter().any(|(n, _)| *n == "track_number") {
                    comments.push((name, track.to_string()));
                }
                total.get_or_insert(of);
            } else if !comments.iter().any(|(n, _)| n == name) {
                // $comments[$name][] = $value; reset() reads the first.
                comments.push((name, value));
            }
        }
        at += 10 + length;
    }
    // $comments['genre'] = array_unique( $genres ): its key keeps the place of
    // the first TCON value; an empty list is skipped by wp_add_id3_tag_data().
    if let Some(at) = comments.iter().position(|(n, _)| *n == "genre") {
        match genres.into_iter().next() {
            Some(first) => comments[at].1 = first,
            None => {
                comments.remove(at);
            }
        }
    }
    if let Some(total) = total {
        comments.push(("totaltracks", total));
    }
    // A missing year comes from the first four digits of recording_time.
    if !comments.iter().any(|(n, _)| *n == "year")
        && let Some((_, time)) = comments.iter().find(|(n, _)| *n == "recording_time")
    {
        let time = time.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0b']);
        if time.len() >= 4 && time.as_bytes()[..4].iter().all(u8::is_ascii_digit) {
            let year = time[..4].to_string();
            comments.push(("year", year));
        }
    }
    Ok((10 + size, comments, cover))
}

/// getid3_id3v1::ArrayOfGenres( true ): the ID3v1 genres with SCMPX's
/// extensions (240-254), by number.
const GENRES: [Option<&str>; 256] = [
    Some("Blues"),
    Some("Classic Rock"),
    Some("Country"),
    Some("Dance"),
    Some("Disco"),
    Some("Funk"),
    Some("Grunge"),
    Some("Hip-Hop"),
    Some("Jazz"),
    Some("Metal"),
    Some("New Age"),
    Some("Oldies"),
    Some("Other"),
    Some("Pop"),
    Some("R&B"),
    Some("Rap"),
    Some("Reggae"),
    Some("Rock"),
    Some("Techno"),
    Some("Industrial"),
    Some("Alternative"),
    Some("Ska"),
    Some("Death Metal"),
    Some("Pranks"),
    Some("Soundtrack"),
    Some("Euro-Techno"),
    Some("Ambient"),
    Some("Trip-Hop"),
    Some("Vocal"),
    Some("Jazz+Funk"),
    Some("Fusion"),
    Some("Trance"),
    Some("Classical"),
    Some("Instrumental"),
    Some("Acid"),
    Some("House"),
    Some("Game"),
    Some("Sound Clip"),
    Some("Gospel"),
    Some("Noise"),
    Some("Alt. Rock"),
    Some("Bass"),
    Some("Soul"),
    Some("Punk"),
    Some("Space"),
    Some("Meditative"),
    Some("Instrumental Pop"),
    Some("Instrumental Rock"),
    Some("Ethnic"),
    Some("Gothic"),
    Some("Darkwave"),
    Some("Techno-Industrial"),
    Some("Electronic"),
    Some("Pop-Folk"),
    Some("Eurodance"),
    Some("Dream"),
    Some("Southern Rock"),
    Some("Comedy"),
    Some("Cult"),
    Some("Gangsta Rap"),
    Some("Top 40"),
    Some("Christian Rap"),
    Some("Pop/Funk"),
    Some("Jungle"),
    Some("Native American"),
    Some("Cabaret"),
    Some("New Wave"),
    Some("Psychedelic"),
    Some("Rave"),
    Some("Showtunes"),
    Some("Trailer"),
    Some("Lo-Fi"),
    Some("Tribal"),
    Some("Acid Punk"),
    Some("Acid Jazz"),
    Some("Polka"),
    Some("Retro"),
    Some("Musical"),
    Some("Rock & Roll"),
    Some("Hard Rock"),
    Some("Folk"),
    Some("Folk/Rock"),
    Some("National Folk"),
    Some("Swing"),
    Some("Fast-Fusion"),
    Some("Bebob"),
    Some("Latin"),
    Some("Revival"),
    Some("Celtic"),
    Some("Bluegrass"),
    Some("Avantgarde"),
    Some("Gothic Rock"),
    Some("Progressive Rock"),
    Some("Psychedelic Rock"),
    Some("Symphonic Rock"),
    Some("Slow Rock"),
    Some("Big Band"),
    Some("Chorus"),
    Some("Easy Listening"),
    Some("Acoustic"),
    Some("Humour"),
    Some("Speech"),
    Some("Chanson"),
    Some("Opera"),
    Some("Chamber Music"),
    Some("Sonata"),
    Some("Symphony"),
    Some("Booty Bass"),
    Some("Primus"),
    Some("Porn Groove"),
    Some("Satire"),
    Some("Slow Jam"),
    Some("Club"),
    Some("Tango"),
    Some("Samba"),
    Some("Folklore"),
    Some("Ballad"),
    Some("Power Ballad"),
    Some("Rhythmic Soul"),
    Some("Freestyle"),
    Some("Duet"),
    Some("Punk Rock"),
    Some("Drum Solo"),
    Some("A Cappella"),
    Some("Euro-House"),
    Some("Dance Hall"),
    Some("Goa"),
    Some("Drum & Bass"),
    Some("Club-House"),
    Some("Hardcore"),
    Some("Terror"),
    Some("Indie"),
    Some("BritPop"),
    Some("Negerpunk"),
    Some("Polsk Punk"),
    Some("Beat"),
    Some("Christian Gangsta Rap"),
    Some("Heavy Metal"),
    Some("Black Metal"),
    Some("Crossover"),
    Some("Contemporary Christian"),
    Some("Christian Rock"),
    Some("Merengue"),
    Some("Salsa"),
    Some("Thrash Metal"),
    Some("Anime"),
    Some("JPop"),
    Some("Synthpop"),
    Some("Abstract"),
    Some("Art Rock"),
    Some("Baroque"),
    Some("Bhangra"),
    Some("Big Beat"),
    Some("Breakbeat"),
    Some("Chillout"),
    Some("Downtempo"),
    Some("Dub"),
    Some("EBM"),
    Some("Eclectic"),
    Some("Electro"),
    Some("Electroclash"),
    Some("Emo"),
    Some("Experimental"),
    Some("Garage"),
    Some("Global"),
    Some("IDM"),
    Some("Illbient"),
    Some("Industro-Goth"),
    Some("Jam Band"),
    Some("Krautrock"),
    Some("Leftfield"),
    Some("Lounge"),
    Some("Math Rock"),
    Some("New Romantic"),
    Some("Nu-Breakz"),
    Some("Post-Punk"),
    Some("Post-Rock"),
    Some("Psytrance"),
    Some("Shoegaze"),
    Some("Space Rock"),
    Some("Trop Rock"),
    Some("World Music"),
    Some("Neoclassical"),
    Some("Audiobook"),
    Some("Audio Theatre"),
    Some("Neue Deutsche Welle"),
    Some("Podcast"),
    Some("Indie-Rock"),
    Some("G-Funk"),
    Some("Dubstep"),
    Some("Garage Rock"),
    Some("Psybient"),
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    Some("Sacred"),
    Some("Northern Europe"),
    Some("Irish & Scottish"),
    Some("Scotland"),
    Some("Ethnic Europe"),
    Some("Enka"),
    Some("Children's Song"),
    Some("Japanese Sky"),
    Some("Japanese Heavy Rock"),
    Some("Japanese Doom Rock"),
    Some("Japanese J-POP"),
    Some("Japanese Seiyu"),
    Some("Japanese Ambient Techno"),
    Some("Japanese Moemoe"),
    Some("Japanese Tokusatsu"),
    Some("Unknown"),
];

/// getid3_id3v2::ParseID3v2GenreString for one TCON value: ID3v2.3's "/"
/// and ";" separators (keeping the slashed genre names it lists), "(n)"
/// references when no separator was found, trimmed, falsy elements
/// dropped, one to three digits looked up with
/// getid3_id3v1::LookupGenreName() and "((" unescaped. A number with no
/// genre (LookupGenreName() false) refuses. The names are what
/// wp_kses_post() makes of them ("R&amp;B").
fn parse_genre(version: u8, value: &str) -> Result<Vec<String>, MediaError> {
    let mut genre = value.to_string();
    if version == 3 {
        if genre.contains('/') {
            genre = genre.replace('/', "\0");
            for slashed in ["Pop/Funk", "Cut-up/DJ", "RnB/Swing", "Funk / Soul"] {
                genre = replace_ascii_ci(&genre, &slashed.replace('/', "\0"), slashed);
            }
        }
        genre = genre.replace(';', "\0");
    }
    if !genre.contains('\0') {
        genre = genre_references(&genre);
    }
    let mut out = Vec::new();
    for element in genre.split('\0') {
        let element = element.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0b']);
        if element.is_empty() || element == "0" {
            continue;
        }
        if element.len() <= 3 && element.bytes().all(|b| b.is_ascii_digit()) {
            let id: usize = element.parse().unwrap_or(usize::MAX);
            match GENRES.get(id).copied().flatten() {
                Some(name) => out.push(name.replace('&', "&amp;")),
                None => return unsupported("ID3v2 genre numbers without a genre"),
            }
        } else {
            out.push(element.replace("((", "("));
        }
    }
    Ok(out)
}

/// preg_replace( '#\(([0-9]{1,3})\)#', '$1' . "\x00", $genre ).
fn genre_references(genre: &str) -> String {
    let bytes = genre.as_bytes();
    let mut out = String::new();
    let mut at = 0;
    let mut copied = 0;
    while at < bytes.len() {
        if bytes[at] == b'(' {
            let digits = bytes[at + 1..]
                .iter()
                .take(3)
                .take_while(|b| b.is_ascii_digit())
                .count();
            if digits > 0 && bytes.get(at + 1 + digits) == Some(&b')') {
                out.push_str(&genre[copied..at]);
                out.push_str(&genre[at + 1..at + 1 + digits]);
                out.push('\0');
                at += digits + 2;
                copied = at;
                continue;
            }
        }
        at += 1;
    }
    out.push_str(&genre[copied..]);
    out
}

/// str_ireplace( $search, $replace, $subject ) for an ASCII search string.
fn replace_ascii_ci(subject: &str, search: &str, replace: &str) -> String {
    let lower = subject.to_ascii_lowercase();
    let needle = search.to_ascii_lowercase();
    let mut out = String::new();
    let mut at = 0;
    while let Some(found) = lower[at..].find(&needle) {
        out.push_str(&subject[at..at + found]);
        out.push_str(replace);
        at += found + needle.len();
    }
    out.push_str(&subject[at..]);
    out
}

/// getID3's COMM branch: the text after the language and the
/// terminated description (with its "strpos() fooled" step), the
/// terminator removed and converted as a whole; None when getID3 adds no
/// comment (a frame under 5 bytes, empty or "0" text). The description
/// only keys the list, so the first comment is the first frame's text.
fn comment_text(version: u8, frame: &[u8]) -> Result<Option<String>, MediaError> {
    if frame.len() < 5 {
        return Ok(None);
    }
    let encoding = frame[0];
    if encoding > 3 || (version == 3 && encoding > 1) {
        return unsupported("ID3v2 comments with invalid text encodings");
    }
    let terminator: &[u8] = if matches!(encoding, 1 | 2) {
        &[0, 0]
    } else {
        &[0]
    };
    let Some(found) = frame[4..]
        .windows(terminator.len())
        .position(|w| w == terminator)
    else {
        return unsupported("ID3v2 comments without a description terminator");
    };
    let mut end = 4 + found;
    if frame.get(end + terminator.len()) == Some(&0) {
        end += 1;
    }
    let text = frame.get(end + terminator.len()..).unwrap_or_default();
    let text = text.strip_suffix(terminator).unwrap_or(text);
    if text.is_empty() || text == b"0" {
        return Ok(None);
    }
    let value = match encoding {
        0 => text.iter().map(|b| char::from(*b)).collect::<String>(),
        3 => match std::str::from_utf8(text) {
            Ok(t) => t.to_string(),
            Err(_) => return unsupported("invalid UTF-8 ID3v2 comments"),
        },
        _ => utf16(encoding, text)?,
    };
    if value.contains('\0') {
        return unsupported("ID3v2 comments with nulls");
    }
    Ok(Some(value))
}

/// getID3's USLT, USER, MCDI and LINK branches (ID3v2.3+): the comment a
/// frame adds as (name, value), None when it adds none or is another frame.
/// USLT keeps its text after the terminated description under
/// "unsynchronised_lyric" (the COMM rules); USER its text after the
/// language under "terms_of_use" (WordPress mends a leading "yright
/// notice."); MCDI its binary data under "music_cd_identifier" (only
/// printable ASCII is accepted, binary data refuses); LINK its URL after the
/// four byte frame id under "linked_information". Malformed frames refuse.
fn lyric_terms_or_link(
    version: u8,
    id: &[u8],
    frame: &[u8],
) -> Result<Option<(&'static str, String)>, MediaError> {
    match id {
        b"USLT" => Ok(comment_text(version, frame)?.map(|t| ("unsynchronised_lyric", t))),
        b"USER" => {
            let Some(&encoding) = frame.first() else {
                return unsupported("empty ID3v2 USER frames");
            };
            if encoding > 3 || (version == 3 && encoding > 1) {
                return unsupported("ID3v2 USER frames with invalid text encodings");
            }
            let terminator: &[u8] = if matches!(encoding, 1 | 2) {
                &[0, 0]
            } else {
                &[0]
            };
            let text = frame.get(4..).unwrap_or_default();
            let text = text.strip_suffix(terminator).unwrap_or(text);
            if text.is_empty() || text == b"0" {
                return Ok(None);
            }
            let value = match encoding {
                0 => text.iter().map(|b| char::from(*b)).collect::<String>(),
                3 => match std::str::from_utf8(text) {
                    Ok(t) => t.to_string(),
                    Err(_) => return unsupported("invalid UTF-8 ID3v2 USER text"),
                },
                _ => utf16(encoding, text)?,
            };
            if value.contains('\0') {
                return unsupported("ID3v2 USER text with nulls");
            }
            let value = match value.strip_prefix("yright notice.") {
                Some(rest) => format!("Copyright notice.{rest}"),
                None => value,
            };
            Ok(Some(("terms_of_use", value)))
        }
        b"MCDI" => {
            // An empty frame is read as padding (a getID3 warning): refuse.
            if frame.is_empty() {
                return unsupported("empty ID3v2 MCDI frames");
            }
            if frame == b"0" {
                return Ok(None);
            }
            if !frame.iter().all(|b| (0x20..0x7f).contains(b)) {
                return unsupported("binary ID3v2 MCDI frames");
            }
            Ok(Some((
                "music_cd_identifier",
                frame.iter().map(|b| char::from(*b)).collect(),
            )))
        }
        b"LINK" => {
            // Frame id, URL, NUL, extra data. A frame shorter than the id
            // makes strpos() raise an error and refuses. Without a NUL,
            // substr() gets a false length (-4): the URL is the text after
            // the id minus its last four bytes.
            let Some(rest) = frame.get(4..) else {
                return unsupported("ID3v2 LINK frames shorter than their frame id");
            };
            let url = match rest.iter().position(|b| *b == 0) {
                Some(found) => &rest[..found],
                None => &rest[..rest.len().saturating_sub(4)],
            };
            if url.is_empty() || url == b"0" {
                return Ok(None);
            }
            Ok(Some((
                "linked_information",
                url.iter().map(|b| char::from(*b)).collect(),
            )))
        }
        _ => Ok(None),
    }
}

/// URL frames with a FrameNameShortLookup() name, and the TXXX/WXXX frames.
const URL_FRAMES: &[(&[u8; 4], &str)] = &[
    (b"WCOM", "commercial_information"),
    (b"WCOP", "copyright"),
    (b"WOAF", "url_file"),
    (b"WOAR", "url_artist"),
    (b"WOAS", "url_source"),
    (b"WORS", "url_station"),
    (b"WPAY", "url_payment"),
    (b"WPUB", "url_publisher"),
];

/// getID3's TXXX, WXXX and W??? branches: the comment a frame adds, as
/// (name, value), None when it adds none or is another frame. TXXX keeps
/// its trimmed text after the terminated description under "text"; WXXX
/// keeps the ISO-8859-1 URL after its description under "url_user"; the
/// other URL frames keep their trimmed ISO-8859-1 data. Empty and "0"
/// values add nothing. Frames getID3 would warn about or mis-split refuse.
fn link_or_user_text(
    version: u8,
    id: &[u8],
    frame: &[u8],
) -> Result<Option<(&'static str, String)>, MediaError> {
    let latin1 = |bytes: &[u8]| bytes.iter().map(|b| char::from(*b)).collect::<String>();
    let trim = |s: &str| {
        s.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0b'])
            .to_string()
    };
    let name = if id == b"TXXX" {
        "text"
    } else if id == b"WXXX" {
        "url_user"
    } else if let Some((_, name)) = URL_FRAMES.iter().find(|(fid, _)| fid.as_slice() == id) {
        name
    } else {
        return Ok(None);
    };
    let value = if name == "text" || name == "url_user" {
        let Some(&encoding) = frame.first() else {
            return unsupported("empty ID3v2 user frames");
        };
        if encoding > 3 || (version == 3 && encoding > 1) {
            return unsupported("ID3v2 user frames with invalid text encodings");
        }
        let terminator: &[u8] = if matches!(encoding, 1 | 2) {
            &[0, 0]
        } else {
            &[0]
        };
        let Some(found) = frame[1..]
            .windows(terminator.len())
            .position(|w| w == terminator)
        else {
            return unsupported("ID3v2 user frames without a description terminator");
        };
        let mut end = 1 + found;
        if frame.get(end + terminator.len()) == Some(&0) {
            end += 1;
        }
        let data = frame.get(end + terminator.len()..).unwrap_or_default();
        if name == "text" {
            let data = data.strip_suffix(terminator).unwrap_or(data);
            if data.is_empty() || data == b"0" {
                return Ok(None);
            }
            let text = match encoding {
                0 => latin1(data),
                3 => match std::str::from_utf8(data) {
                    Ok(t) => t.to_string(),
                    Err(_) => return unsupported("invalid UTF-8 ID3v2 user text"),
                },
                _ => utf16(encoding, data)?,
            };
            trim(&text)
        } else {
            if data.is_empty() || data == b"0" {
                return Ok(None);
            }
            latin1(data)
        }
    } else {
        let text = trim(&latin1(frame));
        if text.is_empty() || text == "0" {
            return Ok(None);
        }
        text
    };
    if value.contains('\0') {
        return unsupported("ID3v2 user frames with nulls");
    }
    Ok(Some((name, value)))
}

/// getID3 module.tag.id3v2 for a T??? frame body after its encoding byte:
/// RemoveStringTerminator, the split into null-separated values, each
/// converted with getid3_lib::iconv_fallback (the mbstring branch) to
/// UTF-8, and the `!empty( $string )` filter. Encodings above 3 and any
/// conversion mbstring would substitute characters for refuse.
fn text_values(encoding: u8, text: &[u8]) -> Result<Vec<String>, MediaError> {
    let wide = matches!(encoding, 1 | 2);
    let terminator: &[u8] = if wide { &[0, 0] } else { &[0] };
    if encoding > 3 {
        return unsupported("ID3v2 text encodings other than 0 to 3");
    }
    let text = text.strip_suffix(terminator).unwrap_or(text);
    // if ( ! empty( $parsedFrame['data'] ) )
    if text.is_empty() || text == b"0" {
        return Ok(Vec::new());
    }
    let size = if wide { 2 } else { 1 };
    let mut elements = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < text.len() {
        if text.len() - i >= size && text[i..i + size].iter().all(|b| *b == 0) {
            elements.push(&text[start..i]);
            start = i + size;
        }
        i += size;
    }
    elements.push(&text[start.min(text.len())..]);
    let mut values = Vec::new();
    for element in elements {
        let value = match encoding {
            0 => element.iter().map(|b| char::from(*b)).collect::<String>(),
            // iconv_fallback() returns UTF-8 input as it is.
            3 => match std::str::from_utf8(element) {
                Ok(t) => t.to_string(),
                Err(_) => return unsupported("invalid UTF-8 ID3v2 text"),
            },
            _ => utf16(encoding, element)?,
        };
        if !value.is_empty() && value != "0" {
            values.push(value);
        }
    }
    Ok(values)
}

/// mb_convert_encoding( $element, 'UTF-8', 'UTF-16' | 'UTF-16BE' ) as
/// iconv_fallback() calls it: UTF-16 without a byte order mark gets
/// "\xFF\xFE" prepended (so it reads little-endian) and a bare mark is ''.
fn utf16(encoding: u8, element: &[u8]) -> Result<String, MediaError> {
    let (little, body) = if encoding == 1 {
        match element {
            [0xff, 0xfe, rest @ ..] => (true, rest),
            [0xfe, 0xff, rest @ ..] => (false, rest),
            _ => (true, element),
        }
    } else {
        (false, element)
    };
    if body.len() % 2 != 0 {
        return unsupported("ID3v2 UTF-16 text of odd length");
    }
    let units = body.as_chunks::<2>().0.iter().map(|c| {
        if little {
            u16::from_le_bytes(*c)
        } else {
            u16::from_be_bytes(*c)
        }
    });
    let mut out = String::new();
    for unit in char::decode_utf16(units) {
        match unit {
            Ok('\u{feff}') | Err(_) => {
                return unsupported(
                    "ID3v2 UTF-16 text with byte order marks or unpaired surrogates",
                );
            }
            Ok(c) => out.push(c),
        }
    }
    Ok(out)
}

/// The ID3v2 comments of an MP3 the reader accepts (the ID3v1 ones when the
/// ID3v2 tag gave none), for media_handle_upload()'s title and description.
pub fn audio_tags(data: &[u8]) -> Result<Tags, MediaError> {
    let (offset, comments) = id3v2(data)?;
    if comments.is_empty() {
        return Ok(id3v1(data, offset)?.unwrap_or(comments));
    }
    Ok(comments)
}

/// The LAME tag after a Xing/Info header (getID3's `mpeg.audio.LAME`), with
/// the fields that reach the audio metadata or GuessEncoderOptions().
struct Lame {
    /// `audio.encoder`, before the last-frame search for a longer string.
    encoder: Vec<u8>,
    raw_method: u8,
    /// `substr(vbr_method, 0, 3)`: the bitrate mode the tag implies.
    mode: &'static str,
    quality: i64,
    lowpass: i64,
    abr: i64,
    bitrate_min: i64,
    nogap: bool,
    source_freq: u8,
    preset_id: i64,
    preset: String,
    noise_shaping: u8,
    stereo_mode: u8,
    ath_type: u8,
    abrbitrate_minbitrate: u8,
}

/// getid3_id3v1::Analyze() for the last 128 bytes of the file: `None` when
/// they carry no "TAG", else the comments in getID3's key order (title,
/// artist, album, year, comment, track_number, genre; empty fields stay
/// empty, an "Unknown" genre is dropped). Fields are cut at the first NUL
/// and trimmed. Anything the port cannot reproduce refuses: bytes outside
/// printable ASCII (getID3's ISO-8859-1/Windows-1251 handling), markup or
/// backslashes (wp_kses_post), a genre number with no name (it would add a
/// genreid comment) and a second ID3v1 tag before this one (iTunes).
fn id3v1(full: &[u8], v2_end: usize) -> Result<Option<Tags>, MediaError> {
    match id3v1_raw(full, v2_end)? {
        Some((_, true)) => unsupported("ID3v1 fields beyond plain ASCII"),
        Some((tags, false)) => Ok(Some(tags)),
        None => Ok(None),
    }
}

/// The ID3v1 tag, with a flag that a field is not valid UTF-8: getID3 keeps
/// the ISO-8859-1 bytes unconverted in `comments`, so the serialised
/// attachment metadata is rejected by wpdb and never saved.
fn id3v1_raw(full: &[u8], v2_end: usize) -> Result<Option<(Tags, bool)>, MediaError> {
    if full.len() < 128 + v2_end || &full[full.len() - 128..full.len() - 125] != b"TAG" {
        return Ok(None);
    }
    let invalid = std::cell::Cell::new(false);
    if full.len() >= 256 + v2_end && &full[full.len() - 256..full.len() - 253] == b"TAG" {
        return unsupported("duplicate ID3v1 tags");
    }
    let tag = &full[full.len() - 128..];
    let cut = |bytes: &[u8]| -> Result<String, MediaError> {
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        let text = &bytes[..end];
        if text.iter().any(|b| *b < 0x20 || *b == 0x7f)
            || text.iter().any(|b| matches!(b, b'<' | b'>' | b'&' | b'\\'))
        {
            return unsupported("ID3v1 fields with control characters or markup");
        }
        let Ok(text) = std::str::from_utf8(text) else {
            invalid.set(true);
            return Ok(String::new());
        };
        Ok(text.trim_matches(' ').to_string())
    };
    let mut out: Tags = vec![
        ("title", cut(&tag[3..33])?),
        ("artist", cut(&tag[33..63])?),
        ("album", cut(&tag[63..93])?),
        ("year", cut(&tag[93..97])?),
    ];
    // ID3v1.1: a NUL then a non-NUL byte at the end of the comment is the
    // track number.
    let version_1_1 = tag[125] == 0 && tag[126] != 0;
    let comment = if version_1_1 {
        &tag[97..125]
    } else {
        &tag[97..127]
    };
    out.push(("comment", cut(comment)?));
    if version_1_1 {
        out.push(("track_number", tag[126].to_string()));
    }
    match GENRES.get(usize::from(tag[127])).copied().flatten() {
        Some("Unknown") => {}
        Some(name) => out.push(("genre", name.replace('&', "&amp;"))),
        None => return unsupported("ID3v1 genre numbers without a genre"),
    }
    Ok(Some((out, invalid.get())))
}

/// getid3_apetag::Analyze(): an APEv2 tag whose footer ends the file (or sits
/// just before the ID3v1 tag) ends the audio data; WordPress reads none of its
/// items, only the audio data's length changes. `data` is the audio after the
/// ID3v1 tag was dropped. Anything else refuses: the footer probe is made at
/// `len - 160` whether or not an ID3v1 tag is there, a tag with no ID3v1
/// behind it that shows "TAG" at `len - 128` (getID3 ignores that false
/// ID3v1), APEv1 tags, sizes beyond the file, and a Lyrics3 tag before it.
fn strip_ape_tag<'a>(data: &'a [u8], full: &[u8], has_v1: bool) -> Result<&'a [u8], MediaError> {
    let at_v1 = full.len() >= 160 && &full[full.len() - 160..full.len() - 152] == b"APETAGEX";
    let at_end = &full[full.len() - 32..full.len() - 24] == b"APETAGEX";
    if !at_v1 && !at_end {
        return Ok(data);
    }
    if at_v1 && !has_v1 {
        return unsupported("APE tags before bytes that are not an ID3v1 tag");
    }
    if !at_v1 && has_v1 {
        return unsupported("APE tags inside what looks like an ID3v1 tag");
    }
    let footer = &data[data.len().saturating_sub(32)..];
    if footer.len() < 32 || &footer[..8] != b"APETAGEX" {
        return unsupported("APE tags that overlap the ID3v2 tag");
    }
    let le = |at: usize| u32::from_le_bytes(footer[at..at + 4].try_into().unwrap());
    if le(8) < 2000 {
        return unsupported("APEv1 tags");
    }
    let size = le(12) as usize;
    let header = le(20) & 0x8000_0000 != 0;
    let total = if header { size + 32 } else { size };
    if size < 32 || total > data.len() {
        return unsupported("APE tags with an impossible size");
    }
    let audio = &data[..data.len() - total];
    if audio.ends_with(b"LYRICSEND") || audio.ends_with(b"LYRICS200") {
        return unsupported("Lyrics3 tags before an APE tag");
    }
    Ok(audio)
}

/// getid3_lyrics3::Analyze(): a Lyrics3 v1/v2 tag that ends the file (or sits
/// just before the ID3v1 tag) ends the audio data; WordPress reads none of its
/// fields (only id3v2 and id3v1 comments), so only the audio data's length
/// changes. `data` is the audio after the ID3v2 and ID3v1 tags were dropped.
/// Refused: a v2 size field that is not digits, a tag that does not start with
/// "LYRICSBEGIN" at the computed offset or reaches into the ID3v2 tag, a probe
/// that only hits because the ID3v1 tag is (not) there, and an APE tag before it.
fn strip_lyrics3_tag<'a>(
    data: &'a [u8],
    full: &[u8],
    has_v1: bool,
) -> Result<&'a [u8], MediaError> {
    let tail = &full[full.len() - 143..];
    let probe = &tail[6..15];
    let at_v1 = probe == b"LYRICSEND" || probe == b"LYRICS200";
    let end = &full[full.len() - 9..];
    let at_end = end == b"LYRICSEND" || end == b"LYRICS200";
    if !at_v1 && !at_end {
        return Ok(data);
    }
    if at_v1 != has_v1 || (at_end && has_v1) {
        return unsupported("Lyrics3 tags next to bytes that are not an ID3v1 tag");
    }
    let (marker, size_field) = if at_v1 {
        (probe, &tail[..6])
    } else {
        (end, &full[full.len() - 15..full.len() - 9])
    };
    let size = if marker == b"LYRICSEND" {
        5100
    } else {
        if !size_field.iter().all(u8::is_ascii_digit) {
            return unsupported("Lyrics3 tags with a size field that is not digits");
        }
        std::str::from_utf8(size_field)
            .ok()
            .and_then(|f| f.parse::<usize>().ok())
            .map_or(usize::MAX, |n| n + 15)
    };
    let Some(start) = data.len().checked_sub(size) else {
        return unsupported("Lyrics3 tags larger than the audio data");
    };
    if !data.ends_with(marker) || !data[start..].starts_with(b"LYRICSBEGIN") {
        return unsupported("Lyrics3 tags without LYRICSBEGIN at the computed start");
    }
    let before = &data[..start];
    if before.len() < 32 || &before[before.len() - 32..before.len() - 24] == b"APETAGEX" {
        return unsupported("Lyrics3 tags before an APE tag");
    }
    Ok(before)
}

/// LAMEvbrMethodLookup(): the method's name, or None for ids getID3 maps to "".
fn lame_method(id: u8) -> Option<&'static str> {
    Some(match id {
        0x00 => "unknown",
        0x01 => "cbr",
        0x02 => "abr",
        0x03 => "vbr-old / vbr-rh",
        0x04 => "vbr-new / vbr-mtrh",
        0x05 => "vbr-mt",
        0x06 => "vbr (full vbr method 4)",
        0x08 => "cbr (constant bitrate 2 pass)",
        0x09 => "abr (2 pass)",
        0x0f => "reserved",
        _ => return None,
    })
}

/// LAMEpresetUsedLookup().
fn lame_preset(id: i64, method: &str, raw_method: u8) -> String {
    if id == 0 {
        return String::new();
    }
    let fast = if raw_method == 4 { "fast " } else { "" };
    match id {
        1000 => "--r3mix".into(),
        1001 => "--alt-preset standard".into(),
        1002 => "--alt-preset extreme".into(),
        1003 => "--alt-preset insane".into(),
        1004 => "--alt-preset fast standard".into(),
        1005 => "--alt-preset fast extreme".into(),
        1006 => "--alt-preset medium".into(),
        1007 => "--alt-preset fast medium".into(),
        1010 => "--preset portable".into(),
        1015 => "--preset radio".into(),
        320 => "--preset insane".into(),
        410 => "-V9".into(),
        420 => "-V8".into(),
        440 => "-V6".into(),
        430 => "--preset radio".into(),
        450 => format!("--preset {fast}portable"),
        460 => format!("--preset {fast}medium"),
        470 => "--r3mix".into(),
        480 => format!("--preset {fast}standard"),
        490 => "-V1".into(),
        500 => format!("--preset {fast}extreme"),
        8..=319 if method == "cbr" => format!("--alt-preset {method} {id}"),
        8..=319 => format!("--alt-preset {id}"),
        _ => format!("new/unknown preset: {id} - report to info@getid3.org"),
    }
}

/// intval() of one dotted version component.
fn intval(part: &[u8]) -> i64 {
    part.iter()
        .take_while(|b| b.is_ascii_digit())
        .fold(0, |n, b| n * 10 + i64::from(b - b'0'))
}

/// The LAME tag at the Xing id offset `xo` of the first frame, if the
/// header carries one. `data` is the audio data (ending before an ID3v1
/// tag, getID3's avdataend); the encoder string is searched for in its last
/// frame.
/// The fields of a Fraunhofer VBRI header that reach the metadata.
struct Vbri {
    quality: u32,
    bytes: u32,
    frames: u32,
}

/// Reads the VBRI header at offset 36 of the first frame. The seek table
/// must lie inside that frame, as it does in real files.
fn vbri_header(data: &[u8], first: &Frame) -> Result<Vbri, MediaError> {
    let Some(h) = data.get(36..62).filter(|_| first.length >= 62) else {
        return unsupported("truncated VBRI headers");
    };
    let be16 = |at: usize| usize::from(u16::from_be_bytes([h[at], h[at + 1]]));
    let be32 = |at: usize| u32::from_be_bytes([h[at], h[at + 1], h[at + 2], h[at + 3]]);
    if 62 + be16(18) * be16(22) > first.length {
        return unsupported("VBRI seek tables beyond the first frame");
    }
    Ok(Vbri {
        quality: u32::from(u16::from_be_bytes([h[8], h[9]])),
        bytes: be32(10),
        frames: be32(14),
    })
}

fn lame_tag(data: &[u8], xo: usize, first: &Frame) -> Result<Option<Lame>, MediaError> {
    if data.get(xo + 120..xo + 124) != Some(b"LAME") {
        return Ok(None);
    }
    if xo + 156 > first.length || xo + 156 > data.len() {
        return unsupported("truncated LAME tags");
    }
    // The regex ^LAME([0-9\.a-z]*) over the 20 bytes of long_version.
    let long = &data[xo + 120..xo + 140];
    let numeric: Vec<u8> = long[4..]
        .iter()
        .copied()
        .take_while(|b| b.is_ascii_digit() || *b == b'.' || b.is_ascii_lowercase())
        .collect();
    if numeric.is_empty() {
        return unsupported("LAME tags without a version");
    }
    let mut parts = numeric.split(|b| *b == b'.');
    let major = parts.next().map_or(0, intval);
    let minor = parts.next().map_or(0, intval);
    if major * 1000 + minor < 3090 {
        return unsupported("LAME tags older than 3.90");
    }
    let at = |x: usize| data[xo + x - 0x24];
    let quality = i64::from(at(0x9b));
    let mut short = data[xo + 120..xo + 129].to_vec();
    let revision_method = at(0xa5);
    let raw_method = revision_method & 0x0f;
    let Some(method) = lame_method(raw_method) else {
        return unsupported("LAME tags with an unknown VBR method");
    };
    let lowpass = i64::from(at(0xa6)) * 100;
    let flags = at(0xaf);
    let abrbitrate_minbitrate = at(0xb0);
    let (abr, bitrate_min) = match raw_method {
        2 => (i64::from(abrbitrate_minbitrate), 0),
        1 => (0, 0),
        _ => (0, i64::from(abrbitrate_minbitrate)),
    };
    let misc = at(0xb4);
    let preset_bytes = u16::from_be_bytes([at(0xb6), at(0xb7)]);
    let preset_id = i64::from(preset_bytes & 0x07ff);
    let preset = lame_preset(preset_id, method, raw_method);
    if short == b"LAME3.90." && preset_id != 0 {
        short = b"LAME3.90.3".to_vec();
    }
    let mut encoder: Vec<u8> = short.clone();
    while encoder.last() == Some(&0) {
        encoder.pop();
    }
    // A version that does not end in a digit or parenthesis may continue in
    // the last frame's padding: look for a longer string there.
    if encoder.starts_with(b"LAME3.") {
        if data.len() < 1441 {
            return unsupported("LAME tags in streams shorter than one frame of padding");
        }
        let mut search = encoder.clone();
        if matches!(search.last(), Some(b'a' | b'b')) {
            search.pop();
        }
        let tail = &data[data.len() - 1441..];
        if let Some(found) = tail.windows(search.len()).position(|w| w == search) {
            let rest = &tail[found..];
            let span = rest
                .iter()
                .take_while(|b| b"LAME0123456789., (abcdefghijklmnopqrstuvwxyzJFSOND)".contains(b))
                .count();
            if span > encoder.len() {
                encoder = rest[..span].to_vec();
            }
        }
        while matches!(encoder.last(), Some(0 | b' ')) {
            encoder.pop();
        }
    }
    if !encoder.iter().all(|b| (0x20..0x7f).contains(b)) {
        return unsupported("LAME tags with a non-ASCII version");
    }
    Ok(Some(Lame {
        encoder,
        raw_method,
        mode: &method[..3],
        quality,
        lowpass,
        abr,
        bitrate_min,
        nogap: flags & 0xc0 != 0,
        source_freq: (misc & 0xc0) >> 6,
        preset_id,
        preset,
        noise_shaping: misc & 0x03,
        stereo_mode: (misc & 0x1c) >> 2,
        ath_type: flags & 0x0f,
        abrbitrate_minbitrate,
    }))
}

/// ClosestStandardMP3Bitrate() for the bitrates a frame header can carry.
fn closest_standard_bitrate(bitrate: i64) -> i64 {
    const STANDARD: [i64; 17] = [
        320000, 256000, 224000, 192000, 160000, 128000, 112000, 96000, 80000, 64000, 56000, 48000,
        40000, 32000, 24000, 16000, 8000,
    ];
    let rounded = (bitrate as f64 / 1000.0).round() as i64 * 1000;
    let mut best = STANDARD[0];
    for standard in STANDARD {
        if rounded as f64 >= standard as f64 + (best - standard) as f64 / 2.0 {
            break;
        }
        best = standard;
    }
    best
}

/// GuessEncoderOptions()'s KnownEncoderValues: (abrbitrate_minbitrate or
/// None for '**', vbr_quality, vbr_method, noise_shaping, stereo_mode,
/// ath_type, lowpass) to preset.
type KnownEncoder = (Option<u8>, i64, u8, u8, u8, u8, i64, &'static str);
const KNOWN_ENCODER_VALUES: &[KnownEncoder] = &[
    (Some(0xff), 58, 1, 1, 3, 2, 20500, "--alt-preset insane"),
    (Some(0xff), 58, 1, 1, 3, 2, 20600, "--alt-preset insane"),
    (Some(0xff), 57, 1, 1, 3, 4, 20500, "--alt-preset insane"),
    (None, 78, 3, 2, 3, 2, 19500, "--alt-preset extreme"),
    (None, 78, 3, 2, 3, 2, 19600, "--alt-preset extreme"),
    (None, 78, 3, 1, 3, 2, 19600, "--alt-preset extreme"),
    (None, 78, 4, 2, 3, 2, 19500, "--alt-preset fast extreme"),
    (None, 78, 4, 2, 3, 2, 19600, "--alt-preset fast extreme"),
    (None, 78, 3, 2, 3, 4, 19000, "--alt-preset standard"),
    (None, 78, 3, 1, 3, 4, 19000, "--alt-preset standard"),
    (None, 78, 4, 2, 3, 4, 19000, "--alt-preset fast standard"),
    (None, 78, 4, 1, 3, 4, 19000, "--alt-preset fast standard"),
    (None, 88, 4, 1, 3, 3, 19500, "--r3mix"),
    (None, 88, 4, 1, 3, 3, 19600, "--r3mix"),
    (None, 67, 4, 1, 3, 4, 18000, "--r3mix"),
    (None, 68, 3, 2, 3, 4, 18000, "--alt-preset medium"),
    (None, 68, 4, 2, 3, 4, 18000, "--alt-preset fast medium"),
    (Some(0xff), 99, 1, 1, 1, 2, 0, "--preset studio"),
    (Some(0xff), 58, 2, 1, 3, 2, 20600, "--preset studio"),
    (Some(0xff), 58, 2, 1, 3, 2, 20500, "--preset studio"),
    (Some(0xff), 57, 2, 1, 3, 4, 20500, "--preset studio"),
    (Some(0xc0), 88, 1, 1, 1, 2, 0, "--preset cd"),
    (Some(0xc0), 58, 2, 2, 3, 2, 19600, "--preset cd"),
    (Some(0xc0), 58, 2, 2, 3, 2, 19500, "--preset cd"),
    (Some(0xc0), 57, 2, 1, 3, 4, 19500, "--preset cd"),
    (Some(0xa0), 78, 1, 1, 3, 2, 18000, "--preset hifi"),
    (Some(0xa0), 58, 2, 2, 3, 2, 18000, "--preset hifi"),
    (Some(0xa0), 57, 2, 1, 3, 4, 18000, "--preset hifi"),
    (Some(0x80), 67, 1, 1, 3, 2, 18000, "--preset tape"),
    (Some(0x80), 67, 1, 1, 3, 2, 15000, "--preset radio"),
    (Some(0x70), 67, 1, 1, 3, 2, 15000, "--preset fm"),
    (Some(0x70), 58, 2, 2, 3, 2, 16000, "--preset tape/radio/fm"),
    (Some(0x70), 57, 2, 1, 3, 4, 16000, "--preset tape/radio/fm"),
    (Some(0x38), 58, 2, 2, 0, 2, 10000, "--preset voice"),
    (Some(0x38), 57, 2, 1, 0, 4, 15000, "--preset voice"),
    (Some(0x38), 57, 2, 1, 0, 4, 16000, "--preset voice"),
    (Some(0x28), 65, 1, 1, 0, 2, 7500, "--preset mw-us"),
    (Some(0x28), 65, 1, 1, 0, 2, 7600, "--preset mw-us"),
    (Some(0x28), 58, 2, 2, 0, 2, 7000, "--preset mw-us"),
    (Some(0x28), 57, 2, 1, 0, 4, 10500, "--preset mw-us"),
    (Some(0x28), 57, 2, 1, 0, 4, 11200, "--preset mw-us"),
    (Some(0x28), 57, 2, 1, 0, 4, 8800, "--preset mw-us"),
    (
        Some(0x18),
        58,
        2,
        2,
        0,
        2,
        4000,
        "--preset phon+/lw/mw-eu/sw",
    ),
    (
        Some(0x18),
        58,
        2,
        2,
        0,
        2,
        3900,
        "--preset phon+/lw/mw-eu/sw",
    ),
    (
        Some(0x18),
        57,
        2,
        1,
        0,
        4,
        5900,
        "--preset phon+/lw/mw-eu/sw",
    ),
    (
        Some(0x18),
        57,
        2,
        1,
        0,
        4,
        6200,
        "--preset phon+/lw/mw-eu/sw",
    ),
    (
        Some(0x18),
        57,
        2,
        1,
        0,
        4,
        3200,
        "--preset phon+/lw/mw-eu/sw",
    ),
    (Some(0x10), 58, 2, 2, 0, 2, 3800, "--preset phone"),
    (Some(0x10), 58, 2, 2, 0, 2, 3700, "--preset phone"),
    (Some(0x10), 57, 2, 1, 0, 4, 5600, "--preset phone"),
];

/// PHP's round() to an integer (half away from zero).
fn php_round(x: f64) -> i64 {
    x.round() as i64
}

/// GuessEncoderOptions() for a stream with a LAME tag; `mode` and `bitrate`
/// are the final `audio.bitrate_mode` and `audio.bitrate`.
fn lame_encoder_options(l: &Lame, mode: &str, bitrate: f64, sample_rate: i64) -> String {
    const NAMED_PRESET_BITRATES: [i64; 9] = [16, 24, 40, 56, 112, 128, 160, 192, 256];
    let mut options = String::new();
    if !l.preset.is_empty() && !NAMED_PRESET_BITRATES.contains(&l.preset_id) {
        options = l.preset.clone();
    } else if l.quality != 0 {
        let known = |min: Option<u8>| {
            KNOWN_ENCODER_VALUES.iter().find(|k| {
                k.0 == min
                    && k.1 == l.quality
                    && k.2 == l.raw_method
                    && k.3 == l.noise_shaping
                    && k.4 == l.stereo_mode
                    && k.5 == l.ath_type
                    && k.6 == l.lowpass
            })
        };
        if let Some(k) = known(Some(l.abrbitrate_minbitrate)).or_else(|| known(None)) {
            options = k.7.to_string();
        } else if mode == "vbr" {
            let v = 10 - (l.quality as f64 / 10.0).ceil() as i64;
            let q = 100 - l.quality - v * 10;
            options = format!("-V{v} -q{q}");
        } else if mode == "cbr" {
            options = format!("CBR{}", (bitrate / 1000.0).ceil() as i64);
        } else {
            options = mode.to_uppercase();
        }
    } else if l.abr > 0 {
        options = format!("ABR{}", l.abr);
    } else if bitrate > 0.0 {
        options = if mode == "cbr" {
            format!("CBR{}", php_round(bitrate / 1000.0))
        } else {
            mode.to_uppercase()
        };
    }
    if l.bitrate_min > 0 {
        options.push_str(&format!(" -b{}", l.bitrate_min));
    }
    if l.nogap {
        options.push_str(" --nogap");
    }
    if l.lowpass != 0 {
        let mut parts: Vec<String> = options.splitn(4, ' ').map(String::from).collect();
        if parts[0] == "--r3mix" {
            parts.resize(2, String::new());
            parts[1] = "r3mix".into();
        }
        if matches!(parts[0].as_str(), "--preset" | "--alt-preset" | "--r3mix") {
            if parts.get(1).map(String::as_str) == Some("fast") {
                let next = parts.get(2).cloned().unwrap_or_default();
                parts[1] = format!("fast {next}");
            }
            let name = parts.get(1).map(String::as_str).unwrap_or_default();
            let expected = match name {
                "insane" => matches!(l.lowpass, 20500 | 20600),
                "medium" | "fast medium" => l.lowpass == 18000,
                "extreme" | "fast extreme" => matches!(l.lowpass, 19500 | 19600),
                "standard" | "fast standard" => l.lowpass == 19000,
                "r3mix" => matches!(l.lowpass, 19500 | 19600 | 18000),
                _ => true,
            };
            let named = matches!(
                name,
                "portable"
                    | "medium"
                    | "standard"
                    | "extreme"
                    | "insane"
                    | "fast portable"
                    | "fast medium"
                    | "fast standard"
                    | "fast extreme"
                    | "fast insane"
                    | "r3mix"
            );
            if named
                && !expected
                && l.lowpass < 22050
                && php_round(l.lowpass as f64 / 1000.0) < php_round(sample_rate as f64 / 2000.0)
            {
                options.push_str(&format!(" --lowpass {}", l.lowpass));
            }
        }
    }
    let resample = format!(" --resample {sample_rate}");
    if (sample_rate == 44100 && l.source_freq != 1) || (sample_rate == 48000 && l.source_freq != 2)
    {
        options.push_str(&resample);
    } else if sample_rate < 44100 && l.source_freq != 0 {
        let parts: Vec<&str> = options.splitn(4, ' ').collect();
        let add = match parts[0] {
            "--preset" | "--alt-preset" => {
                let name = parts.get(1).copied().unwrap_or_default();
                match name {
                    "fast" | "portable" | "medium" | "standard" | "extreme" | "insane" => true,
                    _ => !matches!(
                        (name, sample_rate),
                        ("phon+/lw/mw-eu/sw", 16000)
                            | ("mw-us", 24000 | 32000 | 16000)
                            | ("phone", 16000 | 11025)
                            | ("radio", 32000)
                            | ("fm/radio", 32000)
                            | ("fm", 32000)
                            | ("voice", 32000)
                    ),
                }
            }
            _ => true,
        };
        if add {
            options.push_str(&resample);
        }
    }
    if options.is_empty() && bitrate > 0.0 && !mode.is_empty() {
        options = mode.to_uppercase();
    }
    options
}

pub fn read_audio_metadata(data: &[u8]) -> Result<Vec<(&'static str, AudioValue)>, MediaError> {
    let mut invalid = false;
    let meta = read_audio_metadata_inner(data, &mut invalid)?;
    // wp_update_attachment_metadata() fails on invalid UTF-8: nothing is saved.
    Ok(if invalid { Vec::new() } else { meta })
}

fn read_audio_metadata_inner(
    data: &[u8],
    invalid: &mut bool,
) -> Result<Vec<(&'static str, AudioValue)>, MediaError> {
    let (offset, comments) = id3v2(data)?;
    let full = data;
    let data = &data[offset..];
    if full.len() < 170 {
        // getID3's trailing-tag probes seek to 170 bytes before the end; on
        // a shorter file that throws, analyze() records only the error, and
        // only the file size survives.
        if data.is_empty() {
            return unsupported("empty files");
        }
        return Ok(vec![("filesize", AudioValue::Int(full.len() as i64))]);
    }
    // A trailing ID3v1 tag ends the audio data; its fields are the comments
    // when the ID3v2 tag gave none (wp_add_id3_tag_data() stops at the first
    // of id3v2 and id3v1 with comments).
    let v1 = id3v1_raw(full, offset)?.map(|(tags, bad)| {
        // Only the comments that win (no ID3v2 ones) reach the metadata.
        *invalid = bad && comments.is_empty();
        tags
    });
    let data = if v1.is_some() {
        &data[..data.len() - 128]
    } else {
        data
    };
    let ape = strip_ape_tag(data, full, v1.is_some())?;
    let data = if ape.len() == data.len() {
        strip_lyrics3_tag(data, full, v1.is_some())?
    } else {
        ape
    };
    let comments = match v1 {
        Some(tags) if comments.is_empty() => tags,
        _ => comments,
    };
    let header = data.get(..4).unwrap_or_default();
    let first = frame(header)?;
    // The Xing/Info or VBRI header follows the side information.
    let side_info = if first.channels == 1 { 17 } else { 32 };
    let marker = data.get(4 + side_info..8 + side_info).unwrap_or_default();
    // Fraunhofer's VBRI header sits at a fixed offset and wins over Xing.
    let vbri = if data.get(36..40) == Some(b"VBRI") {
        Some(vbri_header(data, &first)?)
    } else {
        None
    };
    let xing = vbri.is_none() && (marker == b"Xing" || marker == b"Info");
    // The frames' bitrates in stream order; without a Xing/Info header
    // bitrate must stay constant, while padding (head[2] & 0x02, toggled on
    // 44.1 kHz streams) and Joint Stereo mode extension (head[3] & 0x30) may
    // legitimately vary per frame.
    let mut bitrates = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let head = data.get(at..at + 4).unwrap_or_default();
        let this = frame(head)?;
        let same = if xing || vbri.is_some() {
            // Bitrate, padding, and mode extension may differ between frames.
            head[0] == header[0]
                && head[1] == header[1]
                && head[2] & 0x0d == header[2] & 0x0d
                && head[3] & !0x30 == header[3] & !0x30
        } else {
            // Constant bitrate: padding and mode extension may still vary.
            head[0] == header[0]
                && head[1] == header[1]
                && head[2] & 0xfd == header[2] & 0xfd
                && head[3] & !0x30 == header[3] & !0x30
        };
        if !same {
            return unsupported("streams with differing frame headers");
        }
        at += this.length;
        bitrates.push(this.bitrate);
    }
    if at != data.len() {
        return unsupported("streams whose frames do not tile the file");
    }
    let lame = if xing {
        lame_tag(data, 4 + side_info, &first)?
    } else {
        None
    };
    let lame_at = 4 + side_info + 120;
    // In PHP getID3 (module.audio.mp3.php:104), LAME strings embedded in CBR
    // frame padding are ignored when there is no Xing/Info header, and only
    // scanned in the last frame when an incomplete LAME header version doesn't
    // end in a digit or ')'.
    let lame_needs_tail_scan = lame.as_ref().is_some_and(|l| {
        l.encoder.starts_with(b"LAME3.")
            && !l
                .encoder
                .last()
                .is_some_and(|b| b.is_ascii_digit() || *b == b')')
    });
    if data.windows(4).enumerate().any(|(i, w)| {
        (lame_needs_tail_scan && w == b"LAME" && i != lame_at) || w == b"TAG+" || w == b"APET"
    }) || data.len() >= 128 && &data[data.len() - 128..data.len() - 125] == b"TAG"
    {
        return unsupported("tags and encoder headers");
    }
    let compression = |bitrate: f64| bitrate / (first.channels * first.sample_rate * 16) as f64;
    let (bitrate_mode, encoder_options, playtime, compression_ratio);
    let mut bitrate_value = AudioValue::Int(first.bitrate);
    if xing {
        let at = 4 + side_info;
        let flags = u32::from_be_bytes(data[at + 4..at + 8].try_into().unwrap());
        let mut fields = at + 8;
        let mut word = |present: bool| -> Result<Option<u32>, MediaError> {
            if !present {
                return Ok(None);
            }
            let bytes = data
                .get(fields..fields + 4)
                .filter(|_| fields + 4 <= first.length);
            fields += 4;
            match bytes {
                Some(b) => Ok(Some(u32::from_be_bytes(b.try_into().unwrap()))),
                None => unsupported("truncated Xing headers"),
            }
        };
        let frames = word(flags & 1 != 0)?;
        let bytes = word(flags & 2 != 0)?;
        let frames = match frames {
            Some(n) if n > 0 => f64::from(n),
            _ => return unsupported("Xing headers without a frame count"),
        };
        if bytes.is_some_and(|n| n == 0 || n as usize != data.len()) {
            return unsupported("Xing headers whose byte count differs from the stream");
        }
        // $used_filesize / VBR_frames, the MPEG audio portion being the whole
        // stream after the ID3v2 tag.
        let frame_length = (bytes.map_or(data.len(), |n| n as usize) as f64) / frames;
        let channels = first.channels as f64;
        let mut value = frame_length * first.sample_rate as f64 * (2.0 / channels) / 144.0;
        // A LAME tag names the mode; a bare header is "vbr" until proven CBR.
        let mut mode = lame.as_ref().map_or("vbr", |l| l.mode);
        // "LAME CBR": the first frame's bitrate, snapped to a standard one.
        let cbr_value = lame
            .as_ref()
            .filter(|l| l.raw_method == 1)
            .map(|_| closest_standard_bitrate(first.bitrate));
        if let (Some(n), true) = (bytes, matches!(mode, "vbr" | "abr")) {
            // VBR_bitrate: ( bytes / frames * 8 ) * ( sample_rate / 1152 ).
            let vbr = (f64::from(n) / frames) * 8.0 * (first.sample_rate as f64 / 1152.0);
            if vbr > 0.0 {
                value = vbr;
            }
            // RecursiveFrameScanning(): a "vbr" stream whose next 50 frames
            // all have one bitrate within 1% of the header's is treated as CBR.
            let mut seen: Vec<i64> = bitrates.iter().skip(1).take(50).copied().collect();
            seen.sort_unstable();
            seen.dedup();
            if let [only] = seen[..] {
                let deviation = (vbr - only as f64).abs() / only as f64;
                if mode == "vbr" && vbr > 0.0 && deviation < 0.01 {
                    mode = "cbr";
                }
            }
        }
        if let Some(standard) = cbr_value {
            value = standard as f64;
            bitrate_value = AudioValue::Int(standard);
        } else {
            bitrate_value = AudioValue::Float(value);
        }
        bitrate_mode = mode;
        encoder_options = match &lame {
            Some(l) => lame_encoder_options(l, mode, value, first.sample_rate),
            None if mode == "cbr" => format!("CBR{}", (value / 1000.0).round() as i64),
            None => "VBR".to_string(),
        };
        // The header frame is not part of the original encoding.
        let audio = (data.len() as i64 - frame_length.floor() as i64) as f64;
        playtime = audio * 8.0 / value;
        compression_ratio = compression(value);
    } else if let Some(v) = &vbri {
        // VBR_bitrate needs both the stream's frame and byte counts; without
        // it the first frame's bitrate stands.
        let mut mode = "vbr";
        let mut value = first.bitrate as f64;
        if v.frames > 0 && v.bytes > 0 {
            let vbr = (f64::from(v.bytes) / f64::from(v.frames))
                * 8.0
                * (first.sample_rate as f64 / 1152.0);
            if vbr > 0.0 {
                value = vbr;
                bitrate_value = AudioValue::Float(vbr);
                // RecursiveFrameScanning(): see the Xing branch.
                let mut seen: Vec<i64> = bitrates.iter().skip(1).take(50).copied().collect();
                seen.sort_unstable();
                seen.dedup();
                if let [only] = seen[..]
                    && (vbr - only as f64).abs() / (only as f64) < 0.01
                {
                    mode = "cbr";
                }
            }
        }
        bitrate_mode = mode;
        encoder_options = if v.quality != 0 {
            format!("VBR q{}", v.quality)
        } else if mode == "cbr" {
            format!("CBR{}", (value / 1000.0).round() as i64)
        } else {
            "VBR".to_string()
        };
        // The header frame is not part of the original encoding.
        playtime = (data.len() - first.length) as f64 * 8.0 / value;
        compression_ratio = compression(value);
    } else {
        let bitrate = first.bitrate as f64;
        bitrate_mode = "cbr";
        encoder_options = format!("CBR{}", (bitrate / 1000.0).ceil() as i64);
        // ( avdataend - avdataoffset ) * 8 / bitrate.
        playtime = (data.len() as f64) * 8.0 / bitrate;
        compression_ratio = compression(bitrate);
    }
    let mut out = vec![
        ("dataformat", AudioValue::Text("mp3".into())),
        ("channels", AudioValue::Int(first.channels)),
        ("sample_rate", AudioValue::Int(first.sample_rate)),
        ("bitrate", bitrate_value),
    ];
    // The VBRI branch names the codec before the channel mode is read.
    if vbri.is_some() {
        out.push(("codec", AudioValue::Text("Fraunhofer".into())));
    }
    out.extend([
        ("channelmode", AudioValue::Text(first.channelmode.into())),
        ("bitrate_mode", AudioValue::Text(bitrate_mode.into())),
    ]);
    if let Some(l) = &lame {
        out.push(("codec", AudioValue::Text("LAME".into())));
        out.push((
            "encoder",
            AudioValue::Text(String::from_utf8_lossy(&l.encoder).into_owned()),
        ));
    }
    out.extend([
        ("lossless", AudioValue::Bool(false)),
        ("encoder_options", AudioValue::Text(encoder_options)),
        ("compression_ratio", AudioValue::Float(compression_ratio)),
        ("fileformat", AudioValue::Text("mp3".into())),
        ("filesize", AudioValue::Int(full.len() as i64)),
        ("mime_type", AudioValue::Text("audio/mpeg".into())),
        ("length", AudioValue::Int(playtime.round() as i64)),
        (
            "length_formatted",
            AudioValue::Text(playtime_string(playtime)),
        ),
    ]);
    // wp_add_id3_tag_data(): the id3v2 comments (first value of each).
    // Every list is non-empty; `length` is skipped and an existing key keeps
    // its place.
    for (name, value) in comments {
        if name == "length" {
            continue;
        }
        match out.iter_mut().find(|(n, _)| *n == name) {
            Some(slot) => slot.1 = AudioValue::Text(value),
            None => out.push((name, AudioValue::Text(value))),
        }
    }
    Ok(out)
}

/// An MP4 atom: its type and payload.
type Atom<'a> = ([u8; 4], &'a [u8]);

/// The atoms of an MP4 file: (type, payload) pairs.
fn atoms(data: &[u8]) -> Result<Vec<Atom<'_>>, MediaError> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let Some(head) = data.get(at..at + 8) else {
            return unsupported("truncated MP4 atoms");
        };
        let size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        if size < 8 || at + size > data.len() {
            return unsupported("MP4 atoms with extended or invalid sizes");
        }
        out.push((
            [head[4], head[5], head[6], head[7]],
            &data[at + 8..at + size],
        ));
        at += size;
    }
    Ok(out)
}

fn be32(data: &[u8], at: usize) -> Result<u32, MediaError> {
    match data.get(at..at + 4) {
        Some(b) => Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]])),
        None => unsupported("truncated MP4 headers"),
    }
}

/// Exactly the atoms `allowed` (each at most once, `required` present).
fn children<'a>(
    data: &'a [u8],
    allowed: &[&str],
    required: &[&str],
) -> Result<Vec<Atom<'a>>, MediaError> {
    let list = atoms(data)?;
    for (kind, _) in &list {
        let name = std::str::from_utf8(kind).unwrap_or("");
        if !allowed.contains(&name) || list.iter().filter(|(k, _)| k == kind).count() > 1 {
            return unsupported("MP4 files with other atom layouts");
        }
    }
    for name in required {
        if !list.iter().any(|(k, _)| k == name.as_bytes()) {
            return unsupported("MP4 files with other atom layouts");
        }
    }
    Ok(list)
}

fn child<'a>(list: &[Atom<'a>], name: &str) -> Option<&'a [u8]> {
    list.iter()
        .find(|(k, _)| k == name.as_bytes())
        .map(|(_, payload)| *payload)
}

/// The handler type (`vide`, `soun`, ...) of a `trak` atom's payload.
fn track_handler(trak: &[u8]) -> Result<[u8; 4], MediaError> {
    let trak = children(trak, &["tkhd", "edts", "mdia"], &["tkhd", "mdia"])?;
    let mdia = children(
        child(&trak, "mdia").unwrap_or_default(),
        &["mdhd", "hdlr", "minf"],
        &["mdhd", "hdlr", "minf"],
    )?;
    match child(&mdia, "hdlr").and_then(|h| h.get(8..12)) {
        Some(b) => Ok([b[0], b[1], b[2], b[3]]),
        None => unsupported("truncated MP4 headers"),
    }
}

/// The `stbl` children of a track whose handler is known, and its `tkhd`.
fn track_tables<'a>(
    trak: &'a [u8],
    media_header: &str,
    optional: &[&str],
) -> Result<(&'a [u8], Vec<Atom<'a>>), MediaError> {
    let trak = children(trak, &["tkhd", "edts", "mdia"], &["tkhd", "mdia"])?;
    let tkhd = child(&trak, "tkhd").unwrap_or_default();
    if tkhd.first() != Some(&0) {
        return unsupported("version 1 track headers");
    }
    let mdia = children(
        child(&trak, "mdia").unwrap_or_default(),
        &["mdhd", "hdlr", "minf"],
        &["mdhd", "hdlr", "minf"],
    )?;
    let minf = children(
        child(&mdia, "minf").unwrap_or_default(),
        &[media_header, "dinf", "stbl"],
        &[media_header, "stbl"],
    )?;
    let mut allowed = vec!["stsd", "stts", "stsc", "stsz", "stco"];
    allowed.extend_from_slice(optional);
    let stbl = children(
        child(&minf, "stbl").unwrap_or_default(),
        &allowed,
        &["stsd", "stts", "stsc", "stsz", "stco"],
    )?;
    Ok((tkhd, stbl))
}

/// The width and height of an H.264 video track: getID3 takes the sample
/// entry's size over the track header's (`tkhd` holds the display size of a
/// rotated phone clip), and the rotation matrix is not used by WordPress.
fn video_track(trak: &[u8]) -> Result<(i64, i64), MediaError> {
    let (_tkhd, stbl) = track_tables(trak, "vmhd", &["stss", "ctts"])?;
    let stsd = child(&stbl, "stsd").unwrap_or_default();
    // One sample entry: size, 'avc1', then the visual sample entry fields.
    if be32(stsd, 4)? != 1 || stsd.get(12..16) != Some(b"avc1") {
        return unsupported("MP4 tracks other than one H.264 sample entry");
    }
    let (Some(w), Some(h)) = (stsd.get(40..42), stsd.get(42..44)) else {
        return unsupported("truncated MP4 headers");
    };
    let width = i64::from(u16::from_be_bytes([w[0], w[1]]));
    let height = i64::from(u16::from_be_bytes([h[0], h[1]]));
    if width == 0 || height == 0 {
        return unsupported("MP4 tracks without a sample size");
    }
    Ok((width, height))
}

/// Skips an `esds` descriptor's tag and its variable-length size.
fn esds_descriptor(esds: &[u8], at: &mut usize, tag: u8) -> Result<(), MediaError> {
    if esds.get(*at) != Some(&tag) {
        return unsupported("esds atoms without the expected descriptors");
    }
    *at += 1;
    for _ in 0..5 {
        let Some(&b) = esds.get(*at) else {
            return unsupported("truncated MP4 headers");
        };
        *at += 1;
        if b & 0x80 == 0 {
            break;
        }
    }
    Ok(())
}

/// What getID3 reads from an AAC (`mp4a`) audio track.
struct AacTrack {
    channels: u16,
    bits_per_sample: u16,
    sample_rate: f64,
    bitrate: u32,
}

/// One `mp4a` sample entry with an `esds` atom (and a `btrt` one), as getID3 reads it:
/// channels, bit depth and rate from the entry, the average bitrate from
/// the elementary stream descriptor.
fn audio_track(trak: &[u8]) -> Result<AacTrack, MediaError> {
    let (_, stbl) = track_tables(trak, "smhd", &["sgpd", "sbgp"])?;
    let stsd = child(&stbl, "stsd").unwrap_or_default();
    if be32(stsd, 4)? != 1 || stsd.get(12..16) != Some(b"mp4a") {
        return unsupported("MP4 tracks other than one AAC sample entry");
    }
    let entry_size = be32(stsd, 8)? as usize;
    if entry_size != stsd.len().saturating_sub(8) || entry_size < 36 {
        return unsupported("truncated MP4 headers");
    }
    // Version 0 entries from a null vendor, no compression, no packet size.
    let fixed = |at: usize| {
        stsd.get(at..at + 2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]))
    };
    if fixed(24) != Some(0)
        || fixed(26) != Some(0)
        || stsd.get(28..32) != Some(&[0; 4])
        || fixed(36) != Some(0)
        || fixed(38) != Some(0)
    {
        return unsupported("MP4 audio entries other than version 0");
    }
    let (Some(channels), Some(bits_per_sample)) = (fixed(32), fixed(34)) else {
        return unsupported("truncated MP4 headers");
    };
    let sample_rate =
        f64::from(fixed(40).unwrap_or(0)) + f64::from(fixed(42).unwrap_or(0)) / 65536.0;
    let subs = children(
        stsd.get(44..).unwrap_or_default(),
        &["esds", "btrt"],
        &["esds"],
    )?;
    let esds = child(&subs, "esds").unwrap_or_default();
    // version/flags, ES_Descr (0x03) with no dependency, URL or OCR flags,
    // DecoderConfigDescr (0x04): object type, stream type, buffer size,
    // maximum and average bitrate.
    let mut at = 4;
    esds_descriptor(esds, &mut at, 0x03)?;
    if esds.get(at + 2) != Some(&0) {
        return unsupported("esds stream dependency, URL or OCR flags");
    }
    at += 3;
    esds_descriptor(esds, &mut at, 0x04)?;
    let bitrate = be32(esds, at + 9)?;
    if channels == 0 || sample_rate == 0.0 || bits_per_sample == 0 || bitrate == 0 {
        return unsupported("MP4 audio entries without rate, channels or bitrate");
    }
    Ok(AacTrack {
        channels,
        bits_per_sample,
        sample_rate,
        bitrate,
    })
}

/// Whether `data` starts like the MP4 files read_video_metadata accepts,
/// for fileinfo's "ISO Media, MP4 Base Media v1" (video/mp4).
pub fn is_isom_mp4(data: &[u8]) -> bool {
    data.get(4..12) == Some(b"ftypisom")
}

/// wp_read_video_metadata( $file ) without its filter, for an untagged
/// ISO Base Media (isom) file with one H.264 video track and no audio, as
/// getID3's quicktime module reads it: playtime from the movie header,
/// the bitrate from the media data size, the track's dimensions and the
/// movie header's creation time.
pub fn read_video_metadata(data: &[u8]) -> Result<Vec<(&'static str, AudioValue)>, MediaError> {
    if !is_isom_mp4(data) {
        return unsupported("video files other than isom MP4");
    }
    let top = atoms(data)?;
    let names: Vec<&[u8]> = top.iter().map(|(k, _)| k.as_slice()).collect();
    let layout_ok = matches!(
        names.as_slice(),
        [b"ftyp", b"moov", b"mdat"]
            | [b"ftyp", b"moov", b"free", b"mdat"]
            | [b"ftyp", b"mdat", b"moov"]
            | [b"ftyp", b"free", b"mdat", b"moov"]
    );
    if !layout_ok {
        return unsupported("MP4 files with other top-level layouts");
    }
    let moov = child(&top, "moov").unwrap_or_default();
    let mdat = child(&top, "mdat").unwrap_or_default();
    let movie = atoms(moov)?;
    let count = |name: &[u8]| movie.iter().filter(|(k, _)| k == name).count();
    let known = movie
        .iter()
        .all(|(k, _)| matches!(k.as_slice(), b"mvhd" | b"trak" | b"udta"));
    if !known || count(b"mvhd") != 1 || count(b"udta") > 1 || !(1..=2).contains(&count(b"trak")) {
        return unsupported("MP4 files with other atom layouts");
    }
    if let Some(udta) = child(&movie, "udta") {
        // Only an empty iTunes metadata box (an mdir handler, no items).
        let meta = children(udta, &["meta"], &["meta"])?;
        let meta = child(&meta, "meta").unwrap_or_default();
        let inner = children(
            meta.get(4..).unwrap_or_default(),
            &["hdlr", "ilst"],
            &["hdlr"],
        )?;
        if child(&inner, "hdlr").and_then(|h| h.get(8..12)) != Some(b"mdir") {
            return unsupported("MP4 user data");
        }
        // iTunes-style items (ffmpeg's encoder tag, title, artist, ...): each
        // a list of `data` atoms (plus `mean`/`name` for `----` items). The
        // tags land in getID3's quicktime comments, which
        // wp_read_video_metadata() never copies, so they do not change the
        // result.
        if let Some(items) = child(&inner, "ilst") {
            for (_, item) in atoms(items)? {
                let parts = atoms(item)?;
                let tidy = !parts.is_empty()
                    && parts.iter().all(|(k, body)| {
                        matches!(k.as_slice(), b"data" | b"mean" | b"name") && body.len() >= 4
                    });
                if !tidy {
                    return unsupported("MP4 user data");
                }
            }
        }
    }
    let mvhd = child(&movie, "mvhd").unwrap_or_default();
    if mvhd.first() != Some(&0) {
        return unsupported("version 1 movie headers");
    }
    let creation = i64::from(be32(mvhd, 4)?);
    let time_scale = be32(mvhd, 12)?;
    let duration = be32(mvhd, 16)?;
    if time_scale == 0 || duration == 0 {
        return unsupported("MP4 files without a duration");
    }
    let mut video = None;
    let mut audio = None;
    for (_, payload) in movie.iter().filter(|(k, _)| k == b"trak") {
        match &track_handler(payload)? {
            b"vide" if video.is_none() => video = Some(video_track(payload)?),
            b"soun" if audio.is_none() => audio = Some(audio_track(payload)?),
            _ => return unsupported("MP4 tracks other than one video and one audio track"),
        }
    }
    let Some((width, height)) = video else {
        return unsupported("MP4 tracks other than video");
    };
    let playtime = f64::from(duration) / f64::from(time_scale);
    // ( avdataend - avdataoffset ) * 8 / playtime_seconds; with an audio
    // track the video's share is what the audio bitrate leaves.
    // getID3 takes the data from the media data atom's payload to the end of
    // the file, so a movie atom after it counts too.
    let mdat_start = (mdat.as_ptr() as usize).saturating_sub(data.as_ptr() as usize);
    let bitrate = data.len().saturating_sub(mdat_start) as f64 * 8.0 / playtime;
    let video_bitrate = match &audio {
        None => bitrate as i64,
        Some(a) if bitrate > f64::from(a.bitrate) => (bitrate - f64::from(a.bitrate)) as i64,
        Some(_) => return unsupported("MP4 files whose audio bitrate exceeds the file's"),
    };
    let mut out = Vec::new();
    if video_bitrate != 0 {
        out.push(("bitrate", AudioValue::Int(video_bitrate)));
    }
    out.push(("filesize", AudioValue::Int(data.len() as i64)));
    // An mp4a audio track makes getID3 call the file MP4.
    let mime = if audio.is_some() {
        "video/mp4"
    } else {
        "video/quicktime"
    };
    out.push(("mime_type", AudioValue::Text(mime.into())));
    out.push(("length", AudioValue::Int(playtime.round() as i64)));
    out.push((
        "length_formatted",
        AudioValue::Text(playtime_string(playtime)),
    ));
    out.push(("width", AudioValue::Int(width)));
    out.push(("height", AudioValue::Int(height)));
    out.push(("fileformat", AudioValue::Text("mp4".into())));
    out.push(("dataformat", AudioValue::Text("quicktime".into())));
    out.push(("codec", AudioValue::Text("H.264/MPEG-4 AVC".into())));
    if let Some(a) = audio {
        let channelmode = match a.channels {
            1 => Some("mono"),
            2 => Some("stereo"),
            _ => None,
        };
        let ratio = f64::from(a.bitrate)
            / (f64::from(a.channels) * a.sample_rate * f64::from(a.bits_per_sample));
        let mut fields = vec![
            ("dataformat", AudioValue::Text("mp4".into())),
            ("bitrate", AudioValue::Int(i64::from(a.bitrate))),
            ("codec", AudioValue::Text("ISO/IEC 14496-3 AAC".into())),
            ("sample_rate", AudioValue::Float(a.sample_rate)),
            ("channels", AudioValue::Int(i64::from(a.channels))),
            (
                "bits_per_sample",
                AudioValue::Int(i64::from(a.bits_per_sample)),
            ),
            ("lossless", AudioValue::Bool(false)),
        ];
        if let Some(mode) = channelmode {
            fields.push(("channelmode", AudioValue::Text(mode.into())));
        }
        fields.push(("compression_ratio", AudioValue::Float(ratio)));
        out.push(("audio", AudioValue::Array(fields)));
    }
    // wp_get_media_creation_timestamp(): the Mac-epoch creation time.
    out.push((
        "created_timestamp",
        AudioValue::Int(creation - 2_082_844_800),
    ));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aac_video() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
        let mono = std::fs::read(format!("{dir}64x48-aac-mono.mp4")).unwrap();
        let meta = read_video_metadata(&mono).unwrap();
        let text = |s: &str| AudioValue::Text(s.into());
        assert_eq!(meta[0], ("bitrate", AudioValue::Int(16471)));
        let audio = meta.iter().find(|(k, _)| *k == "audio").unwrap();
        let AudioValue::Array(audio) = &audio.1 else {
            panic!("audio is an array")
        };
        assert_eq!(audio[0], ("dataformat", text("mp4")));
        assert_eq!(audio[1], ("bitrate", AudioValue::Int(66065)));
        assert_eq!(audio[3], ("sample_rate", AudioValue::Float(44100.0)));
        assert_eq!(audio[7], ("channelmode", text("mono")));
        let stereo = std::fs::read(format!("{dir}320x240-aac-stereo.mp4")).unwrap();
        assert!(read_video_metadata(&stereo).is_ok());
    }

    #[test]
    fn tagged_video() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
        for name in [
            "64x48-lavf",
            "64x48-tags",
            "96x64-tail-tags",
            "64x48-aac-tags",
        ] {
            let data = std::fs::read(format!("{dir}{name}.mp4")).unwrap();
            assert!(read_video_metadata(&data).is_ok(), "{name}");
        }
    }

    #[test]
    fn rotated_video() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
        for name in ["64x48-rot90", "64x48-rot180", "64x48-portrait"] {
            let data = std::fs::read(format!("{dir}{name}.mp4")).unwrap();
            let meta = read_video_metadata(&data).unwrap();
            assert!(meta.contains(&("width", AudioValue::Int(64))), "{name}");
            assert!(meta.contains(&("height", AudioValue::Int(48))), "{name}");
        }
    }

    #[test]
    fn playtime_strings() {
        assert_eq!(playtime_string(0.990375), "0:01");
        assert_eq!(playtime_string(61.4), "1:01");
        assert_eq!(playtime_string(3725.0), "1:02:05");
    }

    #[test]
    fn cbr_stream() {
        let data = [&[0xff, 0xfb, 0x90, 0x00][..], &[0; 413]]
            .concat()
            .repeat(38);
        let meta = read_audio_metadata(&data).unwrap();
        assert_eq!(meta[3], ("bitrate", AudioValue::Int(128_000)));
        assert_eq!(
            meta[13],
            ("length_formatted", AudioValue::Text("0:01".into()))
        );
        assert!(read_audio_metadata(&data[..data.len() - 1]).is_err());
        let short = read_audio_metadata(&data[..144]).unwrap();
        assert_eq!(short, vec![("filesize", AudioValue::Int(144))]);
    }

    /// A 128-byte ID3v1 tag.
    fn v1_tag(fields: [&[u8]; 5], genre: u8, track: Option<u8>) -> Vec<u8> {
        let pad = |b: &[u8], n: usize| {
            let mut v = b.to_vec();
            v.resize(n, 0);
            v
        };
        let mut tag = b"TAG".to_vec();
        for (field, n) in fields[..4].iter().zip([30, 30, 30, 4]) {
            tag.extend(pad(field, n));
        }
        match track {
            Some(t) => {
                tag.extend(pad(fields[4], 28));
                tag.extend([0, t]);
            }
            None => tag.extend(pad(fields[4], 30)),
        }
        tag.push(genre);
        tag
    }

    #[test]
    fn id3v1_tags() {
        let frames = [&[0xff, 0xfb, 0x90, 0x00][..], &[0; 413]]
            .concat()
            .repeat(38);
        let with = |tag: Vec<u8>| read_audio_metadata(&[frames.clone(), tag].concat());
        let text = |s: &str| AudioValue::Text(s.into());
        // Probed against getID3 1.9: audio fields cover the stream only.
        let meta = with(v1_tag(
            [b"Title", b"Artist", b"Album", b"2020", b"A comment"],
            17,
            None,
        ))
        .unwrap();
        assert_eq!(meta[3], ("bitrate", AudioValue::Int(128_000)));
        assert_eq!(meta[10], ("filesize", AudioValue::Int(15974)));
        assert_eq!(meta[13], ("length_formatted", text("0:01")));
        assert_eq!(
            meta[14..],
            [
                ("title", text("Title")),
                ("artist", text("Artist")),
                ("album", text("Album")),
                ("year", text("2020")),
                ("comment", text("A comment")),
                ("genre", text("Rock")),
            ]
        );
        // ID3v1.1 adds the track number; genre 14 is "R&B".
        let meta = with(v1_tag([b"T", b"", b"", b"1999", b"cm"], 14, Some(7))).unwrap();
        assert_eq!(meta[19], ("track_number", text("7")));
        assert_eq!(meta[20], ("genre", text("R&amp;B")));
        // Empty fields stay empty and the "Unknown" genre adds nothing.
        let meta = with(v1_tag([b"", b"", b"", b"", b""], 255, None)).unwrap();
        assert_eq!(meta.len(), 19);
        assert_eq!(meta[14], ("title", text("")));
        // Unnamed genres, non-ASCII or markup fields and duplicate tags refuse.
        assert!(with(v1_tag([b"x", b"", b"", b"", b""], 200, None)).is_err());
        assert!(with(v1_tag([b"a\x01", b"", b"", b"", b""], 0, None)).is_err());
        // Latin-1 bytes are invalid UTF-8: wpdb rejects the metadata, so none
        // is saved (the ID3v2 comments win when present); valid UTF-8 stays.
        assert!(
            with(v1_tag([b"caf\xe9", b"", b"", b"", b""], 0, None))
                .unwrap()
                .is_empty()
        );
        assert!(
            audio_tags(
                &[
                    frames.clone(),
                    v1_tag([b"caf\xe9", b"", b"", b"", b""], 0, None)
                ]
                .concat()
            )
            .is_err()
        );
        let meta = with(v1_tag([b"caf\xc3\xa9", b"", b"", b"", b""], 0, None)).unwrap();
        assert_eq!(meta[14], ("title", text("café")));
        assert!(with(v1_tag([b"<b>", b"", b"", b"", b""], 0, None)).is_err());
        let one = v1_tag([b"x", b"", b"", b"", b""], 0, None);
        assert!(with([one.clone(), one].concat()).is_err());
    }

    /// An MPEG-1 stereo stream led by a header frame carrying `tag`.
    fn xing_stream(tag: &[u8; 4], rates: &[u8], flags: u32, bytes: Option<u32>) -> Vec<u8> {
        let length = |b: u8| {
            144 * [
                0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
            ][usize::from(b)]
                * 1000
                / 44100
        };
        let mut first = vec![0xff, 0xfb, 0x90, 0x00];
        first.extend([0; 32]);
        first.extend(tag);
        first.extend(flags.to_be_bytes());
        let frames = rates.len() as u32 + 1;
        let total = length(9) + rates.iter().map(|r| length(r >> 4)).sum::<usize>();
        first.extend(frames.to_be_bytes());
        first.extend(bytes.unwrap_or(total as u32).to_be_bytes());
        first.resize(length(9), 0);
        let mut data = first;
        for r in rates {
            let mut f = vec![0xff, 0xfb, *r, 0x00];
            f.resize(length(r >> 4), 0);
            data.extend(f);
        }
        data
    }

    #[test]
    fn xing_streams() {
        // Values from getID3 itself.
        let vbr = xing_stream(b"Xing", &[0x90, 0xb0, 0x50, 0xa0].repeat(10), 3, None);
        assert_eq!(vbr.len(), 18147);
        let meta = read_audio_metadata(&vbr).unwrap();
        assert_eq!(meta[3], ("bitrate", AudioValue::Float(135549.23780487807)));
        assert_eq!(meta[5], ("bitrate_mode", AudioValue::Text("vbr".into())));
        assert_eq!(meta[7], ("encoder_options", AudioValue::Text("VBR".into())));
        assert_eq!(
            meta[8],
            ("compression_ratio", AudioValue::Float(0.09605246443089432))
        );
        assert_eq!(meta[12], ("length", AudioValue::Int(1)));
        let cbr = xing_stream(b"Info", &[0x90; 38], 3, None);
        let meta = read_audio_metadata(&cbr).unwrap();
        assert_eq!(meta[3], ("bitrate", AudioValue::Float(127706.25)));
        assert_eq!(meta[5], ("bitrate_mode", AudioValue::Text("cbr".into())));
        assert_eq!(
            meta[7],
            ("encoder_options", AudioValue::Text("CBR128".into()))
        );
        // No byte count, and a count that differs from the stream.
        let bare = xing_stream(b"Xing", &[0x90, 0xb0].repeat(10), 1, None);
        let meta = read_audio_metadata(&bare).unwrap();
        assert_eq!(meta[3], ("bitrate", AudioValue::Float(158185.41666666666)));
        assert!(read_audio_metadata(&xing_stream(b"Xing", &[0x90, 0xb0], 3, Some(5))).is_err());
        assert!(read_audio_metadata(&xing_stream(b"Xing", &[0x90, 0xb0], 0, None)).is_err());
    }

    /// An MPEG-1 stereo stream led by a Fraunhofer VBRI header frame.
    fn vbri_stream(rates: &[u8], quality: u16, bytes: Option<u32>, frames: Option<u32>) -> Vec<u8> {
        let length = |b: u8| {
            144 * [
                0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
            ][usize::from(b)]
                * 1000
                / 44100
        };
        let mut first = vec![0xff, 0xfb, 0x90, 0x00];
        first.extend([0; 32]);
        first.extend(b"VBRI");
        first.extend([0, 1, 0, 0]);
        first.extend(quality.to_be_bytes());
        let total = length(9) + rates.iter().map(|r| length(r >> 4)).sum::<usize>();
        first.extend(bytes.unwrap_or(total as u32).to_be_bytes());
        first.extend(frames.unwrap_or(rates.len() as u32 + 1).to_be_bytes());
        first.extend([0, 0, 0, 1, 0, 1, 0, 1]);
        first.resize(length(9), 0);
        let mut data = first;
        for r in rates {
            let mut f = vec![0xff, 0xfb, *r, 0x00];
            f.resize(length(r >> 4), 0);
            data.extend(f);
        }
        data
    }

    #[test]
    fn vbri_streams() {
        // Values from getID3 itself.
        let rates = [0x90, 0xb0, 0x50, 0xa0].repeat(10);
        let meta = read_audio_metadata(&vbri_stream(&rates, 75, None, None)).unwrap();
        assert_eq!(meta[3], ("bitrate", AudioValue::Float(135549.23780487807)));
        assert_eq!(meta[6], ("bitrate_mode", AudioValue::Text("vbr".into())));
        assert_eq!(meta[4], ("codec", AudioValue::Text("Fraunhofer".into())));
        assert_eq!(
            meta[8],
            ("encoder_options", AudioValue::Text("VBR q75".into()))
        );
        assert_eq!(
            meta[9],
            ("compression_ratio", AudioValue::Float(0.09605246443089432))
        );
        let meta = read_audio_metadata(&vbri_stream(&rates, 0, None, None)).unwrap();
        assert_eq!(meta[8], ("encoder_options", AudioValue::Text("VBR".into())));
        // Constant frames within 1% of the header's bitrate read as CBR.
        let meta = read_audio_metadata(&vbri_stream(&[0x90; 38], 80, None, None)).unwrap();
        assert_eq!(meta[3], ("bitrate", AudioValue::Float(127706.25)));
        assert_eq!(meta[6], ("bitrate_mode", AudioValue::Text("cbr".into())));
        assert_eq!(
            meta[8],
            ("encoder_options", AudioValue::Text("VBR q80".into()))
        );
        // Without a byte count the first frame's bitrate stands.
        let rates = [0x90, 0xb0].repeat(10);
        let meta = read_audio_metadata(&vbri_stream(&rates, 10, Some(0), None)).unwrap();
        assert_eq!(meta[3], ("bitrate", AudioValue::Int(128000)));
        let meta = read_audio_metadata(&vbri_stream(&rates, 10, None, Some(0))).unwrap();
        assert_eq!(meta[3], ("bitrate", AudioValue::Int(128000)));
        let meta = read_audio_metadata(&vbri_stream(&rates, 10, Some(12345), None)).unwrap();
        assert_eq!(meta[3], ("bitrate", AudioValue::Float(180031.25)));
        let meta = read_audio_metadata(&vbri_stream(&rates, 10, None, Some(500))).unwrap();
        assert_eq!(meta[3], ("bitrate", AudioValue::Float(6643.787499999999)));
    }

    #[test]
    fn xing_streams_with_id3v1() {
        // The ID3v1 tag ends the audio data: the stream's own byte count
        // still matches, and the metadata is the untagged stream's plus the
        // tag's comments.
        let tag = v1_tag([b"Title", b"Artist", b"", b"2001", b"Hi"], 17, None);
        for (stream, flags) in [
            (
                xing_stream(b"Xing", &[0x90, 0xb0, 0x50, 0xa0].repeat(10), 3, None),
                3,
            ),
            (xing_stream(b"Info", &[0x90; 38], 3, None), 3),
            (xing_stream(b"Xing", &[0x90, 0xb0].repeat(10), 1, None), 1),
        ] {
            let plain = read_audio_metadata(&stream).unwrap();
            let tagged = read_audio_metadata(&[stream.clone(), tag.clone()].concat()).unwrap();
            let n = plain.len();
            let mut expected: Vec<_> = plain.clone();
            for (name, value) in [
                ("title", "Title"),
                ("artist", "Artist"),
                ("album", ""),
                ("year", "2001"),
                ("comment", "Hi"),
                ("genre", "Rock"),
            ] {
                expected.push((name, AudioValue::Text(value.into())));
            }
            // filesize grows by the tag; bitrate and length are unchanged
            // when the header names its byte count (flags & 2).
            let size = expected.iter().position(|(n, _)| *n == "filesize").unwrap();
            expected[size].1 = AudioValue::Int(stream.len() as i64 + 128);
            assert_eq!(tagged[..n].len(), n, "flags {flags}");
            assert_eq!(tagged, expected, "flags {flags}");
        }
        // A byte count that includes the tag no longer matches the audio data.
        let stream = xing_stream(b"Xing", &[0x90, 0xb0], 3, Some(0));
        assert!(read_audio_metadata(&[stream, tag].concat()).is_err());
    }

    /// An APEv2 tag (optionally with a header) around a few items.
    fn ape_tag(header: bool, version: u32) -> Vec<u8> {
        let item = |k: &[u8], v: &[u8]| {
            [&(v.len() as u32).to_le_bytes()[..], &[0; 4], k, &[0], v].concat()
        };
        let body = [item(b"Title", b"Hello"), item(b"Artist", b"Me")].concat();
        let size = (body.len() + 32) as u32;
        let edge = |flags: u32| {
            [
                b"APETAGEX".as_slice(),
                &version.to_le_bytes(),
                &size.to_le_bytes(),
                &2u32.to_le_bytes(),
                &flags.to_le_bytes(),
                &[0; 8],
            ]
            .concat()
        };
        let top = if header { 0x8000_0000 } else { 0 };
        let head = if header {
            edge(top | 0x2000_0000)
        } else {
            Vec::new()
        };
        [head, body, edge(top | 0x4000_0000)].concat()
    }

    #[test]
    fn ape_tags_end_the_audio_data() {
        let frames = [&[0xff, 0xfb, 0x90, 0x00][..], &[0; 413]]
            .concat()
            .repeat(38);
        let plain = read_audio_metadata(&frames).unwrap();
        let size = plain.iter().position(|(n, _)| *n == "filesize").unwrap();
        let v1 = v1_tag([b"Title", b"", b"", b"", b""], 17, None);
        for header in [true, false] {
            let ape = ape_tag(header, 2000);
            let tagged = read_audio_metadata(&[frames.clone(), ape.clone()].concat()).unwrap();
            let mut expected = plain.clone();
            expected[size].1 = AudioValue::Int((frames.len() + ape.len()) as i64);
            assert_eq!(tagged, expected, "header {header}");
            // An ID3v1 tag behind it adds its comments.
            let both =
                read_audio_metadata(&[frames.clone(), ape.clone(), v1.clone()].concat()).unwrap();
            assert_eq!(both.len(), expected.len() + 6, "header {header}");
            assert_eq!(both[..size], expected[..size]);
        }
        // APEv1 tags and tags bigger than the file refuse.
        assert!(read_audio_metadata(&[frames.clone(), ape_tag(true, 1000)].concat()).is_err());
        let mut big = ape_tag(false, 2000);
        let n = big.len();
        big[n - 20..n - 16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(read_audio_metadata(&[frames, big].concat()).is_err());
    }

    fn lyrics3(version: u8) -> Vec<u8> {
        if version == 1 {
            let mut v = b"LYRICSBEGIN".to_vec();
            v.resize(5100 - 9, b' ');
            v.extend_from_slice(b"LYRICSEND");
            return v;
        }
        let mut body = b"LYRICSBEGINETT00005HelloEAR00002Me".to_vec();
        let size = format!("{:06}", body.len());
        body.extend_from_slice(size.as_bytes());
        body.extend_from_slice(b"LYRICS200");
        body
    }

    #[test]
    fn lyrics3_tags_end_the_audio_data() {
        let frames = [&[0xff, 0xfb, 0x90, 0x00][..], &[0; 413]]
            .concat()
            .repeat(38);
        let plain = read_audio_metadata(&frames).unwrap();
        let size = plain.iter().position(|(n, _)| *n == "filesize").unwrap();
        let v1 = v1_tag([b"Title", b"", b"", b"", b""], 17, None);
        for version in [1, 2] {
            let ly = lyrics3(version);
            let tagged = read_audio_metadata(&[frames.clone(), ly.clone()].concat()).unwrap();
            let mut expected = plain.clone();
            expected[size].1 = AudioValue::Int((frames.len() + ly.len()) as i64);
            assert_eq!(tagged, expected, "version {version}");
            let both =
                read_audio_metadata(&[frames.clone(), ly.clone(), v1.clone()].concat()).unwrap();
            assert_eq!(both.len(), expected.len() + 6, "version {version}");
            assert_eq!(both[..size], expected[..size]);
        }
        // A size field that is not digits, or that points before the tag
        // start, refuses.
        let mut bad = lyrics3(2);
        let n = bad.len();
        bad[n - 15..n - 9].copy_from_slice(b"00ab12");
        assert!(read_audio_metadata(&[frames.clone(), bad].concat()).is_err());
        let mut bad = lyrics3(2);
        bad[n - 15..n - 9].copy_from_slice(b"000010");
        assert!(read_audio_metadata(&[frames, bad].concat()).is_err());
    }

    fn tag(version: u8, frames: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut body = Vec::new();
        for (id, data) in frames {
            body.extend_from_slice(*id);
            body.extend_from_slice(&(data.len() as u32).to_be_bytes());
            body.extend_from_slice(&[0, 0]);
            body.extend_from_slice(data);
        }
        let n = body.len();
        let size = [
            (n >> 21) as u8 & 0x7f,
            (n >> 14) as u8 & 0x7f,
            (n >> 7) as u8 & 0x7f,
            n as u8 & 0x7f,
        ];
        [b"ID3".as_slice(), &[version, 0, 0], &size, &body].concat()
    }

    #[test]
    fn apic_frames_set_the_cover() {
        let png = [
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0,
            0, 0, 5, 0, 0, 0, 3, 8, 2, 0, 0, 0,
        ];
        let frame = |mime: &[u8], desc: &[u8], enc: u8, picture: &[u8]| {
            let term: &[u8] = if enc == 1 { b"\0\0" } else { b"\0" };
            let mut body = vec![enc];
            body.extend_from_slice(mime);
            body.extend_from_slice(&[0, 3]);
            body.extend_from_slice(desc);
            body.extend_from_slice(term);
            body.extend_from_slice(picture);
            body
        };
        let cover = apic_frame(3, &frame(b"image/png", b"Front", 0, &png))
            .unwrap()
            .unwrap();
        assert_eq!((cover.mime, cover.width, cover.height), ("image/png", 5, 3));
        assert_eq!(cover.data, png);
        // Empty picture data sets no image; other bytes are not a picture.
        assert!(
            apic_frame(3, &frame(b"image/png", b"", 0, b""))
                .unwrap()
                .is_none()
        );
        assert!(apic_frame(3, &frame(b"image/png", b"", 0, b"not an image")).is_err());
        assert!(apic_frame(3, &frame(b"image/png", b"", 3, &png)).is_err());
        assert!(
            apic_frame(4, &frame(b"image/png", b"", 3, &png))
                .unwrap()
                .is_some()
        );
        assert!(apic_frame(3, b"\0image/png").is_err());
    }

    #[test]
    fn utf16_values_and_genres() {
        let le = |s: &str| {
            let mut v = vec![1, 0xff, 0xfe];
            v.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
            v.extend([0, 0]);
            v
        };
        let mut be = vec![2];
        be.extend("Caf\u{e9}".encode_utf16().flat_map(u16::to_be_bytes));
        let data = tag(
            3,
            &[
                (b"TIT2", le("Song (Remix)")),
                (b"TPE1", be),
                (b"TCON", [&[0u8][..], b"Rock/pop/funk; Jazz"].concat()),
                (b"TRCK", [&[0u8][..], b"0\x003/12"].concat()),
                (b"TALB", vec![0, b'0']),
            ],
        );
        let tags = audio_tags(&data).unwrap();
        assert_eq!(
            tags,
            vec![
                ("title", "Song (Remix)".to_string()),
                ("artist", "Caf\u{e9}".to_string()),
                ("genre", "Rock".to_string()),
                ("track_number", "3".to_string()),
                ("totaltracks", "12".to_string()),
            ]
        );
        assert_eq!(
            parse_genre(3, "rock/pop/funk").unwrap(),
            ["rock", "Pop/Funk"]
        );
        assert_eq!(parse_genre(4, "A/B").unwrap(), ["A/B"]);
        assert_eq!(parse_genre(3, "17").unwrap(), ["Rock"]);
        assert_eq!(
            parse_genre(3, "(14)Eurodisco").unwrap(),
            ["R&amp;B", "Eurodisco"]
        );
        assert_eq!(
            parse_genre(4, "(51)(39)").unwrap(),
            ["Techno-Industrial", "Noise"]
        );
        assert_eq!(
            parse_genre(3, "(55)((I think...)").unwrap(),
            ["Dream", "(I think...)"]
        );
        assert_eq!(parse_genre(3, "(17)/Pop").unwrap(), ["(17)", "Pop"]);
        assert!(parse_genre(3, "200").is_err());
        assert!(audio_tags(&tag(3, &[(b"TIT2", vec![1, 0xff, 0xfe, 0x00, 0xd8])])).is_err());
    }

    #[test]
    fn other_text_frames() {
        let latin = |t: &str| [&[0u8][..], t.as_bytes()].concat();
        let data = tag(
            4,
            &[
                (b"TPE2", latin("Band")),
                (b"TQQQ", latin("ignored")),
                (b"TLEN", latin("1000")),
                (b"TDRC", latin(" 2021-05-01")),
            ],
        );
        assert_eq!(
            audio_tags(&data).unwrap(),
            vec![
                ("band", "Band".to_string()),
                ("length", "1000".to_string()),
                ("recording_time", " 2021-05-01".to_string()),
                ("year", "2021".to_string()),
            ]
        );
        assert!(audio_tags(&tag(4, &[(b"TXXX", latin("x"))])).is_err());
    }

    #[test]
    fn lyric_terms_and_link_frames() {
        // Probed against the pinned getID3 (module.tag.id3v2.php).
        let u16 = |t: &str| {
            let mut v = vec![0xff, 0xfe];
            for c in t.encode_utf16() {
                v.extend_from_slice(&c.to_le_bytes());
            }
            v
        };
        for version in [3u8, 4] {
            let tags = |frames: &[(&[u8; 4], Vec<u8>)]| audio_tags(&tag(version, frames));
            let one = |id: &'static [u8; 4], data: &[u8], name: &'static str, value: &str| {
                assert_eq!(
                    tags(&[(id, data.to_vec())]).unwrap(),
                    vec![(name, value.to_string())],
                    "{}",
                    String::from_utf8_lossy(id)
                );
            };
            let none = |id: &'static [u8; 4], data: &[u8]| {
                assert!(tags(&[(id, data.to_vec())]).unwrap().is_empty());
            };
            one(b"USER", b"\0engDo not copy", "terms_of_use", "Do not copy");
            one(b"USER", b"\0engTerms\0", "terms_of_use", "Terms");
            one(b"USER", b"\0eng\xe9", "terms_of_use", "\u{e9}");
            one(
                b"USER",
                &[b"\x01eng".to_vec(), u16("H\u{e9}llo"), vec![0, 0]].concat(),
                "terms_of_use",
                "H\u{e9}llo",
            );
            one(
                b"USER",
                b"\0engyright notice. all",
                "terms_of_use",
                "Copyright notice. all",
            );
            none(b"USER", b"\0eng");
            none(b"USER", b"\0en");
            none(b"USER", b"\0eng0");
            assert!(tags(&[(b"USER", vec![])]).is_err());
            assert!(tags(&[(b"USER", b"\x09engx".to_vec())]).is_err());
            // The first non-empty frame is the one WordPress keeps.
            assert_eq!(
                tags(&[
                    (b"USER", b"\0eng".to_vec()),
                    (b"USER", b"\0engsecond".to_vec()),
                    (b"USER", b"\0engthird".to_vec()),
                ])
                .unwrap(),
                vec![("terms_of_use", "second".to_string())]
            );
            one(
                b"USLT",
                b"\0engdesc\0la la la",
                "unsynchronised_lyric",
                "la la la",
            );
            one(b"USLT", b"\0eng\0la la", "unsynchronised_lyric", "la la");
            // Markup characters refuse (wp_kses_post could change them).
            assert!(tags(&[(b"USLT", b"\0eng\0a & b".to_vec())]).is_err());
            none(b"USLT", b"\0eng\0");
            none(b"USLT", b"\0en");
            assert!(tags(&[(b"USLT", b"\0engabc".to_vec())]).is_err());
            one(b"MCDI", b"CDTOC123", "music_cd_identifier", "CDTOC123");
            none(b"MCDI", b"0");
            assert!(tags(&[(b"MCDI", vec![])]).is_err());
            assert!(tags(&[(b"MCDI", vec![0, 1, 2, 3])]).is_err());
            one(
                b"LINK",
                b"TIT2http://example.com/x\0extra",
                "linked_information",
                "http://example.com/x",
            );
            one(b"LINK", b"TIT2h\xe9\0", "linked_information", "h\u{e9}");
            one(b"LINK", b"TIT2http://a", "linked_information", "http");
            none(b"LINK", b"TIT2\0extra");
            none(b"LINK", b"TIT20\0");
            none(b"LINK", b"TIT2");
            assert!(tags(&[(b"LINK", b"TIT".to_vec())]).is_err());
            assert_eq!(
                tags(&[
                    (b"TIT2", b"\0Song".to_vec()),
                    (b"USER", b"\0engTerms".to_vec()),
                    (b"USLT", b"\0eng\0lyr".to_vec()),
                    (b"MCDI", b"ABC".to_vec()),
                    (b"LINK", b"TALBhttp://u\0".to_vec()),
                ])
                .unwrap(),
                vec![
                    ("title", "Song".to_string()),
                    ("terms_of_use", "Terms".to_string()),
                    ("unsynchronised_lyric", "lyr".to_string()),
                    ("music_cd_identifier", "ABC".to_string()),
                    ("linked_information", "http://u".to_string()),
                ]
            );
        }
    }

    #[test]
    fn comment_frames() {
        let comm = |enc: u8, rest: &[u8]| [&[enc][..], b"eng", rest].concat();
        let utf16 = [
            &[0xffu8, 0xfe, 0, 0][..],
            &[0xff, 0xfe, b'H', 0, b'i', 0, 0, 0],
        ]
        .concat();
        let data = tag(
            3,
            &[
                (b"COMM", comm(0, b"desc\x000")),
                (b"COMM", comm(1, &utf16)),
                (b"COMM", comm(0, b"\x00later")),
            ],
        );
        assert_eq!(
            audio_tags(&data).unwrap(),
            vec![("comment", "Hi".to_string())]
        );
        assert_eq!(comment_text(3, b"\x00en").unwrap(), None);
    }

    /// Each case was read back through getID3 (same frames, comments listed).
    #[test]
    fn user_text_and_url_frames() {
        let t = |frames: &[(&[u8; 4], &[u8])]| {
            let frames: Vec<(&[u8; 4], Vec<u8>)> =
                frames.iter().map(|(i, d)| (*i, d.to_vec())).collect();
            audio_tags(&tag(3, &frames)).unwrap()
        };
        let s = |name: &'static str, v: &str| (name, v.to_string());
        assert_eq!(
            t(&[(b"TIT2", b"\0T"), (b"TXXX", b"\0desc\0Hello World ")]),
            vec![s("title", "T"), s("text", "Hello World")]
        );
        // The first TXXX with a non-empty value, whatever its description.
        assert_eq!(
            t(&[
                (b"TXXX", b"\0a\x000"),
                (b"TXXX", b"\0b\0Second"),
                (b"TXXX", b"\0c\0Third")
            ]),
            vec![s("text", "Second")]
        );
        assert_eq!(t(&[(b"TXXX", b"\0\0value")]), vec![s("text", "value")]);
        assert_eq!(t(&[(b"TXXX", b"\0k\0\0value")]), vec![s("text", "value")]);
        assert_eq!(t(&[(b"TXXX", b"\0k\0\x000")]), vec![]);
        assert_eq!(t(&[(b"TXXX", b"\0d\0caf\xe9")]), vec![s("text", "café")]);
        let le = |s: &str| {
            let mut v = vec![0xff, 0xfe];
            v.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
            v
        };
        let wide = [&[1u8][..], &le("desc"), &[0, 0], &le("Café ✓"), &[0, 0]].concat();
        assert_eq!(t(&[(b"TXXX", &wide)]), vec![s("text", "Café ✓")]);
        // UTF-8 needs ID3v2.4.
        let v4 = tag(4, &[(b"TXXX", "\x03desc\0Zoë ✓".as_bytes().to_vec())]);
        assert_eq!(audio_tags(&v4).unwrap(), vec![s("text", "Zoë ✓")]);
        assert_eq!(
            t(&[(b"WXXX", b"\0link\0http://example.org/a?b=1")]),
            vec![s("url_user", "http://example.org/a?b=1")]
        );
        assert_eq!(
            t(&[(b"WXXX", b"\0link\0"), (b"WXXX", b"\0l2\0http://e.org/")]),
            vec![s("url_user", "http://e.org/")]
        );
        assert_eq!(
            t(&[
                (b"WOAF", b"  http://example.org/file  \0"),
                (b"WOAR", b"http://a"),
                (b"WCOP", b"http://c"),
                (b"WPUB", b"http://p"),
                (b"WCOM", b"http://m"),
                (b"WOAS", b"http://s"),
                (b"WORS", b"http://r"),
                (b"WPAY", b"http://y"),
            ]),
            vec![
                s("url_file", "http://example.org/file"),
                s("url_artist", "http://a"),
                s("copyright", "http://c"),
                s("url_publisher", "http://p"),
                s("commercial_information", "http://m"),
                s("url_source", "http://s"),
                s("url_station", "http://r"),
                s("url_payment", "http://y"),
            ]
        );
        // PRIV and unnamed URL frames add nothing.
        assert_eq!(
            t(&[
                (b"PRIV", b"owner\0\x01\x02"),
                (b"PRIV", b"noterm"),
                (b"WQQQ", b"http://x"),
                (b"TIT2", b"\0P")
            ]),
            vec![s("title", "P")]
        );
        assert_eq!(
            t(&[(b"TCOP", b"\0(c) me"), (b"WCOP", b"http://copyright")]),
            vec![
                s("copyright_message", "(c) me"),
                s("copyright", "http://copyright")
            ]
        );
        // UFID, PCNT and POPM add nothing; malformed ones refuse.
        assert_eq!(
            t(&[
                (b"UFID", b"http://x\0\x01\x02"),
                (b"PCNT", b"\0\0\0\x05"),
                (b"POPM", b"a@b.c\0\xff\0\0\0\x09"),
                (b"TIT2", b"\0U")
            ]),
            vec![s("title", "U")]
        );
        assert!(audio_tags(&tag(3, &[(b"POPM", b"noterm".to_vec())])).is_err());
        assert!(audio_tags(&tag(3, &[(b"POPM", b"x\0".to_vec())])).is_err());
        assert!(audio_tags(&tag(3, &[(b"PCNT", Vec::new())])).is_err());
        // RBUF, POSS, ENCR, GRID and (2.4) SEEK add nothing; short ones refuse.
        assert_eq!(
            t(&[
                (b"RBUF", b"\0\x10\0\x01\0\0\0\x09"),
                (b"POSS", b"\x02\0\0\x01\0"),
                (b"ENCR", b"own\0\x05xyz"),
                (b"GRID", b"own\0\x80grp"),
                (b"TIT2", b"\0U")
            ]),
            vec![s("title", "U")]
        );
        assert!(audio_tags(&tag(3, &[(b"RBUF", b"\0\x01".to_vec())])).is_err());
        assert!(audio_tags(&tag(3, &[(b"POSS", b"\x02".to_vec())])).is_err());
        assert!(audio_tags(&tag(3, &[(b"GRID", b"owner".to_vec())])).is_err());
        assert!(audio_tags(&tag(3, &[(b"ENCR", b"owner\0".to_vec())])).is_err());
        assert!(audio_tags(&tag(3, &[(b"SEEK", b"\0\0\0\x01".to_vec())])).is_ok());
        assert!(audio_tags(&tag(4, &[(b"SEEK", b"\0\0".to_vec())])).is_err());
        assert!(audio_tags(&tag(4, &[(b"SEEK", b"\0\0\x10\0".to_vec())])).is_ok());
        // AENC, OWNE, COMR and (2.4) SIGN and ASPI add nothing; short ones refuse.
        assert_eq!(
            t(&[
                (b"AENC", b"own\0\0\x01\0\x02key"),
                (b"OWNE", b"\0USD1.00\x0020201231Seller"),
                (
                    b"COMR",
                    b"\0USD1/EUR2\x0020201231http://x\0\x01Sel\0\0image/png\0\x89P"
                ),
                (b"TIT2", b"\0U")
            ]),
            vec![s("title", "U")]
        );
        assert!(audio_tags(&tag(3, &[(b"AENC", b"own\0\0\x01".to_vec())])).is_err());
        assert!(audio_tags(&tag(3, &[(b"AENC", b"own".to_vec())])).is_err());
        assert!(audio_tags(&tag(3, &[(b"OWNE", b"\0USD1.00\x002020".to_vec())])).is_err());
        assert!(audio_tags(&tag(3, &[(b"OWNE", b"\0USD1.00".to_vec())])).is_err());
        assert!(audio_tags(&tag(3, &[(b"OWNE", b"\x02USD1\x0020201231".to_vec())])).is_err());
        assert!(audio_tags(&tag(4, &[(b"OWNE", b"\x02USD1\x0020201231".to_vec())])).is_ok());
        assert!(
            audio_tags(&tag(
                3,
                &[(b"COMR", b"\0USD1\x0020201231http://x\0\x01S\0".to_vec())]
            ))
            .is_err()
        );
        assert!(
            audio_tags(&tag(
                3,
                &[(
                    b"COMR",
                    b"\x01USD1\x0020201231http://x\0\x01S\0\0m\0".to_vec()
                )]
            ))
            .is_err()
        );
        assert!(audio_tags(&tag(3, &[(b"SIGN", b"\x05sig".to_vec())])).is_ok());
        assert!(audio_tags(&tag(4, &[(b"SIGN", b"\x05sig".to_vec())])).is_ok());
        assert!(audio_tags(&tag(4, &[(b"SIGN", Vec::new())])).is_err());
        let aspi = |points: u8, bits: u8, tail: &[u8]| {
            let mut f = vec![0, 0, 0, 0x10, 0, 0, 1, 0, 0, points, bits];
            f.extend_from_slice(tail);
            f
        };
        assert!(audio_tags(&tag(4, &[(b"ASPI", aspi(3, 8, &[1, 2, 3]))])).is_ok());
        assert!(audio_tags(&tag(4, &[(b"ASPI", aspi(2, 16, &[1, 2, 3, 4]))])).is_ok());
        assert!(audio_tags(&tag(4, &[(b"ASPI", aspi(3, 8, &[1]))])).is_err());
        assert!(audio_tags(&tag(4, &[(b"ASPI", aspi(0, 8, &[]))])).is_ok());
        assert!(audio_tags(&tag(4, &[(b"ASPI", aspi(1, 0, &[]))])).is_err());
        assert!(audio_tags(&tag(3, &[(b"ASPI", aspi(3, 8, &[1, 2, 3]))])).is_ok());
        // 2.3 ignores SEEK, SIGN and ASPI: any non-empty body is fine.
        assert!(audio_tags(&tag(3, &[(b"SEEK", b"\0".to_vec())])).is_ok());
        assert!(audio_tags(&tag(3, &[(b"ASPI", b"\xff".to_vec())])).is_ok());
        assert!(audio_tags(&tag(3, &[(b"SEEK", Vec::new())])).is_err());
        assert!(audio_tags(&tag(3, &[(b"ASPI", Vec::new())])).is_err());
        // ETCO, SYTC, MLLT and RGAD add nothing; empty frames refuse.
        let t4 = |version: u8, frames: &[(&[u8; 4], &[u8])]| {
            let frames: Vec<(&[u8; 4], Vec<u8>)> =
                frames.iter().map(|(i, d)| (*i, d.to_vec())).collect();
            audio_tags(&tag(version, &frames)).unwrap()
        };
        let mllt = |bits: [u8; 2], tail: &[u8]| {
            let mut f = vec![0, 0x10, 0, 0, 4, 0, 0, 3, bits[0], bits[1]];
            f.extend_from_slice(tail);
            f
        };
        for version in [3, 4] {
            assert_eq!(
                t4(
                    version,
                    &[
                        (b"ETCO", b"\x02\x01\0\0\x03\xe8\x02\0\0\x07\xd0"),
                        (b"SYTC", b"\x02\x78\0\0\0\0\xff\x10\0\0\x03\xe8"),
                        (b"RGAD", b"\x3f\x80\0\0\x20\x32\x40\x1e"),
                        (b"TIT2", b"\0U")
                    ]
                ),
                vec![s("title", "U")]
            );
            assert!(audio_tags(&tag(version, &[(b"MLLT", mllt([8, 8], &[1, 2, 3, 4]))])).is_ok());
            assert!(audio_tags(&tag(version, &[(b"MLLT", mllt([0, 0], &[]))])).is_ok());
            assert!(audio_tags(&tag(version, &[(b"MLLT", mllt([0, 0], &[1, 2]))])).is_err());
            assert!(audio_tags(&tag(version, &[(b"MLLT", vec![0, 0x10, 0, 0])])).is_err());
            for id in [b"ETCO", b"SYTC", b"RGAD"] {
                assert!(audio_tags(&tag(version, &[(id, Vec::new())])).is_err());
            }
        }
        // Volume adjustment, equalisation and reverb frames add no comments.
        let ok = |version: u8, id: &[u8; 4], data: &[u8]| {
            audio_tags(&tag(version, &[(id, data.to_vec())])).is_ok()
        };
        assert!(ok(4, b"RVA2", b"track\0\x01\0\x10\x04\x0f"));
        assert!(ok(4, b"RVA2", b"a\0\x01\0\x10\x01\x0f\x02\xff\xf0\x04\x0a"));
        assert!(ok(4, b"RVA2", b"a\0"));
        assert!(!ok(4, b"RVA2", b"abc"));
        assert!(!ok(4, b"RVA2", b"a\0\x01\0\x10\x08\x0f"));
        assert!(!ok(4, b"RVA2", b"a\0\x01\0\x10\x00\x0f"));
        assert!(!ok(4, b"RVA2", b"a\0\x01\0\x10\x01\x0f\x01"));
        assert!(ok(3, b"RVA2", b"track\0\x01\0\x10\x04\x0f"));
        assert!(!ok(3, b"RVA2", b""));
        assert!(ok(3, b"RVAD", b"\x03\x08\x10\x20\x30\x40"));
        assert!(ok(3, b"RVAD", b"\x03\x10\0\x10\0\x20\0\x30\0\x40"));
        assert!(ok(3, b"RVAD", b"\x0f\x08\x10\x20\x30\x40\x50\x60\x70\x80"));
        assert!(ok(
            3,
            b"RVAD",
            b"\x3f\x08\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c"
        ));
        assert!(!ok(3, b"RVAD", b"\x03\x08\x10\x20"));
        assert!(!ok(3, b"RVAD", b"\x03\x00"));
        assert!(!ok(3, b"RVAD", b"\x03"));
        assert!(ok(4, b"RVAD", b"\x03\x08\x10\x20\x30\x40"));
        assert!(ok(4, b"EQU2", b"\x01eq\0"));
        assert!(!ok(4, b"EQU2", b"\0eq\0\0\x64\0\x10\x01\xc8\xff\xf0"));
        assert!(!ok(4, b"EQU2", b"\x01eq\0\0"));
        assert!(!ok(4, b"EQU2", b"\x01eq"));
        assert!(ok(3, b"EQU2", b"\0eq\0\0\x64\0\x10"));
        assert!(ok(3, b"EQUA", b"\x08\x80\x64\x10\x01\xc8\x20"));
        assert!(ok(3, b"EQUA", b"\x10\x80\x64\0\x10\x01\xc8\0\x20"));
        assert!(ok(3, b"EQUA", b"\x08"));
        assert!(!ok(3, b"EQUA", b"\x08\x80\x64\x10\x01"));
        assert!(!ok(3, b"EQUA", b"\0\x80\x64\x01\xc8"));
        assert!(!ok(3, b"EQUA", b""));
        assert!(ok(4, b"EQUA", b"\x08\x80\x64\x10"));
        for version in [3, 4] {
            assert!(ok(
                version,
                b"RVRB",
                b"\0\x10\0\x20\x01\x02\x03\x04\x05\x06\x07\x08"
            ));
            assert!(!ok(version, b"RVRB", b"\0\x10\0\x20\x01"));
        }
        // GEOB, SYLT and CHAP (without sub-frames) add no comments.
        let ok = |version: u8, id: &[u8; 4], data: &[u8]| {
            audio_tags(&tag(version, &[(id, data.to_vec())])).is_ok()
        };
        for version in [3, 4] {
            assert!(ok(version, b"GEOB", b"\0text/plain\0a.txt\0desc\0DATA"));
            assert!(ok(version, b"GEOB", b"\0x\0\0\0\0DATA"));
            assert!(ok(
                version,
                b"GEOB",
                b"\x01x\0\xff\xfea\0\0\0\xff\xfeb\0\0DATA"
            ));
            assert!(!ok(version, b"GEOB", b"\0x\0f\0"));
            assert!(!ok(version, b"GEOB", b"\0x\0f"));
            assert!(!ok(version, b"GEOB", b"\0\0\0\0"));
            assert!(!ok(version, b"GEOB", b"\x01x\0a\0\0"));
            assert!(!ok(version, b"GEOB", b"\x09x\0f\0d\0z"));
            assert!(!ok(version, b"GEOB", b""));
            assert!(ok(version, b"SYLT", b"\0eng\x02\x01d\0hi\0\0\0\x03\xe8"));
            assert!(ok(version, b"SYLT", b"\0eng"));
            assert!(!ok(version, b"SYLT", b"\x09eng\x02\x01d\0hi\0"));
            assert!(!ok(version, b"SYLT", b""));
            assert!(ok(
                version,
                b"CHAP",
                &[b"ch1\0".as_slice(), &[0; 16]].concat()
            ));
            assert!(ok(version, b"CHAP", b"ch1"));
            assert!(!ok(
                version,
                b"CHAP",
                &[b"ch1\0".as_slice(), &[0; 17]].concat()
            ));
            assert!(!ok(version, b"CHAP", b""));
        }
        assert!(ok(4, b"GEOB", b"\x02x\0\0a\0\0\0b\0\0xyz"));
        assert!(!ok(3, b"GEOB", b"\x02x\0\0a\0\0\0b\0\0xyz"));
        assert!(ok(4, b"SYLT", b"\x03eng\x02\x01d\0hi\0"));
        assert!(!ok(3, b"SYLT", b"\x03eng\x02\x01d\0hi\0"));
        // Markup and a missing description terminator refuse.
        assert!(audio_tags(&tag(3, &[(b"TXXX", b"\0k\0a<b".to_vec())])).is_err());
        assert!(audio_tags(&tag(3, &[(b"TXXX", b"\0nodesc".to_vec())])).is_err());
    }

    /// A stream led by a Xing/Info header frame with a LAME tag.
    #[derive(Clone)]
    struct Cfg {
        rates: Vec<[u8; 2]>,
        first: [u8; 2],
        mono: bool,
        tag: &'static [u8; 4],
        version: &'static [u8],
        rev: u8,
        method: u8,
        quality: u8,
        lowpass: u8,
        abrmin: u8,
        flags: u8,
        srcfreq: u8,
        noise: u8,
        stereo: u8,
        ath: u8,
        preset: u16,
        audio_bytes: u32,
        toc: bool,
    }

    impl Default for Cfg {
        fn default() -> Cfg {
            Cfg {
                rates: rates_c(),
                first: [0x90, 0x00],
                mono: false,
                tag: b"Xing",
                version: b"LAME3.99r",
                rev: 0,
                method: 1,
                quality: 0,
                lowpass: 0,
                abrmin: 0,
                flags: 0,
                srcfreq: 1,
                noise: 1,
                stereo: 3,
                ath: 2,
                preset: 0,
                audio_bytes: 0,
                toc: false,
            }
        }
    }

    fn rates_c() -> Vec<[u8; 2]> {
        vec![[0x90, 0x00]; 38]
    }
    fn rates_v() -> Vec<[u8; 2]> {
        [[0x90, 0x00], [0xb0, 0x00], [0x50, 0x00], [0xa0, 0x00]].repeat(10)
    }
    fn rates_c48() -> Vec<[u8; 2]> {
        vec![[0x94, 0x00]; 38]
    }
    fn rates_c32() -> Vec<[u8; 2]> {
        vec![[0x98, 0x00]; 38]
    }
    fn rates_m() -> Vec<[u8; 2]> {
        [[0x54, 0xc0], [0x74, 0xc0], [0x34, 0xc0]].repeat(12)
    }

    fn lame_stream(c: &Cfg) -> Vec<u8> {
        const BITRATES: [usize; 15] = [
            0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
        ];
        const RATES: [usize; 3] = [44100, 48000, 32000];
        let length = |h: &[u8; 2]| {
            144 * BITRATES[usize::from(h[0] >> 4)] * 1000 / RATES[usize::from((h[0] >> 2) & 3)]
        };
        let mut body = Vec::new();
        for h in &c.rates {
            body.extend([&[0xff, 0xfb][..], h, &vec![0; length(h) - 4]].concat());
        }
        let side = if c.mono { 17 } else { 32 };
        let xo = 4 + side;
        let mut head = [&[0xff, 0xfb][..], &c.first, &vec![0; side], c.tag].concat();
        head.extend((3u32 | if c.toc { 4 } else { 0 }).to_be_bytes());
        head.extend((c.rates.len() as u32 + 1).to_be_bytes());
        head.extend(((length(&c.first) + body.len()) as u32).to_be_bytes());
        if c.toc {
            head.extend([0; 100]);
        }
        head.resize(xo + 119, 0);
        // The LAME tag: quality byte, then 0x9C..0xBF.
        head.push(c.quality);
        let mut t = [0u8; 36];
        t[..9].copy_from_slice(&[c.version, &[0; 9]].concat()[..9]);
        t[9] = c.rev << 4 | c.method;
        t[10] = c.lowpass;
        t[19] = c.flags & 0xf0 | c.ath;
        t[20] = c.abrmin;
        t[24] = c.noise & 3 | (c.stereo & 7) << 2 | (c.srcfreq & 3) << 6;
        t[26..28].copy_from_slice(&c.preset.to_be_bytes());
        t[28..32].copy_from_slice(&c.audio_bytes.to_be_bytes());
        head.extend(t);
        head.resize(length(&c.first), 0);
        [head, body].concat()
    }

    /// Expected audio metadata of each stream, from getID3 1.9 itself:
    /// (bitrate, bitrate_mode, encoder, encoder_options, playtime_seconds).
    #[test]
    fn lame_tags() {
        #[allow(clippy::type_complexity)]
        let cases: Vec<(&str, Cfg, (AudioValue, &str, &str, &str, f64))> = {
            use AudioValue::{Float, Int};
            vec![
                (
                    "cbr",
                    Cfg {
                        rates: rates_c(),
                        ..Cfg::default()
                    },
                    (Int(128000), "cbr", "LAME3.99r", "CBR128", 0.990375),
                ),
                (
                    "cbr_q58_studio",
                    Cfg {
                        rates: rates_c(),
                        method: 1,
                        quality: 58,
                        lowpass: 205,
                        abrmin: 255,
                        noise: 1,
                        stereo: 3,
                        ath: 2,
                        ..Cfg::default()
                    },
                    (
                        Int(128000),
                        "cbr",
                        "LAME3.99r",
                        "--alt-preset insane",
                        0.990375,
                    ),
                ),
                (
                    "extreme",
                    Cfg {
                        rates: rates_v(),
                        method: 3,
                        quality: 78,
                        lowpass: 195,
                        noise: 2,
                        stereo: 3,
                        ath: 2,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "vbr",
                        "LAME3.99r",
                        "--alt-preset extreme",
                        1.0449339464666672,
                    ),
                ),
                (
                    "fast_standard",
                    Cfg {
                        rates: rates_v(),
                        method: 4,
                        quality: 78,
                        lowpass: 190,
                        noise: 2,
                        stereo: 3,
                        ath: 4,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "vbr",
                        "LAME3.99r",
                        "--alt-preset fast standard",
                        1.0449339464666672,
                    ),
                ),
                (
                    "vbr_v8",
                    Cfg {
                        rates: rates_v(),
                        method: 4,
                        quality: 20,
                        lowpass: 170,
                        noise: 1,
                        stereo: 1,
                        ath: 4,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "vbr",
                        "LAME3.99r",
                        "-V8 -q0",
                        1.0449339464666672,
                    ),
                ),
                (
                    "vbr_v8_cbrlike",
                    Cfg {
                        rates: rates_c(),
                        method: 4,
                        quality: 20,
                        lowpass: 170,
                        noise: 1,
                        stereo: 1,
                        ath: 4,
                        ..Cfg::default()
                    },
                    (
                        Float(127706.25),
                        "cbr",
                        "LAME3.99r",
                        "CBR128",
                        0.9926530612244898,
                    ),
                ),
                (
                    "abr192",
                    Cfg {
                        rates: rates_v(),
                        method: 2,
                        abrmin: 192,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "abr",
                        "LAME3.99r",
                        "ABR192",
                        1.0449339464666672,
                    ),
                ),
                (
                    "abr_zero",
                    Cfg {
                        rates: rates_v(),
                        method: 2,
                        abrmin: 0,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "abr",
                        "LAME3.99r",
                        "ABR",
                        1.0449339464666672,
                    ),
                ),
                (
                    "vbr_min32",
                    Cfg {
                        rates: rates_v(),
                        method: 3,
                        abrmin: 32,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "vbr",
                        "LAME3.99r",
                        "VBR -b32",
                        1.0449339464666672,
                    ),
                ),
                (
                    "preset_standard_lowpass",
                    Cfg {
                        rates: rates_v(),
                        method: 3,
                        lowpass: 160,
                        preset: 1001,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "vbr",
                        "LAME3.99r",
                        "--alt-preset standard --lowpass 16000",
                        1.0449339464666672,
                    ),
                ),
                (
                    "preset_standard_lowpass_ok",
                    Cfg {
                        rates: rates_v(),
                        method: 3,
                        lowpass: 190,
                        preset: 1001,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "vbr",
                        "LAME3.99r",
                        "--alt-preset standard",
                        1.0449339464666672,
                    ),
                ),
                (
                    "preset_128_named",
                    Cfg {
                        rates: rates_c(),
                        method: 1,
                        preset: 128,
                        ..Cfg::default()
                    },
                    (Int(128000), "cbr", "LAME3.99r", "CBR128", 0.990375),
                ),
                (
                    "preset_fast_extreme",
                    Cfg {
                        rates: rates_v(),
                        method: 4,
                        lowpass: 170,
                        preset: 500,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "vbr",
                        "LAME3.99r",
                        "--preset fast extreme --lowpass 17000",
                        1.0449339464666672,
                    ),
                ),
                (
                    "preset_alt_192_abr",
                    Cfg {
                        rates: rates_v(),
                        method: 2,
                        abrmin: 200,
                        preset: 200,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "abr",
                        "LAME3.99r",
                        "--alt-preset 200",
                        1.0449339464666672,
                    ),
                ),
                (
                    "preset_cbr_300",
                    Cfg {
                        rates: rates_c(),
                        method: 1,
                        preset: 300,
                        ..Cfg::default()
                    },
                    (
                        Int(128000),
                        "cbr",
                        "LAME3.99r",
                        "--alt-preset cbr 300",
                        0.990375,
                    ),
                ),
                (
                    "preset_unknown",
                    Cfg {
                        rates: rates_v(),
                        method: 3,
                        preset: 999,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "vbr",
                        "LAME3.99r",
                        "new/unknown preset: 999 - report to info@getid3.org",
                        1.0449339464666672,
                    ),
                ),
                (
                    "preset_r3mix",
                    Cfg {
                        rates: rates_v(),
                        method: 3,
                        lowpass: 150,
                        preset: 470,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "vbr",
                        "LAME3.99r",
                        "--r3mix --lowpass 15000",
                        1.0449339464666672,
                    ),
                ),
                (
                    "resample44",
                    Cfg {
                        rates: rates_c(),
                        method: 1,
                        srcfreq: 2,
                        ..Cfg::default()
                    },
                    (
                        Int(128000),
                        "cbr",
                        "LAME3.99r",
                        "CBR128 --resample 44100",
                        0.990375,
                    ),
                ),
                (
                    "nogap",
                    Cfg {
                        rates: rates_c(),
                        method: 1,
                        flags: 64,
                        ..Cfg::default()
                    },
                    (Int(128000), "cbr", "LAME3.99r", "CBR128 --nogap", 0.990375),
                ),
                (
                    "lame390",
                    Cfg {
                        rates: rates_v(),
                        version: b"LAME3.90.",
                        method: 3,
                        preset: 1001,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "vbr",
                        "LAME3.90.3",
                        "--alt-preset standard",
                        1.0449339464666672,
                    ),
                ),
                (
                    "lame3100",
                    Cfg {
                        rates: rates_v(),
                        version: b"LAME3.100",
                        method: 4,
                        quality: 20,
                        noise: 1,
                        stereo: 1,
                        ath: 4,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "vbr",
                        "LAME3.100",
                        "-V8 -q0",
                        1.0449339464666672,
                    ),
                ),
                (
                    "mono_vbr",
                    Cfg {
                        rates: rates_m(),
                        first: [0x54, 0xc0],
                        mono: true,
                        method: 4,
                        quality: 30,
                        ..Cfg::default()
                    },
                    (
                        Float(69189.18918918919),
                        "vbr",
                        "LAME3.99r",
                        "-V7 -q0 --resample 48000",
                        0.8640656250000001,
                    ),
                ),
                (
                    "sr48",
                    Cfg {
                        rates: rates_c48(),
                        first: [0x94, 0x00],
                        method: 1,
                        ..Cfg::default()
                    },
                    (
                        Int(128000),
                        "cbr",
                        "LAME3.99r",
                        "CBR128 --resample 48000",
                        0.912,
                    ),
                ),
                (
                    "sr48_src1",
                    Cfg {
                        rates: rates_c48(),
                        first: [0x94, 0x00],
                        method: 1,
                        srcfreq: 1,
                        ..Cfg::default()
                    },
                    (
                        Int(128000),
                        "cbr",
                        "LAME3.99r",
                        "CBR128 --resample 48000",
                        0.912,
                    ),
                ),
                (
                    "sr32_src2_preset",
                    Cfg {
                        rates: rates_c32(),
                        first: [0x98, 0x00],
                        method: 3,
                        srcfreq: 2,
                        preset: 1001,
                        ..Cfg::default()
                    },
                    (
                        Float(128000.0),
                        "cbr",
                        "LAME3.99r",
                        "--alt-preset standard --resample 32000",
                        1.368,
                    ),
                ),
                (
                    "sr32_src0",
                    Cfg {
                        rates: rates_c32(),
                        first: [0x98, 0x00],
                        method: 1,
                        srcfreq: 0,
                        ..Cfg::default()
                    },
                    (Int(128000), "cbr", "LAME3.99r", "CBR128", 1.368),
                ),
                (
                    "sr32_mw_us",
                    Cfg {
                        rates: rates_c32(),
                        first: [0x98, 0x00],
                        method: 1,
                        quality: 58,
                        lowpass: 70,
                        abrmin: 40,
                        srcfreq: 1,
                        noise: 2,
                        stereo: 0,
                        ath: 2,
                        ..Cfg::default()
                    },
                    (
                        Int(128000),
                        "cbr",
                        "LAME3.99r",
                        "CBR128 --resample 32000",
                        1.368,
                    ),
                ),
                (
                    "method8",
                    Cfg {
                        rates: rates_c(),
                        method: 8,
                        ..Cfg::default()
                    },
                    (
                        Float(127706.25),
                        "cbr",
                        "LAME3.99r",
                        "CBR128",
                        0.9926530612244898,
                    ),
                ),
                (
                    "method9",
                    Cfg {
                        rates: rates_v(),
                        method: 9,
                        abrmin: 128,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "abr",
                        "LAME3.99r",
                        "ABR -b128",
                        1.0449339464666672,
                    ),
                ),
                (
                    "method0",
                    Cfg {
                        rates: rates_v(),
                        method: 0,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "unk",
                        "LAME3.99r",
                        "UNK",
                        1.0449339464666672,
                    ),
                ),
                (
                    "method15",
                    Cfg {
                        rates: rates_v(),
                        method: 15,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "res",
                        "LAME3.99r",
                        "RES",
                        1.0449339464666672,
                    ),
                ),
                (
                    "method5",
                    Cfg {
                        rates: rates_v(),
                        method: 5,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "vbr",
                        "LAME3.99r",
                        "VBR",
                        1.0449339464666672,
                    ),
                ),
                (
                    "rev3_tail",
                    Cfg {
                        rates: [
                            [0x50, 0x00],
                            [0x50, 0x00],
                            [0x50, 0x00],
                            [0x50, 0x00],
                            [0x50, 0x00],
                            [0x50, 0x00],
                        ]
                        .to_vec(),
                        first: [0x50, 0x00],
                        rev: 3,
                        method: 1,
                        ..Cfg::default()
                    },
                    (Int(64000), "cbr", "LAME3.99r1", "CBR64", 0.156),
                ),
                (
                    "abytes_mismatch",
                    Cfg {
                        rates: rates_c(),
                        method: 1,
                        audio_bytes: 1234,
                        ..Cfg::default()
                    },
                    (Int(128000), "cbr", "LAME3.99r", "CBR128", 0.990375),
                ),
                (
                    "info_vbr",
                    Cfg {
                        rates: rates_v(),
                        tag: b"Info",
                        method: 3,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "vbr",
                        "LAME3.99r",
                        "VBR",
                        1.0449339464666672,
                    ),
                ),
                (
                    "tocflag",
                    Cfg {
                        rates: rates_v(),
                        method: 3,
                        toc: true,
                        ..Cfg::default()
                    },
                    (
                        Float(135549.23780487807),
                        "vbr",
                        "LAME3.99r",
                        "VBR",
                        1.0449339464666672,
                    ),
                ),
                (
                    "ver_b",
                    Cfg {
                        rates: rates_c(),
                        version: b"LAME3.94b",
                        method: 1,
                        ..Cfg::default()
                    },
                    (Int(128000), "cbr", "LAME3.94b", "CBR128", 0.990375),
                ),
                (
                    "ver_a15",
                    Cfg {
                        rates: rates_c(),
                        version: b"LAME3.94a",
                        method: 1,
                        ..Cfg::default()
                    },
                    (Int(128000), "cbr", "LAME3.94a", "CBR128", 0.990375),
                ),
            ]
        };
        for (name, cfg, (bitrate, mode, encoder, options, playtime)) in cases {
            let meta =
                read_audio_metadata(&lame_stream(&cfg)).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            let get = |key: &str| meta.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone());
            match (get("bitrate"), &bitrate) {
                (Some(AudioValue::Float(a)), AudioValue::Float(b)) => {
                    assert!((a - b).abs() < 1e-6, "{name}: bitrate {a} != {b}");
                }
                (got, _) => assert_eq!(got, Some(bitrate), "{name}: bitrate"),
            }
            assert_eq!(
                get("bitrate_mode"),
                Some(AudioValue::Text(mode.into())),
                "{name}: mode"
            );
            assert_eq!(
                get("codec"),
                Some(AudioValue::Text("LAME".into())),
                "{name}: codec"
            );
            assert_eq!(
                get("encoder"),
                Some(AudioValue::Text(encoder.into())),
                "{name}: encoder"
            );
            assert_eq!(
                get("encoder_options"),
                Some(AudioValue::Text(options.into())),
                "{name}: options"
            );
            assert_eq!(
                get("length"),
                Some(AudioValue::Int(playtime.round() as i64)),
                "{name}: length"
            );
            assert_eq!(
                get("length_formatted"),
                Some(AudioValue::Text(playtime_string(playtime))),
                "{name}: length_formatted"
            );
        }
        // Unknown VBR methods and tags older than 3.90 refuse.
        let refused = |c: Cfg| read_audio_metadata(&lame_stream(&c)).is_err();
        assert!(refused(Cfg {
            method: 7,
            ..Cfg::default()
        }));
        assert!(refused(Cfg {
            version: b"LAME3.89 ",
            ..Cfg::default()
        }));
        // Another LAME string in the audio data refuses.
        let mut data = lame_stream(&Cfg::default());
        let end = data.len() - 100;
        data[end..end + 4].copy_from_slice(b"LAME");
        assert!(read_audio_metadata(&data).is_err());
    }

    fn pcm_wav(
        channels: u16,
        sample_rate: u32,
        bits_per_sample: u16,
        avg_bytes_per_sec: u32,
        data_len: usize,
        extra_fmt: &[u8],
    ) -> Vec<u8> {
        let block_align = channels * (bits_per_sample / 8);
        let mut fmt = Vec::new();
        fmt.extend_from_slice(&1u16.to_le_bytes());
        fmt.extend_from_slice(&channels.to_le_bytes());
        fmt.extend_from_slice(&sample_rate.to_le_bytes());
        fmt.extend_from_slice(&avg_bytes_per_sec.to_le_bytes());
        fmt.extend_from_slice(&block_align.to_le_bytes());
        fmt.extend_from_slice(&bits_per_sample.to_le_bytes());
        fmt.extend_from_slice(extra_fmt);
        let mut body = Vec::new();
        body.extend_from_slice(b"WAVE");
        body.extend_from_slice(b"fmt ");
        body.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
        body.extend_from_slice(&fmt);
        body.extend_from_slice(b"data");
        body.extend_from_slice(&(data_len as u32).to_le_bytes());
        body.resize(body.len() + data_len + (data_len & 1), 0);
        let mut out = Vec::with_capacity(8 + body.len());
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn wav_pcm_metadata_matches_getid3() {
        // Mono 8kHz 16-bit, 12s (playlist-e2e-test.wav shape).
        let wav = pcm_wav(1, 8000, 16, 16000, 192_000, &[]);
        assert!(is_riff_wav(&wav));
        let meta = read_wav_metadata(&wav).expect("mono pcm wav");
        assert_eq!(
            meta,
            vec![
                ("dataformat", AudioValue::Text("wav".into())),
                ("bitrate_mode", AudioValue::Text("cbr".into())),
                ("wformattag", AudioValue::Int(1)),
                (
                    "codec",
                    AudioValue::Text("Pulse Code Modulation (PCM)".into()),
                ),
                ("channels", AudioValue::Int(1)),
                ("sample_rate", AudioValue::Int(8000)),
                ("bitrate", AudioValue::Int(128_000)),
                ("bits_per_sample", AudioValue::Int(16)),
                ("lossless", AudioValue::Bool(true)),
                ("channelmode", AudioValue::Text("mono".into())),
                ("compression_ratio", AudioValue::Int(1)),
                ("fileformat", AudioValue::Text("wav".into())),
                ("filesize", AudioValue::Int(192_044)),
                ("mime_type", AudioValue::Text("audio/wav".into())),
                ("length", AudioValue::Int(12)),
                ("length_formatted", AudioValue::Text("0:12".into())),
            ]
        );

        // Stereo with 18-byte fmt (cbSize=0) and non-integer compression ratio.
        let wav2 = pcm_wav(2, 44100, 16, 88200, 400, &[0, 0]);
        let meta2 = read_wav_metadata(&wav2).expect("stereo fmt18 wav");
        let get = |k: &str| meta2.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone());
        assert_eq!(get("channelmode"), Some(AudioValue::Text("stereo".into())));
        assert_eq!(get("compression_ratio"), Some(AudioValue::Float(0.5)));
        assert_eq!(get("length"), Some(AudioValue::Int(0)));
        assert_eq!(
            get("length_formatted"),
            Some(AudioValue::Text("0:00".into()))
        );

        // 4-channel omits channelmode.
        let wav4 = pcm_wav(4, 48000, 24, 576_000, 576_000, &[]);
        let meta4 = read_wav_metadata(&wav4).expect("4ch wav");
        assert!(meta4.iter().all(|(k, _)| *k != "channelmode"));

        // Short (<170 bytes), non-PCM, and trailing ID3v1 refuse.
        assert!(read_wav_metadata(&pcm_wav(1, 8000, 16, 16000, 100, &[])).is_err());
        let mut non_pcm = pcm_wav(1, 8000, 16, 16000, 200, &[]);
        non_pcm[20] = 3; // IEEE float
        assert!(read_wav_metadata(&non_pcm).is_err());
        let mut with_tag = pcm_wav(1, 8000, 16, 16000, 200, &[]);
        let tag_at = with_tag.len() - 128;
        with_tag[tag_at..tag_at + 3].copy_from_slice(b"TAG");
        assert!(read_wav_metadata(&with_tag).is_err());
    }
}
