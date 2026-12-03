//! Port of `ParagonIE_Sodium_Core_AES`, `AES_Block`, `AES_KeySchedule`, and `AES_Expanded`
//! (`wp-includes/sodium_compat/src/Core/AES.php` and `src/Core/AES/*.php`).

use super::{SodiumError, util};
use wprs_php::Value;

const U32_MAX: i64 = 0xffff_ffff;

const RCON: [u32; 10] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36];

/// Port of `ParagonIE_Sodium_Core_AES_Block`.
///
/// PHP keeps the words in an ordered hash (`$this->values`); `order` records
/// key insertion order (re-inserting an unset key moves it to the end, which
/// `__debugInfo` shows) and `next_free` mirrors `nNextFreeElement`, which
/// `unset` never lowers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AesBlock {
    pub values: Vec<Option<i64>>,
    order: Vec<usize>,
    next_free: usize,
}

impl AesBlock {
    pub fn new(size: usize) -> Self {
        Self {
            values: vec![Some(0); size],
            order: (0..size).collect(),
            next_free: size,
        }
    }

    pub fn init() -> Self {
        Self::new(8)
    }

    pub fn from_slice(arr: &[i64]) -> Self {
        let mut obj = Self::new(8);
        for (i, &v) in arr.iter().enumerate() {
            obj.set_int(i, v);
        }
        obj
    }

    fn is_set(&self, offset: usize) -> bool {
        self.values.get(offset).copied().flatten().is_some()
    }

    pub fn set_int(&mut self, offset: usize, value: i64) {
        if !self.is_set(offset) {
            self.order.push(offset);
            if offset >= self.next_free {
                self.next_free = offset + 1;
            }
        }
        if offset >= self.values.len() {
            self.values.resize(offset + 1, None);
        }
        self.values[offset] = Some(value);
    }

    pub fn offset_set(&mut self, offset: Option<usize>, value: &Value) -> Result<(), SodiumError> {
        let v = match value {
            Value::Int(i) => *i,
            _ => return Err(SodiumError::invalid_argument("Expected an integer")),
        };
        match offset {
            None => {
                let at = self.next_free;
                self.set_int(at, v);
            }
            Some(i) => self.set_int(i, v),
        }
        Ok(())
    }

    pub fn offset_exists(&self, offset: usize) -> bool {
        self.is_set(offset)
    }

    pub fn offset_unset(&mut self, offset: usize) {
        if self.is_set(offset) {
            self.values[offset] = None;
            self.order.retain(|&k| k != offset);
        }
    }

    pub fn offset_get(&mut self, offset: usize) -> i64 {
        if !self.is_set(offset) {
            self.set_int(offset, 0);
        }
        self.values[offset].unwrap_or(0)
    }

    #[inline]
    pub fn get_u32(&self, i: usize) -> u32 {
        (self.values.get(i).copied().flatten().unwrap_or(0) & U32_MAX) as u32
    }

    #[inline]
    pub fn set_u32(&mut self, i: usize, v: u32) {
        self.set_int(i, i64::from(v));
    }

    pub fn debug_info(&self) -> Vec<String> {
        let parts: Vec<String> = self
            .order
            .iter()
            .filter_map(|&k| self.values[k])
            .map(|v| format!("{:08x}", v as u64))
            .collect();
        vec![parts.join(", ")]
    }

    pub fn swap_n(&mut self, cl: i64, ch: i64, s: u32, x: usize, y: usize) -> &mut Self {
        let a = i64::from(self.get_u32(x));
        let b = i64::from(self.get_u32(y));
        let nx = (a & cl) | (((b & cl) << s) & U32_MAX);
        let ny = (((a & ch) & U32_MAX) >> s) | (b & ch);
        self.set_int(x, nx);
        self.set_int(y, ny);
        self
    }

    pub fn swap2(&mut self, x: usize, y: usize) -> &mut Self {
        self.swap_n(0x5555_5555, 0xaaaa_aaaa, 1, x, y)
    }

    pub fn swap4(&mut self, x: usize, y: usize) -> &mut Self {
        self.swap_n(0x3333_3333, 0xcccc_cccc, 2, x, y)
    }

