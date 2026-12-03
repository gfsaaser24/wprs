//! `ParagonIE_Sodium_Core32_Int32` and `ParagonIE_Sodium_Core32_Int64`
//! (wp-includes/sodium_compat/src/Core32/Int32.php, Int64.php): 16-bit-limb
//! integers for 32-bit PHP, run here on 64-bit PHP integer semantics exactly as
//! the pinned code runs on this platform (limbs are plain `i64`, shifts follow
//! PHP, the quirks of the pinned code are kept). `ParagonIE_Sodium_Compat::$fastMult`
//! is the `fast` argument of the multiplications.
use super::{SodiumError, util};
use wprs_php::Value;

type R<T> = Result<T, SodiumError>;

fn arithmetic(message: &str) -> SodiumError {
    SodiumError {
        class: "ArithmeticError",
        message: message.to_owned(),
    }
}

/// PHP `$x << $n`.
fn shl(x: i64, n: i64) -> R<i64> {
    if n < 0 {
        return Err(arithmetic("Bit shift by negative number"));
    }
    Ok(if n >= 64 { 0 } else { x.wrapping_shl(n as u32) })
}

/// PHP `$x >> $n`.
fn shr(x: i64, n: i64) -> R<i64> {
    if n < 0 {
        return Err(arithmetic("Bit shift by negative number"));
    }
    Ok(if n >= 64 {
        if x < 0 { -1 } else { 0 }
    } else {
        x >> n
    })
}

/// `array_reverse( $limbs )`.
fn rev<const N: usize>(limbs: &[i64; N]) -> Vec<i64> {
    limbs.iter().rev().copied().collect()
}

/// `ParagonIE_Sodium_Core32_Int32::multiplyLong` / `Int64::multiplyLong`
/// (the inner loop runs to `count($a)`, as in the pinned code).
pub fn multiply_long(a: &[i64], b: &[i64], base_log2: i64) -> R<Vec<i64>> {
    let (a_l, b_l) = (a.len(), b.len());
    let mut r = vec![0i64; a_l + b_l + 1];
    let base = shl(1, base_log2)?;
    for i in 0..a_l {
        let a_i = a[i];
        for j in 0..a_l {
            let b_j = b.get(j).copied().unwrap_or(0);
            if r.len() < i + j + 2 {
                r.resize(i + j + 2, 0);
            }
            let product = a_i.wrapping_mul(b_j).wrapping_add(r[i + j]);
            let carry = shr(product, base_log2)? & 0xffff;
            r[i + j] = product.wrapping_sub(carry.wrapping_mul(base)) & 0xffff;
            r[i + j + 1] = r[i + j + 1].wrapping_add(carry);
        }
    }
    r.truncate(5);
    Ok(r)
}

fn string_of(limbs: &[i64]) -> Vec<u8> {
    let mut out = Vec::new();
    for l in limbs {
        out.push(((l >> 8) & 0xff) as u8);
        out.push((l & 0xff) as u8);
    }
    out
}

fn reverse_string_of(limbs: &[i64]) -> Vec<u8> {
    let mut out = Vec::new();
    for l in limbs.iter().rev() {
        out.push((l & 0xff) as u8);
        out.push(((l >> 8) & 0xff) as u8);
    }
    out
}

fn range_error(want: usize, got: usize) -> SodiumError {
    SodiumError::range(format!("String must be {want} bytes; {got} given."))
}

/// `ParagonIE_Sodium_Core32_Int32`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Int32 {
    pub limbs: [i64; 2],
    pub overflow: i64,
    pub unsigned_int: bool,
}

impl Int32 {
    /// `new Int32( array( $l0, $l1 ), $unsignedInt )`.
    pub fn new(limbs: [i64; 2], unsigned_int: bool) -> Self {
        Self {
            limbs,
            overflow: 0,
            unsigned_int,
        }
    }

    fn blank(&self) -> Self {
        Self::new([0, 0], self.unsigned_int)
    }

    pub fn add_int32(&self, addend: &Int32) -> Int32 {
        let r1 = self.limbs[1] + (addend.limbs[1] & 0xffff);
        let carry = r1 >> 16;
        let r0 = self.limbs[0] + (addend.limbs[0] & 0xffff) + carry;
        let carry = r0 >> 16;
        let mut out = Int32::new([r0 & 0xffff, r1 & 0xffff], false);
        out.overflow = carry;
        out.unsigned_int = self.unsigned_int;
        out
    }

