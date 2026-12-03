//! Pure static helpers of the getID3 modules (wp-includes/ID3/module.*.php):
//! the AC-3, DTS, FLAC, Ogg, FLV and ID3v1 lookups. The lookup tables are data
//! (`getid3_tables`); the code around them is ported by hand with PHP's
//! weak-typing rules for the arguments.
use crate::getid3_lib::{self as lib, Thrown};
use crate::getid3_tables::{self as tables, K, T};
use std::cmp::Ordering;
use wprs_php::{Key, PhpArray, Value};

type R<T> = Result<T, Thrown>;

fn t_to_value(t: &T) -> Value {
    match t {
        T::I(i) => Value::Int(*i),
        T::F(f) => Value::Float(*f),
        T::B(b) => Value::Bool(*b),
        T::N => Value::Null,
        T::S(s) => Value::String(s.to_vec()),
        T::A(items) => {
            let mut out = PhpArray::new();
            for (k, v) in items.iter() {
                out.insert(k_to_key(k), t_to_value(v));
            }
            Value::Array(out)
        }
    }
}

fn k_to_key(k: &K) -> Key {
    match k {
        K::I(i) => Key::Int(*i),
        K::S(s) => Key::String(s.to_vec()),
    }
}

fn key_value(k: &K) -> Value {
    match k {
        K::I(i) => Value::Int(*i),
        K::S(s) => Value::String(s.to_vec()),
    }
}

/// A PHP array offset: `$array[ $value ]`.
fn offset(value: &Value) -> R<Key> {
    Ok(match value {
        Value::Int(i) => Key::Int(*i),
        Value::String(s) => Key::from_bytes(s.clone()),
        Value::Bool(b) => Key::Int(i64::from(*b)),
        Value::Float(f) => Key::Int(*f as i64),
        Value::Null => Key::String(Vec::new()),
        _ => {
            return Err(Thrown {
                class: "TypeError",
                message: "Cannot access offset of type array in isset or empty".into(),
            });
        }
    })
}

fn find<'a>(table: &'a [(K, T)], key: &Key) -> Option<&'a T> {
    table
        .iter()
        .find(|(k, _)| match (k, key) {
            (K::I(a), Key::Int(b)) => a == b,
            (K::S(a), Key::String(b)) => *a == b.as_slice(),
            _ => false,
        })
        .map(|(_, v)| v)
}

/// `isset( $table[ $key ] ) ? $table[ $key ] : $default`.
fn lookup(table: &'static [(K, T)], key: &Value, default: Value) -> R<Value> {
    Ok(match find(table, &offset(key)?) {
        Some(t) => t_to_value(t),
        None => default,
    })
}

