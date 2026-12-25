//! Pictures as the webcam sends them: NV12, one byte of light per pixel, then colour at half the size.

/// A quiet dark picture with a ring, for when there is nothing to show.
pub fn card(w: usize, h: usize) -> Vec<u8> {
    let mut v = vec![128u8; w * h * 3 / 2];
    let (cx, cy, r) = (w as f32 / 2.0, h as f32 / 2.0, w.min(h) as f32 * 0.085);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let d = (dx * dx + dy * dy).sqrt();
            // the lens: a ring, and a glint inside it
            let ring = (r * 0.11 - (d - r).abs() + 0.5).clamp(0.0, 1.0);
            let (gx, gy) = (dx + r * 0.30, dy + r * 0.30);
            let dot = (r * 0.19 - (gx * gx + gy * gy).sqrt() + 0.5).clamp(0.0, 1.0);
            let glow = (1.0 - d / (r * 6.0)).clamp(0.0, 1.0);
            v[y * w + x] = (18.0 + 10.0 * glow * glow + 120.0 * ring.max(dot)) as u8;
        }
    }
    v
}
/// The whole of `from` inside `to`, black around it.
pub fn fit(from: &[u8], fw: usize, fh: usize, to: &mut [u8], w: usize, h: usize) {
    let k = (w as f64 / fw as f64).min(h as f64 / fh as f64);
    let (iw, ih) = (((fw as f64 * k).round() as usize & !1).max(2), ((fh as f64 * k).round() as usize & !1).max(2));
    let (ox, oy) = ((w - iw) / 2 & !1, (h - ih) / 2 & !1);
    let (ty, tc) = to.split_at_mut(w * h);
    ty.fill(16);
    tc.fill(128);
    let (sy, sc) = from.split_at(fw * fh);
    plane(sy, (fw, fh), &mut ty[oy * w + ox..], w, (iw, ih), 1);
    plane(sc, (fw / 2, fh / 2), &mut tc[oy / 2 * w + ox..], w, (iw / 2, ih / 2), 2);
}
/// Bilinear, `n` bytes per point.
fn plane(from: &[u8], (fw, fh): (usize, usize), to: &mut [u8], pitch: usize, (w, h): (usize, usize), n: usize) {
    let map = |i: usize, w: usize, fw: usize| {
        let x = (((i as f64 + 0.5) * fw as f64 / w as f64 - 0.5).max(0.0) * 256.0) as usize;
        let a = (x >> 8).min(fw - 1);
        (a, (a + 1).min(fw - 1), x & 255)
    };
    let xs: Vec<_> = (0..w).map(|x| map(x, w, fw)).collect();
    for y in 0..h {
        let (a, b, k) = map(y, h, fh);
        let (ra, rb) = (&from[a * fw * n..][..fw * n], &from[b * fw * n..][..fw * n]);
        let out = &mut to[y * pitch..][..w * n];
        for (o, &(l, r, j)) in out.chunks_exact_mut(n).zip(&xs) {
            for c in 0..n {
                let p = |row: &[u8]| row[l * n + c] as usize * (256 - j) + row[r * n + c] as usize * j;
                o[c] = ((p(ra) * (256 - k) + p(rb) * k) >> 16) as u8;
            }
        }
    }
}
/// Into the buffer Windows gave, in the format it wants.
/// # Safety
/// `at` must hold `h` lines (and half as many again for NV12) of `pitch` bytes.
pub unsafe fn write(from: &[u8], w: usize, h: usize, nv12: bool, at: *mut u8, pitch: isize) {
    unsafe {
        if nv12 {
            for y in 0..h + h / 2 {
                std::ptr::copy_nonoverlapping(from.as_ptr().add(y * w), at.offset(y as isize * pitch), w);
            }
            return;
        }
        let (ys, cs) = from.split_at(w * h);
        for y in 0..h {
            let out = std::slice::from_raw_parts_mut(at.offset(y as isize * pitch), w * 2);
            let (l, c) = (&ys[y * w..][..w], &cs[y / 2 * w..][..w]);
            for ((o, l), c) in out.chunks_exact_mut(4).zip(l.chunks_exact(2)).zip(c.chunks_exact(2)) {
                o.copy_from_slice(&[l[0], c[0], l[1], c[1]]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upright_in_wide() {
        let (fw, fh) = (90, 160);
        let mut from = vec![200u8; fw * fh * 3 / 2];
        from[fw * fh..].fill(90);
        let mut to = vec![0; 320 * 180 * 3 / 2];
        fit(&from, fw, fh, &mut to, 320, 180);
        let row = &to[90 * 320..][..320];
        assert_eq!((row[0], row[160], row[319]), (16, 200, 16));
        assert_eq!((to[320 * 180 + 45 * 320], to[320 * 180 + 45 * 320 + 160]), (128, 90));
    }
}