    pub fn add_int(&self, int: i64) -> Int32 {
        let r1 = self.limbs[1] + (int & 0xffff);
        let carry = r1 >> 16;
        let r0 = self.limbs[0] + ((int >> 16) & 0xffff) + carry;
        let carry = r0 >> 16;
        let mut out = Int32::new([r0 & 0xffff, r1 & 0xffff], false);
        out.overflow = carry;
        out.unsigned_int = self.unsigned_int;
        out
    }

    pub fn compare_int(&self, b: i64) -> R<i64> {
        let (mut gt, mut eq) = (0i64, 1i64);
        let mut i = 2;
        let j = 0;
        while i > 0 {
            i -= 1;
            let x1 = self.limbs[i];
            let x2 = shr(b, shl(j, 4)?)? & 0xffff;
            gt |= ((x2 - x1) >> 8) & eq;
            eq &= ((x2 ^ x1) - 1) >> 8;
        }
        Ok((gt + gt - eq) + 1)
    }

    pub fn is_greater_than(&self, b: i64) -> R<bool> {
        Ok(self.compare_int(b)? > 0)
    }

    pub fn is_less_than_int(&self, b: i64) -> R<bool> {
        Ok(self.compare_int(b)? < 0)
    }

    pub fn mask(&self, m: i64) -> Int32 {
        let hi = (m >> 16) & 0xffff;
        let lo = m & 0xffff;
        Int32::new([self.limbs[0] & hi, self.limbs[1] & lo], self.unsigned_int)
    }

    pub fn mul_int_fast(&self, int: i64) -> R<Int32> {
        let a_neg = (self.limbs[0] >> 15) & 1;
        let b_neg = (int >> 31) & 1;
        let mut a = rev(&self.limbs);
        let mut b = vec![int & 0xffff, (int >> 16) & 0xffff];
        if a_neg != 0 {
            for x in a.iter_mut() {
                *x = (*x ^ 0xffff) & 0xffff;
            }
            a[0] += 1;
        }
        if b_neg != 0 {
            for x in b.iter_mut() {
                *x = (*x ^ 0xffff) & 0xffff;
            }
            b[0] += 1;
        }
        let mut res = multiply_long(&a, &b, 16)?;
        if a_neg != b_neg {
            for x in res.iter_mut().take(2) {
                *x = (0xffff ^ *x) & 0xffff;
            }
            let mut c = 1;
            for x in res.iter_mut().take(2) {
                *x += c;
                c = *x >> 16;
                *x &= 0xffff;
            }
        }
        let mut out = Int32::new([res[1] & 0xffff, res[0] & 0xffff], false);
        if res.len() > 2 {
            out.overflow = res[2] & 0xffff;
        }
        out.unsigned_int = self.unsigned_int;
        Ok(out)
    }

    pub fn mul_int32_fast(&self, right: &Int32) -> R<Int32> {
        let a_neg = (self.limbs[0] >> 15) & 1;
        let b_neg = (right.limbs[0] >> 15) & 1;
        let mut a = rev(&self.limbs);
        let mut b = rev(&right.limbs);
        if a_neg != 0 {
            for x in a.iter_mut() {
                *x = (*x ^ 0xffff) & 0xffff;
            }
            a[0] += 1;
        }
        if b_neg != 0 {
            for x in b.iter_mut() {
                *x = (*x ^ 0xffff) & 0xffff;
            }
            b[0] += 1;
        }
        let mut res = multiply_long(&a, &b, 16)?;
        if a_neg != b_neg {
            for x in res.iter_mut().take(2) {
                *x = (*x ^ 0xffff) & 0xffff;
            }
            let mut c = 1;
            for x in res.iter_mut().take(2) {
                *x += c;
                c = *x >> 16;
                *x &= 0xffff;
            }
        }
        let mut out = Int32::new([res[1] & 0xffff, res[0] & 0xffff], false);
        if res.len() > 2 {
            out.overflow = res[2];
        }
        Ok(out)
    }