fn no() -> Value {
    Value::Bool(false)
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// PHP 8 `$value <=> $n` for an int `$n`.
fn compare_int(value: &Value, n: i64) -> Ordering {
    let float_cmp = |f: f64| f.partial_cmp(&(n as f64)).unwrap_or(Ordering::Greater);
    match value {
        Value::Int(i) => i.cmp(&n),
        Value::Float(f) => float_cmp(*f),
        Value::Bool(b) => (*b).cmp(&(n != 0)),
        Value::Null => false.cmp(&(n != 0)),
        Value::String(s) => match value.numeric_value() {
            Some(Value::Int(i)) => i.cmp(&n),
            Some(Value::Float(f)) => float_cmp(f),
            _ => s.as_slice().cmp(n.to_string().as_bytes()),
        },
        _ => Ordering::Greater,
    }
}

// ---- AC-3 (module.audio.ac3.php) ----

pub fn ac3_sample_rate_code_lookup(fscod: &Value) -> R<Value> {
    lookup(tables::AC3_SAMPLE_RATE_CODE, fscod, no())
}

pub fn ac3_sample_rate_code_lookup2(fscod2: &Value) -> R<Value> {
    lookup(tables::AC3_SAMPLE_RATE_CODE2, fscod2, no())
}

pub fn ac3_service_type_lookup(bsmod: &Value, acmod: &Value) -> R<Value> {
    let first = offset(bsmod).map_err(|mut e| {
        e.message = "Cannot access offset of type array on array".into();
        e
    })?;
    let inner = match find(tables::AC3_SERVICE_TYPE, &first) {
        Some(T::A(items)) => *items,
        _ => return Ok(no()),
    };
    lookup(inner, acmod, no())
}

pub fn ac3_audio_coding_mode_lookup(acmod: &Value) -> R<Value> {
    lookup(tables::AC3_AUDIO_CODING_MODE, acmod, no())
}

pub fn ac3_center_mix_level_lookup(cmixlev: &Value) -> R<Value> {
    lookup(tables::AC3_CENTER_MIX, cmixlev, no())
}

pub fn ac3_surround_mix_level_lookup(surmixlev: &Value) -> R<Value> {
    lookup(tables::AC3_SURROUND_MIX, surmixlev, no())
}

pub fn ac3_dolby_surround_mode_lookup(dsurmod: &Value) -> R<Value> {
    lookup(tables::AC3_DOLBY_SURROUND, dsurmod, no())
}

/// Arithmetic operand check: a non-numeric string (no leading number) throws.
fn arith_operand(value: &Value, left: &str, op: &str, right: &str) -> R<()> {
    if let Value::String(_) = value {
        let t = value.to_string_bytes();
        let t: Vec<u8> = t
            .iter()
            .copied()
            .skip_while(u8::is_ascii_whitespace)
            .collect();
        let rest = if matches!(t.first(), Some(b'+' | b'-')) {
            &t[1..]
        } else {
            &t[..]
        };
        let leading = rest
            .first()
            .is_some_and(|b| b.is_ascii_digit() || *b == b'.');
        if value.numeric_value().is_none() && !leading {
            return Err(Thrown {
                class: "TypeError",
                message: format!("Unsupported operand types: {left} {op} {right}"),
            });
        }
    }
    Ok(())
}

/// `$value & $int`'s operand check: a string must be numeric or start with a number.
fn bitand_operand(value: &Value) -> R<i64> {
    if let Value::String(s) = value {
        let t: Vec<u8> = s
            .iter()
            .copied()
            .skip_while(u8::is_ascii_whitespace)
            .collect();
        let rest = if matches!(t.first(), Some(b'+' | b'-')) {
            &t[1..]
        } else {
            &t[..]
        };
        let digits = rest
            .first()
            .is_some_and(|b| b.is_ascii_digit() || *b == b'.');
        if value.numeric_value().is_none() && !digits {
            return Err(Thrown {
                class: "TypeError",
                message: "Unsupported operand types: string & int".into(),
            });
        }
    }
    if let Value::Array(_) = value {
        return Err(Thrown {
            class: "TypeError",
            message: "Unsupported operand types: array & int".into(),
        });
    }
    Ok(value.to_int())
}

pub fn ac3_channels_enabled_lookup(acmod: &Value, lfeon: &Value) -> R<Value> {
    let loosely = |n: i64| acmod.loose_eq(&Value::Int(n));
    let mut out = PhpArray::new();
    let mut put = |name: &str, v: Value| out.insert(Key::String(name.as_bytes().to_vec()), v);
    put("ch1", Value::Bool(loosely(0)));
    put("ch2", Value::Bool(loosely(0)));
    put(
        "left",
        Value::Bool(compare_int(acmod, 1) == Ordering::Greater),
    );
    put(
        "right",
        Value::Bool(compare_int(acmod, 1) == Ordering::Greater),
    );
    let center = bitand_operand(acmod)? & 1 != 0;
    put("center", Value::Bool(center));
    let (mut mono, mut left, mut right) = (false, false, false);
    if loosely(4) || loosely(5) {
        mono = true;
    } else if loosely(6) || loosely(7) {
        left = true;
        right = true;
    }
    put("surround_mono", Value::Bool(mono));
    put("surround_left", Value::Bool(left));
    put("surround_right", Value::Bool(right));
    put("lfe", lfeon.clone());
    Ok(Value::Array(out))
}

pub fn ac3_heavy_compression(compre: &Value) -> R<Value> {
    let compre = compre.to_int();
    let four = (compre & 0xF0) >> 4;
    let low3 = four & 7;
    let log_gain = if four & 8 != 0 { -8 + low3 } else { low3 };
    let db = lib::rgad_amplitude2db(&Value::Int(2))?.to_float();
    let log_gain = (log_gain + 1) as f64 * db;
    let lin_gain = (16 + (compre & 0x0F)) as f64 / 32.0;
    Ok(Value::Float(log_gain - lin_gain))
}

pub fn ac3_room_type_lookup(roomtyp: &Value) -> R<Value> {
    lookup(tables::AC3_ROOM_TYPE, roomtyp, no())
}

pub fn ac3_frame_size_lookup(frmsizecod: &Value, fscod: &Value) -> R<Value> {
    let code = frmsizecod.to_int();
    let padding = code & 1 != 0;
    let framesizeid = (code & 0x3E) >> 1;
    let padding_bytes = if fscod.loose_eq(&Value::Int(1)) && padding {
        2
    } else {
        0
    };
    let inner = match find(tables::AC3_FRAME_SIZE, &Key::Int(framesizeid)) {
        Some(T::A(items)) => *items,
        _ => return Ok(no()),
    };
    Ok(match find(inner, &offset(fscod)?) {
        Some(T::I(i)) => Value::Int(i + padding_bytes),
        _ => no(),
    })
}

pub fn ac3_bitrate_lookup(frmsizecod: &Value) -> R<Value> {
    let framesizeid = (frmsizecod.to_int() & 0x3E) >> 1;
    lookup(tables::AC3_BITRATE, &Value::Int(framesizeid), no())
}

pub fn ac3_blocks_per_sync_frame(numblkscod: &Value) -> R<Value> {
    lookup(tables::AC3_BLOCKS_PER_SYNC, numblkscod, no())
}

// ---- DTS (module.audio.dts.php) ----

pub fn dts_bitrate_lookup(index: &Value) -> R<Value> {
    lookup(tables::DTS_BITRATE, index, no())
}

pub fn dts_sample_rate_lookup(index: &Value) -> R<Value> {
    lookup(tables::DTS_SAMPLE_RATE, index, no())
}

pub fn dts_bit_per_sample_lookup(index: &Value) -> R<Value> {
    lookup(tables::DTS_BITS_PER_SAMPLE, index, no())
}

pub fn dts_num_channels_lookup(index: &Value) -> Value {
    let hit = |n: i64| index.loose_eq(&Value::Int(n));
    for (cases, channels) in [
        (&[0][..], 1),
        (&[1, 2, 3, 4][..], 2),
        (&[5, 6][..], 3),
        (&[7, 8][..], 4),
        (&[9][..], 5),
        (&[10, 11, 12][..], 6),
        (&[13][..], 7),
        (&[14, 15][..], 8),
    ] {
        if cases.iter().any(|n| hit(*n)) {
            return Value::Int(channels);
        }
    }
    no()
}

pub fn dts_channel_arrangement_lookup(index: &Value) -> R<Value> {
    lookup(tables::DTS_CHANNEL_ARRANGEMENT, index, text("user-defined"))
}

fn php_sub(a: i64, b: &Value) -> R<Value> {
    let b = match b {
        Value::Array(_) | Value::Object { .. } => {
            return Err(Thrown {
                class: "TypeError",
                message: "Unsupported operand types: int - array".into(),
            });
        }
        other => other.to_number(),
    };
    Ok(match b {
        Value::Int(i) => match a.checked_sub(i) {
            Some(r) => Value::Int(r),
            None => Value::Float(a as f64 - i as f64),
        },
        other => Value::Float(a as f64 - other.to_float()),
    })
}

pub fn dts_dialog_normalization(index: &Value, version: &Value) -> R<Value> {
    if version.loose_eq(&Value::Int(7)) {
        return php_sub(0, index);
    }
    if version.loose_eq(&Value::Int(6)) {
        return php_sub(-16, index);
    }
    Ok(no())
}

// ---- FLAC (module.audio.flac.php) ----

pub fn flac_meta_block_type_lookup(blocktype: &Value) -> R<Value> {
    lookup(tables::FLAC_META_BLOCK_TYPE, blocktype, text("reserved"))
}

pub fn flac_application_id_lookup(applicationid: &Value) -> R<Value> {
    lookup(tables::FLAC_APPLICATION_ID, applicationid, text("reserved"))
}

pub fn flac_picture_type_lookup(type_id: &Value) -> R<Value> {
    lookup(tables::FLAC_PICTURE_TYPE, type_id, text("reserved"))
}

// ---- Ogg (module.audio.ogg.php) ----

pub fn ogg_speex_band_mode_lookup(mode: &Value) -> R<Value> {
    lookup(tables::OGG_SPEEX_BAND_MODE, mode, Value::Null)
}

pub fn ogg_theora_color_space(id: &Value) -> R<Value> {
    lookup(tables::OGG_THEORA_COLOR_SPACE, id, Value::Null)
}

pub fn ogg_theora_pixel_format(id: &Value) -> R<Value> {
    lookup(tables::OGG_THEORA_PIXEL_FORMAT, id, Value::Null)
}

/// `getid3_ogg::OggPageSegmentLength( $OggInfoArray, $SegmentNumber )`.
pub fn ogg_page_segment_length(info: &Value, segment_number: &Value) -> R<Value> {
    let count = segment_number.to_int();
    let table = match info {
        Value::Array(a) => a.get_bytes(b"segment_table").cloned(),
        _ => None,
    };
    let mut segmentlength = Value::Int(0);
    let mut i = 0;
    while i < count {
        segmentlength = Value::Int(0);
        if let Some(Value::Array(items)) = &table {
            for (_, value) in items.iter() {
                segmentlength = add_values(&segmentlength, value)?;
                if compare_int(value, 255) == Ordering::Less {
                    break;
                }
            }
        }
        i += 1;
    }
    Ok(segmentlength)
}

fn add_values(a: &Value, b: &Value) -> R<Value> {
    let (a, b) = (a.to_number(), b.to_number());
    Ok(match (a, b) {
        (Value::Int(x), Value::Int(y)) => match x.checked_add(y) {
            Some(r) => Value::Int(r),
            None => Value::Float(x as f64 + y as f64),
        },
        (x, y) => Value::Float(x.to_float() + y.to_float()),
    })
}

/// `getid3_ogg::get_quality_from_nominal_bitrate( $nominal_bitrate )`.
pub fn ogg_get_quality_from_nominal_bitrate(nominal: &Value) -> R<Value> {
    let rate = nominal.to_number().to_float() / 1000.0;
    let qval = if rate < 128.0 {
        (rate - 64.0) / 16.0
    } else if rate < 256.0 {
        rate / 32.0
    } else if rate < 320.0 {
        (rate + 256.0) / 64.0
    } else {
        (rate + 1300.0) / 180.0
    };
    Ok(Value::Float(wprs_php::functions::round(qval, 1)))
}

// ---- FLV (module.audio-video.flv.php) ----

pub fn flv_audio_format_lookup(id: &Value) -> R<Value> {
    lookup(tables::FLV_AUDIO_FORMAT, id, no())
}

pub fn flv_audio_rate_lookup(id: &Value) -> R<Value> {
    lookup(tables::FLV_AUDIO_RATE, id, no())
}

pub fn flv_audio_bit_depth_lookup(id: &Value) -> R<Value> {
    lookup(tables::FLV_AUDIO_BIT_DEPTH, id, no())
}

pub fn flv_video_codec_lookup(id: &Value) -> R<Value> {
    lookup(tables::FLV_VIDEO_CODEC, id, no())
}

// ---- ID3v1 (module.tag.id3v1.php) ----

fn php_trim(bytes: &[u8]) -> Vec<u8> {
    let strip = |c: &u8| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
    let start = bytes.iter().position(|c| !strip(c)).unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|c| !strip(c))
        .map_or(start, |i| i + 1);
    bytes[start..end].to_vec()
}

fn substr(bytes: &[u8], len: usize) -> &[u8] {
    &bytes[..len.min(bytes.len())]
}

/// `getid3_id3v1::cutfield( $str )`.
pub fn id3v1_cutfield(string: &Value) -> R<Vec<u8>> {
    let bytes = string_arg("strcspn", 1, "string", string)?;
    let cut = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    Ok(php_trim(&bytes[..cut]))
}

/// `getid3_id3v1::ArrayOfGenres( $allowSCMPXextended )`.
pub fn id3v1_array_of_genres(allow_scmpx: &Value) -> Value {
    let table = if allow_scmpx.to_bool() {
        tables::ID3V1_GENRES_SCMPX
    } else {
        tables::ID3V1_GENRES
    };
    t_to_value(&T::A(table))
}

fn genre_table(allow_scmpx: bool) -> &'static [(K, T)] {
    if allow_scmpx {
        tables::ID3V1_GENRES_SCMPX
    } else {
        tables::ID3V1_GENRES
    }
}

/// `getid3_id3v1::LookupGenreName( $genreid, $allowSCMPXextended )`.
pub fn id3v1_lookup_genre_name(genreid: &Value, allow_scmpx: &Value) -> R<Value> {
    let mut id = genreid.clone();
    let is_special = genreid.loose_eq(&text("RX")) || genreid.loose_eq(&text("CR"));
    if !is_special {
        let numeric = matches!(genreid, Value::Int(_) | Value::Float(_))
            || (matches!(genreid, Value::String(_)) && genreid.numeric_value().is_some());
        if !numeric {
            return Ok(no());
        }
        id = Value::Int(genreid.to_int());
    }
    let table = genre_table(allow_scmpx.to_bool());
    Ok(match find(table, &offset(&id)?) {
        Some(t) => t_to_value(t),
        None => no(),
    })
}