    pub fn swap8(&mut self, x: usize, y: usize) -> &mut Self {
        self.swap_n(0x0f0f_0f0f, 0xf0f0_f0f0, 4, x, y)
    }

    pub fn orthogonalize(&mut self) -> &mut Self {
        self.swap2(0, 1)
            .swap2(2, 3)
            .swap2(4, 5)
            .swap2(6, 7)
            .swap4(0, 2)
            .swap4(1, 3)
            .swap4(4, 6)
            .swap4(5, 7)
            .swap8(0, 4)
            .swap8(1, 5)
            .swap8(2, 6)
            .swap8(3, 7)
    }

    pub fn shift_rows(&mut self) -> &mut Self {
        for i in 0..8 {
            let x = self.get_u32(i);
            let y = (x & 0x0000_00ff)
                | ((x & 0x0000_fc00) >> 2)
                | ((x & 0x0000_0300) << 6)
                | ((x & 0x00f0_0000) >> 4)
                | ((x & 0x000f_0000) << 4)
                | ((x & 0xc000_0000) >> 6)
                | ((x & 0x3f00_0000) << 2);
            self.set_u32(i, y);
        }
        self
    }

    #[inline]
    pub fn rotr16(x: i64) -> i64 {
        ((x.wrapping_shl(16)) & U32_MAX) | (x >> 16)
    }

    pub fn mix_columns(&mut self) -> &mut Self {
        let mut q = [0i64; 8];
        let mut r = [0i64; 8];
        for i in 0..8 {
            q[i] = self.values.get(i).copied().flatten().unwrap_or(0);
            r[i] = ((q[i] >> 8) | (q[i] << 24)) & U32_MAX;
        }
        self.set_int(0, q[7] ^ r[7] ^ r[0] ^ Self::rotr16(q[0] ^ r[0]));
        self.set_int(
            1,
            q[0] ^ r[0] ^ q[7] ^ r[7] ^ r[1] ^ Self::rotr16(q[1] ^ r[1]),
        );
        self.set_int(2, q[1] ^ r[1] ^ r[2] ^ Self::rotr16(q[2] ^ r[2]));
        self.set_int(
            3,
            q[2] ^ r[2] ^ q[7] ^ r[7] ^ r[3] ^ Self::rotr16(q[3] ^ r[3]),
        );
        self.set_int(
            4,
            q[3] ^ r[3] ^ q[7] ^ r[7] ^ r[4] ^ Self::rotr16(q[4] ^ r[4]),
        );
        self.set_int(5, q[4] ^ r[4] ^ r[5] ^ Self::rotr16(q[5] ^ r[5]));
        self.set_int(6, q[5] ^ r[5] ^ r[6] ^ Self::rotr16(q[6] ^ r[6]));
        self.set_int(7, q[6] ^ r[6] ^ r[7] ^ Self::rotr16(q[7] ^ r[7]));
        self
    }

