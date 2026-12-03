//! The Core32 stream-cipher entry points (wp-includes/sodium_compat/src/Core32/
//! ChaCha20.php, HChaCha20.php, XChaCha20.php, Poly1305.php, SipHash.php).
//!
//! They compute what the Core classes compute but validate through
//! `Int32::fromReverseString()` / `Int64::fromReverseString()`: a short piece
//! raises `RangeException: String must be N bytes; M given.`, a counter must be
//! absent or 8 bytes, a key or input longer than needed is accepted, and the
//! Poly1305 `finish()` mask differs on 64-bit PHP. Words are real 32-bit values,
//! so the arithmetic is the Core code's.
use super::{
    SodiumError, chacha20 as cc,
    chacha20::ChaCha20Ctx,
    core32::{Int32, Int64},
    poly1305::Poly1305State,
    siphash, util,
};

type R<T> = Result<T, SodiumError>;

fn piece_error(len: usize, want: usize) -> SodiumError {
    SodiumError::range(format!("String must be {want} bytes; {len} given."))
}

fn sub(bytes: &[u8], offset: usize, len: usize) -> &[u8] {
    if offset >= bytes.len() {
        return &[];
    }
    &bytes[offset..(offset + len).min(bytes.len())]
}

/// `empty( $counter )` for a string.
fn empty(counter: &[u8]) -> bool {
    counter.is_empty() || counter == b"0"
}

/// The counter pieces Core32's `ChaCha20_Ctx` loads when `$counter` is not empty.
fn check_counter(counter: &[u8]) -> R<()> {
    if empty(counter) {
        return Ok(());
    }
    for off in [0, 4] {
        let piece = sub(counter, off, 4);
        if piece.len() != 4 {
            return Err(piece_error(piece.len(), 4));
        }
    }
    Ok(())
}

/// `ParagonIE_Sodium_Core32_ChaCha20::quarterRound`.
pub fn quarter_round(a: &Int32, b: &Int32, c: &Int32, d: &Int32) -> R<[Int32; 4]> {
    let a = a.add_int32(b);
    let d = d.xor_int32(&a).rotate_left(16)?;
    let c = c.add_int32(&d);
    let b = b.xor_int32(&c).rotate_left(12)?;
    let a = a.add_int32(&b);
    let d = d.xor_int32(&a).rotate_left(8)?;
    let c = c.add_int32(&d);
    let b = b.xor_int32(&c).rotate_left(7)?;
    Ok([a, b, c, d])
}

/// `ParagonIE_Sodium_Core32_HChaCha20::hChaCha20Bytes( array $ctx )`.
pub fn hchacha20_bytes(ctx: &[Int32]) -> R<Vec<u8>> {
    let mut x: Vec<Int32> = ctx.to_vec();
    if x.len() < 16 {
        return Err(SodiumError::type_error("hChaCha20Bytes needs 16 words"));
    }
    for _ in 0..10 {
        for (a, b, c, d) in [
            (0, 4, 8, 12),
            (1, 5, 9, 13),
            (2, 6, 10, 14),
            (3, 7, 11, 15),
            (0, 5, 10, 15),
            (1, 6, 11, 12),
            (2, 7, 8, 13),
            (3, 4, 9, 14),
        ] {
            let [na, nb, nc, nd] = quarter_round(&x[a], &x[b], &x[c], &x[d])?;
            x[a] = na;
            x[b] = nb;
            x[c] = nc;
            x[d] = nd;
        }
    }
    let mut out = Vec::new();
    for i in [0, 1, 2, 3, 12, 13, 14, 15] {
        out.extend_from_slice(&x[i].to_reverse_string());
    }
    Ok(out)
}

