//! Scopes over a picture (D124): its black level, median and white, how saturated its
//! brightest light is, and its light pools; the same numbers for a reference picture.

/// What a picture measures.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stats {
    /// Luminance (display, 0–255) at the 1st, 50th and 99th percentiles.
    pub p1: f32,
    pub median: f32,
    pub p99: f32,
    /// Saturation (0–1) of the brightest 2%.
    pub saturation: f32,
    /// Light pools: bright spots standing out from their surroundings.
    pub pools: usize,
    /// Luminance histogram, 64 bins over 0–255, normalised to the largest.
    pub histogram: Vec<f32>,
}

fn luma(p: &[u8]) -> f32 {
    0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])
}

/// Measures an RGBA8 picture of display values.
pub fn measure(width: u32, height: u32, pixels: &[u8]) -> Stats {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || pixels.len() < w * h * 4 {
        return Stats::default();
    }
    // Every other pixel is plenty for the numbers.
    let step = if w * h > 400_000 { 2 } else { 1 };
    let mut samples: Vec<(f32, usize)> = Vec::with_capacity(w * h / (step * step));
    for y in (0..h).step_by(step) {
        for x in (0..w).step_by(step) {
            let i = (y * w + x) * 4;
            samples.push((luma(&pixels[i..i + 3]), i));
        }
    }
    samples.sort_by(|a, b| a.0.total_cmp(&b.0));
    let n = samples.len();
    let at = |q: f32| samples[((n as f32 - 1.0) * q).round() as usize].0;
    let mut histogram = vec![0f32; 64];
    for (l, _) in &samples {
        histogram[((l / 256.0) * 64.0).clamp(0.0, 63.0) as usize] += 1.0;
    }
    let top = histogram.iter().copied().fold(1.0, f32::max);
    histogram.iter_mut().for_each(|v| *v /= top);
    let saturation = {
        let bright = &samples[n - (n / 50).max(1)..];
        bright
            .iter()
            .map(|(_, i)| {
                let p = &pixels[*i..i + 3];
                let (max, min) = (
                    p.iter().copied().max().unwrap_or(0),
                    p.iter().copied().min().unwrap_or(0),
                );
                if max == 0 {
                    0.0
                } else {
                    f32::from(max - min) / f32::from(max)
                }
            })
            .sum::<f32>()
            / bright.len().max(1) as f32
    };
    Stats {
        p1: at(0.01),
        median: at(0.5),
        p99: at(0.99),
        saturation,
        pools: pools(w, h, pixels),
        histogram,
    }
}

/// Bright spots: cells of a coarse grid much brighter than the cells around them.
fn pools(w: usize, h: usize, pixels: &[u8]) -> usize {
    const CELL: usize = 24;
    let (gw, gh) = (w / CELL, h / CELL);
    if gw < 3 || gh < 3 {
        return 0;
    }
    let mut grid = vec![0f32; gw * gh];
    for gy in 0..gh {
        for gx in 0..gw {
            let mut best = 0f32;
            for y in (gy * CELL..(gy + 1) * CELL).step_by(3) {
                for x in (gx * CELL..(gx + 1) * CELL).step_by(3) {
                    let i = (y * w + x) * 4;
                    best = best.max(luma(&pixels[i..i + 3]));
                }
            }
            grid[gy * gw + gx] = best;
        }
    }
    let mut count = 0;
    let at = |x: usize, y: usize| grid[y * gw + x];
    for gy in 1..gh - 1 {
        for gx in 1..gw - 1 {
            let v = at(gx, gy);
            let ring = [
                (gx - 1, gy - 1),
                (gx, gy - 1),
                (gx + 1, gy - 1),
                (gx - 1, gy),
                (gx + 1, gy),
                (gx - 1, gy + 1),
                (gx, gy + 1),
                (gx + 1, gy + 1),
            ];
            // A local maximum (the first of equals in reading order counts) standing
            // well above its four sides.
            let peak = ring.iter().enumerate().all(|(i, &(x, y))| {
                let n = at(x, y);
                if i < 4 { v > n } else { v >= n }
            });
            let around = (at(gx - 1, gy) + at(gx + 1, gy) + at(gx, gy - 1) + at(gx, gy + 1)) / 4.0;
            if peak && v > 90.0 && v > around * 1.6 {
                count += 1;
            }
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(f: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
        let mut out = Vec::new();
        for y in 0..120 {
            for x in 0..160 {
                let c = f(x, y);
                out.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        out
    }

    /// The numbers follow the picture: a gradient's percentiles, a grey's saturation, a
    /// lit spot counts as a pool.
    #[test]
    fn scopes_measure_what_the_picture_holds() {
        let ramp = picture(|x, _| {
            let v = (x * 255 / 159) as u8;
            [v, v, v]
        });
        let s = measure(160, 120, &ramp);
        assert!(s.p1 < 5.0 && s.p99 > 250.0);
        assert!((s.median - 128.0).abs() < 4.0);
        assert!(s.saturation < 0.01);
        let spot = picture(|x, y| {
            if (60..84).contains(&x) && (48..72).contains(&y) {
                [255, 200, 120]
            } else {
                [20, 20, 20]
            }
        });
        let s = measure(160, 120, &spot);
        assert_eq!(s.pools, 1);
        assert!(s.saturation > 0.4);
    }
}
