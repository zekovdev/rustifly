//! Cover scaling without the per-pixel overhead of the generic `image` paths.
//!
//! `image::imageops::resize` passes every pixel through a generic accessor and
//! an RGBA f32 intermediate, and `thumbnail` calls one generic block sampler
//! per output pixel. Both are replaced here by slice-based passes: the
//! vertical filter runs on eight pixels at a time when AVX2 is present, the
//! horizontal one reads its taps contiguously, and the thumbnail sums its
//! block directly with the same integer rounding. Every operation keeps the
//! order and rounding of the reference, so the pixels come out identical and
//! cached cover copies stay valid.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kernel {
    Lanczos3,
    Triangle,
}

#[inline]
fn sinc(t: f32) -> f32 {
    let a = t * std::f32::consts::PI;
    if t == 0.0 { 1.0 } else { a.sin() / a }
}

#[inline]
fn kernel(kind: Kernel, x: f32) -> f32 {
    match kind {
        Kernel::Lanczos3 => {
            if x.abs() < 3.0 {
                sinc(x) * sinc(x / 3.0)
            } else {
                0.0
            }
        }
        Kernel::Triangle => {
            if x.abs() < 1.0 {
                1.0 - x.abs()
            } else {
                0.0
            }
        }
    }
}

#[inline]
fn clamp_i(v: i64, lo: i64, hi: i64) -> i64 {
    v.clamp(lo, hi)
}