    pub fn mul_int(&self, int: i64, size: i64, fast: bool) -> R<Int32> {
        if fast {
            return self.mul_int_fast(int);
        }
        let size = if size == 0 { 31 } else { size };
        let mut int = int;
        let mut out = self.blank();
        let (mut ret0, mut ret1) = (0i64, 0i64);
        let (mut a0, mut a1) = (self.limbs[0], self.limbs[1]);
        let mut i = size;
        while i >= 0 {
            let m = -(int & 1);
            let x0 = a0 & m;
            let x1 = a1 & m;
            ret1 += x1;
            let c = ret1 >> 16;
            ret0 += x0 + c;
            ret0 &= 0xffff;
            ret1 &= 0xffff;
            a1 <<= 1;
            let x1 = a1 >> 16;
            a0 = (a0 << 1) | x1;
            a0 &= 0xffff;
            a1 &= 0xffff;
            int >>= 1;
            i -= 1;
        }
        out.limbs = [ret0, ret1];
        Ok(out)
    }

    pub fn mul_int32(&self, other: &Int32, size: i64, fast: bool) -> R<Int32> {
        if fast {
            return self.mul_int32_fast(other);
        }
        let size = if size == 0 { 31 } else { size };
        let mut out = self.blank();
        let (mut ret0, mut ret1) = (0i64, 0i64);
        let (mut a0, mut a1) = (self.limbs[0], self.limbs[1]);
        let (mut b0, mut b1) = (other.limbs[0], other.limbs[1]);
        let mut i = size;
        while i >= 0 {
            let m = -(b1 & 1);
            let x0 = a0 & m;
            let x1 = a1 & m;
            ret1 += x1;
            let c = ret1 >> 16;
            ret0 += x0 + c;
            ret0 &= 0xffff;
            ret1 &= 0xffff;
            a1 <<= 1;
            let x1 = a1 >> 16;
            a0 = (a0 << 1) | x1;
            a0 &= 0xffff;
            a1 &= 0xffff;
            let x0 = (b0 & 1) << 16;
            b0 >>= 1;
            b1 = (b1 | x0) >> 1;
            b0 &= 0xffff;
            b1 &= 0xffff;
            i -= 1;
        }
        out.limbs = [ret0, ret1];
        Ok(out)
    }

    pub fn or_int32(&self, b: &Int32) -> Int32 {
        let mut out = Int32::new(
            [self.limbs[0] | b.limbs[0], self.limbs[1] | b.limbs[1]],
            self.unsigned_int,
        );
        out.overflow = self.overflow | b.overflow;
        out
    }

    pub fn rotate_left(&self, c: i64) -> R<Int32> {
        let mut out = self.blank();
        let c = c & 31;
        if c == 0 {
            out.limbs = self.limbs;
        } else {
            let idx_shift = (c >> 4) & 1;
            let sub_shift = c & 15;
            for i in (0..=1i64).rev() {
                let j = ((i + idx_shift) & 1) as usize;
                let k = ((i + idx_shift + 1) & 1) as usize;
                out.limbs[i as usize] =
                    (shl(self.limbs[j], sub_shift)? | shr(self.limbs[k], 16 - sub_shift)?) & 0xffff;
            }
        }
        Ok(out)
    }

    pub fn rotate_right(&self, c: i64) -> R<Int32> {
        let mut out = self.blank();
        let c = c & 31;
        if c == 0 {
            out.limbs = self.limbs;
        } else {
            let idx_shift = (c >> 4) & 1;
            let sub_shift = c & 15;
            for i in (0..=1i64).rev() {
                let j = ((i - idx_shift) & 1) as usize;
                let k = ((i - idx_shift - 1) & 1) as usize;
                out.limbs[i as usize] =
                    (shr(self.limbs[j], sub_shift)? | shl(self.limbs[k], 16 - sub_shift)?) & 0xffff;
            }
        }
        Ok(out)
    }

    pub fn set_unsigned_int(&mut self, flag: bool) {
        self.unsigned_int = flag;
    }

    pub fn shift_left(&self, c: i64) -> R<Int32> {
        let mut out = self.blank();
        let c = c & 63;
        if c == 0 {
            out.limbs = self.limbs;
        } else {
            let tmp = shl(self.limbs[1], c)?;
            out.limbs[1] = tmp & 0xffff;
            let carry = tmp >> 16;
            let tmp = shl(self.limbs[0], c)? | (carry & 0xffff);
            out.limbs[0] = tmp & 0xffff;
        }
        Ok(out)
    }