    pub fn inverse_mix_columns(&mut self) -> &mut Self {
        let mut q = [0i64; 8];
        let mut r = [0i64; 8];
        for i in 0..8 {
            q[i] = self.values.get(i).copied().flatten().unwrap_or(0);
            r[i] = ((q[i] >> 8) | (q[i] << 24)) & U32_MAX;
        }
        self.set_int(
            0,
            q[5] ^ q[6]
                ^ q[7]
                ^ r[0]
                ^ r[5]
                ^ r[7]
                ^ Self::rotr16(q[0] ^ q[5] ^ q[6] ^ r[0] ^ r[5]),
        );
        self.set_int(
            1,
            q[0] ^ q[5]
                ^ r[0]
                ^ r[1]
                ^ r[5]
                ^ r[6]
                ^ r[7]
                ^ Self::rotr16(q[1] ^ q[5] ^ q[7] ^ r[1] ^ r[5] ^ r[6]),
        );
        self.set_int(
            2,
            q[0] ^ q[1]
                ^ q[6]
                ^ r[1]
                ^ r[2]
                ^ r[6]
                ^ r[7]
                ^ Self::rotr16(q[0] ^ q[2] ^ q[6] ^ r[2] ^ r[6] ^ r[7]),
        );
        self.set_int(
            3,
            q[0] ^ q[1]
                ^ q[2]
                ^ q[5]
                ^ q[6]
                ^ r[0]
                ^ r[2]
                ^ r[3]
                ^ r[5]
                ^ Self::rotr16(q[0] ^ q[1] ^ q[3] ^ q[5] ^ q[6] ^ q[7] ^ r[0] ^ r[3] ^ r[5] ^ r[7]),
        );
        self.set_int(
            4,
            q[1] ^ q[2]
                ^ q[3]
                ^ q[5]
                ^ r[1]
                ^ r[3]
                ^ r[4]
                ^ r[5]
                ^ r[6]
                ^ r[7]
                ^ Self::rotr16(q[1] ^ q[2] ^ q[4] ^ q[5] ^ q[7] ^ r[1] ^ r[4] ^ r[5] ^ r[6]),
        );
        self.set_int(
            5,
            q[2] ^ q[3]
                ^ q[4]
                ^ q[6]
                ^ r[2]
                ^ r[4]
                ^ r[5]
                ^ r[6]
                ^ r[7]
                ^ Self::rotr16(q[2] ^ q[3] ^ q[5] ^ q[6] ^ r[2] ^ r[5] ^ r[6] ^ r[7]),
        );
        self.set_int(
            6,
            q[3] ^ q[4]
                ^ q[5]
                ^ q[7]
                ^ r[3]
                ^ r[5]
                ^ r[6]
                ^ r[7]
                ^ Self::rotr16(q[3] ^ q[4] ^ q[6] ^ q[7] ^ r[3] ^ r[6] ^ r[7]),
        );
        self.set_int(
            7,
            q[4] ^ q[5]
                ^ q[6]
                ^ r[4]
                ^ r[6]
                ^ r[7]
                ^ Self::rotr16(q[4] ^ q[5] ^ q[7] ^ r[4] ^ r[7]),
        );
        self
    }

    pub fn inverse_shift_rows(&mut self) -> &mut Self {
        for i in 0..8 {
            let x = self.get_u32(i);
            let y = (x & 0x0000_00ff)
                | ((x & 0x0000_3f00) << 2)
                | ((x & 0x0000_c000) >> 6)
                | ((x & 0x000f_0000) << 4)
                | ((x & 0x00f0_0000) >> 4)
                | ((x & 0x0300_0000) << 6)
                | ((x & 0xfc00_0000) >> 2);
            self.set_u32(i, y);
        }
        self
    }
}

/// Port of `ParagonIE_Sodium_Core_AES_KeySchedule` and `AES_Expanded`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AesKeySchedule {
    pub skey: Vec<i64>,
    pub num_rounds: usize,
    pub expanded: bool,
}

impl AesKeySchedule {
    pub fn new(skey: Vec<i64>, num_rounds: usize, expanded: bool) -> Self {
        Self {
            skey,
            num_rounds,
            expanded,
        }
    }

    pub fn get(&self, i: usize) -> i64 {
        self.skey[i]
    }

    pub fn get_num_rounds(&self) -> usize {
        self.num_rounds
    }

    pub fn get_round_key(&self, offset: usize) -> AesBlock {
        let end = (offset + 8).min(self.skey.len());
        let slice = if offset < self.skey.len() {
            &self.skey[offset..end]
        } else {
            &[]
        };
        AesBlock::from_slice(slice)
    }

    pub fn expand(&self) -> Self {
        let mut exp = vec![0i64; 120];
        let n = (self.num_rounds + 1) << 2;
        for u in 0..n {
            let v = u * 2;
            // PHP reads an absent key as null (0) with a warning.
            let raw = self.skey.get(u).copied().unwrap_or(0);
            let x = raw & 0x5555_5555;
            exp[v] = (x | (x << 1)) & U32_MAX;
            let y = raw & 0xaaaa_aaaa;
            exp[v + 1] = (y | (y >> 1)) & U32_MAX;
        }
        Self::new(exp, self.num_rounds, true)
    }
}

