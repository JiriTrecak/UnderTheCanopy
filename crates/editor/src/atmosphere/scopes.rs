//! Scopes over a picture (D124): its black level, median and white, how saturated its
//! brightest light is, and its light pools; the same numbers for a reference picture, and
//! the fit that moves an atmosphere's light towards a reference's.

use glam::Vec3;

/// What a picture measures.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stats {
    /// Luminance (display, 0–255) at the 1st, 5th, 50th, 95th and 99th percentiles.
    pub p1: f32,
    pub p5: f32,
    pub median: f32,
    pub p95: f32,
    pub p99: f32,
    /// Saturation (0–1) of the brightest 2%.
    pub saturation: f32,
    /// Light pools: bright spots standing out from their surroundings.
    pub pools: usize,
    /// Luminance histogram, 64 bins over 0–255, normalised to the largest.
    pub histogram: Vec<f32>,
    /// Mean colour (linear) of the darkest fifth, the brightest fifth and the top fifth
    /// of the picture (the far ground, where fog shows).
    pub shadows: Vec3,
    pub highlights: Vec3,
    pub far: Vec3,
}

fn linear(v: u8) -> f32 {
    canopy_render::environment::srgb_to_linear(f32::from(v) / 255.0)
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
    let mean = |range: &[(f32, usize)]| {
        let sum = range.iter().fold(Vec3::ZERO, |s, (_, i)| {
            s + Vec3::new(
                linear(pixels[*i]),
                linear(pixels[i + 1]),
                linear(pixels[i + 2]),
            )
        });
        sum / range.len().max(1) as f32
    };
    let fifth = n / 5;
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
    let far: Vec<(f32, usize)> = (0..h / 5)
        .step_by(step)
        .flat_map(|y| (0..w).step_by(step).map(move |x| (0.0, (y * w + x) * 4)))
        .collect();
    Stats {
        p1: at(0.01),
        p5: at(0.05),
        median: at(0.5),
        p95: at(0.95),
        p99: at(0.99),
        saturation,
        pools: pools(w, h, pixels),
        histogram,
        shadows: mean(&samples[..fifth.max(1)]),
        highlights: mean(&samples[n - fifth.max(1)..]),
        far: mean(&far),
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

/// The light fields a fit moves, as they are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Knobs {
    pub sun_strength: f32,
    pub ambient_strength: f32,
    pub sun_tint: Vec3,
    pub ambient_tint: Vec3,
}

/// One step of the fit: the knobs moved so the stage's shadows and highlights come
/// nearer the reference's (in light, half of the way each step).
pub fn fit_step(knobs: Knobs, stage: &Stats, reference: &Stats) -> Knobs {
    let lin = |v: f32| canopy_render::environment::srgb_to_linear(v / 255.0).max(1e-4);
    let (s_lo, s_hi) = (lin(stage.p5), lin(stage.p95));
    let (r_lo, r_hi) = (lin(reference.p5), lin(reference.p95));
    let ambient = (r_lo / s_lo).powf(0.5);
    let spread = ((r_hi - r_lo).max(1e-3) / (s_hi - s_lo).max(1e-3)).powf(0.5);
    // Hue: the colour of each end over the stage's, kept at its own brightness.
    let hue = |r: Vec3, s: Vec3| {
        let ratio = r / s.max(Vec3::splat(1e-4));
        let l = ratio.dot(Vec3::new(0.2126, 0.7152, 0.0722)).max(1e-4);
        (ratio / l).clamp(Vec3::splat(0.5), Vec3::splat(2.0))
    };
    let tint = |t: Vec3, by: Vec3| {
        let next = t * by.powf(0.5);
        next / next.max_element().max(1e-4)
    };
    Knobs {
        sun_strength: (knobs.sun_strength * spread).clamp(0.0, 3.0),
        ambient_strength: (knobs.ambient_strength * ambient).clamp(0.0, 3.0),
        sun_tint: tint(knobs.sun_tint, hue(reference.highlights, stage.highlights)),
        ambient_tint: tint(knobs.ambient_tint, hue(reference.shadows, stage.shadows)),
    }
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

    /// A stage darker than its reference brightens towards it, and a cold reference
    /// cools the shadows.
    #[test]
    fn the_fit_moves_towards_the_reference() {
        let stage = Stats {
            p5: 20.0,
            p95: 120.0,
            shadows: Vec3::splat(0.01),
            highlights: Vec3::splat(0.2),
            ..Stats::default()
        };
        let reference = Stats {
            p5: 40.0,
            p95: 200.0,
            shadows: Vec3::new(0.01, 0.012, 0.02),
            highlights: Vec3::splat(0.5),
            ..Stats::default()
        };
        let knobs = Knobs {
            sun_strength: 1.0,
            ambient_strength: 0.5,
            sun_tint: Vec3::ONE,
            ambient_tint: Vec3::ONE,
        };
        let next = fit_step(knobs, &stage, &reference);
        assert!(next.sun_strength > 1.0 && next.ambient_strength > 0.5);
        assert!(next.ambient_tint.z > next.ambient_tint.x);
    }
}