fn lower_no_space(value: &[u8]) -> Vec<u8> {
    value
        .iter()
        .filter(|b| **b != b' ')
        .map(u8::to_ascii_lowercase)
        .collect()
}

/// `getid3_id3v1::LookupGenreID( $genre, $allowSCMPXextended )`.
pub fn id3v1_lookup_genre_id(genre: &Value, allow_scmpx: &Value) -> R<Value> {
    if let Value::Array(_) = genre {
        return Err(Thrown {
            class: "TypeError",
            message: "strtolower(): Argument #1 ($string) must be of type string, array given"
                .into(),
        });
    }
    let needle = Value::String(lower_no_space(&genre.to_string_bytes()));
    for (key, value) in genre_table(allow_scmpx.to_bool()).iter() {
        let T::S(name) = value else { continue };
        if Value::String(lower_no_space(name)).loose_eq(&needle) {
            return Ok(key_value(key));
        }
    }
    Ok(no())
}

/// `getid3_id3v1::StandardiseID3v1GenreName( $OriginalGenre )`.
pub fn id3v1_standardise_genre_name(original: &Value) -> R<Value> {
    let id = id3v1_lookup_genre_id(original, &Value::Bool(false))?;
    if !matches!(id, Value::Bool(false)) {
        return id3v1_lookup_genre_name(&id, &Value::Bool(true));
    }
    Ok(original.clone())
}

fn pad(mut bytes: Vec<u8>, len: usize, left: bool) -> Vec<u8> {
    if bytes.len() < len {
        let fill = vec![0u8; len - bytes.len()];
        if left {
            let mut out = fill;
            out.append(&mut bytes);
            return out;
        }
        bytes.extend(fill);
    }
    bytes
}

fn string_arg(builtin: &str, position: usize, name: &str, v: &Value) -> R<Vec<u8>> {
    match v {
        Value::Array(_) => Err(Thrown {
            class: "TypeError",
            message: format!(
                "{builtin}(): Argument #{position} (${name}) must be of type string, array given"
            ),
        }),
        other => Ok(other.to_string_bytes()),
    }
}

/// `getid3_id3v1::GenerateID3v1Tag(...)`.
pub fn id3v1_generate_tag(
    title: &Value,
    artist: &Value,
    album: &Value,
    year: &Value,
    genreid: &Value,
    comment: &Value,
    track: &Value,
) -> R<Vec<u8>> {
    let field = |v: &Value, name: &str, width: usize, left: bool| -> R<Vec<u8>> {
        let bytes = string_arg("substr", 1, "string", v)?;
        let _ = name;
        Ok(pad(php_trim(substr(&bytes, width)), width, left))
    };
    let mut tag = b"TAG".to_vec();
    tag.extend(field(title, "title", 30, false)?);
    tag.extend(field(artist, "artist", 30, false)?);
    tag.extend(field(album, "album", 30, false)?);
    tag.extend(field(year, "year", 4, true)?);
    let track_ok = track.to_bool()
        && compare_int(track, 0) == Ordering::Greater
        && compare_int(track, 255) != Ordering::Greater;
    if track_ok {
        tag.extend(field(comment, "comment", 28, false)?);
        tag.push(0);
        let n = match track {
            Value::String(_) => Value::Int(track.to_int()),
            other => other.clone(),
        };
        tag.push((n.to_int() & 0xff) as u8);
    } else {
        tag.extend(field(comment, "comment", 30, false)?);
    }
    let mut genre = genreid.clone();
    if compare_int(&genre, 0) == Ordering::Less || compare_int(&genre, 147) == Ordering::Greater {
        genre = Value::Int(255);
    }
    match genre {
        Value::String(_) | Value::Int(_) => tag.push((genre.to_int() & 0xff) as u8),
        _ => tag.push(255),
    }
    Ok(tag)
}

// ---- getid3_lib::EmbeddedLookup and the ID3v2 / RIFF lookups built on it ----

/// `getid3_lib::EmbeddedLookup( $key, $begin, $end, $file, $name )`: the table the
/// pinned code reads back out of its own source file, for the lookup `name`.
pub fn embedded_lookup(key: &Value, name: &str) -> R<Value> {
    let table = match name {
        "id3v2-languagecode" => tables::EMBED_ID3V2_LANGUAGE,
        "id3v2-framename_long" => tables::EMBED_ID3V2_FRAMENAME_LONG,
        "id3v2-framename_short" => tables::EMBED_ID3V2_FRAMENAME_SHORT,
        "riff-sndm" => tables::EMBED_RIFF_SNDM,
        "riff-wFormatTag" => tables::EMBED_RIFF_WFORMATTAG,
        "riff-fourcc" => tables::EMBED_RIFF_FOURCC,
        "id3v2-currency-units" => tables::EMBED_ID3V2_CURRENCY_UNITS,
        "id3v2-currency-country" => tables::EMBED_ID3V2_CURRENCY_COUNTRY,
        other => {
            return Err(Thrown {
                class: "Error",
                message: format!("Unsupported embedded lookup {other}"),
            });
        }
    };
    lookup(table, key, text(""))
}

// ---- ID3v2 (module.tag.id3v2.php) ----

fn lower(value: &Value, builtin: &str) -> R<Value> {
    Ok(Value::String(
        string_arg(builtin, 1, "string", value)?.to_ascii_lowercase(),
    ))
}

pub fn id3v2_language_lookup(code: &Value, casesensitive: &Value) -> R<Value> {
    let code = if casesensitive.to_bool() {
        code.clone()
    } else {
        lower(code, "strtolower")?
    };
    embedded_lookup(&code, "id3v2-languagecode")
}

pub fn id3v2_etco_event_lookup(index: &Value) -> R<Value> {
    let ge = |n: i64| compare_int(index, n) != Ordering::Less;
    let le = |n: i64| compare_int(index, n) != Ordering::Greater;
    if ge(0x17) && le(0xDF) {
        return Ok(text("reserved for future use"));
    }
    if ge(0xE0) && le(0xEF) {
        return Ok(text("not predefined synch 0-F"));
    }
    if ge(0xF0) && le(0xFC) {
        return Ok(text("reserved for future use"));
    }
    lookup(tables::ID3V2_ETCO_EVENT, index, text(""))
}

pub fn id3v2_sytl_content_type_lookup(index: &Value) -> R<Value> {
    lookup(tables::ID3V2_SYTL_CONTENT_TYPE, index, text(""))
}

pub fn id3v2_apic_picture_type_lookup(index: &Value, returnarray: &Value) -> R<Value> {
    if returnarray.to_bool() {
        return Ok(t_to_value(&T::A(tables::ID3V2_APIC_PICTURE_TYPE)));
    }
    lookup(tables::ID3V2_APIC_PICTURE_TYPE, index, text(""))
}

pub fn id3v2_comr_received_as_lookup(index: &Value) -> R<Value> {
    lookup(tables::ID3V2_COMR_RECEIVED_AS, index, text(""))
}

pub fn id3v2_rva2_channel_type_lookup(index: &Value) -> R<Value> {
    lookup(tables::ID3V2_RVA2_CHANNEL_TYPE, index, text(""))
}

pub fn id3v2_frame_name_long_lookup(name: &Value) -> R<Value> {
    embedded_lookup(name, "id3v2-framename_long")
}

pub fn id3v2_frame_name_short_lookup(name: &Value) -> R<Value> {
    embedded_lookup(name, "id3v2-framename_short")
}

pub fn id3v2_text_encoding_terminator_lookup(encoding: &Value) -> R<Value> {
    lookup(tables::ID3V2_TEXT_ENCODING_TERMINATOR, encoding, text("\0"))
}

pub fn id3v2_text_encoding_name_lookup(encoding: &Value) -> R<Value> {
    lookup(
        tables::ID3V2_TEXT_ENCODING_NAME,
        encoding,
        text("ISO-8859-1"),
    )
}

pub fn id3v2_remove_string_terminator(string: &Value, terminator: &Value) -> R<Value> {
    let term = string_arg("strlen", 1, "string", terminator)?;
    let bytes = string_arg("substr", 1, "string", string)?;
    let n = term.len();
    let tail = if n == 0 {
        &bytes[..0]
    } else {
        &bytes[bytes.len().saturating_sub(n)..]
    };
    if tail == term.as_slice() {
        // substr( $string, 0, -strlen( $terminator ) ); "-0" keeps no byte.
        let keep = if n == 0 {
            0
        } else {
            bytes.len().saturating_sub(n)
        };
        return Ok(Value::String(bytes[..keep].to_vec()));
    }
    Ok(string.clone())
}