/// `ParagonIE_Sodium_Core32_HChaCha20::hChaCha20( $in, $key, $c )`.
pub fn hchacha20(input: &[u8], key: &[u8], c: Option<&[u8]>) -> R<Vec<u8>> {
    let mut pieces: Vec<&[u8]> = Vec::new();
    if let Some(c) = c {
        for i in 0..4 {
            pieces.push(sub(c, i * 4, 4));
        }
    }
    for i in 0..8 {
        pieces.push(sub(key, i * 4, 4));
    }
    for i in 0..4 {
        pieces.push(sub(input, i * 4, 4));
    }
    if let Some(bad) = pieces.iter().find(|p| p.len() != 4) {
        return Err(piece_error(bad.len(), 4));
    }
    let word = |p: &[u8]| u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
    let mut ctx = [0u32; 16];
    let mut k = 0;
    if c.is_some() {
        for slot in ctx.iter_mut().take(4) {
            *slot = word(pieces[k]);
            k += 1;
        }
    } else {
        ctx[..4].copy_from_slice(&[0x6170_7865, 0x3320_646e, 0x7962_2d32, 0x6b20_6574]);
    }
    for slot in ctx.iter_mut().take(16).skip(4) {
        *slot = word(pieces[k]);
        k += 1;
    }
    Ok(cc::hchacha20_core(ctx).to_vec())
}

/// `Core32_ChaCha20::stream( $len, $nonce, $key )`.
pub fn stream(len: i64, nonce: &[u8], key: &[u8]) -> R<Vec<u8>> {
    cc::stream_bytes(len, nonce, key)
}

/// `Core32_ChaCha20::ietfStream( $len, $nonce, $key )`.
pub fn ietf_stream(len: i64, nonce: &[u8], key: &[u8]) -> R<Vec<u8>> {
    cc::ietf_stream_bytes(len, nonce, key)
}

/// `Core32_ChaCha20::streamXorIc( $message, $nonce, $key, $ic )`.
pub fn stream_xor_ic(message: &[u8], nonce: &[u8], key: &[u8], ic: &[u8]) -> R<Vec<u8>> {
    ChaCha20Ctx::new(key, nonce, b"")?;
    check_counter(ic)?;
    let counter = if empty(ic) { &[][..] } else { sub(ic, 0, 8) };
    cc::stream_xor_ic_bytes(message, nonce, key, counter)
}

/// `Core32_ChaCha20::ietfStreamXorIc( $message, $nonce, $key, $ic )`.
pub fn ietf_stream_xor_ic(message: &[u8], nonce: &[u8], key: &[u8], ic: &[u8]) -> R<Vec<u8>> {
    ChaCha20Ctx::new_ietf(key, nonce, b"")?;
    check_counter(ic)?;
    let counter = if empty(ic) { &[][..] } else { sub(ic, 0, 4) };
    cc::ietf_stream_xor_ic_bytes(message, nonce, key, counter)
}

fn xchacha_nonce(nonce: &[u8]) -> R<()> {
    if nonce.len() != 24 {
        return Err(SodiumError::sodium("Nonce must be 24 bytes long"));
    }
    Ok(())
}

/// `Core32_XChaCha20::stream( $len, $nonce, $key )`.
pub fn xchacha20_stream(len: i64, nonce: &[u8], key: &[u8]) -> R<Vec<u8>> {
    xchacha_nonce(nonce)?;
    let subkey = hchacha20(sub(nonce, 0, 16), key, None)?;
    stream(len, sub(nonce, 16, 8), &subkey)
}

/// `Core32_XChaCha20::streamXorIc( $message, $nonce, $key, $ic )`.
pub fn xchacha20_stream_xor_ic(message: &[u8], nonce: &[u8], key: &[u8], ic: &[u8]) -> R<Vec<u8>> {
    xchacha_nonce(nonce)?;
    let subkey = hchacha20(sub(nonce, 0, 16), key, None)?;
    stream_xor_ic(message, sub(nonce, 16, 8), &subkey, ic)
}

/// `Core32_XChaCha20::ietfStreamXorIc( $message, $nonce, $key, $ic )`.
pub fn xchacha20_ietf_stream_xor_ic(
    message: &[u8],
    nonce: &[u8],
    key: &[u8],
    ic: &[u8],
) -> R<Vec<u8>> {
    let subkey = hchacha20(sub(nonce, 0, 16), key, None)?;
    let mut ietf_nonce = vec![0u8; 4];
    ietf_nonce.extend_from_slice(sub(nonce, 16, 8));
    ietf_stream_xor_ic(message, &ietf_nonce, &subkey, ic)
}

