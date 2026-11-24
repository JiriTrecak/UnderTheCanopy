//! Hits as they show (old `ImpactEffects`, D46): a confirmed loss of health throws sparks
//! away from whoever swings at the body, and each melee blow that landed since the last
//! presentation throws dust along the swing and plays the striker's impact effect.

use super::{cells, presenter::Shown, presenter::Stage, selection, yaw};
use crate::effects::{EffectDirector, HitDust, Play, Spark};
use canopy_content::game::Kind;
use canopy_sim::{World, catalog::Catalog, combat::rules::Delivery, entity::EntityId, view::View};
use glam::Vec3;
use std::collections::BTreeMap;

/// A melee blow that lands this tick.
#[derive(Debug, Clone, Copy)]
struct Blow {
    /// The striker's facing on the ground (unit).
    direction: Vec3,
    power: f32,
    seed: u32,
    /// The striker's impact effect (`presentation.impactEffect`).
    effect: Option<usize>,
}

/// Who strikes whom this tick.
pub(super) struct Hits {
    /// Where the first released swing at each target comes from (cells).
    attackers: BTreeMap<EntityId, (f64, f64)>,
    /// Melee blows landed since the last presentation, by target.
    blows: BTreeMap<EntityId, Vec<Blow>>,
}

impl Hits {
    /// The swings of `view` and the melee blows landed after tick `since` (a view of tick
    /// `t` shows the steps before `t`, so a blow at its impact tick shows one tick later);
    /// each blow's impact sound plays now, at its target.
    pub fn of(
        stage: &mut Stage<'_>,
        world: &World,
        view: &View,
        catalog: &Catalog,
        since: u32,
    ) -> Self {
        let tick = view.tick;
        let mut attackers: BTreeMap<EntityId, (f64, f64)> = BTreeMap::new();
        for a in &view.entities {
            if let Some(attack) = a.combat.as_ref().and_then(|c| c.attack.as_ref())
                && attack.released
                && let Some(target) = attack.target
            {
                attackers
                    .entry(target)
                    .or_insert_with(|| cells(a.public.position));
            }
        }
        let content = &stage.shared.content;
        let senses = world.senses();
        let mut blows: BTreeMap<EntityId, Vec<Blow>> = BTreeMap::new();
        for a in view.entities.iter().filter(|a| !a.remembered) {
            if let Some(attack) = a.combat.as_ref().and_then(|c| c.attack.as_ref())
                && attack.released
                && attack.impact >= since
                && attack.impact < tick
                && let Some(target) = attack.target
                && senses
                    .combat
                    .weapon(a.definition())
                    .is_some_and(|w| matches!(w.delivery, Delivery::Melee))
            {
                let d = catalog.get(a.definition());
                let facing = yaw(a.public.rotation);
                let scale = d.model_scale.unwrap_or(1.0) as f32;
                let look = content.look(d.id.as_str());
                let effect = look
                    .and_then(|l| l.impact_effect.as_ref())
                    .and_then(|e| stage.effects.find(e.as_str()));
                if let Some(sounds) = look.and_then(|l| l.sounds.as_deref())
                    && let Some(t) = view.entity(target)
                {
                    let (x, z) = cells(t.public.position);
                    crate::sounds::of_moment(
                        stage.sounds,
                        sounds,
                        canopy_content::sounds::Moment::Impact,
                        [x as f32, z as f32],
                    );
                }
                blows.entry(target).or_default().push(Blow {
                    direction: Vec3::new(facing.sin(), 0.0, facing.cos()),
                    power: scale * if d.is_hero() { 1.2 } else { 1.0 },
                    seed: a.id().0.wrapping_mul(0x9e37_79b1) ^ attack.started,
                    effect,
                });
            }
        }
        Self { attackers, blows }
    }

    /// Unit or building `s`, standing at `position` facing `rotation_y`, lost health this
    /// tick: sparks fly away from its attacker, and dust where each melee blow landed, on
    /// the struck body's near side about waist high, blown along the striker's swing.
    pub fn strike(
        &self,
        effects: &mut EffectDirector,
        s: &Shown<'_>,
        position: Vec3,
        rotation_y: f32,
        tick: u32,
    ) {
        let (id, building) = (s.e.id(), s.d.kind == Kind::Building);
        let (x, z) = cells(s.e.public.position);
        let angle = self.attackers.get(&id).map_or(rotation_y, |&(ax, az)| {
            ((x - ax) as f32).atan2((z - az) as f32)
        });
        let lift = if building { 0.85 } else { 0.55 * s.visual };
        effects.spark(Spark {
            entity: id.0,
            position: position + Vec3::Y * lift,
            tick: f64::from(tick),
            angle,
            power: if s.d.is_hero() { 0.7 } else { 0.5 },
        });
        let Some(blows) = self.blows.get(&id) else {
            return;
        };
        let [radius, height] = selection(s);
        let lift = if building {
            0.45
        } else {
            (height * 0.35).clamp(0.2, 0.8)
        };
        // At the body's edge facing the striker.
        let near = if building { radius * 0.8 } else { radius * 0.9 };
        for blow in blows {
            let at = position - blow.direction * near + Vec3::Y * lift;
            effects.hit_dust(HitDust {
                position: at,
                tick: f64::from(tick),
                direction: blow.direction,
                lift,
                power: blow.power,
                seed: blow.seed,
            });
            if let Some(effect) = blow.effect {
                effects.play(Play {
                    effect,
                    tick: f64::from(tick),
                    seed: blow.seed,
                    at,
                    from: Some(at - blow.direction),
                    radius: None,
                });
            }
        }
    }
}