/// `ParagonIE_Sodium_Core_AES::sbox($q)`
pub fn sbox(q: &mut AesBlock) {
    let x0 = q.get_u32(7);
    let x1 = q.get_u32(6);
    let x2 = q.get_u32(5);
    let x3 = q.get_u32(4);
    let x4 = q.get_u32(3);
    let x5 = q.get_u32(2);
    let x6 = q.get_u32(1);
    let x7 = q.get_u32(0);

    let y14 = x3 ^ x5;
    let y13 = x0 ^ x6;
    let y9 = x0 ^ x3;
    let y8 = x0 ^ x5;
    let t0 = x1 ^ x2;
    let y1 = t0 ^ x7;
    let y4 = y1 ^ x3;
    let y12 = y13 ^ y14;
    let y2 = y1 ^ x0;
    let y5 = y1 ^ x6;
    let y3 = y5 ^ y8;
    let t1 = x4 ^ y12;
    let y15 = t1 ^ x5;
    let y20 = t1 ^ x1;
    let y6 = y15 ^ x7;
    let y10 = y15 ^ t0;
    let y11 = y20 ^ y9;
    let y7 = x7 ^ y11;
    let y17 = y10 ^ y11;
    let y19 = y10 ^ y8;
    let y16 = t0 ^ y11;
    let y21 = y13 ^ y16;
    let y18 = x0 ^ y16;

    let t2 = y12 & y15;
    let t3 = y3 & y6;
    let t4 = t3 ^ t2;
    let t5 = y4 & x7;
    let t6 = t5 ^ t2;
    let t7 = y13 & y16;
    let t8 = y5 & y1;
    let t9 = t8 ^ t7;
    let t10 = y2 & y7;
    let t11 = t10 ^ t7;
    let t12 = y9 & y11;
    let t13 = y14 & y17;
    let t14 = t13 ^ t12;
    let t15 = y8 & y10;
    let t16 = t15 ^ t12;
    let t17 = t4 ^ t14;
    let t18 = t6 ^ t16;
    let t19 = t9 ^ t14;
    let t20 = t11 ^ t16;
    let t21 = t17 ^ y20;
    let t22 = t18 ^ y19;
    let t23 = t19 ^ y21;
    let t24 = t20 ^ y18;

    let t25 = t21 ^ t22;
    let t26 = t21 & t23;
    let t27 = t24 ^ t26;
    let t28 = t25 & t27;
    let t29 = t28 ^ t22;
    let t30 = t23 ^ t24;
    let t31 = t22 ^ t26;
    let t32 = t31 & t30;
    let t33 = t32 ^ t24;
    let t34 = t23 ^ t33;
    let t35 = t27 ^ t33;
    let t36 = t24 & t35;
    let t37 = t36 ^ t34;
    let t38 = t27 ^ t36;
    let t39 = t29 & t38;
    let t40 = t25 ^ t39;

    let t41 = t40 ^ t37;
    let t42 = t29 ^ t33;
    let t43 = t29 ^ t40;
    let t44 = t33 ^ t37;
    let t45 = t42 ^ t41;
    let z0 = t44 & y15;
    let z1 = t37 & y6;
    let z2 = t33 & x7;
    let z3 = t43 & y16;
    let z4 = t40 & y1;
    let z5 = t29 & y7;
    let z6 = t42 & y11;
    let z7 = t45 & y17;
    let z8 = t41 & y10;
    let z9 = t44 & y12;
    let z10 = t37 & y3;
    let z11 = t33 & y4;
    let z12 = t43 & y13;
    let z13 = t40 & y5;
    let z14 = t29 & y2;
    let z15 = t42 & y9;
    let z16 = t45 & y14;
    let z17 = t41 & y8;

    let t46 = z15 ^ z16;
    let t47 = z10 ^ z11;
    let t48 = z5 ^ z13;
    let t49 = z9 ^ z10;
    let t50 = z2 ^ z12;
    let t51 = z2 ^ z5;
    let t52 = z7 ^ z8;
    let t53 = z0 ^ z3;
    let t54 = z6 ^ z7;
    let t55 = z16 ^ z17;
    let t56 = z12 ^ t48;
    let t57 = t50 ^ t53;
    let t58 = z4 ^ t46;
    let t59 = z3 ^ t54;
    let t60 = t46 ^ t57;
    let t61 = z14 ^ t57;
    let t62 = t52 ^ t58;
    let t63 = t49 ^ t58;
    let t64 = z4 ^ t59;
    let t65 = t61 ^ t62;
    let t66 = z1 ^ t63;
    let s0 = t59 ^ t63;
    let s6 = t56 ^ !t62;
    let s7 = t48 ^ !t60;
    let t67 = t64 ^ t65;
    let s3 = t53 ^ t66;
    let s4 = t51 ^ t66;
    let s5 = t47 ^ t65;
    let s1 = t64 ^ !s3;
    let s2 = t55 ^ !t67;

    q.set_u32(7, s0);
    q.set_u32(6, s1);
    q.set_u32(5, s2);
    q.set_u32(4, s3);
    q.set_u32(3, s4);
    q.set_u32(2, s5);
    q.set_u32(1, s6);
    q.set_u32(0, s7);
}

