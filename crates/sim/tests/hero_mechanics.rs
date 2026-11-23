//! The mechanics the forest heroes needed (D215): lines that stop at the first unit, pulls
//! over time, distance scales, cones and strips, random picks, ranked conditions and
//! counts, cooldown changes and freezes, fear, rewinds, damage from behind, backstabs,
//! misses, innate and permanent statuses, released and expired triggers, damage
//! thresholds, returning chains, walls and channel-bound summons. Test-owned content only.

mod abilities_fixture;

use abilities_fixture::*;
use canopy_sim::abilities::EventKind;
use serde_json::{Value, json};

/// Everyone holds position. A cast order ends a hold, so the spell tests also keep their
/// fighters beyond each other's aggro range (12 cells): only the spells touch anyone.
fn hold(ids: &[u32]) -> Vec<(u32, u8, Value)> {
    let mut out = Vec::new();
    for &id in ids {
        let player = if id == 1 { 1 } else { 2 };
        out.push((0, player, json!({"type": "hold", "actors": [id]})));
    }
    out
}

fn with_commands(
    mut base: Vec<(u32, u8, Value)>,
    more: Vec<(u32, u8, Value)>,
) -> Vec<(u32, u8, Value)> {
    base.extend(more);
    base
}

fn distance(a: canopy_sim::entity::Milli, b: canopy_sim::entity::Milli) -> f64 {
    let (dx, dy) = (f64::from(a.x - b.x), f64::from(a.y - b.y));
    (dx * dx + dy * dy).sqrt() / 1000.0
}

fn line(id: &str, max_targets: Option<u32>, retention: Option<u32>, ops: Value) -> Value {
    let mut a = spell(id, "point", &["enemy"], 14, 0, 10, 0, 2, ops);
    let mut delivery = json!({"kind": "line", "speed": 40, "length": 14, "width": 0.8});
    if let Some(m) = max_targets {
        delivery["maxTargets"] = json!(m);
    }
    if let Some(r) = retention {
        delivery["retentionPermille"] = json!(r);
    }
    a["delivery"] = delivery;
    a
}

#[test]
fn a_hook_stops_at_the_first_unit_and_drags_it_home_over_time() {
    let mut spec = Spec::default();
    spec.abilities.push(line(
        "ability.test.hook",
        Some(1),
        None,
        json!([
            {"op": "damage", "target": "target", "amount": 10, "damageType": "spell"},
            {"op": "pull", "target": "target", "amount": 1200, "toward": "caster", "minDistance": 1.5, "durationTicks": 12}
        ]),
    ));
    spec.hero.push(bind("hook", "ability.test.hook", 1));
    let script = Script::new(
        "hook",
        spec,
        vec![
            placed("a", "unit.hero", 100.0, 100.0, 1),
            placed("b", "unit.caster", 106.0, 100.0, 2),
            placed("c", "unit.caster", 110.0, 100.0, 2),
        ],
        50,
        with_commands(
            hold(&[1, 2, 3]),
            vec![(5, 1, cast_at_point(1, "hook", 112, 100))],
        ),
    );
    let played = script.play();
    assert_eq!(
        played.at(EventKind::Damaged, "b").len(),
        1,
        "{}",
        played.dump()
    );
    assert!(
        played.at(EventKind::Damaged, "c").is_empty(),
        "the hook stopped at b"
    );
    assert_eq!(
        played.at(EventKind::Impact, "b").len(),
        1,
        "a stopping line reports its catch"
    );
    let near = distance(played.entity("a").position, played.entity("b").position);
    assert!(
        (1.4..=2.2).contains(&near),
        "dragged to the hook's foot: {near}"
    );
    assert_eq!(
        played.entity("c").position.x,
        110_000,
        "the unit behind stays"
    );
    // Mid-drag the save carries the motion, and the match ends the same.
    let reloaded = script.play_reloading(Some(14));
    assert_eq!(reloaded.prints, played.prints);
}

