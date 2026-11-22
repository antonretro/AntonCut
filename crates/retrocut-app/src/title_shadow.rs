//! A title's drop shadow in the viewer, drawn the way the export draws it:
//! the letters (grown by the outline) as one shape, softened with a real
//! blur, in the shadow colour at the shadow's opacity. Built once as a
//! texture and reused while the title, its size and the softness stay the
//! same; animation and zoom only scale the picture.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, TextureHandle, TextureOptions, Vec2};
use retrocut_core::titles::TitleLook;

/// The letters of one title at its own size, laid out as `draw_title`
/// lays them out: each line's text as far as it is shown, its x offset from
/// the block's left and its y from the block's top (points).
pub(crate) struct ShadowLines<'a> {
    pub lines: Vec<(&'a std::sync::Arc<egui::Galley>, Vec2)>,
    pub block: Vec2,
}

#[derive(Clone, Default)]
struct Cache {
    built: HashMap<u64, (TextureHandle, Rect, u64, u64)>,
    uses: u64,
}

/// Draws the shadow under a title whose text block sits at `block_min` and
/// is `k` times the size the mask was built at. `letter` is the letter size
/// in points (with zoom, without the animation's scale), for the offset.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(p: &egui::Painter, look: &TitleLook, base: &ShadowLines, base_letter: f32, block_min: Pos2, k: f32, letter: f32, alpha: f32) {
    let ppp = p.ctx().pixels_per_point();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    "glyphs".hash(&mut h);
    for (g, at) in &base.lines {
        g.text().hash(&mut h);
        (at.x.to_bits(), at.y.to_bits()).hash(&mut h);
    }
    (look.font.as_str(), base_letter.to_bits(), look.outline_size.to_bits(), look.shadow_blur.to_bits(), ppp.to_bits()).hash(&mut h);
    let Some((tex, rect)) = cached_mask(p.ctx(), h.finish(), || build(p.ctx(), look, base, base_letter, ppp)) else { return };
    paint_mask(p, look, &tex, rect, block_min, k, letter, alpha);
}

/// Draws the drop shadow under a boxed title whose unscaled line boxes sit at
/// `rects` relative to `block_min`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_boxed(p: &egui::Painter, look: &TitleLook, rects: &[Rect], base_letter: f32, block_min: Pos2, k: f32, letter: f32, alpha: f32) {
    let radius = base_letter * look.outline_size.max(0.0) * 0.4;
    draw_rounded(p, look, rects, radius, base_letter, block_min, k, letter, alpha);
}

/// Draws the drop shadow under one or more rounded rectangles whose unscaled
/// geometry sits at `rects` relative to `block_min` with corner `radius`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_rounded(p: &egui::Painter, look: &TitleLook, rects: &[Rect], radius: f32, base_letter: f32, block_min: Pos2, k: f32, letter: f32, alpha: f32) {
    if rects.is_empty() {
        return;
    }
    let ppp = p.ctx().pixels_per_point();
    let blur_pts = blur_size(look, base_letter);
    let mut h = std::collections::hash_map::DefaultHasher::new();
    "rounded".hash(&mut h);
    for r in rects {
        (r.min.x.to_bits(), r.min.y.to_bits(), r.max.x.to_bits(), r.max.y.to_bits()).hash(&mut h);
    }
    (radius.to_bits(), blur_pts.to_bits(), ppp.to_bits()).hash(&mut h);
    let Some((tex, rect)) = cached_mask(p.ctx(), h.finish(), || build_boxed(rects, radius, blur_pts, ppp)) else { return };
    paint_mask(p, look, &tex, rect, block_min, k, letter, alpha);
}

#[allow(clippy::too_many_arguments)]
fn paint_mask(p: &egui::Painter, look: &TitleLook, tex: &TextureHandle, rect: Rect, block_min: Pos2, k: f32, letter: f32, alpha: f32) {
    let (sx, sy) = look.shadow_offset();
    let at = block_min + Vec2::new(sx, sy) * letter;
    let r = Rect::from_min_size(at + rect.min.to_vec2() * k, rect.size() * k);
    let [cr, cg, cb] = look.shadow_colour;
    let a = (alpha * look.shadow_dark).clamp(0.0, 1.0);
    let tint = Color32::from_rgba_unmultiplied(cr, cg, cb, (a * 255.0).round() as u8);
    p.image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), tint);
}

