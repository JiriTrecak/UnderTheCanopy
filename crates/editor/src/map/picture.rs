//! A map seen from straight above as a picture, one or more pixels per cell: the Layout
//! view's map sheet (levels, cliffs' faces, contours over sculpted ground and hills, ramps,
//! water by depth, lakes and rivers among it, rock and void), hills and hollows tinted
//! with their edge as Layout draws them, waterfalls white, then trees, amber, camps and
//! starts marked. A map without blocks is drawn from its heights instead. What MCP's
//! `map_picture` shows an agent laying out a map.

use canopy_content::map::{MAP_HALO, UtcMap};
use canopy_content::placement::Owner;

/// Player colours for the start markers (1 to 8).
const PLAYERS: [[u8; 3]; 8] = [
    [220, 40, 40],
    [40, 90, 230],
    [30, 200, 170],
    [140, 50, 200],
    [240, 220, 40],
    [240, 140, 30],
    [40, 200, 40],
    [240, 110, 190],
];

/// A material's colour from the words of its id.
fn material(id: &str) -> [f32; 3] {
    let id = id.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| id.contains(w));
    if has(&["cliff"]) {
        [92.0, 86.0, 78.0]
    } else if has(&["moss", "dark"]) {
        [58.0, 96.0, 44.0]
    } else if has(&["grass"]) {
        [92.0, 138.0, 58.0]
    } else if has(&["rock", "stone", "paving", "rubble"]) {
        [128.0, 124.0, 116.0]
    } else if has(&["sand"]) {
        [196.0, 178.0, 124.0]
    } else if has(&["dirt", "soil"]) {
        [140.0, 110.0, 74.0]
    } else if has(&["snow", "ice"]) {
        [226.0, 232.0, 238.0]
    } else if has(&["leaf", "autumn"]) {
        [170.0, 110.0, 50.0]
    } else {
        [150.0, 130.0, 100.0]
    }
}

/// The map as an RGB picture, `scale` pixels per cell.
pub fn picture(map: &UtcMap, scale: u32) -> Result<image::RgbImage, String> {
    let scale = scale.max(1);
    let mut out = match crate::world::layout::sheet(map, scale as usize) {
        Some(sheet) => {
            // The sheet holds the halo round the map: the map's own part.
            let edge = MAP_HALO * scale;
            let n = sheet.size[0];
            let side = map.size * scale;
            image::RgbImage::from_fn(side, side, |x, y| {
                let c = sheet.pixels[(y + edge) as usize * n + (x + edge) as usize];
                image::Rgb([c.r(), c.g(), c.b()])
            })
        }
        None => heights(map, scale)?,
    };
    curves(&mut out, map, scale);
    marks(&mut out, map, scale);
    Ok(out)
}

/// Hills and hollows (D191) tinted inside their curve with their edge marked, and
/// rivers' waterfalls white, as the Layout view draws them.
fn curves(out: &mut image::RgbImage, map: &UtcMap, scale: u32) {
    use canopy_content::map::outline;
    let Some(Ok(blocks)) = canopy_content::map::blocks::Blocks::of(&map.authoring.terrain) else {
        return;
    };
    let s = f64::from(scale);
    let (w, h) = (out.width() as i64, out.height() as i64);
    for hill in &blocks.curves.hills {
        let curve: Vec<[f64; 2]> = outline::sample(&hill.points, &hill.sharp, true)
            .iter()
            .map(|c| c.p)
            .collect();
        if curve.len() < 3 {
            continue;
        }
        let tint = crate::world::layout::HILL_TINTS[usize::from(hill.height < 0.0)];
        let share = 0.32 * (f64::from(hill.height.abs()) / 6.0).clamp(0.5, 1.0);
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in &curve {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
        }
        let (x0, x1) = (
            ((lo[0] * s).floor() as i64).max(0),
            ((hi[0] * s).ceil() as i64).min(w),
        );
        let (y0, y1) = (
            ((lo[1] * s).floor() as i64).max(0),
            ((hi[1] * s).ceil() as i64).min(h),
        );
        for py in y0..y1 {
            for px in x0..x1 {
                let at = [(px as f64 + 0.5) / s, (py as f64 + 0.5) / s];
                if inside(at, &curve) {
                    let c = out.get_pixel_mut(px as u32, py as u32);
                    for (v, t) in c.0.iter_mut().zip(tint) {
                        *v = (f64::from(*v) * (1.0 - share) + f64::from(t) * share).round() as u8;
                    }
                }
            }
        }
        // Its edge, dashed: every other metre of the curve.
        let mut run = 0.0;
        for pair in curve.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            run += ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
            if (run / 1.5) as i64 % 2 == 0 {
                put(out, a[0] * s, a[1] * s, tint);
            }
        }
    }
    for river in &blocks.curves.rivers {
        for r in river.course().iter().filter(|r| r.falls) {
            let (nx, nz) = (-r.dir[1], r.dir[0]);
            let steps = (r.half * 2.0 * s).ceil() as i64;
            for k in 0..=steps {
                let off = -r.half + r.half * 2.0 * k as f64 / steps.max(1) as f64;
                put(
                    out,
                    (r.p[0] + nx * off) * s,
                    (r.p[1] + nz * off) * s,
                    [244, 248, 252],
                );
            }
        }
    }
}