#[test]
fn a_moving_unit_cannot_act_until_its_motion_ends() {
    let mut spec = Spec::default();
    spec.abilities.push(spell(
        "ability.test.shove",
        "unit",
        &["enemy"],
        8,
        0,
        10,
        0,
        2,
        json!([{"op": "pull", "target": "target", "amount": 600, "toward": "caster", "away": true, "durationTicks": 30}]),
    ));
    spec.abilities[0]["targeting"]["range"] = json!(20);
    spec.hero.push(bind("shove", "ability.test.shove", 1));
    let at = |ticks: u32| {
        let played = Script::new(
            "shove",
            spec.clone(),
            vec![
                placed("a", "unit.hero", 100.0, 100.0, 1),
                placed("b", "unit.caster", 114.0, 100.0, 2),
            ],
            ticks,
            with_commands(hold(&[1, 2]), vec![(5, 1, cast(1, "shove", 2))]),
        )
        .play();
        let b = played.entity("b");
        (
            b.position.x,
            canopy_sim::abilities::statuses::stunned(played.world.catalog(), b),
        )
    };
    let (mid, stunned) = at(20);
    assert!(stunned, "held while it slides");
    assert!(mid > 114_000 && mid < 120_000, "part of the way: {mid}");
    let (end, stunned) = at(60);
    assert!(!stunned, "free again");
    assert_eq!(end, 120_000, "six world units away");
}

#[test]
fn a_stun_grows_with_the_distance_the_arrow_flew_and_a_falling_line_weakens() {
    let mut spec = Spec::default();
    spec.abilities.push(line(
        "ability.test.arrow",
        Some(1),
        None,
        json!([{"op": "status", "target": "target", "id": "stun", "amount": 4, "polarity": "negative",
            "dispel": true, "stun": true, "scale": {"source": "distance", "permille": 10000}}]),
    ));
    spec.abilities.push(line(
        "ability.test.gust",
        None,
        Some(500),
        json!([{"op": "damage", "target": "target", "amount": 40, "damageType": "spell"}]),
    ));
    spec.hero.push(bind("arrow", "ability.test.arrow", 1));
    spec.hero.push(bind("gust", "ability.test.gust", 1));
    let stun = |x: f64| {
        let played = Script::new(
            "arrow",
            spec.clone(),
            vec![
                placed("a", "unit.hero", 100.0, 100.0, 1),
                placed("b", "unit.caster", x, 100.0, 2),
            ],
            40,
            with_commands(
                hold(&[1, 2]),
                vec![(2, 1, cast_at_point(1, "arrow", 114, 100))],
            ),
        )
        .play();
        played.at(EventKind::StatusApplied, "b")[0]
            .duration_ticks
            .expect("duration")
    };
    let (near, far) = (stun(104.0), stun(112.0));
    assert!((40..=48).contains(&near), "4 + 10 a world unit: {near}");
    assert!((120..=128).contains(&far), "{far}");
    let played = Script::new(
        "gust",
        spec,
        vec![
            placed("a", "unit.hero", 100.0, 100.0, 1),
            placed("b", "unit.caster", 104.0, 100.0, 2),
            placed("c", "unit.caster", 106.0, 100.0, 2),
            placed("d", "unit.caster", 108.0, 100.0, 2),
        ],
        40,
        with_commands(
            hold(&[1, 2, 3, 4]),
            vec![(2, 1, cast_at_point(1, "gust", 114, 100))],
        ),
    )
    .play();
    let dealt: Vec<i64> = ["b", "c", "d"]
        .iter()
        .map(|p| played.at(EventKind::Damaged, p)[0].amount.unwrap_or(0))
        .collect();
    assert_eq!(dealt, [40, 20, 10], "each victim gets half the one before");
}

#[test]
fn cones_strips_and_random_picks_choose_their_recipients() {
    let mut spec = Spec::default();
    let query = |extra: Value| {
        let mut q = json!({"center": "caster", "radius": 9, "relations": ["enemy"]});
        for (k, v) in extra.as_object().expect("object") {
            q[k] = v.clone();
        }
        q
    };
    let mut fan = spell(
        "ability.test.fan",
        "point",
        &["enemy"],
        12,
        0,
        10,
        0,
        2,
        json!([
            {"op": "damage", "target": "target", "query": query(json!({"arcDegrees": 60})), "amount": 5, "damageType": "spell"},
            {"op": "damage", "target": "target", "query": query(json!({"width": 1})), "amount": 7, "damageType": "spell"},
            {"op": "damage", "target": "target", "query": query(json!({"order": "random", "maxTargets": 1})), "amount": 3, "damageType": "spell"}
        ]),
    );
    fan["targeting"]["radius"] = json!(1);
    spec.abilities.push(fan);
    spec.hero.push(bind("fan", "ability.test.fan", 1));
    let play = || {
        Script::new(
            "fan",
            spec.clone(),
            vec![
                placed("a", "unit.hero", 100.0, 100.0, 1),
                placed("b", "unit.caster", 106.0, 100.0, 2),
                placed("c", "unit.caster", 100.0, 106.0, 2),
                placed("d", "unit.caster", 94.0, 100.0, 2),
                placed("e", "unit.caster", 106.0, 103.0, 2),
            ],
            20,
            with_commands(
                hold(&[1, 2, 3, 4, 5]),
                vec![(2, 1, cast_at_point(1, "fan", 110, 100))],
            ),
        )
        .play()
    };
    let played = play();
    let amounts = |p: &str| -> Vec<i64> {
        played
            .at(EventKind::Damaged, p)
            .iter()
            .filter_map(|e| e.amount)
            .filter(|&a| a != 3)
            .collect()
    };
    assert_eq!(amounts("b"), [5, 7], "ahead: cone and strip");
    assert_eq!(amounts("e"), [5], "inside the cone, off the strip");
    assert!(
        amounts("c").is_empty() && amounts("d").is_empty(),
        "beside and behind"
    );
    let picked = |p: &Played| -> Vec<String> {
        ["b", "c", "d", "e"]
            .iter()
            .filter(|n| {
                p.at(EventKind::Damaged, n)
                    .iter()
                    .any(|e| e.amount == Some(3))
            })
            .map(|n| n.to_string())
            .collect()
    };
    assert_eq!(picked(&played).len(), 1, "one random victim");
    assert_eq!(picked(&played), picked(&play()), "the same one every time");
}