/// `Core32_Poly1305::onetimeauth( $m, $key )`.
pub fn onetimeauth(m: &[u8], key: &[u8]) -> R<[u8; 16]> {
    if key.len() < 32 {
        return Err(SodiumError::invalid_argument("Key must be 32 bytes long."));
    }
    let mut state = Poly1305State::new(&key[0..32])?;
    state.update(m)?;
    state.finish_core32()
}

/// `Core32_Poly1305::onetimeauth_verify( $mac, $m, $key )`.
pub fn onetimeauth_verify(mac: &[u8], m: &[u8], key: &[u8]) -> R<bool> {
    let calc = onetimeauth(m, key)?;
    let mac_sub = util::substr_bytes(mac, 0, Some(16));
    Ok(util::hash_equals_bytes(&calc, &mac_sub))
}

/// `Core32_SipHash::sipHash24( $in, $key )`: the key halves load through
/// `Int64::fromReverseString()`.
pub fn sip_hash24(input: &[u8], key: &[u8]) -> R<Vec<u8>> {
    for off in [0, 8] {
        let piece = sub(key, off, 8);
        if piece.len() != 8 {
            return Err(piece_error(piece.len(), 8));
        }
    }
    siphash::sip_hash24(
        &wprs_php::Value::String(input.to_vec()),
        &wprs_php::Value::String(key[..16].to_vec()),
    )
}

/// `ParagonIE_Sodium_Core32_SipHash::sipRound( array $v )`.
pub fn sip_round(mut v: [Int64; 4]) -> R<[Int64; 4]> {
    v[0] = v[0].add_int64(&v[1]);
    v[1] = v[1].rotate_left(13)?;
    v[1] = v[1].xor_int64(&v[0]);
    v[0] = v[0].rotate_left(32)?;
    v[2] = v[2].add_int64(&v[3]);
    v[3] = v[3].rotate_left(16)?;
    v[3] = v[3].xor_int64(&v[2]);
    v[0] = v[0].add_int64(&v[3]);
    v[3] = v[3].rotate_left(21)?;
    v[3] = v[3].xor_int64(&v[0]);
    v[2] = v[2].add_int64(&v[1]);
    v[1] = v[1].rotate_left(17)?;
    v[1] = v[1].xor_int64(&v[2]);
    v[2] = v[2].rotate_left(32)?;
    Ok(v)
}

/// `ParagonIE_Sodium_Core32_ChaCha20_Ctx` and `IetfCtx`.
#[derive(Clone, Debug)]
pub struct Core32ChaCha20Ctx {
    pub container: [Option<Int32>; 16],
}

impl Core32ChaCha20Ctx {
    /// `ParagonIE_Sodium_Core32_ChaCha20_Ctx::__construct( $key, $iv, $counter )`.
    pub fn new(key: &[u8], iv: &[u8], counter: &[u8]) -> R<Self> {
        if key.len() != 32 {
            return Err(SodiumError::invalid_argument(
                "ChaCha20 expects a 256-bit key.",
            ));
        }
        if iv.len() != 8 {
            return Err(SodiumError::invalid_argument(
                "ChaCha20 expects a 64-bit nonce.",
            ));
        }
        let mut container: [Option<Int32>; 16] = std::array::from_fn(|_| None);
        container[0] = Some(Int32::new([0x6170, 0x7865], false));
        container[1] = Some(Int32::new([0x3320, 0x646e], false));
        container[2] = Some(Int32::new([0x7962, 0x2d32], false));
        container[3] = Some(Int32::new([0x6b20, 0x6574], false));
        for i in 0..8 {
            container[4 + i] = Some(Int32::from_reverse_string(sub(key, i * 4, 4))?);
        }
        if empty(counter) {
            container[12] = Some(Int32::new([0, 0], false));
            container[13] = Some(Int32::new([0, 0], false));
        } else {
            container[12] = Some(Int32::from_reverse_string(sub(counter, 0, 4))?);
            container[13] = Some(Int32::from_reverse_string(sub(counter, 4, 4))?);
        }
        container[14] = Some(Int32::from_reverse_string(sub(iv, 0, 4))?);
        container[15] = Some(Int32::from_reverse_string(sub(iv, 4, 4))?);
        Ok(Self { container })
    }