/// `ParagonIE_Sodium_Core_AES::processInversion($q)` (protected)
pub fn process_inversion(q: &mut AesBlock) {
    let q0 = !q.get_u32(0);
    let q1 = !q.get_u32(1);
    let q2 = q.get_u32(2);
    let q3 = q.get_u32(3);
    let q4 = q.get_u32(4);
    let q5 = !q.get_u32(5);
    let q6 = !q.get_u32(6);
    let q7 = q.get_u32(7);
    q.set_u32(7, q1 ^ q4 ^ q6);
    q.set_u32(6, q0 ^ q3 ^ q5);
    q.set_u32(5, q7 ^ q2 ^ q4);
    q.set_u32(4, q6 ^ q1 ^ q3);
    q.set_u32(3, q5 ^ q0 ^ q2);
    q.set_u32(2, q4 ^ q7 ^ q1);
    q.set_u32(1, q3 ^ q6 ^ q0);
    q.set_u32(0, q2 ^ q5 ^ q7);
}

/// `ParagonIE_Sodium_Core_AES::invSbox($q)`
pub fn inv_sbox(q: &mut AesBlock) {
    process_inversion(q);
    sbox(q);
    process_inversion(q);
}

/// `ParagonIE_Sodium_Core_AES::subWord($x)`
pub fn sub_word(x: i64) -> i64 {
    let mut q = AesBlock::from_slice(&[x; 8]);
    q.orthogonalize();
    sbox(&mut q);
    q.orthogonalize();
    i64::from(q.get_u32(0))
}

/// `ParagonIE_Sodium_Core_AES::keySchedule($key)`
pub fn key_schedule(key: &[u8]) -> Result<AesKeySchedule, SodiumError> {
    let key_len = key.len();
    let num_rounds = match key_len {
        16 => 10,
        24 => 12,
        32 => 14,
        _ => {
            return Err(SodiumError::sodium(format!(
                "Invalid key length: {key_len}"
            )));
        }
    };
    let nk = key_len >> 2;
    let nkf = (num_rounds + 1) << 2;
    let mut skey = vec![0i64; nkf << 1];
    let mut tmp: u32 = 0;

    for i in 0..nk {
        tmp = util::load_4_bytes(&key[i * 4..i * 4 + 4])? as u32;
        skey[i << 1] = i64::from(tmp);
        skey[(i << 1) + 1] = i64::from(tmp);
    }

    let mut j = 0usize;
    let mut k = 0usize;
    for i in nk..nkf {
        if j == 0 {
            tmp = tmp.rotate_right(8);
            tmp = (sub_word(i64::from(tmp)) as u32) ^ RCON[k];
        } else if nk > 6 && j == 4 {
            tmp = sub_word(i64::from(tmp)) as u32;
        }
        tmp ^= skey[(i - nk) << 1] as u32;
        skey[i << 1] = i64::from(tmp);
        skey[(i << 1) + 1] = i64::from(tmp);
        j += 1;
        if j == nk {
            j = 0;
            k += 1;
        }
    }

    for i in (0..nkf).step_by(4) {
        let mut q = AesBlock::from_slice(&skey[(i << 1)..(i << 1) + 8]);
        q.orthogonalize();
        for jj in 0..8 {
            skey[(i << 1) + jj] = q.offset_get(jj);
        }
    }

    let mut comp_skey = vec![0i64; nkf];
    for (i, slot) in comp_skey.iter_mut().enumerate() {
        let jj = i * 2;
        *slot = (skey[jj] & 0x5555_5555) | (skey[jj + 1] & 0xaaaa_aaaa);
    }
    Ok(AesKeySchedule::new(comp_skey, num_rounds, false))
}