pub fn id3v2_make_utf16_empty_string_empty(string: &Value) -> Value {
    let empties: [&[u8]; 4] = [b"\x00", b"\x00\x00", b"\xFF\xFE", b"\xFE\xFF"];
    if empties
        .iter()
        .any(|e| string.loose_eq(&Value::String(e.to_vec())))
    {
        return Value::String(Vec::new());
    }
    string.clone()
}

fn is_upper(b: u8) -> bool {
    b.is_ascii_uppercase()
}

fn is_upper_digit(b: u8) -> bool {
    b.is_ascii_uppercase() || b.is_ascii_digit()
}

pub fn id3v2_is_valid_frame_name(framename: &Value, major: &Value) -> R<Value> {
    let bytes = string_arg("preg_match", 2, "subject", framename)?;
    let rest = if major.loose_eq(&Value::Int(2)) {
        2
    } else if major.loose_eq(&Value::Int(3)) || major.loose_eq(&Value::Int(4)) {
        3
    } else {
        return Ok(no());
    };
    let hit = bytes
        .windows(rest + 1)
        .any(|w| is_upper(w[0]) && w[1..].iter().all(|b| is_upper_digit(*b)));
    Ok(Value::Int(i64::from(hit)))
}

pub fn id3v2_is_a_number(number: &Value, allowdecimal: &Value, allownegative: &Value) -> R<Value> {
    let bytes = string_arg("preg_match", 2, "subject", number)?;
    let mut i = 0;
    if allownegative.to_bool() && bytes.first() == Some(&b'-') {
        i = 1;
    }
    let start = i;
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    if i == start {
        return Ok(Value::Int(0));
    }
    if allowdecimal.to_bool() && bytes.get(i) == Some(&b'.') {
        let mut j = i + 1;
        while bytes.get(j).is_some_and(u8::is_ascii_digit) {
            j += 1;
        }
        if j > i + 1 {
            i = j;
        }
    }
    let end_ok = i == bytes.len() || (i + 1 == bytes.len() && bytes[i] == b'\n');
    Ok(Value::Int(i64::from(end_ok)))
}

pub fn id3v2_is_valid_date_stamp_string(datestamp: &Value) -> R<Value> {
    let bytes = string_arg("preg_match", 2, "subject", datestamp)?;
    let body = match bytes.len() {
        8 => &bytes[..],
        9 if bytes[8] == b'\n' => &bytes[..8],
        _ => return Ok(no()),
    };
    let digit = |i: usize| body[i].is_ascii_digit();
    let shape = matches!(body[0], b'1' | b'2')
        && (1..4).all(digit)
        && matches!(body[4], b'0' | b'1')
        && digit(5)
        && matches!(body[6], b'0'..=b'3')
        && digit(7);
    if !shape {
        return Ok(no());
    }
    let num = |a: usize, b: usize| -> i64 {
        std::str::from_utf8(&body[a..b])
            .unwrap_or("0")
            .parse()
            .unwrap_or(0)
    };
    let (year, month, day) = (num(0, 4), num(4, 6), num(6, 8));
    if year == 0 || month == 0 || day == 0 || month > 12 || day > 31 {
        return Ok(no());
    }
    if day > 30 && matches!(month, 4 | 6 | 9 | 11) {
        return Ok(no());
    }
    if day > 29 && month == 2 {
        return Ok(no());
    }
    Ok(Value::Bool(true))
}

pub fn id3v2_header_length(major: &Value) -> Value {
    Value::Int(if major.loose_eq(&Value::Int(2)) {
        6
    } else {
        10
    })
}

pub fn id3v2_itunes_broken_frame_name(frame_name: &Value) -> R<Value> {
    let bytes = string_arg("strlen", 1, "string", frame_name)?;
    if bytes.len() == 4 && (bytes[3] == b' ' || bytes[3] == 0) {
        let key = Key::from_bytes(bytes[..3].to_vec());
        if let Some(T::S(s)) = find(tables::ID3V2_ITUNES_BROKEN_FRAMES, &key) {
            return Ok(Value::String(s.to_vec()));
        }
    }
    Ok(no())
}

// ---- MP3 (module.audio.mp3.php) ----

fn table_value(table: &'static [(K, T)]) -> Value {
    t_to_value(&T::A(table))
}

pub fn mp3_version_array() -> Value {
    table_value(tables::MP3_VERSION)
}
pub fn mp3_layer_array() -> Value {
    table_value(tables::MP3_LAYER)
}
pub fn mp3_bitrate_array() -> Value {
    table_value(tables::MP3_BITRATE)
}
pub fn mp3_frequency_array() -> Value {
    table_value(tables::MP3_FREQUENCY)
}
pub fn mp3_channel_mode_array() -> Value {
    table_value(tables::MP3_CHANNEL_MODE)
}
pub fn mp3_mode_extension_array() -> Value {
    table_value(tables::MP3_MODE_EXTENSION)
}
pub fn mp3_emphasis_array() -> Value {
    table_value(tables::MP3_EMPHASIS)
}

/// `getid3_mp3::MPEGaudioHeaderDecode( $Header4Bytes )`.
pub fn mp3_header_decode(header: &Value) -> R<Value> {
    let bytes = string_arg("strlen", 1, "string", header)?;
    if bytes.len() != 4 {
        return Ok(no());
    }
    let b = |i: usize| i64::from(bytes[i]);
    let mut out = PhpArray::new();
    let mut put =
        |name: &str, v: i64| out.insert(Key::String(name.as_bytes().to_vec()), Value::Int(v));
    put("synch", (((b(0) << 8) | b(1)) & 0xFFE0) >> 4);
    put("version", (b(1) & 0x18) >> 3);
    put("layer", (b(1) & 0x06) >> 1);
    put("protection", b(1) & 0x01);
    put("bitrate", (b(2) & 0xF0) >> 4);
    put("sample_rate", (b(2) & 0x0C) >> 2);
    put("padding", (b(2) & 0x02) >> 1);
    put("private", b(2) & 0x01);
    put("channelmode", (b(3) & 0xC0) >> 6);
    put("modeextension", (b(3) & 0x30) >> 4);
    put("copyright", (b(3) & 0x08) >> 3);
    put("original", (b(3) & 0x04) >> 2);
    put("emphasis", b(3) & 0x03);
    Ok(Value::Array(out))
}

fn raw(array: &PhpArray, name: &str) -> Value {
    array
        .get_bytes(name.as_bytes())
        .cloned()
        .unwrap_or(Value::Null)
}

/// Nested `isset( $table[ $a ][ $b ]... )`.
fn isset_path(table: &'static [(K, T)], keys: &[Value]) -> R<bool> {
    let mut current = table;
    for (i, k) in keys.iter().enumerate() {
        let Some(t) = find(current, &offset(k)?) else {
            return Ok(false);
        };
        if i + 1 == keys.len() {
            return Ok(!matches!(t, T::N));
        }
        match t {
            T::A(items) => current = items,
            _ => return Ok(false),
        }
    }
    Ok(true)
}

fn array_value(t: &T) -> Value {
    t_to_value(t)
}

/// `getid3_mp3::MPEGaudioHeaderValid( $rawarray, $echoerrors, $allowBitrate15 )`.
/// The `$echoerrors` output is not ported.
pub fn mp3_header_valid(rawarray: &Value, echoerrors: &Value, allow15: &Value) -> R<Value> {
    if echoerrors.to_bool() {
        return Err(Thrown {
            class: "Error",
            message: "Unsupported: MPEGaudioHeaderValid echoes its errors".into(),
        });
    }
    let Value::Array(raw_array) = rawarray else {
        return Ok(no());
    };
    let synch = raw(raw_array, "synch");
    if matches!(synch, Value::Null) || (synch.to_int() & 0x0FFE) != 0x0FFE {
        return Ok(no());
    }
    let version_key = raw(raw_array, "version");
    let Some(version) = find(tables::MP3_VERSION, &offset(&version_key)?) else {
        return Ok(no());
    };
    let decoded_version = array_value(version);
    let layer_key = raw(raw_array, "layer");
    let Some(layer) = find(tables::MP3_LAYER, &offset(&layer_key)?) else {
        return Ok(no());
    };
    let decoded_layer = array_value(layer);
    let bitrate = raw(raw_array, "bitrate");
    if !isset_path(
        tables::MP3_BITRATE,
        &[
            decoded_version.clone(),
            decoded_layer.clone(),
            bitrate.clone(),
        ],
    )? && (!bitrate.loose_eq(&Value::Int(15)) || !allow15.to_bool())
    {
        return Ok(no());
    }
    if !isset_path(
        tables::MP3_FREQUENCY,
        &[decoded_version, raw(raw_array, "sample_rate")],
    )? {
        return Ok(no());
    }
    if find(
        tables::MP3_CHANNEL_MODE,
        &offset(&raw(raw_array, "channelmode"))?,
    )
    .is_none()
    {
        return Ok(no());
    }
    if !isset_path(
        tables::MP3_MODE_EXTENSION,
        &[decoded_layer, raw(raw_array, "modeextension")],
    )? {
        return Ok(no());
    }
    if find(tables::MP3_EMPHASIS, &offset(&raw(raw_array, "emphasis"))?).is_none() {
        return Ok(no());
    }
    Ok(Value::Bool(true))
}