#[test]
fn a_ranked_threshold_executes_and_the_kill_resets_the_cooldown() {
    let mut spec = Spec::default();
    let mut cull = spell(
        "ability.test.cull",
        "unit",
        &["enemy"],
        8,
        0,
        400,
        0,
        2,
        json!([
            {"op": "branch",
                "condition": {"kind": "resource", "of": "target", "resource": "health", "measure": "current",
                    "comparison": "lte", "value": {"rankParameter": "threshold"}},
                "then": [{"op": "damage", "target": "target", "amount": 1000, "damageType": "spell", "record": "culled"}],
                "else": [{"op": "damage", "target": "target", "amount": 10, "damageType": "spell", "record": "hurt"}]},
            {"op": "branch",
                "condition": {"kind": "result", "id": "culled", "stat": "kills", "comparison": "gte", "value": 1},
                "then": [{"op": "cooldown", "target": "caster", "amount": 144000, "scope": "ability"}],
                "else": [{"op": "cooldown", "target": "caster", "amount": 0, "scope": "ability"}]}
        ]),
    );
    cull["ranks"] = json!([{"threshold": 60}]);
    cull["targeting"]["range"] = json!(20);
    spec.abilities.push(cull);
    spec.hero.push(bind("cull", "ability.test.cull", 1));
    let played = Script::new(
        "cull",
        spec,
        vec![
            placed("a", "unit.hero", 100.0, 100.0, 1),
            placed("b", "unit.caster", 114.0, 100.0, 2),
            placed("c", "unit.caster", 100.0, 114.0, 2),
        ],
        60,
        with_commands(
            hold(&[1, 2, 3]),
            vec![
                (5, 1, cast(1, "cull", 2)),
                (20, 1, cast(1, "cull", 3)),
                (40, 1, cast(1, "cull", 3)),
            ],
        ),
    )
    .set(0, "b", json!({"hp": 55}))
    .play();
    assert!(!played.alive("b"), "below the line: dead");
    assert_eq!(
        played.at(EventKind::Damaged, "c").len(),
        1,
        "the kill made it ready again; above the line one blow, then the cooldown holds"
    );
    let tick = played.world.state().tick;
    let a = played.entity("a").caster.as_ref().expect("caster");
    assert!(
        a.cooldowns.values().any(|&ready| ready > tick + 300),
        "the second cull cools down"
    );
}

