//! The observer panel's rows (old `observerStats`): every player's colony, units, heroes
//! and production, read from the whole state, with the observers' counts.

use canopy_content::placement::Owner;
use canopy_sim::World;

/// A hero in the observer panel (old `ObserverPlayerStats.heroes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeroStats {
    pub id: u32,
    pub definition: canopy_sim::catalog::Def,
    pub level: u32,
    pub status: HeroStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeroStatus {
    Alive,
    Fallen,
    /// Fallen and queued for revival at a building.
    Reviving,
}

impl HeroStatus {
    /// The status as players read it.
    pub fn label(self) -> String {
        match self {
            Self::Alive => tr!("hud.hero-status-alive"),
            Self::Fallen => tr!("hud.hero-status-fallen"),
            Self::Reviving => tr!("hud.hero-status-reviving"),
        }
    }
}

/// One player's row of the observer panel (old `observerStats`): the colony's goods,
/// supply and population, and the counts the old panel made from the whole state
/// (units inside buildings included, fallen heroes excluded).
#[derive(Debug, Clone, PartialEq)]
pub struct ColonyStats {
    pub player: u8,
    pub colony: canopy_sim::economy::view::Colony,
    pub units: u32,
    pub workers: u32,
    pub army: u32,
    /// By id.
    pub heroes: Vec<HeroStats>,
    /// Living buildings, finished or not.
    pub buildings: u32,
    /// What the living army units cost to make, all goods added up.
    pub army_value: u32,
    /// What the player's buildings are making or researching now.
    pub production: Vec<Producing>,
    /// The observers' counts (income, gathered, lost, killed), when kept.
    pub tally: crate::replay::tally::PlayerTally,
    /// Deliveries per minute by good, in the colony's goods order.
    pub income: Vec<u32>,
    /// Seconds of match time the income has sampled (at most 60).
    pub sampled: u32,
}

/// One kind of thing in production: a unit trained, research, an upgrade, a revival.
#[derive(Debug, Clone, PartialEq)]
pub struct Producing {
    /// Icon asset.
    pub icon: String,
    pub name: String,
    pub count: u32,
    /// The furthest progress among them, 0–1, when one is under way.
    pub progress: Option<f32>,
}

