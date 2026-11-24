//! A patch's outline: rings brushed, traced, smoothed and simplified, and what lies in
//! them (even-odd), how far in, and how much ground they cover.

use super::*;
use canopy_content::map::Patch;

/// `v` to the centimetre, as the files keep it.
pub(super) fn centimetres(v: f32) -> f64 {
    (f64::from(v) * 100.0).round() / 100.0
}

/// The rings of a patch.
pub fn rings_of(patch: &Patch) -> Rings {
    patch
        .outline
        .iter()
        .map(|ring| ring.iter().map(|p| [p[0] as f32, p[1] as f32]).collect())
        .collect()
}

/// The outline as stored: points to the centimetre.
pub fn outline_of(rings: &Rings) -> Vec<Vec<[f64; 2]>> {
    rings
        .iter()
        .map(|ring| {
            ring.iter()
                .map(|p| [centimetres(p[0]), centimetres(p[1])])
                .collect()
        })
        .collect()
}

/// Its box: min x, min z, max x, max z.
pub fn bounds(rings: &Rings) -> Option<[f32; 4]> {
    let mut points = rings.iter().flatten();
    let first = points.next()?;
    Some(
        points.fold([first[0], first[1], first[0], first[1]], |b, p| {
            [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ]
        }),
    )
}

/// Whether (`x`, `z`) is inside (even-odd).
pub fn inside(rings: &Rings, x: f32, z: f32) -> bool {
    let mut odd = false;
    for ring in rings {
        let n = ring.len();
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            if (a[1] > z) != (b[1] > z) {
                let t = (z - a[1]) / (b[1] - a[1]);
                if x < a[0] + (b[0] - a[0]) * t {
                    odd = !odd;
                }
            }
        }
    }
    odd
}

/// How far (`x`, `z`) is from the outline's nearest edge.
pub fn edge_distance(rings: &Rings, x: f32, z: f32) -> f32 {
    let mut best = f32::INFINITY;
    for ring in rings {
        let n = ring.len();
        for i in 0..n {
            best = best.min(to_segment(ring[i], ring[(i + 1) % n], x, z));
        }
    }
    best
}

