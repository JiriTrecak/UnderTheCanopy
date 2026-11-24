//! Decoding the committed terrain grids.

mod map_fixture;

use canopy_content::map::{MAP_HALO, WaterFlow, decode_floats, grid::Grid};
use map_fixture::{SIZE, base64, floats, map, parse, set, vertex_count};
use serde_json::json;

#[test]
fn byte_grids_need_canonical_dimensions() {
    let grid: Grid = serde_json::from_value(json!("AQID")).unwrap();
    assert_eq!(grid.exactly(3).unwrap(), [1, 2, 3]);
    assert!(grid.exactly(2).is_err());
    // Padding is optional; anything but standard base64 is refused.
    let unpadded: Grid = serde_json::from_value(json!("AQI")).unwrap();
    assert_eq!(unpadded.bytes(), [1, 2]);
    for invalid in ["A", "AQ-D", "AQ=D", " AQID"] {
        assert!(
            serde_json::from_value::<Grid>(json!(invalid)).is_err(),
            "{invalid:?}"
        );
    }
    let values = [0.5_f32, -16.0, 24.0, f32::MIN_POSITIVE];
    let grid: Grid = serde_json::from_value(json!(floats(values))).unwrap();
    assert_eq!(decode_floats(&grid, 4).unwrap(), values);
    assert!(decode_floats(&grid, 3).is_err());
}

#[test]
fn terrain_decodes_to_typed_buffers() {
    let n = vertex_count(SIZE);
    let samples = canopy_content::map::paint::side(SIZE).pow(2);
    let span = (SIZE + 2 * MAP_HALO) as usize;
    let heights: Vec<f32> = (0..n).map(|i| (i % 41) as f32 - 16.0).collect();
    let mut flow = vec![0u8; span * span * 4];
    flow[4..8].copy_from_slice(&[1, 2, 3, 0]);
    let mut document = map();
    set(
        &mut document,
        "/authoring/terrain/heights",
        json!(floats(heights.iter().copied())),
    );
    set(
        &mut document,
        "/authoring/terrain/waterFlow",
        json!(base64(&flow)),
    );
    set(
        &mut document,
        "/authoring/terrain/paint",
        json!([{"material": "ground.test", "weights": floats(std::iter::repeat_n(0.25, samples))}]),
    );
    let parsed = parse(document).unwrap_or_else(|e| panic!("{e}"));
    let terrain = &parsed.authoring.terrain;
    assert_eq!((terrain.span(), terrain.vertices()), (288, 289));
    let decoded = terrain.decode().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(decoded.heights, heights);
    assert_eq!(decoded.water_heights, vec![-1.0; n]);
    assert_eq!(decoded.grass.len(), n);
    assert_eq!(decoded.water_flow.len(), span * span);
    assert_eq!(
        decoded.water_flow[1],
        WaterFlow {
            x: 1,
            z: 2,
            foam: 3,
            profile: 0
        }
    );
    assert_eq!(decoded.paint[0].weights, vec![0.25; samples]);
}

#[test]
fn grid_values_are_checked() {
    let n = vertex_count(SIZE);
    let span = (SIZE + 2 * MAP_HALO) as usize;
    let mut too_high = vec![0.0_f32; n];
    too_high[5] = 48.5;
    let mut unknown_profile = vec![128u8; span * span * 4];
    unknown_profile[3] = 1;
    for (pointer, value) in [
        ("/authoring/terrain/heights", floats(too_high)),
        ("/authoring/terrain/heights", floats([f32::NAN].repeat(n))),
        ("/authoring/terrain/grass", floats([1.5].repeat(n))),
        ("/authoring/terrain/waterHeights", floats([-17.5].repeat(n))),
        ("/authoring/terrain/rock", floats([0.0].repeat(n - 1))),
        ("/authoring/terrain/waterFlow", base64(&unknown_profile)),
    ] {
        let mut document = map();
        set(&mut document, pointer, json!(value));
        assert!(parse(document).is_err(), "{pointer}");
    }
    let mut document = map();
    set(
        &mut document,
        "/authoring/terrain/paint",
        json!([{"material": "m", "weights": floats([0.0].repeat(n))}]),
    );
    assert!(parse(document).unwrap_err().to_string().contains("paint.0"));
}