pub fn mp3_header_bytes_valid(head4: &Value, allow15: &Value) -> R<Value> {
    let decoded = mp3_header_decode(head4)?;
    mp3_header_valid(&decoded, &Value::Bool(false), allow15)
}

type FrameKey = (Key, Key, Key, Key, Key);

fn frame_cache() -> &'static std::sync::Mutex<std::collections::HashMap<FrameKey, Value>> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<FrameKey, Value>>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// `getid3_mp3::MPEGaudioFrameLength( &$bitrate, &$version, &$layer, $padding, &$samplerate )`,
/// including its static memo (keyed by the normalised array offsets).
pub fn mp3_frame_length(
    bitrate: &Value,
    version: &Value,
    layer: &Value,
    padding: &Value,
    samplerate: &Value,
) -> R<Value> {
    let key = (
        offset(bitrate)?,
        offset(version)?,
        offset(layer)?,
        offset(padding)?,
        offset(samplerate)?,
    );
    if let Some(hit) = frame_cache().lock().expect("frame cache").get(&key) {
        return Ok(hit.clone());
    }
    let mut result = no();
    if !bitrate.loose_eq(&text("free")) {
        let loose = |v: &Value, n: &str| v.loose_eq(&text(n));
        let (coefficient, slot) = if loose(version, "1") {
            if loose(layer, "1") {
                (48.0, 4.0)
            } else {
                (144.0, 1.0)
            }
        } else if loose(layer, "1") {
            (24.0, 4.0)
        } else if loose(layer, "2") {
            (144.0, 1.0)
        } else {
            (72.0, 1.0)
        };
        if compare_int(samplerate, 0) == Ordering::Greater {
            let new =
                (coefficient * bitrate.to_number().to_float()) / samplerate.to_number().to_float();
            let mut new = (new / slot).floor() * slot;
            if padding.to_bool() {
                new += slot;
            }
            result = Value::Int(new as i64);
        }
    }
    frame_cache()
        .lock()
        .expect("frame cache")
        .insert(key, result.clone());
    Ok(result)
}

fn bitrate_table() -> &'static std::sync::Mutex<std::collections::HashMap<i64, Value>> {
    static TABLE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<i64, Value>>> =
        std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut m = std::collections::HashMap::new();
        m.insert(0, text("-"));
        std::sync::Mutex::new(m)
    })
}

/// `getid3_mp3::ClosestStandardMP3Bitrate( $bit_rate )`, including its static table.
pub fn mp3_closest_standard_bitrate(bit_rate: &Value) -> R<Value> {
    const STANDARD: [i64; 17] = [
        320000, 256000, 224000, 192000, 160000, 128000, 112000, 96000, 80000, 64000, 56000, 48000,
        40000, 32000, 24000, 16000, 8000,
    ];
    let number = bit_rate.to_number().to_float();
    let round_bit_rate = wprs_php::functions::round(number, -3) as i64;
    let mut table = bitrate_table().lock().expect("bitrate table");
    if let std::collections::hash_map::Entry::Vacant(slot) = table.entry(round_bit_rate) {
        if round_bit_rate > STANDARD[0] {
            let digits = bit_rate.to_string_bytes().len() as i32;
            slot.insert(Value::Float(wprs_php::functions::round(number, 2 - digits)));
        } else {
            let mut current = STANDARD[0];
            for standard in STANDARD {
                if (round_bit_rate as f64) >= standard as f64 + ((current - standard) as f64 / 2.0)
                {
                    break;
                }
                current = standard;
            }
            slot.insert(Value::Int(current));
        }
    }
    Ok(table[&round_bit_rate].clone())
}

pub fn mp3_xing_vbr_id_offset(version: &Value, channelmode: &Value) -> R<Value> {
    let inner = match find(tables::MP3_XING_VBR_ID_OFFSET, &offset(version)?) {
        Some(T::A(items)) => *items,
        _ => return Ok(Value::Null),
    };
    Ok(match find(inner, &offset(channelmode)?) {
        Some(t) => t_to_value(t),
        None => Value::Null,
    })
}

pub fn mp3_lame_vbr_method_lookup(id: &Value) -> R<Value> {
    lookup(tables::MP3_LAME_VBR_METHOD, id, text(""))
}
pub fn mp3_lame_misc_stereo_mode_lookup(id: &Value) -> R<Value> {
    lookup(tables::MP3_LAME_STEREO_MODE, id, text(""))
}
pub fn mp3_lame_misc_source_sample_frequency_lookup(id: &Value) -> R<Value> {
    lookup(tables::MP3_LAME_SOURCE_FREQ, id, text(""))
}
pub fn mp3_lame_surround_info_lookup(id: &Value) -> R<Value> {
    lookup(tables::MP3_LAME_SURROUND, id, text("reserved"))
}

/// `getid3_mp3::LAMEpresetUsedLookup( $LAMEtag )`.
pub fn mp3_lame_preset_used_lookup(tag: &Value) -> R<Value> {
    let Value::Array(tag_array) = tag else {
        if matches!(tag, Value::String(_)) {
            return Err(Thrown {
                class: "TypeError",
                message: "Cannot access offset of type string on string".into(),
            });
        }
        return Ok(text(""));
    };
    let preset = raw(tag_array, "preset_used_id");
    if preset.loose_eq(&Value::Int(0)) {
        return Ok(text(""));
    }
    let vbr_method = raw(tag_array, "vbr_method");
    let raw_method = match tag_array.get_bytes(b"raw") {
        Some(Value::Array(r)) => raw(r, "vbr_method"),
        _ => Value::Null,
    };
    let fast = if raw_method.loose_eq(&Value::Int(4)) {
        "fast "
    } else {
        ""
    };
    let id = match offset(&preset)? {
        Key::Int(i) => i,
        Key::String(_) => {
            return Ok(Value::String(
                [
                    b"new/unknown preset: ".as_slice(),
                    &preset.to_string_bytes(),
                    b" - report to info@getid3.org",
                ]
                .concat(),
            ));
        }
    };
    let fixed: Option<String> = match id {
        1000 => Some("--r3mix".into()),
        1001 => Some("--alt-preset standard".into()),
        1002 => Some("--alt-preset extreme".into()),
        1003 => Some("--alt-preset insane".into()),
        1004 => Some("--alt-preset fast standard".into()),
        1005 => Some("--alt-preset fast extreme".into()),
        1006 => Some("--alt-preset medium".into()),
        1007 => Some("--alt-preset fast medium".into()),
        1010 => Some("--preset portable".into()),
        1015 => Some("--preset radio".into()),
        320 => Some("--preset insane".into()),
        410 => Some("-V9".into()),
        420 => Some("-V8".into()),
        440 => Some("-V6".into()),
        430 => Some("--preset radio".into()),
        450 => Some(format!("--preset {fast}portable")),
        460 => Some(format!("--preset {fast}medium")),
        470 => Some("--r3mix".into()),
        480 => Some(format!("--preset {fast}standard")),
        490 => Some("-V1".into()),
        500 => Some(format!("--preset {fast}extreme")),
        8..=319 => {
            if vbr_method.loose_eq(&text("cbr")) {
                let mut s = b"--alt-preset ".to_vec();
                s.extend_from_slice(&vbr_method.to_string_bytes());
                s.extend_from_slice(format!(" {id}").as_bytes());
                return Ok(Value::String(s));
            }
            Some(format!("--alt-preset {id}"))
        }
        _ => None,
    };
    Ok(match fixed {
        Some(s) => text(&s),
        None => Value::String(
            [
                b"new/unknown preset: ".as_slice(),
                &preset.to_string_bytes(),
                b" - report to info@getid3.org",
            ]
            .concat(),
        ),
    })
}

// ---- Matroska (module.audio-video.matroska.php) ----

/// `isset( $table[ $key ] ) ? $table[ $key ] : $key`.
fn lookup_or_key(table: &'static [(K, T)], key: &Value) -> R<Value> {
    Ok(match find(table, &offset(key)?) {
        Some(t) => t_to_value(t),
        None => key.clone(),
    })
}