pub(super) fn to_segment(a: [f32; 2], b: [f32; 2], x: f32, z: f32) -> f32 {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let length = dx * dx + dz * dz;
    let t = if length > 1e-9 {
        (((x - a[0]) * dx + (z - a[1]) * dz) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (x - a[0] - dx * t).hypot(z - a[1] - dz * t)
}

/// How much ground it covers, square metres (its rings' areas, holes taken away).
pub fn area(rings: &Rings) -> f32 {
    // A ring inside an odd number of others is a hole.
    rings
        .iter()
        .enumerate()
        .map(|(k, ring)| {
            let Some(p) = ring.first() else {
                return 0.0;
            };
            let depth = rings
                .iter()
                .enumerate()
                .filter(|(o, other)| *o != k && inside(&vec![(*other).clone()], p[0], p[1]))
                .count();
            let a = shoelace(ring).abs();
            if depth % 2 == 0 { a } else { -a }
        })
        .sum::<f32>()
        .max(0.0)
}

pub(super) fn shoelace(ring: &[[f32; 2]]) -> f32 {
    let n = ring.len();
    (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f32>()
        * 0.5
}

/// The rings moved by (`dx`, `dz`).
pub fn moved(rings: &Rings, dx: f32, dz: f32) -> Rings {
    rings
        .iter()
        .map(|r| r.iter().map(|p| [p[0] + dx, p[1] + dz]).collect())
        .collect()
}

/// The point deepest inside, where the patch's handle stands.
pub fn pole(rings: &Rings) -> Option<[f32; 2]> {
    let b = bounds(rings)?;
    let mut best: Option<(f32, [f32; 2])> = None;
    let n = 24;
    for j in 0..n {
        for i in 0..n {
            let x = b[0] + (b[2] - b[0]) * (i as f32 + 0.5) / n as f32;
            let z = b[1] + (b[3] - b[1]) * (j as f32 + 0.5) / n as f32;
            if inside(rings, x, z) {
                let d = edge_distance(rings, x, z);
                if best.is_none_or(|(e, _)| d > e) {
                    best = Some((d, [x, z]));
                }
            }
        }
    }
    best.map(|(_, p)| p)
        .or_else(|| rings.first()?.first().copied())
}

/// The outline after a brush of `radius` metres went along `path` (world x, z): added
/// to it, or with `cut` taken out of it; the rings the stroke reaches traced again with a
/// smoothed edge, the others kept exactly as they were.
pub fn brushed(rings: &Rings, path: &[[f32; 2]], radius: f32, cut: bool) -> Rings {
    let _span = tracing::info_span!("patch_brush", points = path.len()).entered();
    let radius = radius.max(0.25);
    // The rings the stroke's box reaches, and every ring their boxes meet (a hole goes
    // with the ring round it).
    let reach = (SMOOTH * 2 + 2) as f32 * RESOLUTION;
    let grow = |b: [f32; 4], by: f32| [b[0] - by, b[1] - by, b[2] + by, b[3] + by];
    let meet =
        |a: [f32; 4], b: [f32; 4]| a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3];
    let stroke_box = path
        .iter()
        .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
            [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ]
        });
    let boxes: Vec<[f32; 4]> = rings
        .iter()
        .map(|r| bounds(&vec![r.clone()]).map_or([0.0; 4], |b| grow(b, reach)))
        .collect();
    let mut touched: Vec<bool> = boxes
        .iter()
        .map(|b| meet(*b, grow(stroke_box, radius + reach)))
        .collect();
    loop {
        let before = touched.clone();
        for i in 0..rings.len() {
            if !touched[i] && (0..rings.len()).any(|j| before[j] && meet(boxes[i], boxes[j])) {
                touched[i] = true;
            }
        }
        if touched == before {
            break;
        }
    }
    let kept: Rings = rings
        .iter()
        .zip(&touched)
        .filter(|(_, t)| !**t)
        .map(|(r, _)| r.clone())
        .collect();
    let rings: Rings = rings
        .iter()
        .zip(&touched)
        .filter(|(_, t)| **t)
        .map(|(r, _)| r.clone())
        .collect();
    let mut traced = retrace(&rings, path, radius, cut);
    traced.extend(kept);
    traced
}

/// `rings` with the stroke added or cut, traced again.
pub(super) fn retrace(rings: &Rings, path: &[[f32; 2]], radius: f32, cut: bool) -> Rings {
    let mut b = bounds(rings).unwrap_or([f32::MAX, f32::MAX, f32::MIN, f32::MIN]);
    if !cut {
        for p in path {
            b = [
                b[0].min(p[0] - radius),
                b[1].min(p[1] - radius),
                b[2].max(p[0] + radius),
                b[3].max(p[1] + radius),
            ];
        }
    }
    if b[0] > b[2] {
        return Vec::new();
    }
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let res = RESOLUTION.max((w * h / MOST_SAMPLES).sqrt());
    let margin = (SMOOTH * 2 + 3) as f32 * res;
    let (x0, z0) = (b[0] - margin, b[1] - margin);
    let nx = ((w + 2.0 * margin) / res).ceil() as usize + 1;
    let nz = ((h + 2.0 * margin) / res).ceil() as usize + 1;
    let mut field = fill(rings, x0, z0, res, nx, nz);
    // The brush: every sample within its radius of the path.
    let value = if cut { 0.0 } else { 1.0 };
    let segments: Vec<([f32; 2], [f32; 2])> = match path {
        [] => Vec::new(),
        [only] => vec![(*only, *only)],
        _ => path.windows(2).map(|w| (w[0], w[1])).collect(),
    };
    for (a, c) in segments {
        let lo = |v: f32, o: f32| (((v - radius - o) / res).floor().max(0.0)) as usize;
        let (i0, i1) = (
            lo(a[0].min(c[0]), x0),
            lo(a[0].max(c[0]) + 2.0 * radius, x0),
        );
        let (j0, j1) = (
            lo(a[1].min(c[1]), z0),
            lo(a[1].max(c[1]) + 2.0 * radius, z0),
        );
        for j in j0..=j1.min(nz - 1) {
            for i in i0..=i1.min(nx - 1) {
                let (x, z) = (x0 + i as f32 * res, z0 + j as f32 * res);
                if to_segment(a, c, x, z) <= radius {
                    field[j * nx + i] = value;
                }
            }
        }
    }
    blur(&mut field, nx, nz, SMOOTH);
    blur(&mut field, nx, nz, SMOOTH);
    trace(&field, nx, nz, x0, z0, res)
        .into_iter()
        .map(|ring| simplify(&ring, SIMPLIFY))
        .filter(|ring| ring.len() >= 3 && shoelace(ring).abs() >= SMALLEST)
        .collect()
}