/// Fetches a cached shadow mask or builds and caches it under `key`.
fn cached_mask(ctx: &egui::Context, key: u64, make: impl FnOnce() -> Option<(ColorImage, Rect)>) -> Option<(TextureHandle, Rect)> {
    let id = egui::Id::new("title-shadow-masks");
    let frame = ctx.cumulative_pass_nr();
    let mut cache: Cache = ctx.data_mut(|d| d.get_temp(id)).unwrap_or_default();
    cache.uses += 1;
    let uses = cache.uses;
    let found = cache.built.get_mut(&key).map(|e| {
        e.2 = uses;
        e.3 = frame;
        (e.0.clone(), e.1)
    });
    let out = match found {
        Some(f) => Some(f),
        None => {
            if let Some((img, rect)) = make() {
                let tex = ctx.load_texture(format!("title-shadow-{key:x}"), img, TextureOptions::LINEAR);
                cache.built.insert(key, (tex.clone(), rect, uses, frame));
                // Keep enough for the Titles preset grid; never evict masks used this frame.
                while cache.built.len() > 128 {
                    let old = cache.built.iter().filter(|e| e.1 .3 != frame).min_by_key(|e| e.1 .2).map(|e| *e.0);
                    let Some(o) = old else { break };
                    cache.built.remove(&o);
                }
                Some((tex, rect))
            } else {
                None
            }
        }
    };
    ctx.data_mut(|d| d.insert_temp(id, cache));
    out
}

fn mask_image(m: &[f32], w: usize, h: usize) -> ColorImage {
    let pixels = m.iter().map(|a| {
        let a = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
        Color32::from_rgba_premultiplied(a, a, a, a)
    });
    ColorImage { size: [w, h], pixels: pixels.collect() }
}

/// The softness as a blur size in the same units as `letter`. Kept to the
/// range the panel offers: past it a blur loses the letters' shape.
pub(crate) fn blur_size(look: &TitleLook, letter: f32) -> f32 {
    look.shadow_blur.clamp(0.0, retrocut_core::titles::SHADOW_BLUR_MAX) * letter
}

fn build(ctx: &egui::Context, look: &TitleLook, base: &ShadowLines, letter: f32, ppp: f32) -> Option<(ColorImage, Rect)> {
    let pad = letter * look.outline_size.max(0.0) * ppp;
    // libass's \blur r is a Gaussian of sigma r / sqrt(ln 256).
    let sigma = blur_size(look, letter) * ppp / 256f32.ln().sqrt();
    let margin = (pad + 3.0 * sigma + 2.0).ceil() as usize;
    let w = (base.block.x * ppp).ceil() as usize + 2 * margin;
    let h = (base.block.y * ppp).ceil() as usize + 2 * margin;
    if w < 1 || h < 1 || w > 8192 || h > 8192 {
        return None;
    }
    let mut m = vec![0f32; w * h];
    // Copy each glyph's coverage from the font atlas (the same pixels the
    // text is drawn with).
    ctx.fonts(|f| {
        let atlas = f.texture_atlas();
        let atlas = atlas.lock();
        let img = atlas.image();
        let aw = img.width();
        for (g, at) in &base.lines {
            for row in &g.rows {
                for gl in &row.glyphs {
                    let uv = gl.uv_rect;
                    if uv.is_nothing() {
                        continue;
                    }
                    let lt = (*at + gl.pos.to_vec2() + uv.offset) * ppp;
                    let (ox, oy) = (lt.x.round() as i64 + margin as i64, lt.y.round() as i64 + margin as i64);
                    for ty in uv.min[1]..uv.max[1] {
                        let y = oy + (ty - uv.min[1]) as i64;
                        if y < 0 || y >= h as i64 {
                            continue;
                        }
                        for tx in uv.min[0]..uv.max[0] {
                            let x = ox + (tx - uv.min[0]) as i64;
                            if x < 0 || x >= w as i64 {
                                continue;
                            }
                            let c = img.pixels.get(ty as usize * aw + tx as usize).copied().unwrap_or(0.0);
                            let d = &mut m[y as usize * w + x as usize];
                            *d = d.max(c);
                        }
                    }
                }
            }
        }
    });
    if pad > 0.25 {
        grow(&mut m, w, h, pad);
    }
    if sigma > 0.3 {
        gaussian(&mut m, w, h, sigma);
    }
    let off = margin as f32 / ppp;
    Some((mask_image(&m, w, h), Rect::from_min_size(Pos2::new(-off, -off), Vec2::new(w as f32 / ppp, h as f32 / ppp))))
}