    /// `ParagonIE_Sodium_Core32_ChaCha20_IetfCtx::__construct( $key, $iv, $counter )`.
    pub fn new_ietf(key: &[u8], iv: &[u8], counter: &[u8]) -> R<Self> {
        if iv.len() != 12 {
            return Err(SodiumError::invalid_argument(
                "ChaCha20 expects a 96-bit nonce in IETF mode.",
            ));
        }
        let mut ctx = Self::new(key, sub(iv, 0, 8), counter)?;
        if !empty(counter) {
            ctx.container[12] = Some(Int32::from_reverse_string(sub(counter, 0, 4))?);
        }
        ctx.container[13] = Some(Int32::from_reverse_string(sub(iv, 0, 4))?);
        ctx.container[14] = Some(Int32::from_reverse_string(sub(iv, 4, 4))?);
        ctx.container[15] = Some(Int32::from_reverse_string(sub(iv, 8, 4))?);
        Ok(ctx)
    }

    pub fn offset_set(&mut self, offset: &wprs_php::Value, value: Option<Int32>) -> R<()> {
        let idx = match offset {
            wprs_php::Value::Int(i) => *i,
            _ => return Err(SodiumError::invalid_argument("Expected an integer")),
        };
        let Some(val) = value else {
            return Err(SodiumError::invalid_argument("Expected an integer"));
        };
        if !(0..16).contains(&idx) {
            return Err(SodiumError::runtime("Index invalid or out of range"));
        }
        self.container[idx as usize] = Some(val);
        Ok(())
    }

    pub fn offset_exists(&self, offset: &wprs_php::Value) -> bool {
        let idx = match offset {
            wprs_php::Value::Int(i) => *i,
            _ => return false,
        };
        if !(0..16).contains(&idx) {
            return false;
        }
        self.container[idx as usize].is_some()
    }

    pub fn offset_unset(&mut self, offset: &wprs_php::Value) -> R<()> {
        let idx = offset.to_int();
        if !(0..16).contains(&idx) {
            return Err(SodiumError::runtime("Index invalid or out of range"));
        }
        self.container[idx as usize] = None;
        Ok(())
    }

    pub fn offset_get(&self, offset: &wprs_php::Value) -> Option<Int32> {
        let idx = match offset {
            wprs_php::Value::Int(i) => *i,
            _ => return None,
        };
        if !(0..16).contains(&idx) {
            return None;
        }
        self.container[idx as usize].clone()
    }
}

/// `ParagonIE_Sodium_Core32_ChaCha20::encryptBytes( $ctx, $message )`.
pub fn encrypt_bytes(ctx: &mut Core32ChaCha20Ctx, message: &[u8]) -> R<Vec<u8>> {
    let mut j: [Int32; 16] = std::array::from_fn(|i| {
        ctx.container[i]
            .clone()
            .unwrap_or_else(|| Int32::new([0, 0], false))
    });
    let mut bytes = message.len();
    let mut msg = message.to_vec();
    let mut out = Vec::with_capacity(bytes);
    loop {
        if bytes < 64 {
            msg.resize(msg.len() + (64 - bytes), 0);
        }
        let mut x = j.clone();
        for _ in 0..10 {
            for (a, b, c, d) in [
                (0, 4, 8, 12),
                (1, 5, 9, 13),
                (2, 6, 10, 14),
                (3, 7, 11, 15),
                (0, 5, 10, 15),
                (1, 6, 11, 12),
                (2, 7, 8, 13),
                (3, 4, 9, 14),
            ] {
                let [na, nb, nc, nd] = quarter_round(&x[a], &x[b], &x[c], &x[d])?;
                x[a] = na;
                x[b] = nb;
                x[c] = nc;
                x[d] = nd;
            }
        }
        for i in 0..16 {
            x[i] = x[i].add_int32(&j[i]);
        }
        for (i, xi) in x.iter_mut().enumerate() {
            let mword = Int32::from_reverse_string(sub(&msg, i * 4, 4))?;
            *xi = xi.xor_int32(&mword);
        }
        j[12] = j[12].add_int(1);
        if j[12].limbs[0] == 0 && j[12].limbs[1] == 0 {
            j[13] = j[13].add_int(1);
        }
        let mut block = Vec::with_capacity(64);
        for word in &x {
            block.extend_from_slice(&word.to_reverse_string());
        }
        if bytes < 64 {
            out.extend_from_slice(&block[..bytes]);
            break;
        }
        out.extend_from_slice(&block);
        bytes -= 64;
        if bytes == 0 {
            break;
        }
        msg = msg[64..].to_vec();
    }
    ctx.container[12] = Some(j[12].clone());
    ctx.container[13] = Some(j[13].clone());
    Ok(out)
}