/// `ParagonIE_Sodium_Core_AES::addRoundKey($q, $skey, $offset = 0)`
pub fn add_round_key(q: &mut AesBlock, skey: &AesKeySchedule, offset: usize) {
    let block = skey.get_round_key(offset);
    for j in 0..8 {
        let v = q.get_u32(j) ^ block.get_u32(j);
        q.set_u32(j, v);
    }
}

/// `ParagonIE_Sodium_Core_AES::bitsliceEncryptBlock($skey, $q)`
pub fn bitslice_encrypt_block(skey: &AesKeySchedule, q: &mut AesBlock) {
    add_round_key(q, skey, 0);
    for u in 1..skey.get_num_rounds() {
        sbox(q);
        q.shift_rows();
        q.mix_columns();
        add_round_key(q, skey, u << 3);
    }
    sbox(q);
    q.shift_rows();
    add_round_key(q, skey, skey.get_num_rounds() << 3);
}

/// `ParagonIE_Sodium_Core_AES::bitsliceDecryptBlock($skey, $q)`
pub fn bitslice_decrypt_block(skey: &AesKeySchedule, q: &mut AesBlock) {
    add_round_key(q, skey, skey.get_num_rounds() << 3);
    for u in (1..skey.get_num_rounds()).rev() {
        q.inverse_shift_rows();
        inv_sbox(q);
        add_round_key(q, skey, u << 3);
        q.inverse_mix_columns();
    }
    q.inverse_shift_rows();
    inv_sbox(q);
    add_round_key(q, skey, 0);
}

/// `ParagonIE_Sodium_Core_AES::encryptBlockECB($message, $key)`
pub fn encrypt_block_ecb(message: &[u8], key: &[u8]) -> Result<[u8; 16], SodiumError> {
    if message.len() != 16 {
        return Err(SodiumError::sodium(
            "encryptBlockECB() expects a 16 byte message",
        ));
    }
    let skey = key_schedule(key)?.expand();
    let mut q = AesBlock::init();
    q.set_int(0, util::load_4_bytes(&message[0..4])?);
    q.set_int(2, util::load_4_bytes(&message[4..8])?);
    q.set_int(4, util::load_4_bytes(&message[8..12])?);
    q.set_int(6, util::load_4_bytes(&message[12..16])?);

    q.orthogonalize();
    bitslice_encrypt_block(&skey, &mut q);
    q.orthogonalize();

    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&util::store32_le_bytes(q.offset_get(0)));
    out[4..8].copy_from_slice(&util::store32_le_bytes(q.offset_get(2)));
    out[8..12].copy_from_slice(&util::store32_le_bytes(q.offset_get(4)));
    out[12..16].copy_from_slice(&util::store32_le_bytes(q.offset_get(6)));
    Ok(out)
}

fn gf_mul_128(x: u128, y: u128) -> u128 {
    let mut z = 0u128;
    let mut v = y;
    for i in 0..128 {
        if (x >> (127 - i)) & 1 != 0 {
            z ^= v;
        }
        let lsb = v & 1;
        v >>= 1;
        if lsb != 0 {
            v ^= 0xe100_0000_0000_0000_0000_0000_0000_0000u128;
        }
    }
    z
}

fn ghash(h: u128, aad: &[u8], ct: &[u8]) -> [u8; 16] {
    let mut y = 0u128;
    for chunk in aad.chunks(16) {
        let mut blk = [0u8; 16];
        blk[..chunk.len()].copy_from_slice(chunk);
        y = gf_mul_128(y ^ u128::from_be_bytes(blk), h);
    }
    for chunk in ct.chunks(16) {
        let mut blk = [0u8; 16];
        blk[..chunk.len()].copy_from_slice(chunk);
        y = gf_mul_128(y ^ u128::from_be_bytes(blk), h);
    }
    let len_blk = (((aad.len() as u128) * 8) << 64) | ((ct.len() as u128) * 8);
    y = gf_mul_128(y ^ len_blk, h);
    y.to_be_bytes()
}