pub fn mkv_target_type_value(v: &Value) -> R<Value> {
    lookup_or_key(tables::MKV_TARGET_TYPE, v)
}
pub fn mkv_block_lacing_type(v: &Value) -> R<Value> {
    lookup_or_key(tables::MKV_BLOCK_LACING, v)
}
pub fn mkv_codec_id_to_common_name(v: &Value) -> R<Value> {
    lookup_or_key(tables::MKV_CODEC_ID, v)
}
pub fn mkv_display_unit(v: &Value) -> R<Value> {
    lookup(tables::MKV_DISPLAY_UNIT, v, text("unknown"))
}

// ---- RIFF (module.audio-video.riff.php) lookups over EmbeddedLookup ----

pub fn riff_wave_sndm_tag_lookup(tag: &Value) -> R<Value> {
    embedded_lookup(tag, "riff-sndm")
}

/// `getid3_riff::wFormatTagLookup( $wFormatTag )`: `'0x'.str_pad(strtoupper(dechex($n)),4,'0',LEFT)`.
pub fn riff_wformat_tag_lookup(tag: &Value) -> R<Value> {
    let n = match tag {
        Value::Array(_) => {
            return Err(Thrown {
                class: "TypeError",
                message: "dechex(): Argument #1 ($num) must be of type int, array given".into(),
            });
        }
        other => other.to_int(),
    };
    let hex = format!("0x{:0>4}", format!("{:X}", n as u64));
    embedded_lookup(&text(&hex), "riff-wFormatTag")
}

pub fn riff_fourcc_lookup(fourcc: &Value) -> R<Value> {
    embedded_lookup(fourcc, "riff-fourcc")
}

// ---- ASF (module.audio-video.asf.php) ----

pub fn asf_codec_list_object_type_lookup(v: &Value) -> R<Value> {
    lookup(tables::ASF_CODEC_LIST_TYPE, v, text("Invalid Codec Type"))
}

pub fn asf_known_guids() -> Value {
    table_value(tables::ASF_KNOWN_GUIDS)
}

/// `getid3_asf::GUIDname( $GUIDstring )`: `array_search()`, a loose search.
pub fn asf_guid_name(guid: &Value) -> Value {
    for (key, value) in tables::ASF_KNOWN_GUIDS.iter() {
        if let T::S(text) = value
            && Value::String(text.to_vec()).loose_eq(guid)
        {
            return key_value(key);
        }
    }
    no()
}

pub fn asf_index_object_index_type_lookup(v: &Value) -> R<Value> {
    lookup(tables::ASF_INDEX_TYPE, v, text("invalid"))
}

/// `hexdec()`: non-hex characters are ignored.
fn hexdec(bytes: &[u8]) -> i64 {
    bytes
        .iter()
        .filter_map(|b| (*b as char).to_digit(16))
        .fold(0i64, |acc, d| {
            acc.wrapping_mul(16).wrapping_add(i64::from(d))
        })
}

/// `getid3_asf::GUIDtoBytestring( $GUIDstring )`.
pub fn asf_guid_to_bytestring(guid: &Value) -> R<Value> {
    let bytes = string_arg("substr", 1, "string", guid)?;
    let piece = |at: usize| -> u8 {
        let start = at.min(bytes.len());
        let end = (at + 2).min(bytes.len());
        (hexdec(&bytes[start..end]) & 0xff) as u8
    };
    let order = [6, 4, 2, 0, 11, 9, 16, 14, 19, 21, 24, 26, 28, 30, 32, 34];
    Ok(Value::String(order.iter().map(|at| piece(*at)).collect()))
}

/// `getid3_asf::BytestringToGUID( $Bytestring )`: a missing byte reads as 0.
pub fn asf_bytestring_to_guid(bytes: &Value) -> R<Value> {
    let raw = match bytes {
        Value::String(s) => s.clone(),
        _ => Vec::new(),
    };
    let at = |i: usize| raw.get(i).copied().unwrap_or(0);
    let hex = |i: usize| format!("{:02x}", at(i));
    let groups: [&[usize]; 5] = [
        &[3, 2, 1, 0],
        &[5, 4],
        &[7, 6],
        &[8, 9],
        &[10, 11, 12, 13, 14, 15],
    ];
    let out: Vec<String> = groups
        .iter()
        .map(|g| g.iter().map(|i| hex(*i)).collect::<String>())
        .collect();
    Ok(text(&out.join("-").to_uppercase()))
}

/// Numeric `$a - $b`.
fn numeric_sub(a: &Value, b: i64) -> R<Value> {
    arith_operand(a, "string", "-", "int")?;
    if matches!(a, Value::Array(_)) {
        return Err(Thrown {
            class: "TypeError",
            message: "Unsupported operand types: array - int".into(),
        });
    }
    Ok(match a.to_number() {
        Value::Int(i) => match i.checked_sub(b) {
            Some(r) => Value::Int(r),
            None => Value::Float(i as f64 - b as f64),
        },
        other => Value::Float(other.to_float() - b as f64),
    })
}

/// Numeric `$a / 10000000`.
fn numeric_div(a: &Value, divisor: i64) -> Value {
    match a {
        Value::Int(i) if i % divisor == 0 => Value::Int(i / divisor),
        Value::Int(i) => Value::Float(*i as f64 / divisor as f64),
        other => Value::Float(other.to_float() / divisor as f64),
    }
}

/// `getid3_asf::FILETIMEtoUNIXtime( $FILETIME, $round )`.
pub fn asf_filetime_to_unix_time(filetime: &Value, round: &Value) -> R<Value> {
    let shifted = numeric_div(&numeric_sub(filetime, 116_444_736_000_000_000)?, 10_000_000);
    if round.to_bool() {
        return Ok(Value::Int(
            wprs_php::functions::round(shifted.to_float(), 0) as i64,
        ));
    }
    Ok(shifted)
}

pub fn asf_wm_picture_type_lookup(v: &Value) -> R<Value> {
    lookup(tables::ASF_WM_PICTURE_TYPE, v, text(""))
}

pub fn asf_metadata_library_object_data_type_lookup(v: &Value) -> R<Value> {
    lookup(tables::ASF_METADATA_LIBRARY_TYPE, v, text("invalid"))
}

/// `getid3_asf::TrimTerm( $string )`.
pub fn asf_trim_term(string: &Value) -> R<Value> {
    let bytes = string_arg("substr", 1, "string", string)?;
    if bytes.len() >= 2 && bytes[bytes.len() - 2..] == [0, 0] {
        return Ok(Value::String(bytes[..bytes.len() - 2].to_vec()));
    }
    Ok(Value::String(bytes))
}

// ---- RIFF parsers (module.audio-video.riff.php) ----

fn php_substr(bytes: &[u8], start: usize, len: usize) -> Vec<u8> {
    if start >= bytes.len() {
        return Vec::new();
    }
    bytes[start..(start + len).min(bytes.len())].to_vec()
}

fn int_value(r: R<Value>) -> R<Value> {
    r
}

/// `getid3_riff::parseWAVEFORMATex( $WaveFormatExData )`.
pub fn riff_parse_waveformatex(data: &Value) -> R<Value> {
    let bytes = string_arg("substr", 1, "string", data)?;
    let mut fields: Vec<(&str, Vec<u8>)> = vec![
        ("wFormatTag", php_substr(&bytes, 0, 2)),
        ("nChannels", php_substr(&bytes, 2, 2)),
        ("nSamplesPerSec", php_substr(&bytes, 4, 4)),
        ("nAvgBytesPerSec", php_substr(&bytes, 8, 4)),
        ("nBlockAlign", php_substr(&bytes, 12, 2)),
        ("wBitsPerSample", php_substr(&bytes, 14, 2)),
    ];
    if bytes.len() > 16 {
        fields.push(("cbSize", php_substr(&bytes, 16, 2)));
    }
    let mut raw_array = PhpArray::new();
    for (name, piece) in &fields {
        let v = int_value(lib::little_endian2int(
            &Value::String(piece.clone()),
            &Value::Bool(false),
        ))?;
        raw_array.insert(Key::String(name.as_bytes().to_vec()), v);
    }
    let get = |name: &str| {
        raw_array
            .get_bytes(name.as_bytes())
            .cloned()
            .unwrap_or(Value::Null)
    };
    let mut out = PhpArray::new();
    let mut put = |name: &str, v: Value| out.insert(Key::String(name.as_bytes().to_vec()), v);
    put("raw", Value::Array(raw_array.clone()));
    put("codec", riff_wformat_tag_lookup(&get("wFormatTag"))?);
    put("channels", get("nChannels"));
    put("sample_rate", get("nSamplesPerSec"));
    put("bitrate", mul_int(&get("nAvgBytesPerSec"), 8));
    put("bits_per_sample", get("wBitsPerSample"));
    Ok(Value::Array(out))
}