/// Whether `p` lies inside the closed polygon `ring` (even-odd).
fn inside(p: [f64; 2], ring: &[[f64; 2]]) -> bool {
    let mut odd = false;
    let mut j = ring.len() - 1;
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[j]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            odd = !odd;
        }
        j = i;
    }
    odd
}

fn put(out: &mut image::RgbImage, x: f64, y: f64, colour: [u8; 3]) {
    if x >= 0.0 && y >= 0.0 && (x as u32) < out.width() && (y as u32) < out.height() {
        out.put_pixel(x as u32, y as u32, image::Rgb(colour));
    }
}

/// A map without blocks from its heights: ground and paint shaded by height and slope,
/// water by depth, cliffs dark.
fn heights(map: &UtcMap, scale: u32) -> Result<image::RgbImage, String> {
    let terrain = map.authoring.terrain.decode().map_err(|e| e.to_string())?;
    let size = map.size;
    let side = terrain.vertices as usize;
    let halo = MAP_HALO as usize;
    let at = |grid: &[f32], x: usize, z: usize| grid[(z + halo) * side + x + halo];
    let colours: Vec<[f32; 3]> = terrain
        .paint
        .iter()
        .map(|p| material(&p.material))
        .collect();
    let scale = scale.max(1);
    let mut out = image::RgbImage::new(size * scale, size * scale);
    let soil = [140.0, 110.0, 74.0];
    let grass = [92.0, 138.0, 58.0];
    let rock = [128.0, 124.0, 116.0];
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| {
        let t = t.clamp(0.0, 1.0);
        [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
        ]
    };
    for z in 0..size as usize {
        for x in 0..size as usize {
            let h = at(&terrain.heights, x, z);
            let mut c = mix(soil, grass, at(&terrain.grass, x, z));
            c = mix(c, rock, at(&terrain.rock, x, z));
            for (layer, colour) in terrain.paint.iter().zip(&colours) {
                c = mix(c, *colour, at(&layer.weights, x, z));
            }
            // Slope light from the north-west, height brightening, cliffs dark.
            let (hx, hz) = (
                at(&terrain.heights, x + 1, z),
                at(&terrain.heights, x, z + 1),
            );
            let step = (hx - h).abs().max((hz - h).abs());
            let light = (1.0 - ((hx - h) + (hz - h)) * 0.35).clamp(0.55, 1.35);
            let lift = (0.82 + (h + 4.0) * 0.022).clamp(0.6, 1.25);
            let mut k = light * lift;
            if step > crate::map::tools::CLIFF_STEP {
                k *= 0.55;
            }
            c = [c[0] * k, c[1] * k, c[2] * k];
            let water = at(&terrain.water_heights, x, z);
            if water > h + 0.05 {
                let depth = ((water - h) / 4.0).clamp(0.0, 1.0);
                c = mix([86.0, 150.0, 170.0], [24.0, 62.0, 112.0], depth);
            }
            fill(
                &mut out,
                scale,
                x as i64,
                z as i64,
                1,
                c.map(|v| v.clamp(0.0, 255.0) as u8),
            );
        }
    }
    Ok(out)
}