fn weights(kind: Kernel, src: u32, dst: u32, outi: u32, ws: &mut Vec<f32>) -> usize {
    let support = match kind {
        Kernel::Lanczos3 => 3.0,
        Kernel::Triangle => 1.0,
    };
    let ratio = src as f32 / dst as f32;
    let sratio = if ratio < 1.0 { 1.0 } else { ratio };
    let src_support = support * sratio;
    let input = (outi as f32 + 0.5) * ratio;
    let left = clamp_i((input - src_support).floor() as i64, 0, src as i64 - 1) as u32;
    let right = clamp_i(
        (input + src_support).ceil() as i64,
        left as i64 + 1,
        src as i64,
    ) as u32;
    let input = input - 0.5;
    ws.clear();
    let mut sum = 0.0f32;
    for i in left..right {
        let w = kernel(kind, (i as f32 - input) / sratio);
        ws.push(w);
        sum += w;
    }
    for w in ws.iter_mut() {
        *w /= sum;
    }
    left as usize
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn v_pass_avx2(src: &[u8], len: usize, left: usize, ws: &[f32], dst: &mut [f32]) {
    unsafe {
        use std::arch::x86_64::*;
        dst.fill(0.0);
        for (i, &wt) in ws.iter().enumerate() {
            let srow = src.as_ptr().add((left + i) * len);
            let wv = _mm256_set1_ps(wt);
            let d = dst.as_mut_ptr();
            let mut o = 0usize;
            while o + 8 <= len {
                let b = _mm_loadl_epi64(srow.add(o) as *const __m128i);
                let v = _mm256_cvtepi32_ps(_mm256_cvtepu8_epi32(b));
                let acc = _mm256_loadu_ps(d.add(o));
                _mm256_storeu_ps(d.add(o), _mm256_add_ps(acc, _mm256_mul_ps(v, wv)));
                o += 8;
            }
            while o < len {
                *dst.get_unchecked_mut(o) += *src.get_unchecked((left + i) * len + o) as f32 * wt;
                o += 1;
            }
        }
    }
}

fn resize_scalar<const C: usize>(
    src: &[u8],
    width: u32,
    height: u32,
    nw: u32,
    nh: u32,
    kind: Kernel,
    tmp: &mut [f32],
) -> Vec<u8> {
    let w = width as usize;
    let nwu = nw as usize;
    let nhu = nh as usize;
    let mut ws: Vec<f32> = Vec::with_capacity(24);
    for outy in 0..nhu {
        let left = weights(kind, height, nh, outy as u32, &mut ws);
        let dst = &mut tmp[outy * w * C..(outy + 1) * w * C];
        for (i, &wt) in ws.iter().enumerate() {
            let srow = &src[(left + i) * w * C..][..w * C];
            for (o, &s) in dst.iter_mut().zip(srow) {
                *o += s as f32 * wt;
            }
        }
    }
    let mut out = vec![0u8; nwu * nhu * C];
    for outx in 0..nwu {
        let left = weights(kind, width, nw, outx as u32, &mut ws);
        for y in 0..nhu {
            let srow = &tmp[y * w * C..][..w * C];
            let drow = &mut out[(y * nwu + outx) * C..][..C];
            for (c, d) in drow.iter_mut().enumerate() {
                let mut t = 0.0f32;
                for (i, &wt) in ws.iter().enumerate() {
                    t += srow[(left + i) * C + c] * wt;
                }
                *d = round_u8(t);
            }
        }
    }
    out
}

#[inline]
fn round_u8(t: f32) -> u8 {
    t.clamp(0.0, 255.0).round() as u8
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn resize_avx2<const C: usize>(
    src: &[u8],
    width: u32,
    height: u32,
    nw: u32,
    nh: u32,
    kind: Kernel,
    tmp: &mut [f32],
) -> Vec<u8> {
    let w = width as usize;
    let nwu = nw as usize;
    let nhu = nh as usize;
    let mut ws: Vec<f32> = Vec::with_capacity(24);
    for outy in 0..nhu {
        let left = weights(kind, height, nh, outy as u32, &mut ws);
        unsafe {
            v_pass_avx2(
                src,
                w * C,
                left,
                &ws,
                &mut tmp[outy * w * C..(outy + 1) * w * C],
            );
        }
    }
    // Horizontal pass straight from the row-major intermediate: for one
    // output pixel its taps are contiguous in memory.
    let mut out = vec![0u8; nwu * nhu * C];
    for outx in 0..nwu {
        let left = weights(kind, width, nw, outx as u32, &mut ws);
        for y in 0..nhu {
            let srow = &tmp[y * w * C + left * C..];
            let d = &mut out[(y * nwu + outx) * C..][..C];
            let mut acc = [0f32; 4];
            for (i, &wt) in ws.iter().enumerate() {
                let p = &srow[i * C..i * C + C];
                for c in 0..C {
                    acc[c] += p[c] * wt;
                }
            }
            for c in 0..C {
                d[c] = round_u8(acc[c]);
            }
        }
    }
    out
}

// ImageBuffer can have trailing storage. Limit raw pointers to the visible
// samples and check the arithmetic before entering either vectorized pass.
fn samples<const C: usize>(width: u32, height: u32) -> usize {
    assert!(matches!(C, 3 | 4));
    (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(C))
        .expect("image dimensions exceed addressable memory")
}

fn resize<const C: usize>(
    src: &[u8],
    width: u32,
    height: u32,
    nw: u32,
    nh: u32,
    kind: Kernel,
) -> Vec<u8> {
    let src = &src[..samples::<C>(width, height)];
    let output_len = samples::<C>(nw, nh);
    if src.is_empty() || output_len == 0 {
        return vec![0; output_len];
    }
    let mut tmp = vec![0f32; samples::<C>(width, nh)];
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        // SAFETY: the AVX2 feature was detected above and all buffers are valid.
        return unsafe { resize_avx2::<C>(src, width, height, nw, nh, kind, &mut tmp) };
    }
    resize_scalar::<C>(src, width, height, nw, nh, kind, &mut tmp)
}

/// Downscaling thumbnail, replicating `imageops::thumbnail` for u8 samples.
pub fn thumbnail<const C: usize>(src: &[u8], width: u32, height: u32, nw: u32, nh: u32) -> Vec<u8> {
    assert!(
        nw <= width && nh <= height && nw > 0 && nh > 0 && width > 0 && height > 0,
        "{width}x{height} -> {nw}x{nh}"
    );
    // At exactly 2:1 every span is two pixels. Consecutive row pairs avoid
    // building span tables and branching on four sample shapes per output.
    if width - nw == nw && height - nh == nh {
        let row = width as usize * C;
        let mut out = vec![0; row / 2 * nh as usize];
        for (pair, line) in src[..row * height as usize]
            .chunks_exact(row * 2)
            .zip(out.chunks_exact_mut(row / 2))
        {
            let (top, bottom) = pair.split_at(row);
            for (([a, b], [c, d]), dst) in top
                .as_chunks::<C>()
                .0
                .as_chunks::<2>()
                .0
                .iter()
                .zip(bottom.as_chunks::<C>().0.as_chunks::<2>().0)
                .zip(line.as_chunks_mut::<C>().0)
            {
                for i in 0..C {
                    let sum = a[i] as u16 + b[i] as u16 + c[i] as u16 + d[i] as u16;
                    dst[i] = ((sum + 2) >> 2) as u8;
                }
            }
        }
        return out;
    }
    let w = width as usize;
    let x_ratio = width as f32 / nw as f32;
    let y_ratio = height as f32 / nh as f32;
    // Column and row spans of every output pixel, as the reference computes
    // them: one ceil-based block per output pixel, never empty for a shrink.
    let xs: Vec<(usize, usize)> = (0..nw)
        .map(|outx| {
            let leftf = outx as f32 * x_ratio;
            let left = clamp_i(leftf.ceil() as i64, 0, width as i64 - 1) as usize;
            let right =
                clamp_i((leftf + x_ratio).ceil() as i64, left as i64, width as i64) as usize;
            (left, right)
        })
        .collect();
    let ys: Vec<(usize, usize)> = (0..nh)
        .map(|outy| {
            let bottomf = outy as f32 * y_ratio;
            let bottom = clamp_i(bottomf.ceil() as i64, 0, height as i64 - 1) as usize;
            let top = clamp_i(
                (bottomf + y_ratio).ceil() as i64,
                bottom as i64,
                height as i64,
            ) as usize;
            (bottom, top)
        })
        .collect();
    let mut out = vec![0u8; nw as usize * nh as usize * C];
    for (outy, &(bottom, top)) in ys.iter().enumerate() {
        let bh = top - bottom;
        let out_row = &mut out[outy * nw as usize * C..][..nw as usize * C];
        for (outx, &(left, right)) in xs.iter().enumerate() {
            let bw = right - left;
            let dst = &mut out_row[outx * C..][..C];
            let mut sum = [0u32; 4];
            match (bw, bh) {
                (1, 1) => {
                    dst.copy_from_slice(&src[(bottom * w + left) * C..][..C]);
                    continue;
                }
                (2, 1) => {
                    let row = &src[(bottom * w + left) * C..];
                    for c in 0..C {
                        sum[c] = row[c] as u32 + row[C + c] as u32;
                    }
                }
                (1, 2) => {
                    let a = &src[(bottom * w + left) * C..];
                    let b = &src[((bottom + 1) * w + left) * C..];
                    for c in 0..C {
                        sum[c] = a[c] as u32 + b[c] as u32;
                    }
                }
                (2, 2) => {
                    let a = &src[(bottom * w + left) * C..];
                    let b = &src[((bottom + 1) * w + left) * C..];
                    for c in 0..C {
                        sum[c] = a[c] as u32 + a[C + c] as u32 + b[c] as u32 + b[C + c] as u32;
                    }
                }
                _ => {
                    for y in bottom..top {
                        let row = &src[(y * w + left) * C..];
                        for x in 0..bw {
                            let p = &row[x * C..x * C + C];
                            for c in 0..C {
                                sum[c] += p[c] as u32;
                            }
                        }
                    }
                }
            }
            let n = (bw * bh) as u32;
            let round = n / 2;
            if n == 1 || n == 2 || n == 4 {
                let shift = n.trailing_zeros();
                for c in 0..C {
                    dst[c] = ((sum[c] + round) >> shift).min(255) as u8;
                }
            } else {
                for c in 0..C {
                    dst[c] = ((sum[c] + round) / n).min(255) as u8;
                }
            }
        }
    }
    out
}

/// The `(width, height)` `DynamicImage::thumbnail` fits `width` x `height` into.
fn fit(width: u32, height: u32, nwidth: u32, nheight: u32) -> (u32, u32) {
    let wratio = f64::from(nwidth) / f64::from(width);
    let hratio = f64::from(nheight) / f64::from(height);
    let ratio = wratio.min(hratio);
    let nw = ((f64::from(width) * ratio).round() as u64).max(1);
    let nh = ((f64::from(height) * ratio).round() as u64).max(1);
    if nw > u64::from(u32::MAX) {
        let ratio = f64::from(u32::MAX) / f64::from(width);
        (
            u32::MAX,
            ((f64::from(height) * ratio).round() as u32).max(1),
        )
    } else if nh > u64::from(u32::MAX) {
        let ratio = f64::from(u32::MAX) / f64::from(height);
        (((f64::from(width) * ratio).round() as u32).max(1), u32::MAX)
    } else {
        (nw as u32, nh as u32)
    }
}

/// `image.thumbnail(nwidth, nheight)` with the same pixels.
pub fn thumbnail_image(
    image: &image::DynamicImage,
    nwidth: u32,
    nheight: u32,
) -> image::DynamicImage {
    let (nw, nh) = fit(image.width(), image.height(), nwidth, nheight);
    if nw > image.width() || nh > image.height() {
        return image.thumbnail(nwidth, nheight);
    }
    match image {
        image::DynamicImage::ImageRgb8(p) => image::DynamicImage::ImageRgb8(
            image::RgbImage::from_raw(
                nw,
                nh,
                thumbnail::<3>(p.as_raw(), p.width(), p.height(), nw, nh),
            )
            .expect("same pixel count"),
        ),
        image::DynamicImage::ImageRgba8(p) => image::DynamicImage::ImageRgba8(
            image::RgbaImage::from_raw(
                nw,
                nh,
                thumbnail::<4>(p.as_raw(), p.width(), p.height(), nw, nh),
            )
            .expect("same pixel count"),
        ),
        _ => image.thumbnail(nwidth, nheight),
    }
}

/// `image.resize_exact(nwidth, nheight, filter)` with the same pixels.
pub fn resize_image(
    image: &image::DynamicImage,
    nwidth: u32,
    nheight: u32,
    kind: Kernel,
) -> image::DynamicImage {
    if (nwidth, nheight) == (image.width(), image.height()) {
        return image.clone();
    }
    match image {
        image::DynamicImage::ImageRgb8(p) => image::DynamicImage::ImageRgb8(
            image::RgbImage::from_raw(
                nwidth,
                nheight,
                resize::<3>(p.as_raw(), p.width(), p.height(), nwidth, nheight, kind),
            )
            .expect("same pixel count"),
        ),
        image::DynamicImage::ImageRgba8(p) => image::DynamicImage::ImageRgba8(
            image::RgbaImage::from_raw(
                nwidth,
                nheight,
                resize::<4>(p.as_raw(), p.width(), p.height(), nwidth, nheight, kind),
            )
            .expect("same pixel count"),
        ),
        _ => image.resize_exact(
            nwidth,
            nheight,
            match kind {
                Kernel::Lanczos3 => image::imageops::FilterType::Lanczos3,
                Kernel::Triangle => image::imageops::FilterType::Triangle,
            },
        ),
    }
}

/// The 1D Gaussian kernel the reference builds, quantised to Q0.15 and
/// trimmed of symmetric zero taps.
fn gaussian_kernel(sigma: f32) -> Vec<u32> {
    let sigma = if sigma == 0.0 { 0.8 } else { sigma };
    let possible_size = (((((sigma - 0.8) / 0.3) + 1.) * 2.) + 1.).max(3.) as u32;
    let width = if possible_size.is_multiple_of(2) {
        possible_size + 1
    } else {
        possible_size
    } as usize;
    let mut sum = 0f32;
    let mut kernel = vec![0f32; width];
    let scale = 1f32 / (f32::sqrt(2f32 * std::f32::consts::PI) * sigma);
    let mean = (width / 2) as f32;
    for (x, w) in kernel.iter_mut().enumerate() {
        let new_weight = f32::exp(-0.5f32 * f32::powf((x as f32 - mean) / sigma, 2.0)) * scale;
        *w = new_weight;
        sum += new_weight;
    }
    if sum != 0f32 {
        let inv = 1f32 / sum;
        for w in kernel.iter_mut() {
            *w *= inv;
        }
    }
    let mut k: Vec<u32> = kernel
        .iter()
        .map(|&x| ((x * 32768.0).clamp(0.0, 32767.0)) as u32)
        .collect();
    while k.len() > 2 && k[0] == 0 && k[k.len() - 1] == 0 {
        k.remove(0);
        k.remove(k.len() - 1);
    }
    k
}

#[inline]
fn store_u8(acc: u32) -> u8 {
    ((acc + 16384) >> 15).min(255) as u8
}

fn blur_scalar<const C: usize>(src: &[u8], w: usize, h: usize, k: &[u32]) -> Vec<u8> {
    let mid = k.len() / 2;
    let row_len = w * C;
    // horizontal
    let mut tmp = vec![0u8; h * row_len];
    for y in 0..h {
        let srow = &src[y * row_len..(y + 1) * row_len];
        let drow = &mut tmp[y * row_len..(y + 1) * row_len];
        for x in 0..w {
            for c in 0..C {
                let center = srow[x * C + c] as u32 * k[mid];
                let mut acc = center;
                for (i, &ki) in k.iter().enumerate().take(mid) {
                    let xf = (x as isize - (mid - i) as isize).max(0) as usize;
                    let xb = (x + mid - i).min(w - 1);
                    acc += (srow[xf * C + c] as u32 + srow[xb * C + c] as u32) * ki;
                }
                drow[x * C + c] = store_u8(acc);
            }
        }
    }
    // vertical
    let mut out = vec![0u8; h * row_len];
    for y in 0..h {
        let drow = &mut out[y * row_len..(y + 1) * row_len];
        for x in 0..row_len {
            let mut acc = tmp[y * row_len + x] as u32 * k[mid];
            for (i, &ki) in k.iter().enumerate().take(mid) {
                let yf = (y as isize - (mid - i) as isize).max(0) as usize;
                let yb = (y + mid - i).min(h - 1);
                acc += (tmp[yf * row_len + x] as u32 + tmp[yb * row_len + x] as u32) * ki;
            }
            drow[x] = store_u8(acc);
        }
    }
    out
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn blur_avx2<const C: usize>(src: &[u8], w: usize, h: usize, k: &[u32]) -> Vec<u8> {
    use std::arch::x86_64::*;
    let mid = k.len() / 2;
    let row_len = w * C;
    let mut tmp = vec![0u8; h * row_len];
    unsafe {
        let round = _mm256_set1_epi32(16384);
        let cap = _mm256_set1_epi32(255);
        let kmid = _mm256_set1_epi32(k[mid] as i32);
        for y in 0..h {
            let srow = src.as_ptr().add(y * row_len);
            let drow = tmp.as_mut_ptr().add(y * row_len);
            // left/right edge pixels scalar, interior vectorised over channel stream
            let edge = mid * C;
            for x in 0..w.min(mid) {
                for c in 0..C {
                    let mut acc = *srow.add(x * C + c) as u32 * k[mid];
                    for (i, &ki) in k.iter().enumerate().take(mid) {
                        let xf = (x as isize - (mid - i) as isize).max(0) as usize;
                        let xb = (x + mid - i).min(w - 1);
                        acc += (*srow.add(xf * C + c) as u32 + *srow.add(xb * C + c) as u32) * ki;
                    }
                    *drow.add(x * C + c) = store_u8(acc);
                }
            }
            let mut o = edge;
            let end = (w.saturating_sub(mid)) * C;
            while o + 8 <= end {
                let c0 = _mm_loadl_epi64(srow.add(o) as *const __m128i);
                let mut acc = _mm256_mullo_epi32(_mm256_cvtepu8_epi32(c0), kmid);
                for (i, &ki) in k.iter().enumerate().take(mid) {
                    let off = (mid - i) * C;
                    let fw = _mm_loadl_epi64(srow.add(o - off) as *const __m128i);
                    let bw = _mm_loadl_epi64(srow.add(o + off) as *const __m128i);
                    let sum = _mm256_add_epi32(_mm256_cvtepu8_epi32(fw), _mm256_cvtepu8_epi32(bw));
                    let kv = _mm256_set1_epi32(ki as i32);
                    acc = _mm256_add_epi32(acc, _mm256_mullo_epi32(sum, kv));
                }
                let v = _mm256_srli_epi32(_mm256_add_epi32(acc, round), 15);
                let v = _mm256_min_epi32(v, cap);
                // narrow 8 x u32 -> 8 x u8
                let lo = _mm256_castsi256_si128(v);
                let hi = _mm256_extracti128_si256(v, 1);
                let p16 = _mm_packus_epi32(lo, hi);
                let p8 = _mm_packus_epi16(p16, p16);
                _mm_storel_epi64(drow.add(o) as *mut __m128i, p8);
                o += 8;
            }
            while o < end {
                let x = o / C;
                let c = o % C;
                let mut acc = *srow.add(x * C + c) as u32 * k[mid];
                for (i, &ki) in k.iter().enumerate().take(mid) {
                    let xf = x - (mid - i);
                    let xb = x + mid - i;
                    acc += (*srow.add(xf * C + c) as u32 + *srow.add(xb * C + c) as u32) * ki;
                }
                *drow.add(o) = store_u8(acc);
                o += 1;
            }
            // A narrow image can lie entirely inside the left edge.
            for x in w.saturating_sub(mid).max(mid)..w {
                for c in 0..C {
                    let mut acc = *srow.add(x * C + c) as u32 * k[mid];
                    for (i, &ki) in k.iter().enumerate().take(mid) {
                        let xf = (x as isize - (mid - i) as isize).max(0) as usize;
                        let xb = (x + mid - i).min(w - 1);
                        acc += (*srow.add(xf * C + c) as u32 + *srow.add(xb * C + c) as u32) * ki;
                    }
                    *drow.add(x * C + c) = store_u8(acc);
                }
            }
        }
        // vertical over rows
        let mut out = vec![0u8; h * row_len];
        let mut acc = vec![0u32; row_len];
        for y in 0..h {
            let center = tmp.as_ptr().add(y * row_len);
            let aptr = acc.as_mut_ptr();
            let mut o = 0usize;
            while o + 8 <= row_len {
                let c0 = _mm_loadl_epi64(center.add(o) as *const __m128i);
                _mm256_storeu_si256(
                    aptr.add(o) as *mut __m256i,
                    _mm256_mullo_epi32(_mm256_cvtepu8_epi32(c0), kmid),
                );
                o += 8;
            }
            while o < row_len {
                *acc.get_unchecked_mut(o) = *tmp.get_unchecked(y * row_len + o) as u32 * k[mid];
                o += 1;
            }
            for (i, &ki) in k.iter().enumerate().take(mid) {
                let yf = (y as isize - (mid - i) as isize).max(0) as usize;
                let yb = (y + mid - i).min(h - 1);
                let fw = tmp.as_ptr().add(yf * row_len);
                let bw = tmp.as_ptr().add(yb * row_len);
                let kv = _mm256_set1_epi32(ki as i32);
                let mut o = 0usize;
                while o + 8 <= row_len {
                    let a = _mm_loadl_epi64(fw.add(o) as *const __m128i);
                    let b = _mm_loadl_epi64(bw.add(o) as *const __m128i);
                    let sum = _mm256_add_epi32(_mm256_cvtepu8_epi32(a), _mm256_cvtepu8_epi32(b));
                    let cur = _mm256_loadu_si256(aptr.add(o) as *const __m256i);
                    _mm256_storeu_si256(
                        aptr.add(o) as *mut __m256i,
                        _mm256_add_epi32(cur, _mm256_mullo_epi32(sum, kv)),
                    );
                    o += 8;
                }
                while o < row_len {
                    *acc.get_unchecked_mut(o) += (*tmp.get_unchecked(yf * row_len + o) as u32
                        + *tmp.get_unchecked(yb * row_len + o) as u32)
                        * ki;
                    o += 1;
                }
            }
            let drow = out.as_mut_ptr().add(y * row_len);
            let mut o = 0usize;
            while o + 8 <= row_len {
                let v = _mm256_loadu_si256(aptr.add(o) as *const __m256i);
                let v = _mm256_srli_epi32(_mm256_add_epi32(v, round), 15);
                let v = _mm256_min_epi32(v, cap);
                let lo = _mm256_castsi256_si128(v);
                let hi = _mm256_extracti128_si256(v, 1);
                let p16 = _mm_packus_epi32(lo, hi);
                let p8 = _mm_packus_epi16(p16, p16);
                _mm_storel_epi64(drow.add(o) as *mut __m128i, p8);
                o += 8;
            }
            while o < row_len {
                *drow.add(o) = store_u8(*acc.get_unchecked(o));
                o += 1;
            }
        }
        out
    }
}

fn blur<const C: usize>(src: &[u8], w: u32, h: u32, sigma: f32) -> Vec<u8> {
    let src = &src[..samples::<C>(w, h)];
    if src.is_empty() {
        return Vec::new();
    }
    let k = gaussian_kernel(sigma);
    if k.is_empty() {
        return src.to_vec();
    }
    let (w, h) = (w as usize, h as usize);
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        // SAFETY: the CPU supports AVX2, src has w*h*C samples, and the
        // Gaussian kernel has odd length with a nonempty center tap.
        return unsafe { blur_avx2::<C>(src, w, h, &k) };
    }
    blur_scalar::<C>(src, w, h, &k)
}

/// `image.blur(sigma)` with the same pixels.
pub fn blur_image(image: &image::DynamicImage, sigma: f32) -> image::DynamicImage {
    match image {
        image::DynamicImage::ImageRgb8(p) => image::DynamicImage::ImageRgb8(
            image::RgbImage::from_raw(
                p.width(),
                p.height(),
                blur::<3>(p.as_raw(), p.width(), p.height(), sigma),
            )
            .expect("same pixel count"),
        ),
        image::DynamicImage::ImageRgba8(p) => image::DynamicImage::ImageRgba8(
            image::RgbaImage::from_raw(
                p.width(),
                p.height(),
                blur::<4>(p.as_raw(), p.width(), p.height(), sigma),
            )
            .expect("same pixel count"),
        ),
        _ => image.blur(sigma),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::imageops::FilterType;

    fn rgb(w: u32, h: u32) -> image::RgbImage {
        image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([(x * 7 + y * 3) as u8, (x ^ y) as u8, (y * 11 + x) as u8])
        })
    }

    fn rgba(w: u32, h: u32) -> image::RgbaImage {
        image::RgbaImage::from_fn(w, h, |x, y| {
            image::Rgba([
                (x * 5) as u8,
                (y * 9) as u8,
                (x + y) as u8,
                (x * 13 + y * 7) as u8,
            ])
        })
    }

    #[test]
    fn resize_matches_the_image_crate_pixel_for_pixel() {
        for (w, h) in [(97, 61), (160, 120), (31, 47)] {
            let src = rgb(w, h);
            for (kind, filter) in [
                (Kernel::Lanczos3, FilterType::Lanczos3),
                (Kernel::Triangle, FilterType::Triangle),
            ] {
                for (nw, nh) in [
                    (1, 1),
                    (16, 16),
                    (48, 31),
                    (64, 64),
                    (w * 2, h),
                    (w, h),
                    (13, 91),
                ] {
                    let want = image::imageops::resize(&src, nw, nh, filter);
                    let got = resize::<3>(src.as_raw(), w, h, nw, nh, kind);
                    assert_eq!(
                        &got[..],
                        &want.as_raw()[..],
                        "rgb {w}x{h} -> {nw}x{nh} {kind:?}"
                    );
                }
            }
        }
        let src = rgba(89, 73);
        for kind in [Kernel::Lanczos3, Kernel::Triangle] {
            for (nw, nh) in [(16, 16), (45, 36), (128, 96)] {
                let want = image::imageops::resize(
                    &src,
                    nw,
                    nh,
                    match kind {
                        Kernel::Lanczos3 => FilterType::Lanczos3,
                        Kernel::Triangle => FilterType::Triangle,
                    },
                );
                let got = resize::<4>(src.as_raw(), 89, 73, nw, nh, kind);
                assert_eq!(&got[..], &want.as_raw()[..], "rgba -> {nw}x{nh} {kind:?}");
            }
        }
    }

    #[test]
    fn thumbnail_matches_the_image_crate_pixel_for_pixel() {
        for (w, h) in [(2, 2), (64, 64), (154, 98), (640, 640)] {
            let a = rgb(w, h);
            let b = rgba(w, h);
            assert_eq!(
                thumbnail::<3>(a.as_raw(), w, h, w / 2, h / 2),
                image::imageops::thumbnail(&a, w / 2, h / 2).into_raw()
            );
            assert_eq!(
                thumbnail::<4>(b.as_raw(), w, h, w / 2, h / 2),
                image::imageops::thumbnail(&b, w / 2, h / 2).into_raw()
            );
        }
        for (w, h) in [(97, 61), (160, 120), (240, 240), (333, 217)] {
            let src = rgb(w, h);
            for (nw, nh) in [(1, 1), (7, 5), (48, 48), (96, 31), (w, h), (w / 2, h / 3)] {
                let want = image::imageops::thumbnail(&src, nw, nh);
                let got = thumbnail::<3>(src.as_raw(), w, h, nw, nh);
                assert_eq!(&got[..], &want.as_raw()[..], "rgb {w}x{h} -> {nw}x{nh}");
            }
        }
        let src = rgba(120, 80);
        for (nw, nh) in [(16, 13), (60, 60), (120, 80)] {
            let want = image::imageops::thumbnail(&src, nw, nh);
            let got = thumbnail::<4>(src.as_raw(), 120, 80, nw, nh);
            assert_eq!(&got[..], &want.as_raw()[..], "rgba -> {nw}x{nh}");
        }
    }

    #[test]
    fn wrappers_keep_the_colour_type_and_up_scaling_matches() {
        let src = image::DynamicImage::ImageRgb8(rgb(80, 40));
        let thumb = thumbnail_image(&src, 640, 640);
        assert!(matches!(thumb, image::DynamicImage::ImageRgb8(_)));
        assert_eq!(
            thumb.to_rgb8().as_raw(),
            src.thumbnail(640, 640).to_rgb8().as_raw()
        );
        let broad = image::DynamicImage::ImageRgba8(rgba(60, 90));
        let shrunk = thumbnail_image(&broad, 30, 30);
        assert!(matches!(shrunk, image::DynamicImage::ImageRgba8(_)));
        assert_eq!(
            shrunk.to_rgba8().as_raw(),
            broad.thumbnail(30, 30).to_rgba8().as_raw()
        );
        let wide = resize_image(&src, 160, 80, Kernel::Lanczos3);
        assert_eq!(
            wide.to_rgb8().as_raw(),
            src.resize_exact(160, 80, FilterType::Lanczos3)
                .to_rgb8()
                .as_raw()
        );
        let same = resize_image(&src, 80, 40, Kernel::Triangle);
        assert_eq!(same.to_rgb8().as_raw(), src.to_rgb8().as_raw());
        // Other colour types keep the reference path.
        let gray =
            image::DynamicImage::ImageLuma8(image::GrayImage::from_pixel(40, 40, image::Luma([9])));
        assert_eq!(
            thumbnail_image(&gray, 20, 20).to_luma8().as_raw(),
            gray.thumbnail(20, 20).to_luma8().as_raw()
        );
        assert_eq!(
            resize_image(&gray, 20, 20, Kernel::Triangle)
                .to_luma8()
                .as_raw(),
            gray.resize_exact(20, 20, FilterType::Triangle)
                .to_luma8()
                .as_raw()
        );
    }

    #[test]
    fn empty_and_narrow_covers_match_the_reference() {
        for (w, h) in [
            (0, 0),
            (0, 5),
            (7, 0),
            (1, 1),
            (1, 17),
            (19, 1),
            (7, 3),
            (33, 5),
        ] {
            let img = image::DynamicImage::ImageRgb8(rgb(w, h));
            for (nw, nh) in [(9, 4), (2, 3), (0, 3), (3, 0)] {
                let want = img.resize_exact(nw, nh, image::imageops::FilterType::Lanczos3);
                let got = resize_image(&img, nw, nh, Kernel::Lanczos3);
                assert_eq!(got, want, "{w}x{h} to {nw}x{nh}");
            }
            if w > 0 && h > 0 {
                for sigma in [0.8, 1.5, 9.0] {
                    let want = img.blur(sigma);
                    assert_eq!(blur_image(&img, sigma), want, "{w}x{h}, sigma {sigma}");
                    assert_eq!(
                        blur_scalar::<3>(
                            img.as_bytes(),
                            w as usize,
                            h as usize,
                            &gaussian_kernel(sigma)
                        ),
                        want.as_bytes()
                    );
                }
            } else {
                assert_eq!(blur_image(&img, 1.5), img);
            }
        }
    }

    #[test]
    fn short_buffers_are_rejected_before_sampling() {
        assert!(std::panic::catch_unwind(|| blur::<3>(&[1; 14], 5, 1, 1.5)).is_err());
        assert!(
            std::panic::catch_unwind(|| resize::<4>(&[1; 31], 4, 2, 2, 1, Kernel::Triangle))
                .is_err()
        );
        assert!(std::panic::catch_unwind(|| samples::<4>(u32::MAX, u32::MAX)).is_err());
    }

    #[test]
    fn blur_matches_the_image_crate_pixel_for_pixel() {
        let rgb = image::RgbImage::from_fn(97, 61, |x, y| {
            image::Rgb([(x * 7 + y * 3) as u8, (x ^ y) as u8, (y * 11 + x) as u8])
        });
        let rgba = image::RgbaImage::from_fn(64, 50, |x, y| {
            image::Rgba([
                (x * 5) as u8,
                (y * 9) as u8,
                (x + y) as u8,
                (x * 13 + y * 7) as u8,
            ])
        });
        for sigma in [0.8f32, 1.0, 1.5, 2.2, 4.8, 9.0] {
            for (img, tag) in [
                (image::DynamicImage::ImageRgb8(rgb.clone()), "rgb"),
                (image::DynamicImage::ImageRgba8(rgba.clone()), "rgba"),
            ] {
                let want = img.blur(sigma);
                let got = blur_image(&img, sigma);
                assert_eq!(got.as_bytes(), want.as_bytes(), "{tag} sigma {sigma}");
            }
        }
        let gray = image::DynamicImage::ImageLuma8(image::GrayImage::from_fn(40, 30, |x, y| {
            image::Luma([(x * 3 + y) as u8])
        }));
        assert_eq!(
            blur_image(&gray, 1.5).as_bytes(),
            gray.blur(1.5).as_bytes(),
            "luma keeps the reference path"
        );
    }
}
