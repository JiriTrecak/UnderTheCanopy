//! Campaign packages (`.utcc`): `campaign.json` is checked against the content and the
//! package's own maps, and its steps add up to each mission's tech. Test-owned content and
//! campaigns; the shipped campaigns pass the package check (`canopy-sim`'s
//! `mission_shipped`).

use canopy_content::{Content, campaign};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

fn definition(id: &str, kind: &str, extra: Value) -> Value {
    let mut definition = json!({
        "id": id, "kind": kind, "name": id, "description": "",
        "asset": "asset.model", "icon": "asset.icon",
    });
    for (key, value) in extra.as_object().expect("object") {
        definition[key] = value.clone();
    }
    definition
}

fn game() -> Value {
    let body = json!({"maxHp": 100, "armor": 0, "armorType": "armor.plain"});
    let unit = json!({"body": body, "supplyCost": 1, "dimensions": {"radius": 0.4, "height": 1, "formationSpacing": 1}, "behaviors": {"movement": {"speed": 1}}});
    let hall = json!({"body": body, "footprint": {"width": 4, "depth": 4}, "entrance": {"x": 0.5, "y": 2.5}, "behaviors": {"storage": {"capacity": 50, "accepts": ["item.coin"]}}});
    let meta = json!({"name": "Command", "description": "", "icon": "asset.icon", "priority": 0});
    let race = |roster: Value, setup: Value| json!({"name": "Race", "description": "", "roster": roster, "startingSetup": setup});
    let setup = |id: &str, fort: &str, worker: &str| {
        json!({
            "id": id, "fort": fort, "inventory": {"item.coin": 10},
            "units": [{"definition": worker, "offset": {"x": 0, "y": 4}}],
        })
    };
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
    json!({
        "behaviorSets": [],
        "actions": {"navigation": {"back": meta}, "categories": {}, "actions": actions, "overrides": {}},
        "rules": {
            "id": "rules.test",
            "armorTypes": {"armor.plain": {"name": "Plain", "icon": "asset.icon"}},
            "maxUnits": 100, "maxSupply": 100, "supplyIcon": "asset.icon", "maxBuildings": 100,
            "constructionHpPermille": 100, "constructionRefundPermille": 500, "repairTicks": 10,
            "research": {}, "lootPools": {},
            "armorCoefficient": 0.06,
            "damageTypes": {"damage.plain": {"name": "Plain", "appliesArmor": true}},
            "heroStunDurationPermille": 500,
            "experience": {
                "unitRewards": [1], "heroRewards": [1], "neutralLevelCap": 2,
                "neutralMultipliersPermille": [500], "summonMultiplierPermille": 500,
                "globalFallback": false, "soloHeroTierBonusPermille": [0],
            },
            "damageMultipliers": {"damage.plain": {"armor.plain": 1000}},
            "defaultRace": "red",
            "races": {
                "red": race(
                    json!(["building.red.hall", "unit.red.worker", "unit.red.soldier", "unit.red.flier"]),
                    setup("setup.red", "building.red.hall", "unit.red.worker"),
                ),
                "blue": race(
                    json!(["building.blue.hall", "unit.blue.soldier"]),
                    setup("setup.blue", "building.blue.hall", "unit.blue.soldier"),
                ),
            },
            "startingSetup": {
                "id": "setup.test", "fort": "building.red.hall", "inventory": {"item.coin": 10},
                "units": [{"definition": "unit.red.worker", "offset": {"x": 0, "y": 4}}],
            },
        },
        "definitions": [
            definition("building.red.hall", "building", hall.clone()),
            definition("building.blue.hall", "building", hall),
            definition("item.coin", "item", json!({"stackLimit": 100, "currency": true})),
            definition("unit.red.worker", "unit", unit.clone()),
            definition("unit.red.soldier", "unit", unit.clone()),
            definition("unit.red.flier", "unit", unit.clone()),
            definition("unit.blue.soldier", "unit", unit),
        ],
    })
}

fn content() -> &'static Content {
    static CONTENT: OnceLock<Content> = OnceLock::new();
    CONTENT.get_or_init(|| {
        let records = vec![
            canopy_content::testing::image("asset.icon"),
            canopy_content::testing::model("asset.model"),
        ];
        canopy_content::testing::DataFolder::new(game(), records)
            .load("campaign-format")
            .unwrap_or_else(|errors| panic!("{errors}"))
    })
}

