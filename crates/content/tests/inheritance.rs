//! Content errors about fields an element inherits through `"base"` (docs/packages.md)
//! name the field, the element it came from and both values, on a test-owned data folder.

use serde_json::{Value, json};

const ICON: &str = "asset.test.icon";

fn building(id: &str, footprint: u32, extra: Value) -> Value {
    let mut b = json!({"id": id, "kind": "building", "name": id, "description": "",
        "asset": "asset.test.model", "icon": ICON,
        "body": {"maxHp": 100, "armor": 0, "armorType": "plain"},
        "footprint": {"width": footprint, "depth": footprint}, "entrance": {"x": 0.5, "y": 2.5}});
    for (key, value) in extra.as_object().into_iter().flatten() {
        b[key] = value.clone();
    }
    b
}

/// The load errors of a folder whose tower upgrades into a larger spire, and a copy of
/// the tower that changes only its health.
fn errors() -> String {
    let meta = json!({"name": "Do", "description": "", "icon": ICON, "priority": 0});
    let actions: serde_json::Map<String, Value> = [
        "move",
        "attack",
        "stop",
        "hold",
        "patrol",
        "follow",
        "garrison",
        "unload",
        "build",
        "produce",
        "cancel",
        "rally",
        "pause",
        "upgrade",
        "cancelUpgrade",
        "research",
        "cancelResearch",
    ]
    .into_iter()
    .map(|name| (name.to_string(), meta.clone()))
    .collect();
    let setup =
        json!({"id": "setup.test", "fort": "building.test.fort", "inventory": {}, "units": []});
    let game = json!({
        "behaviorSets": [],
        "actions": {"navigation": {"back": meta}, "categories": {}, "actions": actions, "overrides": {}},
        "rules": {
            "id": "test", "armorTypes": {"plain": {"name": "Plain", "icon": ICON}},
            "maxUnits": 10, "maxSupply": 10, "supplyIcon": ICON, "maxBuildings": 10,
            "constructionHpPermille": 100, "constructionRefundPermille": 500, "repairTicks": 10,
            "research": {}, "lootPools": {}, "armorCoefficient": 0.06,
            "damageTypes": {"spell": {"name": "Spell", "appliesArmor": false}},
            "heroStunDurationPermille": 500,
            "experience": {"unitRewards": [], "heroRewards": [], "neutralLevelCap": 5,
                "neutralMultipliersPermille": [], "summonMultiplierPermille": 500,
                "globalFallback": false, "soloHeroTierBonusPermille": []},
            "damageMultipliers": {"spell": {"plain": 1000}},
            "startingSetup": setup,
            "defaultRace": "red",
            "races": {"red": {"name": "Red", "description": "", "roster": [], "startingSetup": setup}},
        },
        "definitions": [
            building("building.test.fort", 4, json!({})),
            building("building.test.tower", 4, json!({"upgrade": {"target": "building.test.spire", "items": [], "workTicks": 10}})),
            building("building.test.spire", 6, json!({})),
            {"id": "building.test.copy", "kind": "building", "base": "building.test.tower", "name": "Copy", "description": "",
                "body": {"maxHp": 90, "armor": 0, "armorType": "plain"}},
        ]
    });
    use canopy_content::testing::{image, model};
    canopy_content::testing::DataFolder::new(game, vec![image(ICON), model("asset.test.model")])
        .load("inheritance")
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default()
}

#[test]
fn an_inherited_field_is_named_with_its_origin_and_both_values() {
    let errors = errors();
    assert!(
        errors.contains(
            "upgrade (inherited from building.test.tower) to building.test.spire: footprint 4 × 4 ≠ the target's 6 × 6"
        ),
        "{errors}"
    );
    assert!(
        errors.contains("building.test.tower: upgrade to building.test.spire: footprint"),
        "{errors}"
    );
}