    pub fn shift_right(&self, c: i64) -> R<Int32> {
        let mut out = self.blank();
        let c = c & 63;
        if c >= 16 {
            out.limbs = [self.overflow & 0xffff, self.limbs[0]];
            out.overflow = self.overflow >> 16;
            return out.shift_right(c & 15);
        }
        if c == 0 {
            out.limbs = self.limbs;
        } else {
            let mask = shl(1, c + 1)? - 1;
            let carry_left = self.overflow & mask;
            out.limbs[0] = ((self.limbs[0] >> c) | shl(carry_left, 16 - c)?) & 0xffff;
            let carry_right = self.limbs[0] & mask;
            out.limbs[1] = ((self.limbs[1] >> c) | shl(carry_right, 16 - c)?) & 0xffff;
            out.overflow >>= c;
        }
        Ok(out)
    }

    pub fn sub_int(&self, int: i64) -> Int32 {
        let mut out = self.blank();
        let tmp = self.limbs[1] - (int & 0xffff);
        let carry = tmp >> 16;
        out.limbs[1] = tmp & 0xffff;
        let tmp = self.limbs[0] - ((int >> 16) & 0xffff) + carry;
        out.limbs[0] = tmp & 0xffff;
        out
    }

    pub fn sub_int32(&self, b: &Int32) -> Int32 {
        let mut out = self.blank();
        let tmp = self.limbs[1] - (b.limbs[1] & 0xffff);
        let carry = tmp >> 16;
        out.limbs[1] = tmp & 0xffff;
        let tmp = self.limbs[0] - (b.limbs[0] & 0xffff) + carry;
        out.limbs[0] = tmp & 0xffff;
        out
    }

    pub fn xor_int32(&self, b: &Int32) -> Int32 {
        Int32::new(
            [self.limbs[0] ^ b.limbs[0], self.limbs[1] ^ b.limbs[1]],
            self.unsigned_int,
        )
    }

    pub fn from_int(signed: i64) -> Int32 {
        Int32::new([(signed >> 16) & 0xffff, signed & 0xffff], false)
    }

    pub fn from_string(bytes: &[u8]) -> R<Int32> {
        if bytes.len() != 4 {
            return Err(range_error(4, bytes.len()));
        }
        let b = |i: usize| i64::from(bytes[i]);
        Ok(Int32::new([(b(0) << 8) | b(1), (b(2) << 8) | b(3)], false))
    }

    pub fn from_reverse_string(bytes: &[u8]) -> R<Int32> {
        if bytes.len() != 4 {
            return Err(range_error(4, bytes.len()));
        }
        let b = |i: usize| i64::from(bytes[i]);
        Ok(Int32::new([(b(3) << 8) | b(2), (b(1) << 8) | b(0)], false))
    }

    pub fn to_array(&self) -> Vec<i64> {
        vec![(self.limbs[0] << 16) | self.limbs[1]]
    }

    pub fn to_string_bytes(&self) -> Vec<u8> {
        string_of(&self.limbs)
    }

    pub fn to_int(&self) -> i64 {
        ((self.limbs[0] & 0xffff) << 16) | (self.limbs[1] & 0xffff)
    }

    pub fn to_int32(&self) -> Int32 {
        let mut out = Int32::new(
            [self.limbs[0] & 0xffff, self.limbs[1] & 0xffff],
            self.unsigned_int,
        );
        out.overflow = self.overflow & 0x7fff_ffff;
        out
    }

    pub fn to_int64(&self) -> Int64 {
        let mut out = Int64::new([0, 0, 0, 0], self.unsigned_int);
        if self.unsigned_int {
            out.limbs[0] += (self.overflow >> 16) & 0xffff;
            out.limbs[1] += self.overflow & 0xffff;
        } else {
            let neg = -((self.limbs[0] >> 15) & 1);
            out.limbs[0] = neg & 0xffff;
            out.limbs[1] = neg & 0xffff;
        }
        out.limbs[2] = self.limbs[0] & 0xffff;
        out.limbs[3] = self.limbs[1] & 0xffff;
        out
    }

    pub fn to_reverse_string(&self) -> Vec<u8> {
        reverse_string_of(&self.limbs)
    }
}