/// Writes a campaign package with `campaign` and empty map packages named `maps`.
fn package(name: &str, campaign: Value, maps: &[&str]) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("campaign-format")
        .join(name)
        .join(format!("{name}.utcc"));
    let _ = std::fs::remove_dir_all(&root);
    let write = |path: &Path, value: Value| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, value.to_string()).unwrap();
    };
    write(
        &root.join("package.json"),
        json!({"format": 1, "id": name, "kind": "campaign", "name": "Test campaign", "version": "1.0.0"}),
    );
    write(&root.join("campaign.json"), campaign);
    for id in maps {
        write(
            &root.join(format!("missions/{id}.utcm/package.json")),
            json!({"format": 1, "id": id, "kind": "map", "name": id, "version": "1.0.0"}),
        );
    }
    root
}

fn steps() -> Value {
    json!([
        {"kind": "chapter", "id": "prologue", "title": "Prologue", "art": "asset.icon"},
        {"kind": "story", "id": "tale", "title": "A Tale",
         "pages": [{"art": "asset.icon", "text": "Once."}, {"text": "Twice."}]},
        {"kind": "mission", "id": "first", "map": "first-map", "title": "First",
         "chapterLine": "Prologue · Mission One", "story": "One.\n\nTwo.", "heroLevelCap": 3,
         "tech": {"new": ["building.red.hall", "unit.red.worker", "unit.red.flier"], "blocked": []}},
        {"kind": "cinematic", "id": "scene", "title": "Scene", "note": "What it will show."},
        {"kind": "mission", "id": "second", "map": "second-map", "title": "Second",
         "tech": {"new": ["unit.red.soldier"], "blocked": ["unit.red.flier"]}}
    ])
}

fn messages(campaign: &campaign::CampaignPackage) -> Vec<String> {
    campaign::validate(campaign, content())
        .into_iter()
        .map(|e| format!("{} {}", e.location, e.message))
        .collect()
}

#[test]
fn a_campaign_reads_its_steps_and_maps() {
    let root = package(
        "valid",
        json!({"race": "red", "card": "asset.icon", "background": "asset.icon", "steps": steps()}),
        &["first-map", "second-map"],
    );
    let found = campaign::open(&root, campaign::Origin::Shipped).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(messages(&found), Vec::<String>::new());
    assert_eq!(found.missions.len(), 2);
    assert_eq!(found.campaign.steps.len(), 5);
    assert!(!canopy_content::kinds::changes_content(&found.package));
    let listed = campaign::folder(root.parent().unwrap()).unwrap_or_else(|e| panic!("{e}"));
    assert!(listed.iter().any(|c| c.id() == "valid"));
}

#[test]
fn tech_adds_up_down_the_steps() {
    let found = campaign::open(
        &package(
            "tech",
            json!({"race": "red", "steps": steps()}),
            &["first-map", "second-map"],
        ),
        campaign::Origin::Shipped,
    )
    .unwrap();
    let c = &found.campaign;
    let ids = |set: std::collections::BTreeSet<canopy_content::Id>| {
        set.into_iter().map(|i| i.to_string()).collect::<Vec<_>>()
    };
    // The first mission: what it unlocks is open, the rest of the race is locked.
    assert_eq!(ids(c.locked(content(), 2)), vec!["unit.red.soldier"]);
    // The second: the soldier opens, the flier is blocked for this mission only.
    assert_eq!(ids(c.locked(content(), 4)), vec!["unit.red.flier"]);
    // Another race's units are never the campaign's tech.
    assert!(
        !campaign::race_tech(content(), "red")
            .iter()
            .any(|i| i.as_str() == "unit.blue.soldier")
    );
}

