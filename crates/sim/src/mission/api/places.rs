//! `Region` (the map's circles), `Doodad` (its scenery objects, D204) and `Vision.Reveal`.

use super::{Api, Arg, Args, Reply, one, seconds_to_ticks};

/// Scenery objects a search answers at most.
const MOST_DOODADS: usize = 100;
use crate::{
    entity::Milli,
    mission::{
        effect::MissionEffect,
        sandbox::{Handle, Kind, Scalar},
    },
};
use canopy_content::{map::Region, placement::Owner};

fn region_handle(id: &str) -> Scalar {
    Scalar::Handle(Handle::new(Kind::Region, id))
}

fn doodad_handle(id: &str) -> Scalar {
    Scalar::Handle(Handle::new(Kind::Doodad, id))
}

impl<'a> Api<'a> {
    fn region(&self, a: Arg) -> Result<&'a Region, String> {
        let id = a.region()?;
        self.script
            .region(id)
            .ok_or_else(|| format!("Unknown region: {id}"))
    }
}

pub fn region_get(api: &mut Api, a: &Args) -> Reply {
    let id = a.get(0).text()?;
    one(if api.script.region(id).is_some() {
        region_handle(id)
    } else {
        Scalar::Nil
    })
}

pub fn region_get_id(_: &mut Api, a: &Args) -> Reply {
    one(Scalar::String(a.get(0).region()?.to_string()))
}

pub fn region_get_center(api: &mut Api, a: &Args) -> Reply {
    let r = api.region(a.get(0))?;
    Ok(vec![
        Scalar::Integer(i64::from(r.x)),
        Scalar::Integer(i64::from(r.y)),
    ])
}

pub fn region_get_radius(api: &mut Api, a: &Args) -> Reply {
    one(Scalar::Number(api.region(a.get(0))?.radius))
}

pub fn region_has_point(api: &mut Api, a: &Args) -> Reply {
    let r = api.region(a.get(0))?;
    let (x, y) = (a.get(1).number()?, a.get(2).number()?);
    let (dx, dy) = (x - f64::from(r.x), y - f64::from(r.y));
    one(Scalar::Boolean(dx * dx + dy * dy <= r.radius * r.radius))
}

pub fn region_find_units(api: &mut Api, a: &Args) -> Reply {
    let id = a.get(0).region()?;
    api.find(a.get(1), None, Some(id))
}

pub fn doodad_get(api: &mut Api, a: &Args) -> Reply {
    let id = a.get(0).text()?;
    one(if api.script.doodads.contains_key(id) {
        doodad_handle(id)
    } else {
        Scalar::Nil
    })
}

/// Scenery objects by asset, nearest first within a circle, then by id.
pub fn doodad_find(api: &mut Api, a: &Args) -> Reply {
    let filter = a.get(0);
    let near = match filter.field("near").opt() {
        None => None,
        Some(near) => Some((
            near.field("x").number()?,
            near.field("y").number()?,
            near.field("radius").number()?,
        )),
    };
    let assets: Vec<&str> = match filter.field("assets").opt() {
        None => Vec::new(),
        Some(one) if one.text().is_ok() => vec![one.text()?],
        Some(list) => list.items()?.map(Arg::text).collect::<Result<_, _>>()?,
    };
    let limit = match filter.field("limit").opt() {
        None => MOST_DOODADS,
        Some(limit) => limit.integer()? as usize,
    };
    let mut found: Vec<(f64, &String)> = api
        .script
        .doodads
        .iter()
        .filter(|(_, d)| assets.is_empty() || assets.contains(&d.asset.as_str()))
        .filter_map(|(id, d)| match near {
            None => Some((0.0, id)),
            Some((x, y, r)) => {
                let dist = (crate::math::sq(d.x - x) + crate::math::sq(d.y - y)).sqrt();
                (dist <= r).then_some((dist, id))
            }
        })
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
    one(Scalar::List(
        found
            .into_iter()
            .take(limit)
            .map(|(_, id)| doodad_handle(id))
            .collect(),
    ))
}

/// A doodad of the map and whether it is hidden, this run's own changes first.
fn doodad<'a>(
    api: &Api<'a>,
    a: &Args,
) -> Result<(&'a crate::mission::script::Doodad, bool), String> {
    let id = a.get(0).doodad()?;
    let d = api
        .script
        .doodads
        .get(id)
        .ok_or_else(|| format!("No doodad {id}"))?;
    let hidden = api
        .effects
        .iter()
        .rev()
        .find_map(|e| match e {
            MissionEffect::Doodad { id: i, visible } if i == id => Some(!visible),
            _ => None,
        })
        .unwrap_or_else(|| api.state.hidden_doodads.contains(id));
    Ok((d, hidden))
}

pub fn doodad_get_position(api: &mut Api, a: &Args) -> Reply {
    let (d, _) = doodad(api, a)?;
    Ok(vec![Scalar::number(d.x), Scalar::number(d.y)])
}

pub fn doodad_get_asset(api: &mut Api, a: &Args) -> Reply {
    let (d, _) = doodad(api, a)?;
    one(Scalar::String(d.asset.clone()))
}

pub fn doodad_is_visible(api: &mut Api, a: &Args) -> Reply {
    let (_, hidden) = doodad(api, a)?;
    one(Scalar::Boolean(!hidden))
}

pub fn doodad_set_visible(api: &mut Api, a: &Args) -> Reply {
    doodad(api, a)?;
    api.effect(MissionEffect::Doodad {
        id: a.get(0).doodad()?.to_string(),
        visible: a.get(1).flag()?,
    })
}

/// An area shown to players for a while: everyone is every seated player (observers see
/// it all anyway).
pub fn vision_reveal(api: &mut Api, a: &Args) -> Reply {
    let audience = api.audience(a.get(0))?;
    let players: Vec<u8> = if audience.is_everyone() {
        api.script
            .teams
            .owners()
            .iter()
            .filter_map(|o| match o {
                Owner::Player(p) => Some(*p),
                Owner::Nobody => None,
            })
            .collect()
    } else {
        audience.named().to_vec()
    };
    let cell = f64::from(Milli::CELL);
    let (x, y) = (a.get(1).number()?, a.get(2).number()?);
    let radius = a.get(3).number()?;
    let ticks = seconds_to_ticks(a.get(4).number()?);
    let options = a.get(5);
    let detect = options.field("detect").opt().map(Arg::flag).transpose()? == Some(true);
    let ignore_terrain = options.field("terrain").opt().map(Arg::flag).transpose()? == Some(false);
    api.effect(MissionEffect::Reveal {
        players,
        point: Milli {
            x: (x * cell) as i32,
            y: (y * cell) as i32,
        },
        radius: (radius * cell) as u32,
        ticks,
        detect,
        ignore_terrain,
    })
}