/// `ParagonIE_Sodium_Core32_Int64`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Int64 {
    pub limbs: [i64; 4],
    pub overflow: i64,
    pub unsigned_int: bool,
}

impl Int64 {
    /// `new Int64( array( $l0, $l1, $l2, $l3 ), $unsignedInt )`.
    pub fn new(limbs: [i64; 4], unsigned_int: bool) -> Self {
        Self {
            limbs,
            overflow: 0,
            unsigned_int,
        }
    }

    fn blank(&self) -> Self {
        Self::new([0; 4], self.unsigned_int)
    }

    pub fn add_int64(&self, addend: &Int64) -> Int64 {
        let r3 = self.limbs[3] + (addend.limbs[3] & 0xffff);
        let carry = r3 >> 16;
        let r2 = self.limbs[2] + (addend.limbs[2] & 0xffff) + carry;
        let carry = r2 >> 16;
        let r1 = self.limbs[1] + (addend.limbs[1] & 0xffff) + carry;
        let carry = r1 >> 16;
        let r0 = self.limbs[0] + (addend.limbs[0] & 0xffff) + carry;
        let carry = r0 >> 16;
        let mut out = Int64::new([r0 & 0xffff, r1 & 0xffff, r2 & 0xffff, r3 & 0xffff], false);
        out.overflow = carry;
        out.unsigned_int = self.unsigned_int;
        out
    }

    pub fn add_int(&self, int: i64) -> Int64 {
        let r3 = self.limbs[3] + (int & 0xffff);
        let carry = r3 >> 16;
        let r2 = self.limbs[2] + ((int >> 16) & 0xffff) + carry;
        let carry = r2 >> 16;
        let r1 = self.limbs[1] + carry;
        let carry = r1 >> 16;
        let r0 = self.limbs[0] + carry;
        let carry = r0 >> 16;
        let mut out = Int64::new([r0 & 0xffff, r1 & 0xffff, r2 & 0xffff, r3 & 0xffff], false);
        out.overflow = carry;
        out.unsigned_int = self.unsigned_int;
        out
    }

    pub fn compare_int(&self, b: i64) -> R<i64> {
        let (mut gt, mut eq) = (0i64, 1i64);
        let mut i = 4;
        let j = 0;
        while i > 0 {
            i -= 1;
            let x1 = self.limbs[i];
            let x2 = shr(b, shl(j, 4)?)? & 0xffff;
            gt |= ((x2 - x1) >> 8) & eq;
            eq &= ((x2 ^ x1) - 1) >> 8;
        }
        Ok((gt + gt - eq) + 1)
    }

    pub fn is_greater_than(&self, b: i64) -> R<bool> {
        Ok(self.compare_int(b)? > 0)
    }

    pub fn is_less_than_int(&self, b: i64) -> R<bool> {
        Ok(self.compare_int(b)? < 0)
    }

    pub fn mask64(&self, hi: i64, lo: i64) -> Int64 {
        let a = (hi >> 16) & 0xffff;
        let b = hi & 0xffff;
        let c = (lo >> 16) & 0xffff;
        let d = lo & 0xffff;
        Int64::new(
            [
                self.limbs[0] & a,
                self.limbs[1] & b,
                self.limbs[2] & c,
                self.limbs[3] & d,
            ],
            self.unsigned_int,
        )
    }

    pub fn mul_int(&self, int: i64, size: i64, fast: bool) -> R<Int64> {
        if fast {
            return self.mul_int_fast(int);
        }
        let size = if size == 0 { 63 } else { size };
        let mut int = int;
        let mut out = self.blank();
        let mut ret = [0i64; 4];
        let mut a = self.limbs;
        let mut i = size;
        while i >= 0 {
            let mask = -(int & 1);
            let x = [a[0] & mask, a[1] & mask, a[2] & mask, a[3] & mask];
            ret[3] += x[3];
            let c = ret[3] >> 16;
            ret[2] += x[2] + c;
            let c = ret[2] >> 16;
            ret[1] += x[1] + c;
            let c = ret[1] >> 16;
            ret[0] += x[0] + c;
            for r in ret.iter_mut() {
                *r &= 0xffff;
            }
            a[3] <<= 1;
            let x3 = a[3] >> 16;
            a[2] = (a[2] << 1) | x3;
            let x2 = a[2] >> 16;
            a[1] = (a[1] << 1) | x2;
            let x1 = a[1] >> 16;
            a[0] = (a[0] << 1) | x1;
            for l in a.iter_mut() {
                *l &= 0xffff;
            }
            int >>= 1;
            i -= 1;
        }
        out.limbs = ret;
        Ok(out)
    }