#[test]
fn broken_campaigns_say_what_is_wrong() {
    let broken = |name: &str, change: &dyn Fn(&mut Value), expected: &str| {
        let mut document = json!({"race": "red", "steps": steps()});
        change(&mut document);
        let found = campaign::open(
            &package(name, document, &["first-map", "second-map"]),
            campaign::Origin::Shipped,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let found = messages(&found);
        assert!(
            found.iter().any(|m| m.contains(expected)),
            "{name}: expected {expected:?}, got {found:?}"
        );
    };
    broken(
        "race",
        &|d| d["race"] = json!("green"),
        "unknown race green",
    );
    broken(
        "twice",
        &|d| d["steps"][3]["id"] = json!("first"),
        "step id first is used twice",
    );
    broken(
        "map",
        &|d| d["steps"][2]["map"] = json!("elsewhere"),
        "no map elsewhere",
    );
    broken(
        "foreign",
        &|d| d["steps"][4]["tech"]["new"] = json!(["unit.blue.soldier"]),
        "not tech of the red race",
    );
    broken(
        "unknown-tech",
        &|d| d["steps"][4]["tech"]["new"] = json!(["unit.red.ghost"]),
        "unknown tech unit.red.ghost",
    );
    broken(
        "both",
        &|d| d["steps"][4]["tech"]["blocked"] = json!(["unit.red.soldier"]),
        "both new and blocked",
    );
    broken(
        "art",
        &|d| d["steps"][1]["pages"][0]["art"] = json!("asset.nowhere"),
        "unknown asset asset.nowhere",
    );
    broken(
        "cap",
        &|d| d["steps"][2]["heroLevelCap"] = json!(0),
        "heroLevelCap",
    );
    broken("empty", &|d| d["steps"] = json!([]), "at least one step");
    broken(
        "no-map",
        &|d| {
            d["steps"][2].as_object_mut().unwrap().remove("map");
        },
        "only a draft may have none yet",
    );
    broken(
        "two-lines",
        &|d| {
            let steps = d["steps"].as_array_mut().unwrap();
            steps.push(json!({"kind": "earlyAccess", "id": "line"}));
            steps.push(json!({"kind": "earlyAccess", "id": "again"}));
        },
        "may stand only once",
    );
    // Unknown fields are refused when the package opens.
    let mut extra = json!({"race": "red", "steps": steps()});
    extra["steps"][2]["nextMission"] = json!("second");
    assert!(
        campaign::open(
            &package("extra", extra, &["first-map"]),
            campaign::Origin::Shipped
        )
        .is_err()
    );
}

/// D110: drafts check loosely and never ship; one early access line in all the campaigns,
/// after which a release ships nothing.
#[test]
fn drafts_and_the_early_access_line_shape_a_release() {
    let mut lined = steps();
    let list = lined.as_array_mut().unwrap();
    list.insert(3, json!({"kind": "earlyAccess", "id": "line"}));
    list.insert(
        3,
        json!({"kind": "mission", "id": "later", "title": "Later", "draft": true}),
    );
    list.insert(
        1,
        json!({"kind": "story", "id": "sketch", "title": "Sketch", "draft": true,
                          "pages": [{"text": ""}]}),
    );
    let held = package(
        "held",
        json!({"race": "red", "order": 1, "steps": lined}),
        &["first-map", "second-map"],
    );
    let write = |path: PathBuf, value: Value| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, value.to_string()).unwrap();
    };
    write(
        held.join("text/en/campaign.json"),
        json!({"campaign.held.first.title": "First", "campaign.held.second.title": "Second"}),
    );
    write(
        held.join("outlines/later.json"),
        json!({"pitch": "Hold the yard.", "kinds": ["defend"]}),
    );
    let found = campaign::open(&held, campaign::Origin::Shipped).unwrap();
    assert_eq!(
        messages(&found),
        Vec::<String>::new(),
        "drafts may lack maps and pages"
    );
    assert_eq!(found.campaign.early_access(), Some(5));
    assert_eq!(found.campaign.playable().steps.len(), 6);
    write(held.join("outlines/nowhere.json"), json!({"tension": 7}));
    let found = messages(&campaign::open(&held, campaign::Origin::Shipped).unwrap());
    assert!(
        found.iter().any(|m| m.contains("no step nowhere")),
        "{found:?}"
    );
    assert!(
        found.iter().any(|m| m.contains("tension is 1 to 5")),
        "{found:?}"
    );
    std::fs::remove_file(held.join("outlines/nowhere.json")).unwrap();

    // Three campaigns in one folder: a draft, the one holding the line and one after it.
    let after = package(
        "after",
        json!({"race": "red", "order": 2, "steps": steps()}),
        &["first-map", "second-map"],
    );
    let sketched = package(
        "sketched",
        json!({"race": "red", "order": 0, "draft": true, "steps": [{"kind": "chapter", "id": "c", "title": "C"}]}),
        &[],
    );
    let shelf = Path::new(env!("CARGO_TARGET_TMPDIR")).join("campaign-format/release");
    let _ = std::fs::remove_dir_all(&shelf);
    std::fs::create_dir_all(&shelf).unwrap();
    for root in [&held, &after, &sketched] {
        std::fs::rename(root, shelf.join(root.file_name().unwrap())).unwrap();
    }
    let trimmed = campaign::release(&shelf).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(trimmed.campaigns, ["sketched", "after"]);
    assert_eq!(
        trimmed.steps,
        ["held/sketch", "held/later", "held/scene", "held/second"]
    );
    assert_eq!(trimmed.maps, ["held/second-map"]);
    assert_eq!(
        trimmed.assets,
        ["asset.icon"],
        "the art the removed steps name"
    );
    let left = campaign::folder(&shelf).unwrap();
    assert_eq!(left.len(), 1);
    let ids: Vec<&str> = left[0]
        .campaign
        .steps
        .iter()
        .map(|s| s.id().as_str())
        .collect();
    assert_eq!(ids, ["prologue", "tale", "first", "line"]);
    assert_eq!(left[0].missions.len(), 1);
    let held = shelf.join("held.utcc");
    assert!(!held.join("outlines").exists());
    let words = std::fs::read_to_string(held.join("text/en/campaign.json")).unwrap();
    assert!(words.contains("campaign.held.first.title") && !words.contains("campaign.held.second"));

    // A second line anywhere is refused.
    let mut twice = steps();
    twice
        .as_array_mut()
        .unwrap()
        .push(json!({"kind": "earlyAccess", "id": "line"}));
    let other = package(
        "other",
        json!({"race": "red", "steps": twice}),
        &["first-map", "second-map"],
    );
    std::fs::rename(&other, shelf.join("other.utcc")).unwrap();
    let refused = campaign::folder(&shelf).unwrap_err().to_string();
    assert!(refused.contains("the game has one"), "{refused}");
}