fn mul_int(a: &Value, n: i64) -> Value {
    match a.to_number() {
        Value::Int(i) => match i.checked_mul(n) {
            Some(r) => Value::Int(r),
            None => Value::Float(i as f64 * n as f64),
        },
        other => Value::Float(other.to_float() * n as f64),
    }
}

/// `getid3_riff::ParseBITMAPINFOHEADER( $BITMAPINFOHEADER, $littleEndian )`.
pub fn riff_parse_bitmapinfoheader(data: &Value, little_endian: &Value) -> R<Value> {
    let bytes = string_arg("substr", 1, "string", data)?;
    let fields: [(&str, usize, usize); 10] = [
        ("biSize", 0, 4),
        ("biWidth", 4, 4),
        ("biHeight", 8, 4),
        ("biPlanes", 12, 2),
        ("biBitCount", 14, 2),
        ("biSizeImage", 20, 4),
        ("biXPelsPerMeter", 24, 4),
        ("biYPelsPerMeter", 28, 4),
        ("biClrUsed", 32, 4),
        ("biClrImportant", 36, 4),
    ];
    let mut out = PhpArray::new();
    for (name, start, len) in fields {
        let piece = Value::String(php_substr(&bytes, start, len));
        let v = if little_endian.to_bool() {
            lib::little_endian2int(&piece, &Value::Bool(false))?
        } else {
            lib::big_endian2int(&piece, &Value::Bool(false), &Value::Bool(false))?
        };
        out.insert(Key::String(name.as_bytes().to_vec()), v);
    }
    out.insert(
        Key::String(b"fourcc".to_vec()),
        Value::String(php_substr(&bytes, 16, 4)),
    );
    Ok(Value::Array(out))
}

/// `getid3_riff::ParseDIVXTAG( $DIVXTAG, $raw )`.
pub fn riff_parse_divxtag(data: &Value, raw: &Value) -> R<Value> {
    let bytes = string_arg("substr", 1, "string", data)?;
    let field = |start: usize, len: usize| php_trim(&php_substr(&bytes, start, len));
    let int_of = |b: Vec<u8>| Value::Int(Value::String(b).to_int());
    let genre_id = int_of(field(112, 3)).to_int();
    let rating_id = php_substr(&bytes, 115, 1)
        .first()
        .copied()
        .map_or(0, i64::from);
    let name = |table: &'static [(K, T)], id: i64| match find(table, &Key::Int(id)) {
        Some(t) => t_to_value(t),
        None => Value::Int(id),
    };
    let mut entries: Vec<(&str, Value)> = vec![
        ("title", Value::String(field(0, 32))),
        ("artist", Value::String(field(32, 28))),
        ("year", int_of(field(60, 4))),
        ("comment", Value::String(field(64, 48))),
        ("genre_id", Value::Int(genre_id)),
        ("rating_id", Value::Int(rating_id)),
        ("genre", name(tables::RIFF_DIVX_GENRE, genre_id)),
        ("rating", name(tables::RIFF_DIVX_RATING, rating_id)),
    ];
    if !raw.to_bool() {
        entries.retain(|(k, _)| *k != "genre_id" && *k != "rating_id");
        entries.retain(|(_, v)| v.to_bool());
    }
    let mut out = PhpArray::new();
    for (k, v) in entries {
        let mut wrapped = PhpArray::new();
        wrapped.insert(Key::Int(0), v);
        out.insert(Key::String(k.as_bytes().to_vec()), Value::Array(wrapped));
    }
    Ok(Value::Array(out))
}

/// `getid3_riff::parseComments( &$RIFFinfoArray, &$CommentsTargetArray )`: returns the
/// updated target array.
pub fn riff_parse_comments(info: &Value, target: &Value) -> R<Value> {
    const KEYS: [(&str, &str); 41] = [
        ("IARL", "archivallocation"),
        ("IART", "artist"),
        ("ICDS", "costumedesigner"),
        ("ICMS", "commissionedby"),
        ("ICMT", "comment"),
        ("ICNT", "country"),
        ("ICOP", "copyright"),
        ("ICRD", "creationdate"),
        ("IDIM", "dimensions"),
        ("IDIT", "digitizationdate"),
        ("IDPI", "resolution"),
        ("IDST", "distributor"),
        ("IEDT", "editor"),
        ("IENG", "engineers"),
        ("IFRM", "accountofparts"),
        ("IGNR", "genre"),
        ("IKEY", "keywords"),
        ("ILGT", "lightness"),
        ("ILNG", "language"),
        ("IMED", "orignalmedium"),
        ("IMUS", "composer"),
        ("INAM", "title"),
        ("IPDS", "productiondesigner"),
        ("IPLT", "palette"),
        ("IPRD", "product"),
        ("IPRO", "producer"),
        ("IPRT", "part"),
        ("IRTD", "rating"),
        ("ISBJ", "subject"),
        ("ISFT", "software"),
        ("ISGN", "secondarygenre"),
        ("ISHP", "sharpness"),
        ("ISRC", "sourcesupplier"),
        ("ISRF", "digitizationsource"),
        ("ISTD", "productionstudio"),
        ("ISTR", "starring"),
        ("ITCH", "encoded_by"),
        ("IWEB", "url"),
        ("IWRI", "writer"),
        ("____", "comment"),
        ("", ""),
    ];
    let mut target_array = match target {
        Value::Array(a) => a.clone(),
        _ => PhpArray::new(),
    };
    let mut changed = false;
    let Value::Array(info_array) = info else {
        return Ok(target.clone());
    };
    for (key, name) in KEYS.iter().take(40) {
        let Some(Value::Array(comments)) = info_array.get_bytes(key.as_bytes()) else {
            continue;
        };
        for (_, commentdata) in comments.iter() {
            let data = match commentdata {
                Value::Array(a) => a.get_bytes(b"data").cloned().unwrap_or(Value::Null),
                _ => Value::Null,
            };
            let bytes = data.to_string_bytes();
            if data.to_bool() && !php_trim(&bytes).is_empty() {
                changed = true;
                let trimmed = Value::String(php_trim(&bytes));
                let name_key = Key::from_bytes(name.as_bytes().to_vec());
                match target_array.get(&name_key) {
                    Some(Value::Array(existing)) => {
                        let mut list = existing.clone();
                        let next = list
                            .iter()
                            .filter_map(|(k, _)| match k {
                                Key::Int(i) => Some(*i),
                                Key::String(_) => None,
                            })
                            .max()
                            .map_or(0, |m| m + 1);
                        list.insert(Key::Int(next), trimmed);
                        target_array.insert(name_key, Value::Array(list));
                    }
                    _ => {
                        let mut list = PhpArray::new();
                        list.insert(Key::Int(0), trimmed);
                        target_array.insert(name_key, Value::Array(list));
                    }
                }
            }
        }
    }
    if !changed {
        return Ok(target.clone());
    }
    Ok(Value::Array(target_array))
}

// ---- getid3_lib by-reference helpers ----

/// `getid3_lib::ksort_recursive( &$theArray )`: the sorted array.
pub fn ksort_recursive(array: &Value) -> R<Value> {
    let Value::Array(items) = array else {
        return Err(Thrown {
            class: "TypeError",
            message: format!(
                "ksort(): Argument #1 ($array) must be of type array, {} given",
                lib_type_name(array)
            ),
        });
    };
    let mut sorted = items.clone();
    wprs_php::functions_php::wp_recursive_ksort(&mut sorted);
    Ok(Value::Array(sorted))
}

fn lib_type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(true) => "true",
        Value::Bool(false) => "false",
        Value::Int(_) => "int",
        Value::Float(_) => "float",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object { .. } => "object",
    }
}

/// `getid3_lib::safe_inc( &$variable, $increment )`: the updated variable.
pub fn safe_inc(variable: &Value, increment: &Value) -> R<Value> {
    if matches!(variable, Value::Null) {
        return Ok(increment.clone());
    }
    if let (Value::Array(left), Value::Array(right)) = (variable, increment) {
        let mut union = left.clone();
        for (k, v) in right.iter() {
            if union.get(k).is_none() {
                union.insert(k.clone(), v.clone());
            }
        }
        return Ok(Value::Array(union));
    }
    if matches!(variable, Value::Array(_)) || matches!(increment, Value::Array(_)) {
        return Err(Thrown {
            class: "TypeError",
            message: format!(
                "Unsupported operand types: {} + {}",
                php_type(variable),
                php_type(increment)
            ),
        });
    }
    arith_operand(variable, "string", "+", &php_type(increment))?;
    arith_operand(increment, &php_type(variable), "+", "string")?;
    let (a, b) = (variable.to_number(), increment.to_number());
    Ok(match (a, b) {
        (Value::Int(x), Value::Int(y)) => match x.checked_add(y) {
            Some(r) => Value::Int(r),
            None => Value::Float(x as f64 + y as f64),
        },
        (x, y) => Value::Float(x.to_float() + y.to_float()),
    })
}