    /// `Int64::ctSelect( $A, $B )`.
    pub fn ct_select(a: &Int64, b: &Int64, fast: bool) -> R<(Int64, Int64)> {
        let a_neg = (a.limbs[0] >> 15) & 1;
        let b_neg = (b.limbs[0] >> 15) & 1;
        let m = (-(a_neg & b_neg)) | 1;
        let swap = b_neg & !a_neg;
        let d = -swap;
        let x = a.xor_int64(b).mask64(d, d);
        Ok((
            a.xor_int64(&x).mul_int(m, 0, fast)?,
            b.xor_int64(&x).mul_int(m, 0, fast)?,
        ))
    }

    pub fn mul_int_fast(&self, int: i64) -> R<Int64> {
        let a_neg = (self.limbs[0] >> 15) & 1;
        let b_neg = (int >> 31) & 1;
        let mut a = rev(&self.limbs);
        let mut b = vec![
            int & 0xffff,
            (int >> 16) & 0xffff,
            (-b_neg) & 0xffff,
            (-b_neg) & 0xffff,
        ];
        if a_neg != 0 {
            for x in a.iter_mut() {
                *x = (*x ^ 0xffff) & 0xffff;
            }
            a[0] += 1;
        }
        if b_neg != 0 {
            for x in b.iter_mut() {
                *x = (*x ^ 0xffff) & 0xffff;
            }
            b[0] += 1;
        }
        let mut res = multiply_long(&a, &b, 16)?;
        if a_neg != b_neg {
            for x in res.iter_mut().take(4) {
                *x = (0xffff ^ *x) & 0xffff;
            }
            let mut c = 1;
            for x in res.iter_mut().take(4) {
                *x += c;
                c = *x >> 16;
                *x &= 0xffff;
            }
        }
        let mut out = Int64::new(
            [
                res[3] & 0xffff,
                res[2] & 0xffff,
                res[1] & 0xffff,
                res[0] & 0xffff,
            ],
            false,
        );
        if res.len() > 4 {
            out.overflow = res[4] & 0xffff;
        }
        out.unsigned_int = self.unsigned_int;
        Ok(out)
    }

    pub fn mul_int64_fast(&self, right: &Int64) -> R<Int64> {
        let a_neg = (self.limbs[0] >> 15) & 1;
        let b_neg = (right.limbs[0] >> 15) & 1;
        let mut a = rev(&self.limbs);
        let mut b = rev(&right.limbs);
        if a_neg != 0 {
            for x in a.iter_mut() {
                *x = (*x ^ 0xffff) & 0xffff;
            }
            a[0] += 1;
        }
        if b_neg != 0 {
            for x in b.iter_mut() {
                *x = (*x ^ 0xffff) & 0xffff;
            }
            b[0] += 1;
        }
        let mut res = multiply_long(&a, &b, 16)?;
        if a_neg != b_neg {
            for x in res.iter_mut().take(4) {
                *x = (*x ^ 0xffff) & 0xffff;
            }
            let mut c = 1;
            for x in res.iter_mut().take(4) {
                *x += c;
                c = *x >> 16;
                *x &= 0xffff;
            }
        }
        let mut out = Int64::new(
            [
                res[3] & 0xffff,
                res[2] & 0xffff,
                res[1] & 0xffff,
                res[0] & 0xffff,
            ],
            false,
        );
        if res.len() > 4 {
            out.overflow = res[4];
        }
        Ok(out)
    }