/// `ParagonIE_Sodium_Core32_Poly1305_State`.
#[derive(Clone, Debug)]
pub struct Core32Poly1305State {
    pub r: [Int32; 5],
    pub h: [Int32; 5],
    pub pad: [Int64; 4],
    buffer: [u8; 16],
    leftover: usize,
    final_: bool,
}

impl Core32Poly1305State {
    /// `ParagonIE_Sodium_Core32_Poly1305_State::__construct( $key )`.
    pub fn new(key: &[u8]) -> R<Self> {
        if key.len() < 32 {
            return Err(SodiumError::invalid_argument(
                "Poly1305 requires a 32-byte key",
            ));
        }
        let load_u32 = |off: usize| -> R<Int32> {
            let mut x = Int32::from_reverse_string(sub(key, off, 4))?;
            x.set_unsigned_int(true);
            Ok(x)
        };
        let r = [
            load_u32(0)?.mask(0x3ff_ffff),
            load_u32(3)?.shift_right(2)?.mask(0x3ff_ff03),
            load_u32(6)?.shift_right(4)?.mask(0x3ff_c0ff),
            load_u32(9)?.shift_right(6)?.mask(0x3f0_3fff),
            load_u32(12)?.shift_right(8)?.mask(0x00f_ffff),
        ];
        let h = std::array::from_fn(|_| Int32::new([0, 0], true));
        let pad = [
            load_u32(16)?.to_int64(),
            load_u32(20)?.to_int64(),
            load_u32(24)?.to_int64(),
            load_u32(28)?.to_int64(),
        ];
        Ok(Self {
            r,
            h,
            pad,
            buffer: [0u8; 16],
            leftover: 0,
            final_: false,
        })
    }

    /// `ParagonIE_Sodium_Core32_Poly1305_State::update( $message )`.
    pub fn update(&mut self, mut message: &[u8]) -> R<()> {
        let mut bytes = message.len();
        if self.leftover > 0 {
            let want = (16 - self.leftover).min(bytes);
            for (i, &b) in message.iter().take(want).enumerate() {
                self.buffer[self.leftover + i] = b;
            }
            message = &message[want..];
            bytes = message.len();
            self.leftover += want;
            if self.leftover < 16 {
                return Ok(());
            }
            let buf = self.buffer;
            self.blocks(&buf, 16)?;
            self.leftover = 0;
        }
        if bytes >= 16 {
            let want = bytes & !15;
            if want >= 16 {
                self.blocks(&message[..want], want)?;
                message = &message[want..];
                bytes = message.len();
            }
        }
        if bytes > 0 {
            for (i, &b) in message.iter().take(bytes).enumerate() {
                self.buffer[self.leftover + i] = b;
            }
            self.leftover += bytes;
        }
        Ok(())
    }