/// Trees and props, placements, camps' reach and starts marked over the ground.
fn marks(out: &mut image::RgbImage, map: &UtcMap, scale: u32) {
    let out = &mut *out;
    for o in &map.authoring.objects {
        let colour =
            if o.asset.contains("pine") || o.asset.contains("tree") || o.asset.contains("oak") {
                [26, 64, 30]
            } else {
                [70, 70, 60]
            };
        fill(
            out,
            scale,
            o.x.floor() as i64,
            o.z.floor() as i64,
            1,
            colour,
        );
    }
    let member: std::collections::HashSet<&str> = map
        .camps
        .iter()
        .flat_map(|c| c.members.iter().map(String::as_str))
        .collect();
    for e in &map.entities {
        let (x, z) = (e.position.x.floor() as i64, e.position.y.floor() as i64);
        let colour = if map.base_of(&e.id).is_some() {
            [255, 176, 30]
        } else if member.contains(e.id.as_str()) {
            [235, 60, 60]
        } else if e.owner == Owner::Nobody {
            [235, 235, 235]
        } else {
            [200, 200, 255]
        };
        fill(out, scale, x - 1, z - 1, 3, colour);
    }
    for camp in &map.camps {
        ring(
            out,
            scale,
            camp.home.x,
            camp.home.y,
            camp.aggro_range as f64,
            [235, 60, 60],
        );
    }
    for s in &map.player_starts {
        let colour = PLAYERS[(s.player as usize).saturating_sub(1) % 8];
        let (x, z) = (s.x.floor() as i64, s.z.floor() as i64);
        fill(out, scale, x - 4, z - 4, 9, colour);
        ring(out, scale, s.x, s.z, 14.0, colour);
    }
}

/// The picture as PNG bytes.
pub fn png(map: &UtcMap, scale: u32) -> Result<Vec<u8>, String> {
    let picture = picture(map, scale)?;
    let mut bytes = Vec::new();
    picture
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn fill(out: &mut image::RgbImage, scale: u32, x: i64, z: i64, cells: i64, colour: [u8; 3]) {
    let s = scale as i64;
    let (w, h) = (out.width() as i64, out.height() as i64);
    for py in (z * s).max(0)..((z + cells) * s).min(h) {
        for px in (x * s).max(0)..((x + cells) * s).min(w) {
            out.put_pixel(px as u32, py as u32, image::Rgb(colour));
        }
    }
}

fn ring(out: &mut image::RgbImage, scale: u32, x: f64, z: f64, radius: f64, colour: [u8; 3]) {
    let s = scale as f64;
    let n = (radius * s * 6.0).max(24.0) as usize;
    for i in 0..n {
        let a = i as f64 / n as f64 * std::f64::consts::TAU;
        let (px, py) = ((x + a.cos() * radius) * s, (z + a.sin() * radius) * s);
        if px >= 0.0 && py >= 0.0 && (px as u32) < out.width() && (py as u32) < out.height() {
            out.put_pixel(px as u32, py as u32, image::Rgb(colour));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopy_content::map::blocks::Blocks;
    use canopy_content::map::curves::{Hill, River};

    /// Hills and rivers (D191) show on the picture: a hill tints the ground inside its
    /// curve, a river is water, as the Layout view draws them.
    #[test]
    fn hills_and_rivers_show_from_above() {
        let root = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../base/maps/test/test-match.utcm"
        );
        let package = canopy_content::package::Package::open(std::path::Path::new(root)).unwrap();
        let mut map = canopy_content::map::package::load_package(&package).unwrap();
        let bare = picture(&map, 1).unwrap();
        let mut blocks = Blocks::of(&map.authoring.terrain).unwrap().unwrap();
        let prior = blocks.clone();
        blocks.curves.hills = vec![Hill {
            id: "hill".into(),
            points: vec![[150.0, 30.0], [180.0, 30.0], [180.0, 60.0], [150.0, 60.0]],
            sharp: vec![0, 1, 2, 3],
            height: 4.0,
            falloff: 6.0,
        }];
        blocks.curves.rivers = vec![River {
            id: "river".into(),
            points: vec![[150.0, 90.0], [200.0, 92.0]],
            sharp: Vec::new(),
            surface: vec![2.2],
            width: vec![6.0],
            depth: vec![1.5],
        }];
        blocks.settle_outlines(&prior);
        blocks.apply(&mut map.authoring.terrain);
        let shown = picture(&map, 1).unwrap();
        if let Ok(path) = std::env::var("CANOPY_PICTURE_OUT") {
            shown.save(path).unwrap();
        }
        let (hill, river) = (*shown.get_pixel(165, 45), *shown.get_pixel(175, 91));
        assert_ne!(hill, *bare.get_pixel(165, 45), "the hill is tinted");
        assert!(hill.0[0] > hill.0[2], "warm: {hill:?}");
        assert!(
            river.0[2] > river.0[0] + 30,
            "the river is water: {river:?}"
        );
    }
}
