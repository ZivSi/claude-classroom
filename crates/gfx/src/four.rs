//! Four pixels at once: SSE2 is a part of every x86_64 processor, and SIMD of every browser of the last years. The results are exactly
//! those of the functions for one pixel in `paint.rs`. Slices must have at least four pixels.

#[cfg(target_arch = "x86_64")]
mod parts {
    pub use std::arch::x86_64::__m128i as Four;
    use std::arch::x86_64::*;

    // SAFETY, for this whole module: SSE2 is always there, and reading and writing check the length. Places need not be even.
    #[inline(always)]
    pub fn load(from: &[u32]) -> Four {
        let from: &[u32; 4] = from.first_chunk().expect("four pixels");
        unsafe { _mm_loadu_si128(from.as_ptr().cast()) }
    }
    #[inline(always)]
    pub fn store(to: &mut [u32], v: Four) {
        let to: &mut [u32; 4] = to.first_chunk_mut().expect("four pixels");
        unsafe { _mm_storeu_si128(to.as_mut_ptr().cast(), v) }
    }
    /// The same pixel four times.
    #[inline(always)]
    pub fn all(pixel: u32) -> Four {
        unsafe { _mm_set1_epi32(pixel as i32) }
    }
    /// The same number for each of eight parts.
    #[inline(always)]
    pub fn each_part(k: u32) -> Four {
        unsafe { _mm_set1_epi16(k as i16) }
    }
    #[inline(always)]
    pub fn add(a: Four, b: Four) -> Four {
        unsafe { _mm_add_epi8(a, b) }
    }
    #[inline(always)]
    pub fn is_solid(v: Four) -> bool {
        unsafe { _mm_movemask_epi8(_mm_cmpeq_epi8(v, _mm_set1_epi8(-1))) & 0x8888 == 0x8888 }
    }
    #[inline(always)]
    pub fn is_nothing(v: Four) -> bool {
        unsafe { _mm_movemask_epi8(_mm_cmpeq_epi8(v, _mm_setzero_si128())) == 0xFFFF }
    }
    /// Two pixels each, with 16 bits for each part.
    #[inline(always)]
    pub fn wide(v: Four) -> (Four, Four) {
        unsafe { (_mm_unpacklo_epi8(v, _mm_setzero_si128()), _mm_unpackhi_epi8(v, _mm_setzero_si128())) }
    }
    #[inline(always)]
    pub fn narrow(low: Four, high: Four) -> Four {
        unsafe { _mm_packus_epi16(low, high) }
    }
    /// Eight parts times `k / 255`, rounded.
    #[inline(always)]
    pub fn part(v: Four, k: Four) -> Four {
        unsafe {
            let t = _mm_add_epi16(_mm_mullo_epi16(v, k), _mm_set1_epi16(128));
            _mm_srli_epi16(_mm_add_epi16(t, _mm_srli_epi16(t, 8)), 8)
        }
    }
    /// `a * j + b * k`, of 256.
    #[inline(always)]
    pub fn part_of_two(a: Four, b: Four, j: Four, k: Four) -> Four {
        unsafe { _mm_srli_epi16(_mm_add_epi16(_mm_add_epi16(_mm_mullo_epi16(a, j), _mm_mullo_epi16(b, k)), _mm_set1_epi16(128)), 8) }
    }
    /// 255 minus the alpha, for each part of its pixel.
    #[inline(always)]
    pub fn rest(v: Four) -> (Four, Four) {
        unsafe {
            let rest = _mm_srli_epi32(_mm_xor_si128(v, _mm_set1_epi32(-1)), 24);
            let rest = _mm_or_si128(rest, _mm_slli_epi32(rest, 16));
            (_mm_unpacklo_epi32(rest, rest), _mm_unpackhi_epi32(rest, rest))
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod parts {
    pub use std::arch::wasm32::v128 as Four;
    use std::arch::wasm32::*;

    #[inline(always)]
    pub fn load(from: &[u32]) -> Four {
        let from: &[u32; 4] = from.first_chunk().expect("four pixels");
        // SAFETY: it has 16 bytes, and places need not be even.
        unsafe { v128_load(from.as_ptr().cast()) }
    }
    #[inline(always)]
    pub fn store(to: &mut [u32], v: Four) {
        let to: &mut [u32; 4] = to.first_chunk_mut().expect("four pixels");
        // SAFETY: as above
        unsafe { v128_store(to.as_mut_ptr().cast(), v) }
    }
    #[inline(always)]
    pub fn all(pixel: u32) -> Four {
        u32x4_splat(pixel)
    }
    #[inline(always)]
    pub fn each_part(k: u32) -> Four {
        u16x8_splat(k as u16)
    }
    #[inline(always)]
    pub fn add(a: Four, b: Four) -> Four {
        u8x16_add(a, b)
    }
    #[inline(always)]
    pub fn is_solid(v: Four) -> bool {
        u32x4_all_true(u32x4_ge(v, u32x4_splat(0xFF00_0000)))
    }
    #[inline(always)]
    pub fn is_nothing(v: Four) -> bool {
        !v128_any_true(v)
    }
    #[inline(always)]
    pub fn wide(v: Four) -> (Four, Four) {
        (u16x8_extend_low_u8x16(v), u16x8_extend_high_u8x16(v))
    }
    #[inline(always)]
    pub fn narrow(low: Four, high: Four) -> Four {
        u8x16_narrow_i16x8(low, high)
    }
    #[inline(always)]
    pub fn part(v: Four, k: Four) -> Four {
        let t = u16x8_add(u16x8_mul(v, k), u16x8_splat(128));
        u16x8_shr(u16x8_add(t, u16x8_shr(t, 8)), 8)
    }
    #[inline(always)]
    pub fn part_of_two(a: Four, b: Four, j: Four, k: Four) -> Four {
        u16x8_shr(u16x8_add(u16x8_add(u16x8_mul(a, j), u16x8_mul(b, k)), u16x8_splat(128)), 8)
    }
    #[inline(always)]
    pub fn rest(v: Four) -> (Four, Four) {
        wide(v128_not(u8x16_shuffle::<3, 3, 3, 3, 7, 7, 7, 7, 11, 11, 11, 11, 15, 15, 15, 15>(v, v)))
    }
}

pub use parts::*;

/// All parts times `k / 255`, with `k` from `each_part`.
#[inline(always)]
pub fn scaled(v: Four, k: Four) -> Four {
    let (low, high) = wide(v);
    narrow(part(low, k), part(high, k))
}

/// Colours over what is below them.
#[inline(always)]
pub fn over(below: Four, color: Four) -> Four {
    let ((low, high), (rest_low, rest_high)) = (wide(below), rest(color));
    add(color, narrow(part(low, rest_low), part(high, rest_high)))
}

/// `j` 256ths of the first and `k` of the second.
#[inline(always)]
pub fn mix(a: Four, b: Four, j: Four, k: Four) -> Four {
    let ((a_low, a_high), (b_low, b_high)) = (wide(a), wide(b));
    narrow(part_of_two(a_low, b_low, j, k), part_of_two(a_high, b_high, j, k))
}
