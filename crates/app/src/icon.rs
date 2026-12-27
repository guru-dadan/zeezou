//! The icon of the app, drawn in code, so that no picture file has to be shipped.
//!
//! A navy rounded square with a yellow Z, like the colors of the design. In the tray a small dot in the
//! corner says whether the services run.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dot {
    /// No dot: nothing runs, or this is the icon of the window.
    None,
    /// Some of the services run.
    Some,
    /// All of the services run.
    All,
}

type Rgb = [f32; 3];

const NAVY: Rgb = [0x14 as f32, 0x1C as f32, 0x33 as f32];
const AMBER: Rgb = [0xFF as f32, 0xC6 as f32, 0x3D as f32];
const GREEN: Rgb = [0x2E as f32, 0xCC as f32, 0x71 as f32];
const ORANGE: Rgb = [0xF3 as f32, 0x9C as f32, 0x12 as f32];

/// How much of a pixel is inside a shape, from its distance to the edge in pixels (negative inside).
fn cover(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
}

fn distance_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (ab, ap) = ((b.0 - a.0, b.1 - a.1), (p.0 - a.0, p.1 - a.1));
    let t = ((ap.0 * ab.0 + ap.1 * ab.1) / (ab.0 * ab.0 + ab.1 * ab.1)).clamp(0.0, 1.0);
    ((p.0 - (a.0 + t * ab.0)).powi(2) + (p.1 - (a.1 + t * ab.1)).powi(2)).sqrt()
}

/// Puts a color over what is there, with the given cover. The pixel is straight (not premultiplied) RGBA.
fn over(pixel: &mut [f32; 4], color: Rgb, cover: f32) {
    if cover <= 0.0 {
        return;
    }
    let before = pixel[3];
    let alpha = cover + before * (1.0 - cover);
    for (channel, new) in pixel.iter_mut().zip(color) {
        *channel = (new * cover + *channel * before * (1.0 - cover)) / alpha;
    }
    pixel[3] = alpha;
}

/// RGBA pixels of a square icon.
pub fn render(size: u32, dot: Dot) -> Vec<u8> {
    let s = size as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            // The point in the middle of the pixel, with the icon as a square from 0 to 1.
            let (px, py) = ((x as f32 + 0.5) / s, (y as f32 + 0.5) / s);
            let mut pixel = [0.0, 0.0, 0.0, 0.0];

            // The rounded square.
            let (radius, half) = (0.22, 0.5);
            let (qx, qy) = ((px - 0.5).abs() - (half - radius), (py - 0.5).abs() - (half - radius));
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius;
            over(&mut pixel, NAVY, cover(outside * s));

            // The Z: a bar on top, a diagonal, and a bar at the bottom, with round ends.
            let (left, right, top, bottom, thick) = (0.22, 0.62, 0.24, 0.62, 0.06);
            let z = distance_to_segment((px, py), (left, top), (right, top))
                .min(distance_to_segment((px, py), (right, top), (left, bottom)))
                .min(distance_to_segment((px, py), (left, bottom), (right, bottom)))
                - thick;
            over(&mut pixel, AMBER, cover(z * s));

            // The dot, with a ring in the color of the square so that it stands out from the Z.
            if dot != Dot::None {
                let d = ((px - 0.75).powi(2) + (py - 0.75).powi(2)).sqrt();
                over(&mut pixel, NAVY, cover((d - 0.21) * s));
                over(&mut pixel, if dot == Dot::All { GREEN } else { ORANGE }, cover((d - 0.15) * s));
            }
            out.extend(pixel[..3].iter().map(|c| c.round().clamp(0.0, 255.0) as u8));
            out.push((pixel[3] * 255.0).round() as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(pixels: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    }

    #[test]
    fn the_icon_is_a_rounded_square_with_a_yellow_z() {
        let icon = render(64, Dot::None);
        assert_eq!(icon.len(), 64 * 64 * 4);
        // The corner is outside the rounded square, and so see-through.
        assert_eq!(at(&icon, 64, 0, 0)[3], 0);
        // The middle of the top bar of the Z is yellow, and the empty space beside it is navy.
        assert_eq!(at(&icon, 64, 28, 15), [0xFF, 0xC6, 0x3D, 255]);
        assert_eq!(at(&icon, 64, 8, 34), [0x14, 0x1C, 0x33, 255]);
        // Without a dot the corner of the icon where a dot would be shows the square.
        assert_eq!(at(&icon, 64, 48, 48), [0x14, 0x1C, 0x33, 255]);
    }

    #[test]
    fn the_dot_tells_how_many_services_run() {
        assert_eq!(at(&render(64, Dot::All), 64, 48, 48), [0x2E, 0xCC, 0x71, 255]);
        assert_eq!(at(&render(64, Dot::Some), 64, 48, 48), [0xF3, 0x9C, 0x12, 255]);
        // The rest of the icon does not change.
        assert_eq!(at(&render(64, Dot::All), 64, 28, 15), at(&render(64, Dot::None), 64, 28, 15));
    }
}