    pub fn mul_int64(&self, other: &Int64, size: i64, fast: bool) -> R<Int64> {
        if fast {
            return self.mul_int64_fast(other);
        }
        let size = if size == 0 { 63 } else { size };
        let (a, b) = Int64::ct_select(self, other, fast)?;
        let mut out = self.blank();
        let mut ret = [0i64; 4];
        let mut a = a.limbs;
        let mut b = b.limbs;
        let mut i = size;
        while i >= 0 {
            let mask = -(b[3] & 1);
            let x = [a[0] & mask, a[1] & mask, a[2] & mask, a[3] & mask];
            ret[3] += x[3];
            let c = ret[3] >> 16;
            ret[2] += x[2] + c;
            let c = ret[2] >> 16;
            ret[1] += x[1] + c;
            let c = ret[1] >> 16;
            ret[0] += x[0] + c;
            for r in ret.iter_mut() {
                *r &= 0xffff;
            }
            a[3] <<= 1;
            let x3 = a[3] >> 16;
            a[2] = (a[2] << 1) | x3;
            let x2 = a[2] >> 16;
            a[1] = (a[1] << 1) | x2;
            let x1 = a[1] >> 16;
            a[0] = (a[0] << 1) | x1;
            for l in a.iter_mut() {
                *l &= 0xffff;
            }
            let x0 = (b[0] & 1) << 16;
            let x1 = (b[1] & 1) << 16;
            let x2 = (b[2] & 1) << 16;
            b[0] >>= 1;
            b[1] = (b[1] | x0) >> 1;
            b[2] = (b[2] | x1) >> 1;
            b[3] = (b[3] | x2) >> 1;
            for l in b.iter_mut() {
                *l &= 0xffff;
            }
            i -= 1;
        }
        out.limbs = ret;
        Ok(out)
    }

    pub fn or_int64(&self, b: &Int64) -> Int64 {
        Int64::new(
            [
                self.limbs[0] | b.limbs[0],
                self.limbs[1] | b.limbs[1],
                self.limbs[2] | b.limbs[2],
                self.limbs[3] | b.limbs[3],
            ],
            self.unsigned_int,
        )
    }

    pub fn rotate_left(&self, c: i64) -> R<Int64> {
        let mut out = self.blank();
        let c = c & 63;
        if c == 0 {
            out.limbs = self.limbs;
        } else {
            let idx_shift = (c >> 4) & 3;
            let sub_shift = c & 15;
            for i in (0..=3i64).rev() {
                let j = ((i + idx_shift) & 3) as usize;
                let k = ((i + idx_shift + 1) & 3) as usize;
                out.limbs[i as usize] =
                    (shl(self.limbs[j], sub_shift)? | shr(self.limbs[k], 16 - sub_shift)?) & 0xffff;
            }
        }
        Ok(out)
    }

    pub fn rotate_right(&self, c: i64) -> R<Int64> {
        let mut out = self.blank();
        let c = c & 63;
        if c == 0 {
            out.limbs = self.limbs;
        } else {
            let idx_shift = (c >> 4) & 3;
            let sub_shift = c & 15;
            for i in (0..=3i64).rev() {
                let j = ((i - idx_shift) & 3) as usize;
                let k = ((i - idx_shift - 1) & 3) as usize;
                out.limbs[i as usize] =
                    (shr(self.limbs[j], sub_shift)? | shl(self.limbs[k], 16 - sub_shift)?) & 0xffff;
            }
        }
        Ok(out)
    }

    pub fn shift_left(&self, c: i64) -> R<Int64> {
        let mut out = self.blank();
        let c = c & 63;
        if c >= 16 {
            out.limbs = if c >= 48 {
                [self.limbs[3], 0, 0, 0]
            } else if c >= 32 {
                [self.limbs[2], self.limbs[3], 0, 0]
            } else {
                [self.limbs[1], self.limbs[2], self.limbs[3], 0]
            };
            return out.shift_left(c & 15);
        }
        if c == 0 {
            out.limbs = self.limbs;
        } else {
            let mut carry = 0i64;
            for i in (0..=3usize).rev() {
                let tmp = shl(self.limbs[i], c)? | (carry & 0xffff);
                out.limbs[i] = tmp & 0xffff;
                carry = tmp >> 16;
            }
        }
        Ok(out)
    }