#[test]
fn counting_conditions_branch_on_what_stands_behind_the_target() {
    let mut spec = Spec::default();
    let stun = |amount: u32| {
        json!({"op": "status", "target": "target", "id": format!("bound{amount}"), "amount": amount,
            "polarity": "negative", "dispel": true, "stun": true})
    };
    let behind = json!({"center": "target", "radius": 5, "relations": ["enemy"], "arcDegrees": 60, "excludePrimary": true});
    spec.abilities.push(spell(
        "ability.test.snare",
        "unit",
        &["enemy"],
        10,
        0,
        10,
        0,
        2,
        json!([{"op": "branch",
            "condition": {"kind": "count", "query": behind, "comparison": "gte", "value": 1},
            "then": [stun(100)], "else": [stun(20)]}]),
    ));
    spec.hero.push(bind("snare", "ability.test.snare", 1));
    let bound = |others: Vec<Value>| {
        let mut entities = vec![
            placed("a", "unit.hero", 100.0, 100.0, 1),
            placed("b", "unit.caster", 105.0, 100.0, 2),
        ];
        let n = 2 + others.len() as u32;
        entities.extend(others);
        let ids: Vec<u32> = (1..=n).collect();
        let played = Script::new(
            "snare",
            spec.clone(),
            entities,
            20,
            with_commands(hold(&ids), vec![(2, 1, cast(1, "snare", 2))]),
        )
        .play();
        played.at(EventKind::StatusApplied, "b")[0].duration_ticks
    };
    assert_eq!(bound(vec![]), Some(20), "nothing behind");
    assert_eq!(
        bound(vec![placed("c", "unit.caster", 108.0, 100.0, 2)]),
        Some(100)
    );
    assert_eq!(
        bound(vec![placed("c", "unit.caster", 105.0, 104.0, 2)]),
        Some(20),
        "beside it is not behind it"
    );
}

#[test]
fn frozen_cooldowns_stand_still_and_fear_runs_from_its_source() {
    let mut spec = Spec::default();
    spec.abilities.push(spell(
        "ability.test.zap",
        "unit",
        &["enemy"],
        20,
        0,
        60,
        0,
        2,
        json!([{"op": "damage", "target": "target", "amount": 5, "damageType": "spell"}]),
    ));
    spec.abilities.push(spell(
        "ability.test.hours",
        "unit",
        &["enemy"],
        20,
        0,
        10,
        0,
        2,
        json!([
            {"op": "status", "target": "target", "id": "frozen", "amount": 40, "polarity": "negative", "dispel": true, "freezeCooldowns": true},
            {"op": "status", "target": "target", "id": "dread", "amount": 30, "polarity": "negative", "dispel": true, "fear": true}
        ]),
    ));
    spec.hero.push(bind("hours", "ability.test.hours", 1));
    spec.caster.push(bind("zap", "ability.test.zap", 1));
    let played = Script::new(
        "hours",
        spec,
        vec![
            placed("a", "unit.hero", 100.0, 100.0, 1),
            placed("b", "unit.caster", 114.0, 100.0, 2),
        ],
        50,
        with_commands(
            hold(&[1, 2]),
            vec![(2, 2, cast(2, "zap", 1)), (10, 1, cast(1, "hours", 2))],
        ),
    )
    .play();
    let zapped = played.at(EventKind::Damaged, "a")[0].tick;
    let tick = played.world.state().tick;
    let ready = *played
        .entity("b")
        .caster
        .as_ref()
        .expect("caster")
        .cooldowns
        .values()
        .next()
        .expect("cooldown");
    assert!(
        ready >= zapped + 60 + 35,
        "the zap's cooldown stood still about 40 ticks: ready {ready}, zapped {zapped}, now {tick}"
    );
    let fled = distance(played.entity("a").position, played.entity("b").position);
    assert!(fled > 16.5, "it ran: {fled}");
}

#[test]
fn a_rewind_heals_what_was_lost_lately_and_a_curse_echoes_it() {
    let mut spec = Spec::default();
    spec.abilities.push(spell(
        "ability.test.zap",
        "unit",
        &["enemy"],
        20,
        0,
        10,
        0,
        2,
        json!([{"op": "damage", "target": "target", "amount": 30, "damageType": "spell"}]),
    ));
    spec.abilities.push(spell(
        "ability.test.backstep",
        "self",
        &["ally"],
        0,
        0,
        10,
        0,
        2,
        json!([{"op": "heal", "target": "caster", "amount": 0,
            "scale": {"source": "caster", "stat": "damageTaken", "ticks": 40, "permille": 1000}}]),
    ));
    spec.hero.push(bind("backstep", "ability.test.backstep", 1));
    spec.caster.push(bind("zap", "ability.test.zap", 1));
    let played = Script::new(
        "rewind",
        spec,
        vec![
            placed("a", "unit.hero", 100.0, 100.0, 1),
            placed("b", "unit.caster", 114.0, 100.0, 2),
        ],
        120,
        with_commands(
            hold(&[1, 2]),
            vec![
                (2, 2, cast(2, "zap", 1)),
                (60, 2, cast(2, "zap", 1)),
                (80, 1, cast(1, "backstep", 1)),
            ],
        ),
    )
    .set(0, "a", json!({"hp": 300}))
    .play();
    let healed = played.at(EventKind::Healed, "a");
    assert_eq!(healed.len(), 1, "{}", played.dump());
    assert_eq!(healed[0].amount, Some(30), "only the second zap is recent");
}