/// The operand type name PHP prints in "Unsupported operand types".
fn php_type(v: &Value) -> String {
    match v {
        Value::Bool(_) => "bool".into(),
        other => lib_type_name(other).into(),
    }
}

// ---- getID3 (getid3.php): file format detection ----

pub fn getid3_get_file_format_array() -> Value {
    table_value(tables::GETID3_FORMAT_ARRAY)
}

fn preg(pattern: &[u8], subject: &[u8]) -> R<bool> {
    wprs_php::pcre::preg_match(pattern, subject)
        .map(|m| m.is_some())
        .map_err(|e| Thrown {
            class: "Error",
            message: e.to_string(),
        })
}

fn with_include(entry: &T) -> Value {
    let Value::Array(mut info) = t_to_value(entry) else {
        return no();
    };
    let get = |name: &str| {
        info.get_bytes(name.as_bytes())
            .map(Value::to_string_bytes)
            .unwrap_or_default()
    };
    let include = [
        b"module.".as_slice(),
        &get("group"),
        b".",
        &get("module"),
        b".php",
    ]
    .concat();
    info.insert(Key::String(b"include".to_vec()), Value::String(include));
    Value::Array(info)
}

/// `getID3::GetFileFormat( &$filedata, $filename )`.
pub fn getid3_get_file_format(filedata: &Value, filename: &Value) -> R<Value> {
    let data = string_arg("preg_match", 2, "subject", filedata)?;
    for (_, entry) in tables::GETID3_FORMAT_ARRAY.iter() {
        let T::A(fields) = entry else { continue };
        let Some(T::S(pattern)) = find(fields, &Key::String(b"pattern".to_vec())) else {
            continue;
        };
        if pattern.is_empty() || *pattern == b"0" {
            continue;
        }
        let full = [b"#".as_slice(), pattern, b"#s"].concat();
        if preg(&full, &data)? {
            return Ok(with_include(entry));
        }
    }
    let name = string_arg("preg_match", 2, "subject", filename)?;
    let format = |key: &str| -> Value {
        match find(
            tables::GETID3_FORMAT_ARRAY,
            &Key::String(key.as_bytes().to_vec()),
        ) {
            Some(t) => with_include(t),
            None => no(),
        }
    };
    if preg(br"#\.mp[123a]$#i", &name)? {
        return Ok(format("mp3"));
    }
    if preg(br"#\.mp[cp\+]$#i", &name)?
        && preg(
            br"#[\x00\x01\x10\x11\x40\x41\x50\x51\x80\x81\x90\x91\xC0\xC1\xD0\xD1][\x20-37][\x00\x20\x40\x60\x80\xA0\xC0\xE0]#s",
            &data,
        )?
    {
        return Ok(format("mpc"));
    }
    if preg(br"#\.cue$#i", &name)?
        && preg(br#"#FILE "[^"]+" (BINARY|MOTOROLA|AIFF|WAVE|MP3)#"#, &data)?
    {
        return Ok(format("cue"));
    }
    Ok(no())
}

// ---- ID3v2 instance lookups and FLAC STREAMINFO ----

pub fn id3v2_lookup_ext_header_tag_size_limits(i: &Value) -> R<Value> {
    lookup(tables::ID3V2_EXT_TAG_SIZE, i, text(""))
}
pub fn id3v2_lookup_ext_header_text_encodings(i: &Value) -> R<Value> {
    lookup(tables::ID3V2_EXT_TEXT_ENCODINGS, i, text(""))
}
pub fn id3v2_lookup_ext_header_text_field_size(i: &Value) -> R<Value> {
    lookup(tables::ID3V2_EXT_TEXT_FIELD_SIZE, i, text(""))
}
pub fn id3v2_lookup_ext_header_image_encoding(i: &Value) -> R<Value> {
    lookup(tables::ID3V2_EXT_IMAGE_ENCODING, i, text(""))
}
pub fn id3v2_lookup_ext_header_image_size_size(i: &Value) -> R<Value> {
    lookup(tables::ID3V2_EXT_IMAGE_SIZE, i, text(""))
}
pub fn id3v2_lookup_currency_units(id: &Value) -> R<Value> {
    embedded_lookup(id, "id3v2-currency-units")
}
pub fn id3v2_lookup_currency_country(id: &Value) -> R<Value> {
    embedded_lookup(id, "id3v2-currency-country")
}

/// `getid3_flac::parseSTREAMINFOdata( $BlockData )`.
pub fn flac_parse_streaminfo_data(block: &Value) -> R<Value> {
    let bytes = string_arg("substr", 1, "string", block)?;
    let piece = |start: usize, len: usize| Value::String(php_substr(&bytes, start, len));
    let be = |v: Value| lib::big_endian2int(&v, &Value::Bool(false), &Value::Bool(false));
    let mut out = PhpArray::new();
    let mut put = |name: &str, v: Value| out.insert(Key::String(name.as_bytes().to_vec()), v);
    put("min_block_size", be(piece(0, 2))?);
    put("max_block_size", be(piece(2, 2))?);
    put("min_frame_size", be(piece(4, 3))?);
    put("max_frame_size", be(piece(7, 3))?);
    let bin = lib::big_endian2bin(&piece(10, 8))?;
    let bits = |start: usize, len: usize| Value::String(php_substr(&bin, start, len));
    let dec = |v: Value| lib::bin2dec(&v, &Value::Bool(false));
    put("sample_rate", dec(bits(0, 20))?);
    put("channels", add_one(dec(bits(20, 3))?));
    put("bits_per_sample", add_one(dec(bits(23, 5))?));
    put("samples_stream", dec(bits(28, 36))?);
    put("audio_signature", piece(18, 16));
    Ok(Value::Array(out))
}

fn add_one(v: Value) -> Value {
    match v {
        Value::Int(i) => match i.checked_add(1) {
            Some(r) => Value::Int(r),
            None => Value::Float(i as f64 + 1.0),
        },
        other => Value::Float(other.to_float() + 1.0),
    }
}

// ---- QuickTime (module.audio-video.quicktime.php) lookups ----

/// `getid3_quicktime::QuicktimeLanguageLookup( $languageid )`.
pub fn quicktime_language_lookup(id: &Value) -> R<Value> {
    if compare_int(id, 138) == Ordering::Greater && compare_int(id, 32767) == Ordering::Less {
        let n = id.to_int();
        let iso: Vec<u8> = [(n & 0x7C00) >> 10, (n & 0x03E0) >> 5, n & 0x001F]
            .iter()
            .map(|v| ((v + 0x60) & 0xff) as u8)
            .collect();
        return id3v2_language_lookup(&Value::String(iso), &Value::Bool(false));
    }
    lookup(tables::QT_LANGUAGE, id, text("invalid"))
}

pub fn quicktime_video_codec_lookup(id: &Value) -> R<Value> {
    lookup(tables::QT_VIDEO_CODEC, id, text(""))
}
pub fn quicktime_audio_codec_lookup(id: &Value) -> R<Value> {
    lookup(tables::QT_AUDIO_CODEC, id, text(""))
}
pub fn quicktime_dcom_lookup(id: &Value) -> R<Value> {
    lookup(tables::QT_DCOM, id, text(""))
}
pub fn quicktime_color_name_lookup(id: &Value) -> R<Value> {
    lookup(tables::QT_COLOR_NAME, id, text("invalid"))
}
pub fn quicktime_stik_lookup(id: &Value) -> R<Value> {
    lookup(tables::QT_STIK, id, text("invalid"))
}
pub fn quicktime_iods_audio_profile_name(id: &Value) -> R<Value> {
    lookup(
        tables::QT_IODS_AUDIO,
        id,
        text("ISO Reserved / User Private"),
    )
}
pub fn quicktime_iods_video_profile_name(id: &Value) -> R<Value> {
    lookup(tables::QT_IODS_VIDEO, id, text("ISO Reserved Profile"))
}
pub fn quicktime_content_rating_lookup(id: &Value) -> R<Value> {
    lookup(tables::QT_CONTENT_RATING, id, text("invalid"))
}
pub fn quicktime_store_account_type_lookup(id: &Value) -> R<Value> {
    lookup(tables::QT_STORE_ACCOUNT, id, text("invalid"))
}
pub fn quicktime_store_front_code_lookup(id: &Value) -> R<Value> {
    lookup(tables::QT_STORE_FRONT, id, text("invalid"))
}