fn gctr(key: &[u8], nonce: &[u8], data: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let mut out = Vec::with_capacity(data.len());
    let mut counter: u32 = 2;
    let mut cb = [0u8; 16];
    cb[..12].copy_from_slice(nonce);
    for chunk in data.chunks(16) {
        cb[12..16].copy_from_slice(&counter.to_be_bytes());
        let ks = encrypt_block_ecb(&cb, key)?;
        for (b, k) in chunk.iter().zip(ks.iter()) {
            out.push(b ^ k);
        }
        counter = counter.wrapping_add(1);
    }
    Ok(out)
}

/// NIST SP 800-38D AES-256-GCM encryption returning `ciphertext || tag`.
pub fn aes256_gcm_encrypt(
    plaintext: &[u8],
    aad: &[u8],
    nonce: &[u8],
    key: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    let h = u128::from_be_bytes(encrypt_block_ecb(&[0u8; 16], key)?);
    let mut j0 = [0u8; 16];
    j0[..12].copy_from_slice(nonce);
    j0[15] = 1;
    let mut out = gctr(key, nonce, plaintext)?;
    let s = ghash(h, aad, &out);
    let e_j0 = encrypt_block_ecb(&j0, key)?;
    for i in 0..16 {
        out.push(s[i] ^ e_j0[i]);
    }
    Ok(out)
}

/// NIST SP 800-38D AES-256-GCM decryption returning `Ok(None)` on authentication failure.
pub fn aes256_gcm_decrypt(
    ciphertext: &[u8],
    aad: &[u8],
    nonce: &[u8],
    key: &[u8],
) -> Result<Option<Vec<u8>>, SodiumError> {
    let ct_len = ciphertext.len() - 16;
    let (ct, tag) = ciphertext.split_at(ct_len);
    let h = u128::from_be_bytes(encrypt_block_ecb(&[0u8; 16], key)?);
    let mut j0 = [0u8; 16];
    j0[..12].copy_from_slice(nonce);
    j0[15] = 1;
    let s = ghash(h, aad, ct);
    let e_j0 = encrypt_block_ecb(&j0, key)?;
    let mut expected_tag = [0u8; 16];
    for i in 0..16 {
        expected_tag[i] = s[i] ^ e_j0[i];
    }
    if !util::hash_equals_bytes(&expected_tag, tag) {
        return Ok(None);
    }
    gctr(key, nonce, ct).map(Some)
}

/// `ParagonIE_Sodium_Core_AES::decryptBlockECB($message, $key)`
pub fn decrypt_block_ecb(message: &[u8], key: &[u8]) -> Result<[u8; 16], SodiumError> {
    if message.len() != 16 {
        return Err(SodiumError::sodium(
            "decryptBlockECB() expects a 16 byte message",
        ));
    }
    let skey = key_schedule(key)?.expand();
    let mut q = AesBlock::init();
    q.set_int(0, util::load_4_bytes(&message[0..4])?);
    q.set_int(2, util::load_4_bytes(&message[4..8])?);
    q.set_int(4, util::load_4_bytes(&message[8..12])?);
    q.set_int(6, util::load_4_bytes(&message[12..16])?);

    q.orthogonalize();
    bitslice_decrypt_block(&skey, &mut q);
    q.orthogonalize();

    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&util::store32_le_bytes(q.offset_get(0)));
    out[4..8].copy_from_slice(&util::store32_le_bytes(q.offset_get(2)));
    out[8..12].copy_from_slice(&util::store32_le_bytes(q.offset_get(4)));
    out[12..16].copy_from_slice(&util::store32_le_bytes(q.offset_get(6)));
    Ok(out)
}