#[test]
fn damage_from_behind_is_scaled_and_a_backstab_needs_the_back() {
    let mut spec = Spec::default();
    spec.abilities.push(spell(
        "ability.test.zap",
        "unit",
        &["enemy"],
        12,
        0,
        10,
        0,
        2,
        json!([{"op": "damage", "target": "target", "amount": 40, "damageType": "spell"}]),
    ));
    let mut spines = passive("ability.test.spines", json!([]));
    spines["combatModifiers"] =
        json!({"fromBehind": {"arcDegrees": 180, "damageTakenPermille": 500}});
    spec.abilities.push(spines);
    spec.hero.push(bind("spines", "ability.test.spines", 1));
    spec.caster.push(bind("zap", "ability.test.zap", 1));
    let taken = |caster_y: f64| {
        let played = Script::new(
            "spines",
            spec.clone(),
            vec![
                placed("a", "unit.hero", 100.0, 100.0, 1),
                placed("b", "unit.caster", 100.0, caster_y, 2),
            ],
            20,
            with_commands(hold(&[1, 2]), vec![(2, 2, cast(2, "zap", 1))]),
        )
        .set(0, "a", json!({"rotation": 0}))
        .play();
        played.at(EventKind::Damaged, "a")[0].amount
    };
    assert_eq!(taken(105.0), Some(40), "in front: all of it");
    assert_eq!(taken(95.0), Some(20), "behind: half");

    // A backstab: the bonus only from the victim's back, grown by the attacker's agility.
    let mut spec = Spec::default();
    let mut stab = passive("ability.test.stab", json!([]));
    stab["combatModifiers"] = json!({"attackBonus": {"amount": 5, "manaCost": 0, "weapon": "any",
        "fromBehindDegrees": 120, "scale": {"source": "mapStat", "of": "caster", "stat": "agi", "permille": 1000}}});
    spec.abilities.push(stab);
    spec.hero.push(bind("stab", "ability.test.stab", 1));
    let first_hit = |victim_rotation: i64| {
        // An unarmed victim keeps its facing while it is struck.
        let played = Script::new(
            "stab",
            spec.clone(),
            vec![
                placed("a", "unit.hero", 100.0, 100.0, 1),
                placed("b", "unit.worker", 100.0, 101.0, 2),
            ],
            40,
            vec![
                (0, 2, json!({"type": "hold", "actors": [2]})),
                (0, 1, json!({"type": "attack", "actors": [1], "target": 2})),
            ],
        )
        .set(0, "a", json!({"stats": {"agi": 20}}))
        .set(0, "b", json!({"rotation": victim_rotation}))
        .play();
        50 - played.hp("b")
    };
    // The hero stands south of its victim: behind one facing north (0), before one facing
    // south (180000). One blow lands 12, from behind 12 + 5 + 20 agility.
    assert_eq!(first_hit(0), 37, "a backstab");
    assert_eq!(first_hit(180_000), 12, "a plain blow");
}

#[test]
fn misses_and_true_strikes() {
    let mut spec = Spec::default();
    let mut blind = passive("ability.test.blind", json!([]));
    blind["combatModifiers"] = json!({"missPermille": 1000});
    let mut dodge = passive("ability.test.dodge", json!([]));
    dodge["combatModifiers"] = json!({"evasionPermille": 1000});
    let mut sure = passive("ability.test.sure", json!([]));
    sure["combatModifiers"] = json!({"trueStrike": true});
    spec.abilities.extend([blind, dodge, sure]);
    let fight = |hero: &[(&str, &str)], caster: &[(&str, &str)]| {
        let mut s = spec.clone();
        s.hero = hero.iter().map(|(b, a)| bind(b, a, 1)).collect();
        s.caster = caster.iter().map(|(b, a)| bind(b, a, 1)).collect();
        let played = Script::new(
            "miss",
            s,
            vec![
                placed("a", "unit.hero", 100.0, 100.0, 1),
                placed("b", "unit.caster", 101.0, 100.0, 2),
            ],
            120,
            vec![
                (0, 2, json!({"type": "hold", "actors": [2]})),
                (0, 1, json!({"type": "attack", "actors": [1], "target": 2})),
            ],
        )
        .play();
        150 - played.hp("b")
    };
    assert!(fight(&[], &[]) > 0);
    assert_eq!(
        fight(&[("blind", "ability.test.blind")], &[]),
        0,
        "every blow misses"
    );
    assert_eq!(
        fight(&[], &[("dodge", "ability.test.dodge")]),
        0,
        "every blow is evaded"
    );
    assert!(
        fight(
            &[("sure", "ability.test.sure")],
            &[("dodge", "ability.test.dodge")]
        ) > 0,
        "true strikes are not evaded"
    );
}