    pub fn shift_right(&self, c: i64) -> R<Int64> {
        let mut out = self.blank();
        let c = c & 63;
        let negative = -((self.limbs[0] >> 15) & 1);
        if c >= 16 {
            let n = negative & 0xffff;
            out.limbs = if c >= 48 {
                [n, n, n, self.limbs[0]]
            } else if c >= 32 {
                [n, n, self.limbs[0], self.limbs[1]]
            } else {
                [n, self.limbs[0], self.limbs[1], self.limbs[2]]
            };
            return out.shift_right(c & 15);
        }
        if c == 0 {
            out.limbs = self.limbs;
        } else {
            let mut carry_right = negative & 0xffff;
            let mask = (shl(1, c + 1)? - 1) & 0xffff;
            for i in 0..4 {
                out.limbs[i] = ((self.limbs[i] >> c) | shl(carry_right, 16 - c)?) & 0xffff;
                carry_right = self.limbs[i] & mask;
            }
        }
        Ok(out)
    }

    pub fn sub_int(&self, int: i64) -> Int64 {
        let mut out = self.blank();
        let mut carry = 0i64;
        for i in (0..=3usize).rev() {
            let tmp = self.limbs[i] - ((int >> 16) & 0xffff) + carry;
            carry = tmp >> 16;
            out.limbs[i] = tmp & 0xffff;
        }
        out
    }

    pub fn sub_int64(&self, b: &Int64) -> Int64 {
        let mut out = self.blank();
        let mut carry = 0i64;
        for i in (0..=3usize).rev() {
            let tmp = self.limbs[i] - b.limbs[i] + carry;
            carry = tmp >> 16;
            out.limbs[i] = tmp & 0xffff;
        }
        out
    }

    pub fn xor_int64(&self, b: &Int64) -> Int64 {
        Int64::new(
            [
                self.limbs[0] ^ b.limbs[0],
                self.limbs[1] ^ b.limbs[1],
                self.limbs[2] ^ b.limbs[2],
                self.limbs[3] ^ b.limbs[3],
            ],
            self.unsigned_int,
        )
    }

    pub fn from_ints(low: i64, high: i64) -> Int64 {
        Int64::new(
            [
                (high >> 16) & 0xffff,
                high & 0xffff,
                (low >> 16) & 0xffff,
                low & 0xffff,
            ],
            false,
        )
    }

    pub fn from_int(low: i64) -> Int64 {
        Int64::new([0, 0, (low >> 16) & 0xffff, low & 0xffff], false)
    }

    pub fn to_int(&self) -> i64 {
        ((self.limbs[2] & 0xffff) << 16) | (self.limbs[3] & 0xffff)
    }

    pub fn from_string(bytes: &[u8]) -> R<Int64> {
        if bytes.len() != 8 {
            return Err(range_error(8, bytes.len()));
        }
        let b = |i: usize| i64::from(bytes[i]);
        Ok(Int64::new(
            [
                (b(0) << 8) | b(1),
                (b(2) << 8) | b(3),
                (b(4) << 8) | b(5),
                (b(6) << 8) | b(7),
            ],
            false,
        ))
    }

    pub fn from_reverse_string(bytes: &[u8]) -> R<Int64> {
        if bytes.len() != 8 {
            return Err(range_error(8, bytes.len()));
        }
        let b = |i: usize| i64::from(bytes[i]);
        Ok(Int64::new(
            [
                (b(7) << 8) | b(6),
                (b(5) << 8) | b(4),
                (b(3) << 8) | b(2),
                (b(1) << 8) | b(0),
            ],
            false,
        ))
    }

    pub fn to_array(&self) -> Vec<i64> {
        vec![
            ((self.limbs[0] & 0xffff) << 16) | (self.limbs[1] & 0xffff),
            ((self.limbs[2] & 0xffff) << 16) | (self.limbs[3] & 0xffff),
        ]
    }

    pub fn to_int32(&self) -> R<Int32> {
        let mut out = Int32::new([self.limbs[2], self.limbs[3]], self.unsigned_int);
        out.overflow = util::abs(&Value::Int(self.limbs[1]), Some(&Value::Int(16)))? & 0xffff;
        Ok(out)
    }

    pub fn to_int64(&self) -> R<Int64> {
        let mut out = Int64::new(self.limbs, self.unsigned_int);
        out.overflow = util::abs(&Value::Int(self.overflow), None)?;
        Ok(out)
    }

    pub fn set_unsigned_int(&mut self, flag: bool) {
        self.unsigned_int = flag;
    }

    pub fn to_string_bytes(&self) -> Vec<u8> {
        string_of(&self.limbs)
    }

    pub fn to_reverse_string(&self) -> Vec<u8> {
        reverse_string_of(&self.limbs)
    }
}