/// Builds a soft rounded-box shadow mask covering the union of `rects`.
fn build_boxed(rects: &[Rect], radius: f32, blur_pts: f32, ppp: f32) -> Option<(ColorImage, Rect)> {
    if rects.is_empty() {
        return None;
    }
    let mut bounds = rects[0];
    for r in &rects[1..] {
        bounds = bounds.union(*r);
    }
    let sigma = blur_pts * ppp / 256f32.ln().sqrt();
    let margin = (3.0 * sigma + 2.0).ceil() as usize;
    let w = (bounds.width() * ppp).ceil() as usize + 2 * margin;
    let h = (bounds.height() * ppp).ceil() as usize + 2 * margin;
    if w < 1 || h < 1 || w > 8192 || h > 8192 {
        return None;
    }
    let origin = bounds.min - Vec2::splat(margin as f32 / ppp);
    let mut m = vec![0f32; w * h];
    for r in rects {
        let cr = radius.clamp(0.0, r.width().min(r.height()) * 0.5);
        let c = r.center();
        let half = r.size() * 0.5;
        let inner_x = (half.x - cr).max(0.0);
        let inner_y = (half.y - cr).max(0.0);
        let x0 = ((r.min.x - origin.x) * ppp).floor().max(0.0) as usize;
        let x1 = (((r.max.x - origin.x) * ppp).ceil() as usize + 1).min(w);
        let y0 = ((r.min.y - origin.y) * ppp).floor().max(0.0) as usize;
        let y1 = (((r.max.y - origin.y) * ppp).ceil() as usize + 1).min(h);
        for py in y0..y1 {
            let y = origin.y + (py as f32 + 0.5) / ppp;
            let qy = (y - c.y).abs() - inner_y;
            for px in x0..x1 {
                let x = origin.x + (px as f32 + 0.5) / ppp;
                let qx = (x - c.x).abs() - inner_x;
                let dist = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - cr;
                let cov = (0.5 - dist * ppp).clamp(0.0, 1.0);
                let idx = py * w + px;
                m[idx] = m[idx].max(cov);
            }
        }
    }
    if sigma > 0.3 {
        gaussian(&mut m, w, h, sigma);
    }
    Some((mask_image(&m, w, h), Rect::from_min_size(origin, Vec2::new(w as f32 / ppp, h as f32 / ppp))))
}

/// Grows the shape by `r` pixels (as the outline does), using the distance
/// from every pixel to the nearest inside one.
fn grow(m: &mut [f32], w: usize, h: usize, r: f32) {
    const FAR: f32 = 1e12;
    let mut d: Vec<f32> = m.iter().map(|c| if *c >= 0.5 { 0.0 } else { FAR }).collect();
    let mut f = vec![0f32; w.max(h)];
    let mut out = vec![0f32; w.max(h)];
    for x in 0..w {
        for y in 0..h {
            f[y] = d[y * w + x];
        }
        edt_1d(&f[..h], &mut out[..h]);
        for y in 0..h {
            d[y * w + x] = out[y];
        }
    }
    for y in 0..h {
        f[..w].copy_from_slice(&d[y * w..y * w + w]);
        edt_1d(&f[..w], &mut out[..w]);
        d[y * w..y * w + w].copy_from_slice(&out[..w]);
    }
    for (c, d2) in m.iter_mut().zip(d) {
        let grown = (r + 0.5 - d2.sqrt()).clamp(0.0, 1.0);
        *c = c.max(grown);
    }
}

