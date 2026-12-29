//! Error-diffusion dithering algorithms for grayscale quantization.

/// Dithering algorithm to apply before mapping brightness to characters.
///
/// Dithering reduces banding by distributing quantization error to
/// neighbouring pixels, producing smoother-looking results at the cost
/// of some CPU time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DitheringStrategy {
    /// No dithering — raw brightness-to-character mapping.
    #[default]
    None,
    /// Floyd–Steinberg error diffusion — fast, classic, good all-rounder.
    FloydSteinberg,
    /// Atkinson dithering — preserves more contrast, good for sharp edges.
    Atkinson,
    /// Riemersma dithering — follows a space-filling curve; can produce
    /// more natural grain patterns.
    Riemersma,
}

impl DitheringStrategy {
    /// Apply this dithering strategy to a flat grayscale buffer.
    ///
    /// * `grayscale` — slice of `f32` luminance values (0.0–255.0), mutated in place.
    /// * `width` / `height` — dimensions of the image.
    /// * `levels` — number of output levels (typically the character ramp length).
    ///
    /// This method is total and never panics: if `levels < 2`, either dimension
    /// is `0`, `width * height` overflows `usize`, or `grayscale.len()` is
    /// smaller than `width * height`, it returns without mutating the buffer.
    pub fn apply(&self, grayscale: &mut [f32], width: usize, height: usize, levels: usize) {
        if levels < 2 || width == 0 || height == 0 {
            return;
        }
        let Some(total_pixels) = width.checked_mul(height) else {
            return;
        };
        if grayscale.len() < total_pixels {
            return;
        }
        let pixels = &mut grayscale[..total_pixels];

        match self {
            DitheringStrategy::None => {}
            DitheringStrategy::FloydSteinberg => floyd_steinberg(pixels, width, height, levels),
            DitheringStrategy::Atkinson => atkinson(pixels, width, height, levels),
            DitheringStrategy::Riemersma => riemersma(pixels, width, height, levels),
        }
    }
}

fn floyd_steinberg(image: &mut [f32], width: usize, height: usize, levels: usize) {
    let scale = 255.0 / (levels - 1) as f32;

    for y in 0..height {
        for x in 0..width {
            let i = y * width + x;

            let old_pixel = image[i];
            let new_pixel = (old_pixel / scale).round() * scale;
            let error = old_pixel - new_pixel;

            image[i] = new_pixel;

            if x + 1 < width {
                image[y * width + (x + 1)] += error * 7.0 / 16.0;
            }
            if y + 1 < height {
                if x > 0 {
                    image[(y + 1) * width + (x - 1)] += error * 3.0 / 16.0;
                }
                image[(y + 1) * width + x] += error * 5.0 / 16.0;
                if x + 1 < width {
                    image[(y + 1) * width + (x + 1)] += error * 1.0 / 16.0;
                }
            }
        }
    }

    for pixel in image.iter_mut() {
        *pixel = pixel.clamp(0.0, 255.0);
    }
}

fn atkinson(image: &mut [f32], width: usize, height: usize, levels: usize) {
    let scale = 255.0 / (levels - 1) as f32;

    for y in 0..height {
        for x in 0..width {
            let i = y * width + x;

            let old_pixel = image[i];
            let new_pixel = (old_pixel / scale).round() * scale;
            let error = old_pixel - new_pixel;
            let error_fraction = error / 8.0;

            image[i] = new_pixel;

            if x + 1 < width {
                image[y * width + (x + 1)] += error_fraction;
            }
            if x + 2 < width {
                image[y * width + (x + 2)] += error_fraction;
            }
            if y + 1 < height {
                if x > 0 {
                    image[(y + 1) * width + (x - 1)] += error_fraction;
                }
                image[(y + 1) * width + x] += error_fraction;
                if x + 1 < width {
                    image[(y + 1) * width + (x + 1)] += error_fraction;
                }
            }
            if y + 2 < height {
                image[(y + 2) * width + x] += error_fraction;
            }
        }
    }

    for pixel in image.iter_mut() {
        *pixel = pixel.clamp(0.0, 255.0);
    }
}

fn riemersma(image: &mut [f32], width: usize, height: usize, levels: usize) {
    let scale = 255.0 / (levels - 1) as f32;
    let total_pixels = image.len();
    let mut visited = vec![false; total_pixels];
    let mut error = 0.0f32;

    let directions: [(isize, isize); 8] = [
        (0, 1),
        (1, 0),
        (0, -1),
        (-1, 0),
        (1, 1),
        (1, -1),
        (-1, -1),
        (-1, 1),
    ];

    let mut row: usize = 0;
    let mut col: usize = 0;
    visited[0] = true;

    for _ in 0..total_pixels {
        let idx = row * width + col;
        let old_pixel = image[idx] + error;
        let new_pixel = (old_pixel / scale).round() * scale;

        error = old_pixel - new_pixel;
        image[idx] = new_pixel;

        for &(dr, dc) in &directions {
            let Some(new_row) = row.checked_add_signed(dr) else {
                continue;
            };
            let Some(new_col) = col.checked_add_signed(dc) else {
                continue;
            };

            if new_row < height && new_col < width {
                let new_idx = new_row * width + new_col;
                if !visited[new_idx] {
                    row = new_row;
                    col = new_col;
                    visited[new_idx] = true;
                    break;
                }
            }
        }
    }

    for pixel in image.iter_mut() {
        *pixel = pixel.clamp(0.0, 255.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_floyd_steinberg_clamps_values() {
        let mut data = vec![0.0, 128.0, 255.0, 64.0];
        DitheringStrategy::FloydSteinberg.apply(&mut data, 2, 2, 2);
        assert!(data.iter().all(|&x| (0.0..=255.0).contains(&x)));
    }

    #[test]
    fn test_atkinson_clamps_values() {
        let mut data = vec![0.0, 128.0, 255.0, 64.0];
        DitheringStrategy::Atkinson.apply(&mut data, 2, 2, 2);
        assert!(data.iter().all(|&x| (0.0..=255.0).contains(&x)));
    }

    #[test]
    fn test_riemersma_clamps_values() {
        let mut data = vec![0.0, 128.0, 255.0, 64.0];
        DitheringStrategy::Riemersma.apply(&mut data, 2, 2, 2);
        assert!(data.iter().all(|&x| (0.0..=255.0).contains(&x)));
    }

    #[test]
    fn apply_handles_invalid_dimensions_and_levels_without_panicking() {
        for strategy in [
            DitheringStrategy::None,
            DitheringStrategy::FloydSteinberg,
            DitheringStrategy::Atkinson,
            DitheringStrategy::Riemersma,
        ] {
            let mut empty: Vec<f32> = Vec::new();
            strategy.apply(&mut empty, 0, 0, 16);
            strategy.apply(&mut empty, 4, 0, 16);

            let mut buf = vec![10.0, 20.0, 30.0];
            let original = buf.clone();
            // levels < 2 must be a safe no-op
            strategy.apply(&mut buf, 1, 3, 0);
            strategy.apply(&mut buf, 1, 3, 1);
            // mismatched slice length must be a safe no-op
            strategy.apply(&mut buf, 4, 4, 16);
            // overflowing dimensions must be a safe no-op
            strategy.apply(&mut buf, usize::MAX, 2, 16);
            assert_eq!(buf, original);
        }
    }
}
