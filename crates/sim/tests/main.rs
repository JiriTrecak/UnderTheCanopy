//! The simulation's integration tests in one test binary: `cargo test -p canopy-sim --test sim`,
//! `… --test sim movement_perf -- --ignored` for one file's tests. Each file of `tests/` is a
//! module of an area's tests; `*_fixture` and `span_timer` hold the test-owned content and
//! tools they share. One binary compiles the optimised simulation's generic code once, not
//! once a file, and runs every test in one pool.

mod abilities_fixture;
mod ai_fixture;
mod combat_fixture;
mod economy_fixture;
mod mission_fixture;
mod movement_fixture;
mod shipped;
mod span_timer;
mod terrain_fixture;
mod vision_fixture;

mod abilities_casting;
mod abilities_deliveries;
mod abilities_operations;
mod abilities_perf;
mod abilities_statuses;
mod abilities_triggers;
mod ai_abilities;
mod ai_campaign;
mod ai_economy;
mod ai_match;
mod ai_operations;
mod ai_perf;
mod autoplay;
mod away;
mod campaign_heroes;
mod campaign_tech;
mod combat_camps;
mod combat_chase;
mod combat_determinism;
mod combat_duels;
mod combat_garrisons;
mod combat_heroes;
mod combat_mission;
mod combat_orders;
mod combat_perf;
mod denies;
mod determinism;
mod economy_construction;
mod economy_determinism;
mod economy_harvest;
mod economy_income;
mod economy_losses;
mod economy_nectar;
mod economy_network;
mod economy_perf;
mod economy_production;
mod economy_queue;
mod economy_research;
mod economy_revival;
mod economy_victory;
mod economy_view;
mod economy_wells;
mod encounter;
mod hero_mechanics;
mod item_charges;
mod items_abilities;
mod items_effects;
mod items_inventory;
mod lab;
mod map_computers;
mod map_script;
mod map_shipped;
mod mechanics_machines;
mod mission_check;
mod mission_lifecycle;
mod mission_scenes;
mod mission_shipped;
mod mission_staging;
mod movement_determinism;
mod movement_feel;
mod movement_idle;
mod movement_orders;
mod movement_perf;
mod movement_surfaces;
mod movement_traffic;
mod neutral_features;
mod pings;
mod players32;
mod rewind;
mod script_api;
mod script_doodads;
mod shipped_items;
mod spell_guards;
mod terrain_compile;
mod terrain_ford;
mod terrain_ramp;
mod terrain_shape;
mod terrain_slope;
mod terrain_spawn;
mod text_keys;
mod tunnels;
mod vision_determinism;
mod vision_knowledge;
mod vision_layers;
mod vision_perf;
mod vision_sight;

/// `autotests = false` (Cargo.toml) builds only this crate, so a file of `tests/` that is
/// not a module here would never run.
#[test]
fn every_test_file_is_a_module() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let main = include_str!("main.rs");
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let module = if path.is_dir() && path.join("mod.rs").is_file() {
            path.file_name()
        } else if path.extension().is_some_and(|e| e == "rs") {
            path.file_stem()
        } else {
            continue;
        };
        let module = module.unwrap().to_str().unwrap();
        assert!(
            module == "main" || main.contains(&format!("\nmod {module};\n")),
            "tests/{module} is not a module of tests/main.rs"
        );
    }
}