    /// `ParagonIE_Sodium_Core32_Poly1305_State::blocks( $message, $bytes )`.
    pub fn blocks(&mut self, message: &[u8], mut bytes: usize) -> R<()> {
        let mut msg = message.to_vec();
        if msg.len() < 16 {
            msg.resize(16, 0);
        }
        let mut hibit = Int32::from_int(if self.final_ { 0 } else { 1 << 24 });
        hibit.set_unsigned_int(true);
        let zero = Int64::new([0, 0, 0, 0], true);

        let r0 = self.r[0].to_int64();
        let r1 = self.r[1].to_int64();
        let r2 = self.r[2].to_int64();
        let r3 = self.r[3].to_int64();
        let r4 = self.r[4].to_int64();

        let s1 = r1.to_int64()?.mul_int(5, 3, false)?;
        let s2 = r2.to_int64()?.mul_int(5, 3, false)?;
        let s3 = r3.to_int64()?.mul_int(5, 3, false)?;
        let s4 = r4.to_int64()?.mul_int(5, 3, false)?;

        let mut h0 = self.h[0].clone();
        let mut h1 = self.h[1].clone();
        let mut h2 = self.h[2].clone();
        let mut h3 = self.h[3].clone();
        let mut h4 = self.h[4].clone();

        let mut slice = msg.as_slice();
        while bytes >= 16 {
            let h0_64 = h0
                .add_int32(&Int32::from_reverse_string(sub(slice, 0, 4))?.mask(0x3ff_ffff))
                .to_int64();
            let h1_64 = h1
                .add_int32(
                    &Int32::from_reverse_string(sub(slice, 3, 4))?
                        .shift_right(2)?
                        .mask(0x3ff_ffff),
                )
                .to_int64();
            let h2_64 = h2
                .add_int32(
                    &Int32::from_reverse_string(sub(slice, 6, 4))?
                        .shift_right(4)?
                        .mask(0x3ff_ffff),
                )
                .to_int64();
            let h3_64 = h3
                .add_int32(
                    &Int32::from_reverse_string(sub(slice, 9, 4))?
                        .shift_right(6)?
                        .mask(0x3ff_ffff),
                )
                .to_int64();
            let h4_64 = h4
                .add_int32(
                    &Int32::from_reverse_string(sub(slice, 12, 4))?
                        .shift_right(8)?
                        .or_int32(&hibit),
                )
                .to_int64();

            let d0 = zero
                .add_int64(&h0_64.mul_int64(&r0, 27, false)?)
                .add_int64(&s4.mul_int64(&h1_64, 27, false)?)
                .add_int64(&s3.mul_int64(&h2_64, 27, false)?)
                .add_int64(&s2.mul_int64(&h3_64, 27, false)?)
                .add_int64(&s1.mul_int64(&h4_64, 27, false)?);
            let mut d1 = zero
                .add_int64(&h0_64.mul_int64(&r1, 27, false)?)
                .add_int64(&h1_64.mul_int64(&r0, 27, false)?)
                .add_int64(&s4.mul_int64(&h2_64, 27, false)?)
                .add_int64(&s3.mul_int64(&h3_64, 27, false)?)
                .add_int64(&s2.mul_int64(&h4_64, 27, false)?);
            let mut d2 = zero
                .add_int64(&h0_64.mul_int64(&r2, 27, false)?)
                .add_int64(&h1_64.mul_int64(&r1, 27, false)?)
                .add_int64(&h2_64.mul_int64(&r0, 27, false)?)
                .add_int64(&s4.mul_int64(&h3_64, 27, false)?)
                .add_int64(&s3.mul_int64(&h4_64, 27, false)?);
            let mut d3 = zero
                .add_int64(&h0_64.mul_int64(&r3, 27, false)?)
                .add_int64(&h1_64.mul_int64(&r2, 27, false)?)
                .add_int64(&h2_64.mul_int64(&r1, 27, false)?)
                .add_int64(&h3_64.mul_int64(&r0, 27, false)?)
                .add_int64(&s4.mul_int64(&h4_64, 27, false)?);
            let mut d4 = zero
                .add_int64(&h0_64.mul_int64(&r4, 27, false)?)
                .add_int64(&h1_64.mul_int64(&r3, 27, false)?)
                .add_int64(&h2_64.mul_int64(&r2, 27, false)?)
                .add_int64(&h3_64.mul_int64(&r1, 27, false)?)
                .add_int64(&h4_64.mul_int64(&r0, 27, false)?);

            let c = d0.shift_right(26)?;
            h0 = d0.to_int32()?.mask(0x3ff_ffff);
            d1 = d1.add_int64(&c);

            let c = d1.shift_right(26)?;
            h1 = d1.to_int32()?.mask(0x3ff_ffff);
            d2 = d2.add_int64(&c);

            let c = d2.shift_right(26)?;
            h2 = d2.to_int32()?.mask(0x3ff_ffff);
            d3 = d3.add_int64(&c);

            let c = d3.shift_right(26)?;
            h3 = d3.to_int32()?.mask(0x3ff_ffff);
            d4 = d4.add_int64(&c);

            let c = d4.shift_right(26)?;
            h4 = d4.to_int32()?.mask(0x3ff_ffff);
            h0 = h0.add_int32(&c.to_int32()?.mul_int(5, 3, false)?);

            let c = h0.shift_right(26)?;
            h0 = h0.mask(0x3ff_ffff);
            h1 = h1.add_int32(&c);

            slice = if slice.len() >= 16 { &slice[16..] } else { &[] };
            bytes -= 16;
        }
        self.h = [h0, h1, h2, h3, h4];
        Ok(())
    }