/// The game offers the shipped campaigns, then the player's installed ones, each by
/// `order`, then id. The early access line is the shipped campaigns' alone: a player's
/// campaign plays in full. A player's campaign that takes an id already listed, or does not
/// open, is left out with a note.
#[test]
fn player_campaigns_list_after_the_shipped_and_play_in_full() {
    let one_chapter = |order: Option<u32>, line: bool| {
        let mut steps = vec![json!({"kind": "chapter", "id": "c", "title": "C"})];
        if line {
            steps.push(json!({"kind": "earlyAccess", "id": "line"}));
        }
        let mut campaign = json!({"race": "red", "steps": steps});
        if let Some(order) = order {
            campaign["order"] = json!(order);
        }
        campaign
    };
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("campaign-format/installed");
    let _ = std::fs::remove_dir_all(&root);
    let (data, user) = (root.join("data"), root.join("user"));
    let shelve = |package: PathBuf, folder: &Path, name: &str| {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::rename(package, folder.join(format!("{name}.utcc"))).unwrap();
    };
    let shipped = data.join("base/campaigns");
    shelve(
        package("early", one_chapter(Some(2), true), &[]),
        &shipped,
        "early",
    );
    shelve(
        package("late", one_chapter(Some(1), false), &[]),
        &shipped,
        "late",
    );
    shelve(
        package("fan", one_chapter(Some(0), false), &[]),
        &user,
        "fan",
    );
    shelve(
        package("lined", one_chapter(None, true), &[]),
        &user,
        "lined",
    );
    let broken = package("broken", json!({"race": "red"}), &[]);
    shelve(broken, &user, "broken");
    // Two that take ids already listed: a shipped campaign's, and another player's.
    for (folder, id) in [("imposter", "early"), ("twin", "fan")] {
        let copy = package(folder, one_chapter(None, false), &[]);
        std::fs::write(
            copy.join("package.json"),
            json!({"format": 1, "id": id, "kind": "campaign", "name": "Copy", "version": "1.0.0"})
                .to_string(),
        )
        .unwrap();
        shelve(copy, &user, folder);
    }

    let player = campaign::package_folders(&user).unwrap();
    let installed = campaign::installed(&data, &player).unwrap_or_else(|e| panic!("{e}"));
    let listed: Vec<(&str, campaign::Origin)> = installed
        .campaigns
        .iter()
        .map(|c| (c.id(), c.origin))
        .collect();
    use campaign::Origin::{Player, Shipped};
    assert_eq!(
        listed,
        [
            ("late", Shipped),
            ("early", Shipped),
            ("fan", Player),
            ("lined", Player)
        ]
    );
    let early = &installed.campaigns[1].campaign;
    assert_eq!(early.early_access(), Some(1), "the shipped line stays");
    let lined = &installed.campaigns[3].campaign;
    assert_eq!(
        lined.early_access(),
        None,
        "a player's campaign plays in full"
    );
    assert_eq!(lined.steps.len(), 1);
    let notes: Vec<String> = installed.notes.iter().map(|n| n.to_string()).collect();
    let noted = |what: &str| notes.iter().filter(|n| n.contains(what)).count();
    assert_eq!(notes.len(), 4, "{notes:#?}");
    assert_eq!(
        noted("campaign early is already installed"),
        1,
        "{notes:#?}"
    );
    assert_eq!(noted("campaign fan is already installed"), 1, "{notes:#?}");
    assert_eq!(noted("plays without it"), 1, "{notes:#?}");
    assert_eq!(noted("broken"), 1, "{notes:#?}");
}