/// The outline sampled on a grid: 1 inside, 0 outside (scanlines, even-odd).
pub(super) fn fill(rings: &Rings, x0: f32, z0: f32, res: f32, nx: usize, nz: usize) -> Vec<f32> {
    let mut field = vec![0.0f32; nx * nz];
    let mut crossings = Vec::new();
    for j in 0..nz {
        let z = z0 + j as f32 * res;
        crossings.clear();
        for ring in rings {
            let n = ring.len();
            for i in 0..n {
                let (a, b) = (ring[i], ring[(i + 1) % n]);
                if (a[1] > z) != (b[1] > z) {
                    crossings.push(a[0] + (b[0] - a[0]) * (z - a[1]) / (b[1] - a[1]));
                }
            }
        }
        crossings.sort_by(f32::total_cmp);
        for pair in crossings.chunks_exact(2) {
            let i0 = ((pair[0] - x0) / res).ceil().max(0.0) as usize;
            let i1 = ((pair[1] - x0) / res).floor();
            if i1 < 0.0 {
                continue;
            }
            for i in i0..=(i1 as usize).min(nx - 1) {
                field[j * nx + i] = 1.0;
            }
        }
    }
    field
}

/// A box blur of radius `r` samples, along x then z.
pub(super) fn blur(field: &mut [f32], nx: usize, nz: usize, r: usize) {
    let mut row = vec![0.0f32; nx.max(nz)];
    let width = (2 * r + 1) as f32;
    for j in 0..nz {
        for (i, out) in row.iter_mut().enumerate().take(nx) {
            let (a, b) = (i.saturating_sub(r), (i + r).min(nx - 1));
            *out = field[j * nx + a..=j * nx + b].iter().sum::<f32>() / width;
        }
        field[j * nx..(j + 1) * nx].copy_from_slice(&row[..nx]);
    }
    for i in 0..nx {
        for (j, out) in row.iter_mut().enumerate().take(nz) {
            let (a, b) = (j.saturating_sub(r), (j + r).min(nz - 1));
            *out = (a..=b).map(|k| field[k * nx + i]).sum::<f32>() / width;
        }
        for (j, value) in row.iter().enumerate().take(nz) {
            field[j * nx + i] = *value;
        }
    }
}