#[test]
fn innate_statuses_hold_while_learned_and_permanent_stacks_survive_death() {
    let mut spec = Spec::default();
    spec.abilities.push(spell(
        "ability.test.zap",
        "unit",
        &["enemy"],
        12,
        0,
        10,
        0,
        2,
        json!([{"op": "damage", "target": "target", "amount": 40, "damageType": "spell"}]),
    ));
    let mut hide = passive("ability.test.hide", json!([]));
    hide["innate"] = json!([{"op": "status", "target": "caster", "id": "hide", "amount": 0, "lifetime": "untilDeath",
        "polarity": "positive", "dispel": false, "damageTakenPermille": {"spell": 500}}]);
    spec.abilities.push(hide);
    spec.abilities.push(spell(
        "ability.test.harvest",
        "self",
        &["ally"],
        0,
        0,
        0,
        0,
        2,
        json!([{"op": "status", "target": "caster", "id": "souls", "amount": 0, "lifetime": "permanent",
            "polarity": "positive", "dispel": false, "modifiers": {"damage": 2},
            "stacking": {"max": 8, "scope": "ability", "lossOnDeathPermille": 500}}]),
    ));
    spec.hero.push(bind("hide", "ability.test.hide", 1));
    spec.hero.push(bind("harvest", "ability.test.harvest", 1));
    spec.caster.push(bind("zap", "ability.test.zap", 1));
    let played = Script::new(
        "innate",
        spec,
        vec![
            placed("a", "unit.hero", 100.0, 100.0, 1),
            placed("b", "unit.caster", 104.0, 100.0, 2),
        ],
        60,
        with_commands(
            hold(&[1, 2]),
            vec![
                (2, 1, cast(1, "harvest", 1)),
                (8, 1, cast(1, "harvest", 1)),
                (14, 1, cast(1, "harvest", 1)),
                (20, 2, cast(2, "zap", 1)),
                (40, 2, cast(2, "zap", 1)),
            ],
        ),
    )
    .set(30, "a", json!({"hp": 15}))
    .play();
    let hits: Vec<_> = played
        .at(EventKind::Damaged, "a")
        .iter()
        .filter_map(|e| e.amount)
        .collect();
    assert_eq!(hits[0], 20, "the innate hide halves spells");
    let a = played.entity("a");
    assert!(a.fallen, "the second zap felled it");
    let stacks: Vec<_> = a.statuses.iter().map(|s| s.stacks).collect();
    assert_eq!(
        stacks,
        [Some(1)],
        "three souls, half (rounded up) lost, the hide gone"
    );
}

#[test]
fn released_triggers_stack_and_damage_thresholds_count_up() {
    let mut spec = Spec::default();
    spec.abilities.push(spell(
        "ability.test.spark",
        "unit",
        &["enemy"],
        12,
        0,
        0,
        0,
        2,
        json!([{"op": "damage", "target": "target", "amount": 20, "damageType": "spell"}]),
    ));
    let mut kindle = passive("ability.test.kindle", json!([]));
    kindle["triggers"] = json!([{"id": "kindle", "event": "released", "operations": [
        {"op": "status", "target": "caster", "id": "fire", "amount": 400, "polarity": "positive", "dispel": true,
            "modifiers": {"moveSpeedPermille": 50}, "stacking": {"max": 4, "scope": "ability"}}]}]);
    let mut shell = passive("ability.test.shell", json!([]));
    shell["triggers"] = json!([{"id": "shell", "event": "damaged", "threshold": 30, "operations": [
        {"op": "mana", "target": "caster", "amount": 1}]}]);
    spec.abilities.extend([kindle, shell]);
    spec.hero.push(bind("spark", "ability.test.spark", 1));
    spec.hero.push(bind("kindle", "ability.test.kindle", 1));
    spec.caster.push(bind("shell", "ability.test.shell", 1));
    let played = Script::new(
        "kindle",
        spec,
        vec![
            placed("a", "unit.hero", 100.0, 100.0, 1),
            placed("b", "unit.caster", 104.0, 100.0, 2),
        ],
        40,
        with_commands(
            hold(&[1, 2]),
            vec![
                (2, 1, cast(1, "spark", 2)),
                (10, 1, cast(1, "spark", 2)),
                (18, 1, cast(1, "spark", 2)),
            ],
        ),
    )
    .play();
    let stacks: Vec<_> = played
        .entity("a")
        .statuses
        .iter()
        .map(|s| s.stacks)
        .collect();
    assert_eq!(stacks, [Some(3)], "a stack for each spell");
    assert_eq!(
        played.of(EventKind::ManaRestored).len(),
        1,
        "60 damage crosses a 30 threshold once and starts counting again"
    );
}

