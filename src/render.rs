//! Pure bar rendering: fill width, hue interpolation, and pixel painting.
//!
//! No Wayland knowledge lives here. The buffer is `wl_shm` `Argb8888`
//! in memory order B, G, R, A (little-endian `u32`).

/// Number of colored pixels for `percentage`% of `width`, left-aligned.
pub fn fill_width(width: u32, percentage: u8) -> u32 {
    (u64::from(width) * u64::from(percentage.clamp(0, 100)) / 100) as u32
}

/// Whether a new percentage requires a redraw compared with the last drawn one.
pub fn needs_redraw(last: Option<u8>, current: u8) -> bool {
    last != Some(current)
}

/// Converts HSV (hue in degrees, saturation and value in 0.0..=1.0)
/// to an `(r, g, b)` triple of bytes.
pub fn hsv_to_rgb(hue_degrees: f64, saturation: f64, value: f64) -> (u8, u8, u8) {
    let hue = hue_degrees.rem_euclid(360.0) / 60.0;
    let chroma = value * saturation;
    let x = chroma * (1.0 - (hue % 2.0 - 1.0).abs());
    let (r, g, b) = match hue as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = value - chroma;
    let to_byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    (to_byte(r + m), to_byte(g + m), to_byte(b + m))
}

/// Bar color for a percentage: hue sweeps linearly 0° (red) through
/// 60° (yellow) to 120° (green) at full saturation and brightness.
pub fn color_for(percentage: u8) -> (u8, u8, u8) {
    hsv_to_rgb(f64::from(percentage.clamp(0, 100)) * 1.2, 1.0, 1.0)
}

/// Paints the bar into `canvas`, a row-major buffer of `width` x
/// `height` pixels with the given row `stride` in bytes.
///
/// The first [`fill_width`] columns are the bar color; every other
/// pixel is fully transparent so the underlying client shows through.
///
/// # Panics
///
/// Never panics: a canvas shorter than
/// `(height - 1) * stride + width * 4`, or a `stride` smaller than
/// `width * 4`, is silently left unpainted.
pub fn draw(canvas: &mut [u8], width: u32, height: u32, stride: usize, percentage: u8) {
    let needed =
        (u64::from(height.saturating_sub(1)) * stride as u64).checked_add(u64::from(width) * 4);
    if stride < width as usize * 4 || needed.is_none_or(|needed| (canvas.len() as u64) < needed) {
        return;
    }
    let (r, g, b) = color_for(percentage);
    let filled = fill_width(width, percentage);
    for y in 0..height {
        let row = &mut canvas[y as usize * stride..y as usize * stride + width as usize * 4];
        for x in 0..width {
            let pixel = &mut row[x as usize * 4..x as usize * 4 + 4];
            if x < filled {
                pixel[0] = b;
                pixel[1] = g;
                pixel[2] = r;
                pixel[3] = 0xFF;
            } else {
                pixel[0] = 0;
                pixel[1] = 0;
                pixel[2] = 0;
                pixel[3] = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(canvas: &[u8], stride: usize, x: u32, y: u32) -> [u8; 4] {
        let offset = y as usize * stride + x as usize * 4;
        canvas[offset..offset + 4].try_into().expect("pixel slice")
    }

    fn painted(width: u32, height: u32, percentage: u8) -> Vec<u8> {
        let stride = width as usize * 4;
        let mut canvas = vec![0xEE; stride * height as usize];
        draw(&mut canvas, width, height, stride, percentage);
        canvas
    }

    #[test]
    fn fill_width_scales_with_percentage() {
        assert_eq!(fill_width(200, 0), 0);
        assert_eq!(fill_width(200, 33), 66);
        assert_eq!(fill_width(200, 50), 100);
        assert_eq!(fill_width(200, 100), 200);
    }

    #[test]
    fn color_endpoints_and_midpoint() {
        assert_eq!(color_for(0), (255, 0, 0));
        assert_eq!(color_for(50), (255, 255, 0));
        assert_eq!(color_for(100), (0, 255, 0));
    }

    #[test]
    fn zero_percent_paints_nothing() {
        let canvas = painted(10, 2, 0);
        assert_eq!(pixel(&canvas, 40, 0, 0), [0, 0, 0, 0]);
    }

    #[test]
    fn hundred_percent_paints_all_green() {
        let canvas = painted(10, 2, 100);
        // B, G, R, A order.
        assert_eq!(pixel(&canvas, 40, 9, 1), [0, 255, 0, 0xFF]);
    }

    #[test]
    fn half_percent_is_left_aligned_yellow_with_transparent_remainder() {
        let canvas = painted(10, 1, 50);
        assert_eq!(pixel(&canvas, 40, 4, 0), [0, 255, 255, 0xFF]);
        assert_eq!(pixel(&canvas, 40, 5, 0), [0, 0, 0, 0]);
    }

    #[test]
    fn redraw_only_on_change() {
        assert!(needs_redraw(None, 50));
        assert!(!needs_redraw(Some(50), 50));
        assert!(needs_redraw(Some(50), 49));
    }
}