/// The rings where `field` crosses one half (marching squares), each closed.
pub(super) fn trace(field: &[f32], nx: usize, nz: usize, x0: f32, z0: f32, res: f32) -> Rings {
    const T: f32 = 0.5;
    let at = |i: usize, j: usize| field[j * nx + i];
    // Edge ids: a horizontal edge from sample (i, j) to (i + 1, j) is 2(j·nx + i), a
    // vertical one to (i, j + 1) is 2(j·nx + i) + 1.
    let horizontal = |i: usize, j: usize| 2 * (j * nx + i);
    let vertical = |i: usize, j: usize| 2 * (j * nx + i) + 1;
    let point = |edge: usize| -> [f32; 2] {
        let cell = edge / 2;
        let (i, j) = (cell % nx, cell / nx);
        let (a, b, di, dj) = if edge.is_multiple_of(2) {
            (at(i, j), at(i + 1, j), 1.0, 0.0)
        } else {
            (at(i, j), at(i, j + 1), 0.0, 1.0)
        };
        let t = if (b - a).abs() > 1e-6 {
            ((T - a) / (b - a)).clamp(0.0, 1.0)
        } else {
            0.5
        };
        [
            x0 + (i as f32 + di * t) * res,
            z0 + (j as f32 + dj * t) * res,
        ]
    };
    let mut segments: Vec<[usize; 2]> = Vec::new();
    for j in 0..nz - 1 {
        for i in 0..nx - 1 {
            let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
            let case = usize::from(a > T)
                | usize::from(b > T) << 1
                | usize::from(c > T) << 2
                | usize::from(d > T) << 3;
            let (top, right, bottom, left) = (
                horizontal(i, j),
                vertical(i + 1, j),
                horizontal(i, j + 1),
                vertical(i, j),
            );
            let centre = (a + b + c + d) * 0.25 > T;
            let pairs: &[[usize; 2]] = match case {
                1 | 14 => &[[left, top]],
                2 | 13 => &[[top, right]],
                3 | 12 => &[[left, right]],
                4 | 11 => &[[right, bottom]],
                6 | 9 => &[[top, bottom]],
                7 | 8 => &[[left, bottom]],
                5 if centre => &[[top, right], [bottom, left]],
                5 => &[[left, top], [right, bottom]],
                10 if centre => &[[left, top], [right, bottom]],
                10 => &[[top, right], [bottom, left]],
                _ => &[],
            };
            segments.extend_from_slice(pairs);
        }
    }
    // Every crossing is shared by the two segments either side of it.
    let mut by_edge: std::collections::HashMap<usize, [usize; 2]> = Default::default();
    for (k, s) in segments.iter().enumerate() {
        for e in s {
            by_edge
                .entry(*e)
                .and_modify(|v| v[1] = k)
                .or_insert([k, usize::MAX]);
        }
    }
    let mut used = vec![false; segments.len()];
    let mut out = Vec::new();
    for start in 0..segments.len() {
        if used[start] {
            continue;
        }
        let mut ring = Vec::new();
        let mut k = start;
        let mut from = segments[k][0];
        loop {
            used[k] = true;
            ring.push(point(from));
            let to = if segments[k][0] == from {
                segments[k][1]
            } else {
                segments[k][0]
            };
            let [p, q] = by_edge[&to];
            let next = if p == k { q } else { p };
            from = to;
            if next == usize::MAX || used[next] {
                break;
            }
            k = next;
        }
        if ring.len() >= 3 {
            out.push(ring);
        }
    }
    out
}

/// A closed ring with the points that stray less than `tolerance` from it taken away
/// (Ramer–Douglas–Peucker, from its two farthest-apart points).
pub(super) fn simplify(ring: &[[f32; 2]], tolerance: f32) -> Vec<[f32; 2]> {
    if ring.len() < 8 {
        return ring.to_vec();
    }
    let far = (1..ring.len())
        .max_by(|&a, &b| {
            let d = |k: usize| (ring[k][0] - ring[0][0]).hypot(ring[k][1] - ring[0][1]);
            d(a).total_cmp(&d(b))
        })
        .unwrap_or(ring.len() / 2);
    let mut keep = vec![false; ring.len() + 1];
    keep[0] = true;
    keep[far] = true;
    keep[ring.len()] = true;
    let at = |k: usize| ring[k % ring.len()];
    let mut stack = vec![(0, far), (far, ring.len())];
    while let Some((a, b)) = stack.pop() {
        let mut best = (0.0, 0);
        for k in a + 1..b {
            let p = at(k);
            let d = to_segment(at(a), at(b), p[0], p[1]);
            if d > best.0 {
                best = (d, k);
            }
        }
        if best.0 > tolerance {
            keep[best.1] = true;
            stack.push((a, best.1));
            stack.push((best.1, b));
        }
    }
    (0..ring.len())
        .filter(|k| keep[*k])
        .map(|k| ring[k])
        .collect()
}
