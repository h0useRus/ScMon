// The app icon: the user's emblem (assets/icon/emblem.png, unchanged) on a filled circle
// whose color shows the state. Included by build.rs (the exe icon) and by tray.rs, so it
// uses nothing but `image`.

/// RGBA pixels (`size`×`size`) of the emblem scaled to 88 % on an anti-aliased circle of `rgb`.
#[allow(dead_code)]
pub fn compose(emblem: &image::RgbaImage, size: u32, rgb: [u8; 3]) -> Vec<u8> {
    let inner = ((size as f32) * 0.88).round().max(1.0) as u32;
    let scaled =
        image::imageops::resize(emblem, inner, inner, image::imageops::FilterType::Lanczos3);
    let offset = (size - inner) / 2;
    let r = size as f32 / 2.0;
    let mut out = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            // Circle coverage from 4×4 samples per pixel.
            let mut hits = 0u32;
            for sy in 0..4 {
                for sx in 0..4 {
                    let px = x as f32 + (sx as f32 + 0.5) / 4.0 - r;
                    let py = y as f32 + (sy as f32 + 0.5) / 4.0 - r;
                    if px * px + py * py <= r * r {
                        hits += 1;
                    }
                }
            }
            let bg_a = hits as f32 / 16.0;
            let (mut cr, mut cg, mut cb, mut ca) = (
                rgb[0] as f32 / 255.0,
                rgb[1] as f32 / 255.0,
                rgb[2] as f32 / 255.0,
                bg_a,
            );
            if x >= offset && y >= offset && x - offset < inner && y - offset < inner {
                let p = scaled.get_pixel(x - offset, y - offset).0;
                let fa = p[3] as f32 / 255.0;
                // Emblem over the circle ("over" operator, straight alpha).
                let oa = fa + ca * (1.0 - fa);
                if oa > 0.0 {
                    cr = (p[0] as f32 / 255.0 * fa + cr * ca * (1.0 - fa)) / oa;
                    cg = (p[1] as f32 / 255.0 * fa + cg * ca * (1.0 - fa)) / oa;
                    cb = (p[2] as f32 / 255.0 * fa + cb * ca * (1.0 - fa)) / oa;
                }
                ca = oa;
            }
            let i = ((y * size + x) * 4) as usize;
            out[i] = (cr * 255.0).round() as u8;
            out[i + 1] = (cg * 255.0).round() as u8;
            out[i + 2] = (cb * 255.0).round() as u8;
            out[i + 3] = (ca * 255.0).round() as u8;
        }
    }
    out
}