/// `ParagonIE_Sodium_Core_AES::aesRound($x, $y)`
pub fn aes_round(x: &[u8], y: &[u8]) -> Result<[u8; 16], SodiumError> {
    let mut q = AesBlock::init();
    q.set_int(0, util::load_4_bytes(&util::substr_bytes(x, 0, Some(4)))?);
    q.set_int(2, util::load_4_bytes(&util::substr_bytes(x, 4, Some(4)))?);
    q.set_int(4, util::load_4_bytes(&util::substr_bytes(x, 8, Some(4)))?);
    q.set_int(6, util::load_4_bytes(&util::substr_bytes(x, 12, Some(4)))?);

    let y0 = util::load_4_bytes(&util::substr_bytes(y, 0, Some(4)))?;
    let y1 = util::load_4_bytes(&util::substr_bytes(y, 4, Some(4)))?;
    let y2 = util::load_4_bytes(&util::substr_bytes(y, 8, Some(4)))?;
    let y3 = util::load_4_bytes(&util::substr_bytes(y, 12, Some(4)))?;

    q.orthogonalize();
    sbox(&mut q);
    q.shift_rows();
    q.mix_columns();
    q.orthogonalize();

    let rk = [y0, y0, y1, y1, y2, y2, y3, y3];
    for (i, &r) in rk.iter().enumerate() {
        let cur = q.offset_get(i);
        q.set_int(i, cur ^ r);
    }

    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&util::store32_le_bytes(q.offset_get(0)));
    out[4..8].copy_from_slice(&util::store32_le_bytes(q.offset_get(2)));
    out[8..12].copy_from_slice(&util::store32_le_bytes(q.offset_get(4)));
    out[12..16].copy_from_slice(&util::store32_le_bytes(q.offset_get(6)));
    Ok(out)
}

/// `ParagonIE_Sodium_Core_AES::doubleRound($b0, $rk0, $b1, $rk1)`
pub fn double_round(
    b0: &[u8],
    rk0: &[u8],
    b1: &[u8],
    rk1: &[u8],
) -> Result<([u8; 16], [u8; 16]), SodiumError> {
    let mut q = AesBlock::init();
    q.set_int(0, util::load_4_bytes(&util::substr_bytes(b0, 0, Some(4)))?);
    q.set_int(2, util::load_4_bytes(&util::substr_bytes(b0, 4, Some(4)))?);
    q.set_int(4, util::load_4_bytes(&util::substr_bytes(b0, 8, Some(4)))?);
    q.set_int(6, util::load_4_bytes(&util::substr_bytes(b0, 12, Some(4)))?);

    q.set_int(1, util::load_4_bytes(&util::substr_bytes(b1, 0, Some(4)))?);
    q.set_int(3, util::load_4_bytes(&util::substr_bytes(b1, 4, Some(4)))?);
    q.set_int(5, util::load_4_bytes(&util::substr_bytes(b1, 8, Some(4)))?);
    q.set_int(7, util::load_4_bytes(&util::substr_bytes(b1, 12, Some(4)))?);

    let rk = [
        util::load_4_bytes(&util::substr_bytes(rk0, 0, Some(4)))?,
        util::load_4_bytes(&util::substr_bytes(rk1, 0, Some(4)))?,
        util::load_4_bytes(&util::substr_bytes(rk0, 4, Some(4)))?,
        util::load_4_bytes(&util::substr_bytes(rk1, 4, Some(4)))?,
        util::load_4_bytes(&util::substr_bytes(rk0, 8, Some(4)))?,
        util::load_4_bytes(&util::substr_bytes(rk1, 8, Some(4)))?,
        util::load_4_bytes(&util::substr_bytes(rk0, 12, Some(4)))?,
        util::load_4_bytes(&util::substr_bytes(rk1, 12, Some(4)))?,
    ];

    q.orthogonalize();
    sbox(&mut q);
    q.shift_rows();
    q.mix_columns();
    q.orthogonalize();

    for (i, &r) in rk.iter().enumerate() {
        let cur = q.offset_get(i);
        q.set_int(i, cur ^ r);
    }

    let mut out0 = [0u8; 16];
    out0[0..4].copy_from_slice(&util::store32_le_bytes(q.offset_get(0)));
    out0[4..8].copy_from_slice(&util::store32_le_bytes(q.offset_get(2)));
    out0[8..12].copy_from_slice(&util::store32_le_bytes(q.offset_get(4)));
    out0[12..16].copy_from_slice(&util::store32_le_bytes(q.offset_get(6)));

    let mut out1 = [0u8; 16];
    out1[0..4].copy_from_slice(&util::store32_le_bytes(q.offset_get(1)));
    out1[4..8].copy_from_slice(&util::store32_le_bytes(q.offset_get(3)));
    out1[8..12].copy_from_slice(&util::store32_le_bytes(q.offset_get(5)));
    out1[12..16].copy_from_slice(&util::store32_le_bytes(q.offset_get(7)));

    Ok((out0, out1))
}