    /// `ParagonIE_Sodium_Core32_Poly1305_State::finish()`.
    pub fn finish(&mut self) -> R<Vec<u8>> {
        if self.leftover > 0 {
            let mut i = self.leftover;
            self.buffer[i] = 1;
            i += 1;
            while i < 16 {
                self.buffer[i] = 0;
                i += 1;
            }
            self.final_ = true;
            let buf = self.buffer;
            self.blocks(&buf, 16)?;
        }

        let mut h0 = self.h[0].clone();
        let mut h1 = self.h[1].clone();
        let mut h2 = self.h[2].clone();
        let mut h3 = self.h[3].clone();
        let mut h4 = self.h[4].clone();

        let c = h1.shift_right(26)?;
        h1 = h1.mask(0x3ff_ffff);

        h2 = h2.add_int32(&c);
        let c = h2.shift_right(26)?;
        h2 = h2.mask(0x3ff_ffff);

        h3 = h3.add_int32(&c);
        let c = h3.shift_right(26)?;
        h3 = h3.mask(0x3ff_ffff);

        h4 = h4.add_int32(&c);
        let c = h4.shift_right(26)?;
        h4 = h4.mask(0x3ff_ffff);

        h0 = h0.add_int32(&c.mul_int(5, 3, false)?);
        let c = h0.shift_right(26)?;
        h0 = h0.mask(0x3ff_ffff);
        h1 = h1.add_int32(&c);

        let g0 = h0.add_int(5);
        let c = g0.shift_right(26)?;
        let g0 = g0.mask(0x3ff_ffff);
        let g1 = h1.add_int32(&c);
        let c = g1.shift_right(26)?;
        let g1 = g1.mask(0x3ff_ffff);
        let g2 = h2.add_int32(&c);
        let c = g2.shift_right(26)?;
        let g2 = g2.mask(0x3ff_ffff);
        let g3 = h3.add_int32(&c);
        let c = g3.shift_right(26)?;
        let g3 = g3.mask(0x3ff_ffff);
        let g4 = h4.add_int32(&c).sub_int(1 << 26);

        let mask = (g4.to_int() >> 31) + 1;
        let g0 = g0.mask(mask);
        let g1 = g1.mask(mask);
        let g2 = g2.mask(mask);
        let g3 = g3.mask(mask);
        let g4 = g4.mask(mask);

        let mask = !mask;
        h0 = h0.mask(mask).or_int32(&g0);
        h1 = h1.mask(mask).or_int32(&g1);
        h2 = h2.mask(mask).or_int32(&g2);
        h3 = h3.mask(mask).or_int32(&g3);
        h4 = h4.mask(mask).or_int32(&g4);

        h0 = h0.or_int32(&h1.shift_left(26)?);
        h1 = h1.shift_right(6)?.or_int32(&h2.shift_left(20)?);
        h2 = h2.shift_right(12)?.or_int32(&h3.shift_left(14)?);
        h3 = h3.shift_right(18)?.or_int32(&h4.shift_left(8)?);

        let f = h0.to_int64().add_int64(&self.pad[0]);
        let h0 = f.to_int32()?;
        let f = h1.to_int64().add_int64(&self.pad[1]).add_int(h0.overflow);
        let h1 = f.to_int32()?;
        let f = h2.to_int64().add_int64(&self.pad[2]).add_int(h1.overflow);
        let h2 = f.to_int32()?;
        let f = h3.to_int64().add_int64(&self.pad[3]).add_int(h2.overflow);
        let h3 = f.to_int32()?;

        let mut out = Vec::with_capacity(16);
        out.extend_from_slice(&h0.to_reverse_string());
        out.extend_from_slice(&h1.to_reverse_string());
        out.extend_from_slice(&h2.to_reverse_string());
        out.extend_from_slice(&h3.to_reverse_string());
        Ok(out)
    }
}

/// `Int64` is used by Core32 SipHash; re-exported so the vectors can build it.
pub type SipWord = Int64;