/// Squared distance transform along one line (Felzenszwalb and Huttenlocher).
fn edt_1d(f: &[f32], out: &mut [f32]) {
    let n = f.len();
    if n == 0 {
        return;
    }
    let f: Vec<f64> = f.iter().map(|x| *x as f64).collect();
    let mut v = vec![0usize; n];
    let mut z = vec![0f64; n + 1];
    let mut k = 0usize;
    z[0] = f64::NEG_INFINITY;
    z[1] = f64::INFINITY;
    for q in 1..n {
        let qf = q as f64;
        let mut s;
        loop {
            let p = v[k] as f64;
            s = ((f[q] + qf * qf) - (f[v[k]] + p * p)) / (2.0 * qf - 2.0 * p);
            if s <= z[k] && k > 0 {
                k -= 1;
            } else {
                break;
            }
        }
        if s <= z[k] {
            // Only possible at k == 0: the new parabola is lower everywhere.
            v[0] = q;
            z[1] = f64::INFINITY;
            continue;
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f64::INFINITY;
    }
    k = 0;
    for (q, o) in out.iter_mut().enumerate().take(n) {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let dq = q as f64 - v[k] as f64;
        *o = (dq * dq + f[v[k]]).min(f32::MAX as f64) as f32;
    }
}

/// A Gaussian blur, as three box blurs each way.
fn gaussian(m: &mut [f32], w: usize, h: usize, sigma: f32) {
    // Box sizes for three passes (Kovesi).
    let n = 3.0;
    let wl = ((12.0 * sigma * sigma / n + 1.0).sqrt()).floor();
    let wl = if wl as i64 % 2 == 0 { wl - 1.0 } else { wl };
    let wu = wl + 2.0;
    let mm = ((12.0 * sigma * sigma - n * wl * wl - 4.0 * n * wl - 3.0 * n) / (-4.0 * wl - 4.0)).round();
    let mut tmp = vec![0f32; m.len()];
    for i in 0..3 {
        let size = if (i as f32) < mm { wl } else { wu };
        let r = ((size - 1.0) / 2.0).max(0.0) as usize;
        if r == 0 {
            continue;
        }
        box_pass(m, &mut tmp, w, h, r, true);
        box_pass(&tmp, m, w, h, r, false);
    }
}

/// One box blur of radius `r` along rows (`across`) or columns, edges clear.
fn box_pass(src: &[f32], dst: &mut [f32], w: usize, h: usize, r: usize, across: bool) {
    let (len, lines) = if across { (w, h) } else { (h, w) };
    let at = |line: usize, i: usize| if across { line * w + i } else { i * w + line };
    let scale = 1.0 / (2 * r + 1) as f32;
    for line in 0..lines {
        let mut sum = 0f32;
        for i in 0..=r.min(len - 1) {
            sum += src[at(line, i)];
        }
        for i in 0..len {
            dst[at(line, i)] = sum * scale;
            let add = i + r + 1;
            if add < len {
                sum += src[at(line, add)];
            }
            if i >= r {
                sum -= src[at(line, i - r)];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growing_a_dot_makes_a_disc() {
        let (w, h) = (21, 21);
        let mut m = vec![0f32; w * h];
        m[10 * w + 10] = 1.0;
        grow(&mut m, w, h, 5.0);
        assert_eq!(m[10 * w + 14], 1.0);
        assert_eq!(m[10 * w + 15], 0.5, "the edge is smooth");
        assert_eq!(m[10 * w + 17], 0.0);
        assert!(m[(10 + 3) * w + 10 + 3] > 0.9, "diagonal within the radius");
        assert_eq!(m[(10 + 5) * w + 10 + 5], 0.0, "corner outside the disc, not a square");
    }

    #[test]
    fn blur_keeps_the_amount_and_spreads_it() {
        let (w, h) = (61, 61);
        let mut m = vec![0f32; w * h];
        m[30 * w + 30] = 1.0;
        gaussian(&mut m, w, h, 4.0);
        let total: f32 = m.iter().sum();
        assert!((total - 1.0).abs() < 1e-3, "{total}");
        assert!(m[30 * w + 30] < 0.05);
        assert!(m[30 * w + 34] > 0.0);
        // Round, not a box: as much falls straight across as on the diagonal at the same distance.
        let straight = m[30 * w + 30 + 6];
        let diag = m[(30 + 4) * w + 30 + 4];
        assert!((straight - diag).abs() < straight * 0.5, "{straight} {diag}");
    }

    #[test]
    fn boxed_shadow_builds_soft_mask_over_the_box() {
        let box_rect = Rect::from_min_size(Pos2::new(-6.0, -6.0), Vec2::new(60.0, 24.0));
        let (img, out_rect) = build_boxed(&[box_rect], 2.4, 4.0, 1.0).expect("shadow mask");
        assert!(out_rect.min.x < box_rect.min.x && out_rect.max.x > box_rect.max.x);
        let center = (img.size[1] / 2) * img.size[0] + (img.size[0] / 2);
        assert!(img.pixels[center].a() > 230, "opaque inside box");
        assert_eq!(img.pixels[0].a(), 0, "transparent outside blur margin");
    }
}