#[test]
fn an_expiring_poison_bursts_for_its_applier() {
    let mut spec = Spec::default();
    let mut venom = spell(
        "ability.test.venom",
        "unit",
        &["enemy"],
        20,
        0,
        10,
        0,
        2,
        json!([{"op": "status", "target": "target", "id": "venom", "amount": 20, "polarity": "negative", "dispel": true,
            "modifiers": {"moveSpeedPermille": -100}}]),
    );
    venom["triggers"] = json!([{"id": "burst", "event": "expired", "whileStatus": "venom", "executor": "statusSource",
        "operations": [{"op": "damage", "target": "target", "query": {"center": "point", "radius": 4, "relations": ["enemy"], "allowSelf": true},
            "amount": 25, "damageType": "spell"}]}]);
    spec.abilities.push(venom);
    spec.hero.push(bind("venom", "ability.test.venom", 1));
    let played = Script::new(
        "venom",
        spec,
        vec![
            placed("a", "unit.hero", 100.0, 100.0, 1),
            placed("b", "unit.caster", 114.0, 100.0, 2),
            placed("c", "unit.caster", 116.0, 100.0, 2),
        ],
        60,
        with_commands(hold(&[1, 2, 3]), vec![(2, 1, cast(1, "venom", 2))]),
    )
    .play();
    assert_eq!(played.hp("b"), 125, "{}", played.dump());
    assert_eq!(played.hp("c"), 125, "its neighbour too");
    assert_eq!(played.hp("a"), 300, "not the applier");
}

#[test]
fn a_returning_chain_bounces_back_and_forth() {
    let mut spec = Spec::default();
    let chain = |id: &str, repeat: bool| {
        let mut a = spell(
            id,
            "unit",
            &["enemy"],
            20,
            0,
            10,
            0,
            2,
            json!([{"op": "damage", "target": "target", "amount": 4, "damageType": "spell"}]),
        );
        a["delivery"] = json!({"kind": "chain", "bounces": 5, "radius": 6, "intervalTicks": 4,
            "retentionPermille": 1000, "repeatTargets": repeat});
        a
    };
    spec.abilities.push(chain("ability.test.once", false));
    spec.abilities.push(chain("ability.test.frost", true));
    spec.hero.push(bind("once", "ability.test.once", 1));
    spec.hero.push(bind("frost", "ability.test.frost", 1));
    let hits = |binding: &str| {
        let played = Script::new(
            "chain",
            spec.clone(),
            vec![
                placed("a", "unit.hero", 88.0, 100.0, 1),
                placed("b", "unit.caster", 101.0, 100.0, 2),
                placed("c", "unit.caster", 103.0, 100.0, 2),
            ],
            60,
            with_commands(hold(&[1, 2, 3]), vec![(2, 1, cast(1, binding, 2))]),
        )
        .play();
        (played.hp("b"), played.hp("c"))
    };
    assert_eq!(hits("once"), (146, 146), "each once");
    assert_eq!(hits("frost"), (138, 142), "b, c, b, c, b");
}