/// What `player`'s buildings are making now, the furthest along first.
fn production(world: &World, player: u8) -> Vec<Producing> {
    use canopy_content::game::Creation;
    use canopy_sim::economy::lane::Item;
    let state = world.state();
    let catalog = world.catalog();
    let content = &catalog.content;
    let mut out: Vec<Producing> = Vec::new();
    let mut add = |icon: &str, name: &str, progress: Option<f32>| match out
        .iter_mut()
        .find(|p| p.name == name)
    {
        Some(p) => {
            p.count += 1;
            if let Some(v) = progress {
                p.progress = Some(p.progress.map_or(v, |w| w.max(v)));
            }
        }
        None => out.push(Producing {
            icon: icon.to_owned(),
            name: name.to_owned(),
            count: 1,
            progress,
        }),
    };
    for e in state.entities.iter() {
        if e.owner != Owner::Player(player) || !e.alive() {
            continue;
        }
        let d = catalog.get(e.definition);
        let upgrade = e.upgrade.as_ref().zip(d.upgrade.as_ref());
        // One queue per building (D72): only its first item is under way, and none while
        // it upgrades.
        for (i, item) in canopy_sim::economy::lane::of(e).into_iter().enumerate() {
            let working = i == 0 && upgrade.is_none();
            let fraction = |done: u32, total: u32| {
                working.then(|| (done as f32 / total.max(1) as f32).clamp(0.0, 1.0))
            };
            match item {
                Item::Training(q) => {
                    let od = catalog.get(q.definition);
                    let total = od.creation.as_ref().map_or(1, |c| match c {
                        Creation::Train { work_ticks, .. }
                        | Creation::Construct { work_ticks, .. }
                        | Creation::Harvest { work_ticks, .. }
                        | Creation::Plant { work_ticks, .. } => *work_ticks,
                    });
                    let progress = e
                        .production
                        .as_ref()
                        .and_then(|p| p.active.as_ref())
                        .filter(|a| a.queue == Some(q.id))
                        .and_then(|a| fraction(a.progress, total));
                    add(od.icon.as_str(), &od.name, progress);
                }
                Item::Research(entry) => {
                    let rule = content.rules.research.get(entry.id.as_str());
                    add(
                        rule.map_or("", |x| x.icon.as_str()),
                        rule.map_or(entry.id.as_str(), |x| x.name.as_str()),
                        fraction(entry.progress, rule.map_or(1, |x| x.work_ticks)),
                    );
                }
                Item::Revival(r) => {
                    let hero = state
                        .entities
                        .get(r.hero)
                        .map(|h| catalog.get(h.definition));
                    let total = d.behaviors.revival.as_ref().map_or(1, |policy| {
                        canopy_sim::economy::revival::terms(policy, r.level).1
                    });
                    add(
                        hero.map_or("", |h| h.icon.as_str()),
                        &match hero {
                            Some(h) => tr!("hud.revive-named", name = &h.name),
                            None => tr!("hud.revive-hero"),
                        },
                        fraction(r.progress, total),
                    );
                }
            }
        }
        if let Some((up, rule)) = upgrade {
            let target = content.definition(rule.target.as_str());
            add(
                target.map_or("", |t| t.icon.as_str()),
                &tr!(
                    "hud.upgrade-named",
                    name = target.map_or("", |t| t.name.as_str())
                ),
                Some((up.progress as f32 / rule.work_ticks.max(1) as f32).clamp(0.0, 1.0)),
            );
        }
    }
    out.sort_by(|a, b| {
        b.progress
            .unwrap_or(-1.0)
            .total_cmp(&a.progress.unwrap_or(-1.0))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

/// Every slot's row of the observer panel (observers only: it reads the whole state),
/// with the observers' counts from `tally`.
pub fn colonies_with(
    world: &World,
    tally: Option<&crate::replay::tally::Tally>,
) -> Vec<ColonyStats> {
    use canopy_content::game::SelectionClass;
    let state = world.state();
    let catalog = world.catalog();
    let reviving: std::collections::BTreeSet<canopy_sim::entity::EntityId> = state
        .entities
        .iter()
        .filter(|e| e.alive())
        .flat_map(|e| {
            e.revival
                .iter()
                .flat_map(|r| r.queue.iter().map(|q| q.hero))
        })
        .collect();
    let mut rows: Vec<ColonyStats> = world
        .setup()
        .slots
        .iter()
        .map(|s| ColonyStats {
            player: s.player,
            colony: canopy_sim::economy::view::colony(
                state,
                catalog,
                world.economy(),
                Owner::Player(s.player),
            ),
            units: 0,
            workers: 0,
            army: 0,
            heroes: Vec::new(),
            buildings: 0,
            army_value: 0,
            production: production(world, s.player),
            tally: tally
                .and_then(|t| t.players.get(&s.player).cloned())
                .unwrap_or_default(),
            income: Vec::new(),
            sampled: tally.map_or(0, |t| t.sampled_seconds()),
        })
        .collect();
    rows.sort_by_key(|r| r.player);
    for e in state.entities.iter() {
        let Owner::Player(player) = e.owner else {
            continue;
        };
        let Some(row) = rows.iter_mut().find(|r| r.player == player) else {
            continue;
        };
        let d = catalog.get(e.definition);
        let living = e.alive();
        if e.unit.is_none() {
            if living && d.kind == canopy_content::game::Kind::Building {
                row.buildings += 1;
            }
            continue;
        }
        if living {
            row.units += 1;
            if d.behaviors.work.is_some() {
                row.workers += 1;
            }
            if d.selection_class == Some(SelectionClass::Army) {
                row.army += 1;
                row.army_value += crate::replay::tally::value(world, e.definition);
            }
        }
        if d.is_hero() && (living || e.fallen) {
            row.heroes.push(HeroStats {
                id: e.id.0,
                definition: e.definition,
                level: canopy_sim::stats::level(catalog, e),
                status: if living {
                    HeroStatus::Alive
                } else if reviving.contains(&e.id) {
                    HeroStatus::Reviving
                } else {
                    HeroStatus::Fallen
                },
            });
        }
    }
    for row in &mut rows {
        row.heroes.sort_by_key(|h| h.id);
        if let Some(t) = tally {
            row.income = row
                .colony
                .goods
                .iter()
                .map(|g| t.per_minute(row.player, g.item.as_str()))
                .collect();
        }
    }
    rows
}