#[test]
fn a_wall_stands_in_a_line_and_a_channelled_ward_ends_with_its_channel() {
    let mut spec = Spec::default();
    spec.definitions.push(definition(
        "unit.stone",
        "unit",
        json!({"body": {"maxHp": 100, "armor": 0, "armorType": "armor.light"}, "supplyCost": 0, "vision": 2,
            "dimensions": {"radius": 0.4, "height": 1.5, "formationSpacing": 1.2}, "behaviors": {}}),
    ));
    let mut rift = spell(
        "ability.test.rift",
        "point",
        &["enemy"],
        12,
        0,
        10,
        0,
        2,
        json!([{"op": "summon", "target": "point", "amount": 4, "definition": "unit.stone", "durationTicks": 200,
            "replace": false, "radius": 8, "line": true}]),
    );
    rift["targeting"]["radius"] = json!(1);
    let mut ward = spell(
        "ability.test.ward",
        "point",
        &["enemy"],
        12,
        0,
        10,
        0,
        2,
        json!([{"op": "summon", "target": "point", "amount": 1, "definition": "unit.stone", "maxActive": 1,
            "replace": false, "radius": 1, "endsWithChannel": true}]),
    );
    ward["targeting"]["radius"] = json!(1);
    ward["cast"]["channel"] = json!({"waves": 4, "intervalTicks": 10});
    spec.abilities.extend([rift, ward]);
    spec.hero.push(bind("rift", "ability.test.rift", 1));
    spec.hero.push(bind("ward", "ability.test.ward", 1));
    let stones = |played: &Played| -> Vec<canopy_sim::entity::Milli> {
        let world = &played.world;
        let stone = world
            .catalog()
            .find("unit.stone")
            .expect("stone definition");
        world
            .state()
            .entities
            .iter()
            .filter(|e| e.definition == stone && e.hp.is_some_and(|hp| hp > 0))
            .map(|e| e.position)
            .collect()
    };
    let played = Script::new(
        "rift",
        spec.clone(),
        vec![placed("a", "unit.hero", 100.0, 100.0, 1)],
        10,
        with_commands(hold(&[1]), vec![(2, 1, cast_at_point(1, "rift", 110, 100))]),
    )
    .play();
    let wall = stones(&played);
    assert_eq!(wall.len(), 4);
    assert!(
        wall.iter()
            .all(|p| (p.y - 100_000).abs() <= 1000 && p.x > 100_000 && p.x <= 109_000),
        "along the line toward the aim: {wall:?}"
    );
    let ward = |ticks: u32| {
        stones(
            &Script::new(
                "ward",
                spec.clone(),
                vec![placed("a", "unit.hero", 100.0, 100.0, 1)],
                ticks,
                with_commands(hold(&[1]), vec![(2, 1, cast_at_point(1, "ward", 104, 100))]),
            )
            .play(),
        )
        .len()
    };
    assert_eq!(ward(20), 1, "while channelling");
    assert_eq!(ward(80), 0, "gone with the channel");
}

#[test]
fn a_blink_strike_lands_behind_its_target() {
    let mut spec = Spec::default();
    spec.abilities.push(spell(
        "ability.test.step",
        "unit",
        &["enemy"],
        12,
        0,
        10,
        0,
        2,
        json!([{"op": "teleport", "target": "caster", "amount": 3, "destination": "target",
            "preserveOffset": false, "behind": true}]),
    ));
    spec.hero.push(bind("step", "ability.test.step", 1));
    let played = Script::new(
        "step",
        spec,
        vec![
            placed("a", "unit.hero", 100.0, 100.0, 1),
            placed("b", "unit.caster", 108.0, 100.0, 2),
        ],
        10,
        with_commands(hold(&[1, 2]), vec![(2, 1, cast(1, "step", 2))]),
    )
    // Facing east, its back is to the west... and the hero comes in from the west, so
    // face it north to tell "behind" from "nearest".
    .set(0, "b", json!({"rotation": 0}))
    .play();
    let (a, b) = (played.entity("a").position, played.entity("b").position);
    assert!(
        a.y < b.y - 500,
        "south of a victim facing north: {a:?} {b:?}"
    );
}

#[test]
fn an_active_spell_keeps_its_passive_half_and_hides_from_enemy_minimaps() {
    let mut spec = Spec::default();
    let mut haze = spell(
        "ability.test.haze",
        "self",
        &["ally"],
        0,
        0,
        10,
        0,
        2,
        json!([{"op": "status", "target": "caster", "id": "unseen", "amount": 40, "polarity": "positive",
            "dispel": false, "minimapHidden": true}]),
    );
    haze["innate"] = json!([{"op": "status", "target": "caster", "id": "blur", "amount": 0, "lifetime": "untilDeath",
        "polarity": "positive", "dispel": false, "combatModifiers": {"evasionPermille": 1000}}]);
    spec.abilities.push(haze);
    spec.hero.push(bind("haze", "ability.test.haze", 1));
    let played = Script::new(
        "haze",
        spec,
        vec![placed("a", "unit.hero", 100.0, 100.0, 1)],
        20,
        with_commands(hold(&[1]), vec![(5, 1, cast(1, "haze", 1))]),
    )
    .play();
    let world = &played.world;
    let a = played.entity("a");
    let names: Vec<_> = a
        .statuses
        .iter()
        .map(|s| world.catalog().spells.status(s.key).name.clone())
        .collect();
    assert_eq!(
        names,
        ["blur", "unseen"],
        "the passive half from the start, the active on use"
    );
    assert!(canopy_sim::abilities::statuses::minimap_hidden(
        world.catalog(),
        a,
        world.state().tick
    ));
}
