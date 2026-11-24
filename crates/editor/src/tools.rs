//! The editor's tools, one table ([`TOOLS`]): what an agent over MCP and the editor's own
//! assistant can call. Each row is the whole tool — its name, description and argument
//! schema (what MCP lists and the assistant offers), when it answers and so how long a
//! caller waits, whether the assistant asks the user first, and the shell's answer. The
//! server (`mcp.rs`), the assistant (`assistant/`), the shell's dispatch
//! (`shell/serve.rs`), the server's instructions and the assistant's prompt all read it,
//! so a new tool is one row here plus its answer.

use crate::campaign::tools as campaign;
use crate::document::Command;
use crate::shell::Shell;
use crate::shell::maps::args as maps;
use crate::{images, sound};
use rmcp::handler::server::common::{schema_for_empty_input, schema_for_type};
use rmcp::model::JsonObject;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

/// Where a tool's answer goes.
pub type Reply = tokio::sync::oneshot::Sender<Result<Value, String>>;

/// One tool.
pub struct Spec {
    pub name: &'static str,
    pub group: Group,
    pub timing: Timing,
    /// Whether the assistant asks the user before running a call with these arguments:
    /// the tool writes files at once or spends money.
    pub approval: fn(&Value) -> bool,
    pub description: &'static str,
    /// The arguments' JSON Schema.
    pub schema: fn() -> Arc<JsonObject>,
    /// Answers a call on the editor's thread: at once, or later from a thread of its own
    /// ([`Timing::Later`]).
    pub run: fn(&mut Shell, Value, Reply),
}

/// What a tool works on, for the server's instructions and the assistant's prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Documents,
    Maps,
    Campaigns,
    Sounds,
    Assets,
    Trying,
    Repository,
}

impl Group {
    const ALL: [Group; 7] = [
        Group::Documents,
        Group::Maps,
        Group::Campaigns,
        Group::Sounds,
        Group::Assets,
        Group::Trying,
        Group::Repository,
    ];

    fn label(self) -> &'static str {
        match self {
            Group::Documents => "Documents",
            Group::Maps => "Maps (the block editor's tools)",
            Group::Campaigns => "Campaigns, outlines and their pictures",
            Group::Sounds => "Sounds",
            Group::Assets => "Assets",
            Group::Trying => "Trying things",
            Group::Repository => "The repository's skills and docs",
        }
    }
}

/// When a tool answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timing {
    /// In the frame the call arrives.
    Now,
    /// Once the check of the latest edits has landed: what it answers depends on the
    /// check (`problems`, `save`, `encounter`).
    AfterCheck,
    /// From a thread or a subprocess when it finishes, which can take minutes (a cook
    /// may compile the cooker first, a take of music is long, a lab run plays a whole
    /// scenario).
    Later,
}

impl Timing {
    /// How long a caller waits for the answer before giving up.
    pub fn timeout(self) -> Duration {
        Duration::from_secs(match self {
            Timing::Now | Timing::AfterCheck => 90,
            Timing::Later => 900,
        })
    }
}

/// The tool named `name`.
pub fn spec(name: &str) -> Option<&'static Spec> {
    TOOLS.iter().find(|t| t.name == name)
}

/// Every tool's definition (name, description, input schema), as MCP lists them and the
/// assistant offers them.
pub fn definitions() -> Vec<rmcp::model::Tool> {
    TOOLS
        .iter()
        .map(|t| rmcp::model::Tool::new(t.name, t.description, (t.schema)()))
        .collect()
}

/// The tools by group, one line each: the server's instructions and the assistant's
/// prompt list them so.
pub fn overview() -> String {
    Group::ALL
        .iter()
        .map(|&group| {
            let names: Vec<&str> = TOOLS
                .iter()
                .filter(|t| t.group == group)
                .map(|t| t.name)
                .collect();
            format!("- {}: {}.", group.label(), names.join(", "))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The arguments of a call as `T`; none is an empty object.
pub fn parse<T: DeserializeOwned>(args: Value) -> Result<T, String> {
    let args = if args.is_null() { json!({}) } else { args };
    serde_json::from_value(args).map_err(|e| format!("invalid arguments: {e}"))
}

fn never(_: &Value) -> bool {
    false
}

fn always(_: &Value) -> bool {
    true
}

/// Listing the machine's maps writes nothing; importing one does.
fn with_source(args: &Value) -> bool {
    args.get("source").is_some_and(|s| !s.is_null())
}

/// A row whose answer is ready when its call is answered.
macro_rules! now {
    ($name:literal, $group:ident, $timing:ident, $approval:ident, $description:expr, |$shell:ident| $body:expr) => {
        Spec {
            name: $name,
            group: Group::$group,
            timing: Timing::$timing,
            approval: $approval,
            description: $description,
            schema: schema_for_empty_input,
            run: |$shell, _, reply| {
                let _ = reply.send($body);
            },
        }
    };
    ($name:literal, $group:ident, $timing:ident, $approval:ident, $description:expr, |$shell:ident, $a:ident: $args:ty| $body:expr) => {
        Spec {
            name: $name,
            group: Group::$group,
            timing: Timing::$timing,
            approval: $approval,
            description: $description,
            schema: schema_for_type::<$args>,
            run: |$shell, args, reply| {
                let _ = reply.send(parse::<$args>(args).and_then(|$a| $body));
            },
        }
    };
}

/// A row that hands its reply to work that answers when it finishes.
macro_rules! later {
    ($name:literal, $group:ident, $timing:ident, $approval:ident, $description:expr, |$shell:ident, $reply:ident| $body:expr) => {
        Spec {
            name: $name,
            group: Group::$group,
            timing: Timing::$timing,
            approval: $approval,
            description: $description,
            schema: schema_for_empty_input,
            run: |$shell, _, $reply| $body,
        }
    };
    ($name:literal, $group:ident, $timing:ident, $approval:ident, $description:expr, |$shell:ident, $a:ident: $args:ty, $reply:ident| $body:expr) => {
        Spec {
            name: $name,
            group: Group::$group,
            timing: Timing::$timing,
            approval: $approval,
            description: $description,
            schema: schema_for_type::<$args>,
            run: |$shell, args, $reply| match parse::<$args>(args) {
                Ok($a) => $body,
                Err(error) => {
                    let _ = $reply.send(Err(error));
                }
            },
        }
    };
}

/// Every tool.
pub static TOOLS: &[Spec] = &[
    now!(
        "status",
        Documents,
        Now,
        never,
        "The editor's state: the package, unsaved documents, what undo and redo would do, and the problems the last check found.",
        |shell| shell.status()
    ),
    now!(
        "list_elements",
        Documents,
        Now,
        never,
        "Every element of the package (or of one editor): its editor, id, name and document path.",
        |shell, a: ListArgs| shell.list_elements(a.editor)
    ),
    now!(
        "read_document",
        Documents,
        Now,
        never,
        "A document's current value as the editor holds it (unsaved edits included), and whether it has unsaved edits.",
        |shell, a: DocumentArgs| shell.read_document(&a.document)
    ),
    now!(
        "document_schema",
        Documents,
        Now,
        never,
        "The JSON Schema of a document as the package stores it (null for kinds of document without one). Fields with format canopy-id name another element.",
        |_shell, a: DocumentArgs| Ok(
            canopy_content::schema::of_document(&a.document).unwrap_or(Value::Null)
        )
    ),
    now!(
        "edit",
        Documents,
        Now,
        never,
        "Changes documents as one undo step: set, insert, remove, create or delete. Edits stay in the editor until save; the loader checks the package after every step (see problems).",
        |shell, a: EditArgs| shell.edit(&a.label, a.commands)
    ),
    now!(
        "undo",
        Documents,
        Now,
        never,
        "Takes back the last step (whoever made it).",
        |shell| shell.undo_step()
    ),
    now!(
        "redo",
        Documents,
        Now,
        never,
        "Does the last undone step again.",
        |shell| shell.redo_step()
    ),
    now!(
        "save",
        Documents,
        AfterCheck,
        always,
        "Writes every changed document to the package's files. Refused while the check finds problems, unless force is true.",
        |shell, a: SaveArgs| shell.save_checked(a.force)
    ),
    now!(
        "problems",
        Documents,
        AfterCheck,
        never,
        "Waits for the loader's check of the latest edits and lists its problems: file, location and message.",
        |shell| Ok(shell.problems_value())
    ),
    now!(
        "find_uses",
        Documents,
        Now,
        never,
        "Every use of an id in the package: document and JSON pointer.",
        |shell, a: UsesArgs| Ok(shell.uses_value(&a.id))
    ),
    now!(
        "rename_id",
        Documents,
        Now,
        never,
        "Renames an element's id and every use of it across the package, in one undo step.",
        |shell, a: RenameArgs| shell.rename_element(&a.document, &a.new)
    ),
    now!(
        "delete_element",
        Documents,
        Now,
        never,
        "Deletes an element (its document, and its name and description in the text library) in one undo step, as the editor's Delete does. Refused while anything uses it (see find_uses).",
        |shell, a: DocumentArgs| shell.delete_element(&a.document)
    ),
    now!(
        "open",
        Documents,
        Now,
        never,
        "Shows a document to the user in its editor (a unit, an ability, a map, a campaign, a lab scenario …), as a click in its library does: its tab opens and comes to the front.",
        |shell, a: DocumentArgs| shell.open_document(&a.document)
    ),
    now!(
        "create_map",
        Maps,
        Now,
        never,
        "Creates a map package made of flat blocks (level 1), with players 1 and 2 in opposite corners. Shape it with map_blocks and furnish it with map_place; its biome generates its look.",
        |shell, a: maps::MapCreateArgs| shell.create_map(a)
    ),
    now!(
        "map_info",
        Maps,
        Now,
        never,
        "A map's layout: size, biome, bases (D167), starts, camps, tree count, paint materials and trees it can use, a coarse height and water grid, and the check's problems for it.",
        |shell, a: maps::MapArgs| shell.map_info(&a.map)
    ),
    now!(
        "map_picture",
        Maps,
        Now,
        never,
        "The map from straight above as a PNG: ground shaded by height and slope, water blue by depth, cliffs dark, trees dark green, fruit orange, camps red with their aggro ring, starts in player colours. North (z = 0) is up.",
        |shell, a: maps::MapPictureArgs| shell.map_picture(a)
    ),
    now!(
        "map_blocks",
        Maps,
        Now,
        never,
        "Edits a map's blocks (D80; a block is one cell, D190) as the block editor's tools do, one undo step: raise, lower, level, paint a kind, stamp a ramp across a cliff (eight directions, a width and length in cells; refused where the ground at its ends is not one level apart) or remove one, slopes (natural hills joining two levels, D128) and diagonal cuts over an area. Heights, cliffs, water and closed ground follow from the blocks; the world is generated from them.",
        |shell, a: maps::MapBlocksArgs| shell.map_blocks(a)
    ),
    now!(
        "map_ramps",
        Maps,
        Now,
        never,
        "A map's ramps (D160), as the block editor's Ramp tool and its ramp panel make them, one undo step each: list them; place one (width and length in cells, how many cells of it are cut into the plateau, straight or natural edges) locked onto the nearest cliff edge near a point, falling straight out from it; change one's size, cut or edges; remove one. Each ramp is one object; its ground is made from it, the blocks under it unchanged, so removing it leaves the cliff as it was.",
        |shell, a: maps::MapRampsArgs| shell.map_ramps(a)
    ),
    now!(
        "map_outlines",
        Maps,
        Now,
        never,
        "A map's outlines (D191), as the block editor's Outline tool makes them, one undo step each: list them; create a closed curve through points (smooth unless a point is sharp) at a block level and of a kind (ground, closed rock, void, or water: a lake with a free surface and depth); change its points, corners, level, kind, surface or depth; remove it; reorder the stack (the last on top); reroll the rocks of one stretch or take its skirt (the rocks on its wall) off; add, change or remove ramps on its edge (at any angle, falling straight out of or into the curve, sized in metres, moving with its points). The outlines are laid into the 1 m cells over the base layer the block tools paint: a cell takes the topmost outline its middle lies in, a diagonal cut where the curve crosses it, so the walkable edge lies within about half a metre of the curve.",
        |shell, a: maps::MapOutlinesArgs| shell.map_outlines(a)
    ),
    now!(
        "map_rivers",
        Maps,
        Now,
        never,
        "A map's rivers (D191), one undo step each: list; create an open curve with a surface height, width and depth at each control point (interpolated along it); change; remove. Its cells become water, the surface sloping along it and flowing downhill; where the surface falls faster than a metre a metre it is a waterfall, white with foam below.",
        |shell, a: maps::MapRiversArgs| shell.map_rivers(a)
    ),
    now!(
        "map_hills",
        Maps,
        Now,
        never,
        "A map's hills (D191), one undo step each: list; create a closed curve that raises (or sinks) the sculpted ground inside it by a height (±6 m), eased in over a falloff from its curve; change; remove (the shape the brushes made stays). Hills ease out before water, ramps and voids and never change levels, cliffs or pathing.",
        |shell, a: maps::MapHillsArgs| shell.map_hills(a)
    ),
    now!(
        "map_shape",
        Maps,
        Now,
        never,
        "Sculpts a map's ground within its levels (D122) as the block editor's Shape brushes do, one undo step: raise, lower, smooth, flatten, reset (to the level), roughen along a stroke, or set corners' offsets directly. Hills and slopes are walkable; sight, high ground and cliffs keep to the levels; a building needs ground that varies by at most 1 m.",
        |shell, a: maps::MapShapeArgs| shell.map_shape(a)
    ),
    now!(
        "map_paint",
        Maps,
        Now,
        never,
        "Paints a map's ground (D188) as the block editor's Ground brush does, one undo step: list the biome's soils, then paint one soil's weight along a stroke (points, radius, strength, falloff, noise) or inside a polygon (fill), the other soils giving way; erase takes everything back towards the base. Symmetry mirrors it. Shown only: no rule reads paint.",
        |shell, a: maps::MapPaintArgs| shell.map_paint(a)
    ),
    now!(
        "map_details",
        Maps,
        Now,
        never,
        "A map's ground details (D133: stones, pebbles, cracked crust, sand ripples, stains, moss, wet sand and leaves pressed onto the ground as pictures; shown only, no rule reads them), as the block editor's Detail brush lays them, one undo step: list the biome's sets and pieces, scatter a group or one piece along a stroke (radius, density, size, vary, turn, seed), place details exactly, or erase along a stroke. Keep them sparse: the ground should read calm at game zoom.",
        |shell, a: maps::MapDetailsArgs| shell.map_details(a)
    ),
    now!(
        "map_scatter",
        Maps,
        Now,
        never,
        "A map's scattered scenery (D164), as the block editor's Scatter brush lays it, one undo step: list the scatter sets, scatter a set's pieces along a stroke (radius, density, mode: area, rim, foot or bank; scale, seed), or erase the set's pieces along a stroke. Every piece is ordinary scenery. Keep fighting ground open: dress rims, banks, islands and the frame.",
        |shell, a: maps::MapScatterArgs| shell.map_scatter(a)
    ),
    now!(
        "map_patch",
        Maps,
        Now,
        never,
        "A map's procedural patches (D169), as the block editor's Patch tool makes them, one undo step each: list the recipes and the map's patches; create a patch of a recipe from a brushed outline (points and radius) or an outline; edit one (recipe, density, seed, a new outline, a stroke added or cut, a move): it is made again from its seed; delete one with everything it made. A patch lays ordinary scenery and soft ground details, light and small at its edge, fuller and bigger towards its core. Dress the ground between lanes and the frame, not the fighting ground.",
        |shell, a: maps::MapPatchArgs| shell.map_patch(a)
    ),
    now!(
        "map_lights",
        Maps,
        Now,
        never,
        "A map's lights (the light layer, M7): lists the placed scenery lights in a box (object id, scenery, position and height, effective colour, intensity, range and reach, falloff, flicker, out, the fields the placement sets), how many a game view holds at most against the renderer's budget. With set, changes fields on many lights by ids (or in the box), as one undo step. The sun is the atmosphere's (atmosphere_info).",
        |shell, a: maps::MapLightsArgs| shell.map_lights(a)
    ),
    now!(
        "map_place",
        Maps,
        Now,
        never,
        "Places what a click of the editor's Place tool places, as one undo step: a main base (a player's hall spot and its fruit of Nectar, D167), an expansion (the same, nobody's) or a creep camp. A base snaps to the building lattice and is refused with the reason where it may not stand (no hall fits, the ground between hall and fruit is closed, a gnaw spot cannot be reached).",
        |shell, a: maps::MapPlaceArgs| shell.map_place(a)
    ),
    now!(
        "map_convert_bases",
        Maps,
        Now,
        never,
        "Turns an older map's player starts and amber sites into bases (D167), as one undo step: each start becomes a main base whose fruit takes the place of its nearest amber, every other amber cluster an expansion with a hall spot worked out beside it. Answers the bases made and what it could not convert.",
        |shell, a: maps::MapConvertBasesArgs| shell.map_convert_bases(a)
    ),
    now!(
        "map_remove",
        Maps,
        Now,
        never,
        "Removes starts, entities and trees around a point, as one undo step.",
        |shell, a: maps::MapRemoveArgs| shell.map_remove(a)
    ),
    now!(
        "map_atmosphere",
        Maps,
        Now,
        never,
        "Sets the atmosphere a map is seen in (D118, D124; `landscape.environment.atmosphere`), or with none back to its biome's own, as one undo step. Only that field changes: the map's hour, weather, water and own fog stay.",
        |shell, a: maps::MapAtmosphereArgs| shell.map_atmosphere(a)
    ),
    now!(
        "atmosphere_info",
        Maps,
        Now,
        never,
        "An atmosphere (D124, D182) as the renderer reads it: its name, the atmosphere it derives from, its light (the sun's direction as compass bearing and height in degrees, its linear colour and lux; the sky's and lower hemisphere's linear colours and intensity; exposure, reflection average, ambient occlusion, shadow distance and cascades, giants' shadow ceiling, fog of war, finish, vignette, LUT), bloom, fog, weather, and the biomes and maps that use it. The light does not change with the hour. Change it with edit on landscape/atmospheres/<name>.json (a derived one holds only its differences; light.sunDirection is a unit vector towards the sun, y up).",
        |shell, a: maps::AtmosphereArgs| shell.atmosphere_info(&a.atmosphere)
    ),
    now!(
        "map_preview",
        Maps,
        Now,
        always,
        "Writes the map's preview for the map picker (preview.webp in its package, the illustrated atlas with fruit, camps and starts) from the map as the editor holds it, and returns it as a PNG. Cook afterwards for the game to show it.",
        |shell, a: maps::MapArgs| shell.map_preview(&a.map)
    ),
    now!(
        "map_resize",
        Maps,
        Now,
        never,
        "Gives a map a new playable area and border, as the Map panel's Size does: the map grows or shrinks round its playable area, and everything on it (blocks, paint, curves, ramps, scenery, details, patches, bases, starts, camps, a mission's regions and cameras) keeps its place on the old playable area. One undo step.",
        |shell, a: maps::MapResizeArgs| shell.map_resize(a)
    ),
    now!(
        "create_campaign",
        Campaigns,
        Now,
        never,
        "Creates a campaign package campaigns/<id>.utcc: its package.json and a campaign.json for a race with its first chapter. Add steps with add_campaign_step.",
        |shell, a: campaign::CreateCampaign| shell.answer_campaign(campaign::Call::Create(a))
    ),
    now!(
        "campaign_steps",
        Campaigns,
        Now,
        never,
        "A campaign's steps in order: index, kind, id, title (a text key) and titleText (its words), a mission's map and what its tech makes new and blocks, and the campaign check's problems for it.",
        |shell, a: campaign::CampaignArgs| shell.answer_campaign(campaign::Call::Steps(a))
    ),
    now!(
        "add_campaign_step",
        Campaigns,
        Now,
        never,
        "Adds a chapter, story, mission, cinematic or earlyAccess step to a campaign, one undo step; draft: true adds a draft (only outlined, never played or shipped, D110). A new mission gets its own map package of flat blocks in the campaign's missions/ unless it names one there or is a draft. The game has one early access line, across all campaigns.",
        |shell, a: campaign::AddStep| shell.answer_campaign(campaign::Call::Add(a))
    ),
    now!(
        "move_campaign_step",
        Campaigns,
        Now,
        never,
        "Moves a campaign's step to another place in its list.",
        |shell, a: campaign::MoveStep| shell.answer_campaign(campaign::Call::Move(a))
    ),
    now!(
        "remove_campaign_step",
        Campaigns,
        Now,
        never,
        "Removes a step from a campaign (a mission's map stays in missions/, listed as not in the campaign).",
        |shell, a: campaign::StepArgs| shell.answer_campaign(campaign::Call::Remove(a))
    ),
    now!(
        "set_campaign_step",
        Campaigns,
        Now,
        never,
        "Sets fields of a campaign step (title, art, chapterLine, story, heroLevelCap, pages, note, music, map, id …) as one undo step; null removes a field.",
        |shell, a: campaign::SetStep| shell.answer_campaign(campaign::Call::Set(a))
    ),
    now!(
        "set_mission_tech",
        Campaigns,
        Now,
        never,
        "Sets what a mission's tech makes new or blocks (units, buildings, research of the campaign's race), as the Tech view's clicks do, one undo step. Returns the mission's tech and the contradictions it leaves (something allowed whose building is blocked or locked).",
        |shell, a: campaign::SetTech| shell.answer_campaign(campaign::Call::Tech(a))
    ),
    now!(
        "mission_tech_tree",
        Campaigns,
        Now,
        never,
        "The campaign race's tech tree in one mission, as the Tech view draws it: every building (by hall tier), unit and research with its state (locked, available, new, blocked), whether it can be reached, and the contradictions.",
        |shell, a: campaign::StepArgs| shell.answer_campaign(campaign::Call::Tree(a))
    ),
    now!(
        "set_mission_players",
        Campaigns,
        Now,
        never,
        "Sets a mission's computer players and their campaign AI (behaviour, waves, skirmish limits), replacing its list, one undo step; name the mission by its map, or by campaign and step. The map gets its mission section when it has none. Returns what the format check says of them.",
        |shell, a: campaign::MissionPlayers| shell.answer_campaign(campaign::Call::Players(a))
    ),
    now!(
        "campaign_outline",
        Campaigns,
        Now,
        never,
        "A campaign step's outline (D110, outlines/<step id>.json): what the step is for, its cast, threads, tension; a mission's kinds, pitch, pillars, objectives, story beats and tabletop sketch; a cinematic's shots. Empty when it has none.",
        |shell, a: campaign::StepArgs| shell.answer_campaign(campaign::Call::Outline(a))
    ),
    now!(
        "set_campaign_outline",
        Campaigns,
        Now,
        never,
        "Sets fields of a campaign step's outline (D110), creating it when missing, as one undo step; null removes a field. Plain words, never text keys; releases leave outlines out.",
        |shell, a: campaign::SetOutline| shell.answer_campaign(campaign::Call::SetOutline(a))
    ),
    now!(
        "campaign_read_through",
        Campaigns,
        Now,
        never,
        "The whole story's outlines in play order (D110), to read before and after a step: every campaign (or one), each step's kind, id, title words, mission number, draft, map, which side of the early access line it is on, and its outline (purpose, cast, threads, tension, kinds, pitch, pillars, objectives, beats, shots, notes, pictures; a sketch only counted unless sketches is true). from and to narrow it to steps of one campaign. Unsaved edits included.",
        |shell, a: campaign::ReadThrough| shell.answer_campaign(campaign::Call::ReadThrough(a))
    ),
    later!(
        "generate_image",
        Campaigns,
        Later,
        always,
        "Paints concept pictures for a campaign step's outline with OpenAI's image models (on the key in the assistant's Settings; costs money), writes them to the campaign's outlines/images/ at once and adds them to the outline's pictures (one undo step; a picture no saved outline names is removed on save). references start from earlier pictures or the game's art, to vary or refine them. Returns the files, the outline's pictures and a preview to look at. Takes up to two minutes. Skill canopy-outlines has the house style and how to iterate.",
        |shell, a: images::GenerateImage, reply| shell.start_image(a, reply)
    ),
    now!(
        "view_image",
        Campaigns,
        Now,
        never,
        "Looks at a picture: one of a campaign's outline pictures (file in outlines/images) or an image asset of the game (story pages, mission art, portraits, icons, by asset id). Returns it with what the outlines say of it.",
        |shell, a: images::ViewImage| shell.view_image(a)
    ),
    now!(
        "sound_events",
        Sounds,
        Now,
        never,
        "Every sound event of the package (D97): id, category, clips, loop and its note. What units, buildings, races, rules, biomes, maps and campaigns name.",
        |shell| shell.sound_events()
    ),
    later!(
        "generate_sound",
        Sounds,
        Later,
        always,
        "Generates takes of a sound with ElevenLabs (D97; skill canopy-sounds): an effect or loop, music, a designed voice's previews, or a text library line spoken in a kept voice. Takes land in target/sound-takes/<name>/; audition them, then pick_sound (keep_voice for a voice). Costs ElevenLabs credits: generate only what Jiri asked for.",
        |shell, a: sound::GenerateSound, reply| shell
            .start_sound(sound::Call::Generate(Box::new(a)), reply)
    ),
    later!(
        "pick_sound",
        Sounds,
        Later,
        always,
        "Picks a take of a generated sound into its asset folder (audio, asset.json, generation.json) and creates or extends its sound event. Effects are stored as 16-bit WAV, music and lines as MP3 that streams.",
        |shell, a: sound::PickSound, reply| shell.start_sound(sound::Call::Pick(a), reply)
    ),
    later!(
        "keep_voice",
        Sounds,
        Later,
        always,
        "Keeps one preview of a designed voice as its speaker's voice (tools/sound/voices.json), for lines to be spoken in.",
        |shell, a: sound::KeepVoice, reply| shell.start_sound(sound::Call::Keep(a), reply)
    ),
    now!(
        "unused_assets",
        Assets,
        Now,
        never,
        "Assets nothing names: no definition, ability, effect, scenery, biome, map, config file or code. Delete one with edit (delete its asset.json): its folder goes on save.",
        |shell| Ok(json!({ "unused": shell.unused_assets() }))
    ),
    now!(
        "import_asset",
        Assets,
        Now,
        always,
        "Copies a glTF binary or a PNG in as a new asset folder with its asset.json (a model's clips and socket_* nodes filled in). Written at once; cook afterwards.",
        |shell, a: crate::assets::ImportArgs| shell.import_asset_tool(a)
    ),
    later!(
        "cook",
        Assets,
        Later,
        always,
        "Cooks the changed assets into the pack (as `just cook`), then the editor's viewports show them. Waits for the cook.",
        |shell, reply| shell.start_cook_for(reply)
    ),
    later!(
        "import_starcraft",
        Assets,
        Later,
        with_source,
        "Imports a StarCraft II melee map as a new block map (cliff levels, ramps, chasms as deep water, its playable area with a forest border, bases from its starts and mineral fields, substance deposits for geysers); one of its cells is two here. Without a source, lists the melee maps found on this machine (the game's Maps folder and the Battle.net cache). Written at once with its preview; returns what it did and the problems the check finds.",
        |shell, a: crate::starcraft::ImportStarcraftArgs, reply| shell
            .start_import_starcraft(a, reply)
    ),
    now!(
        "encounter",
        Trying,
        AfterCheck,
        never,
        "Casts an ability on test targets with the real simulation, as the editor's ability stage does, and runs the take to its end: free and ready at once, on a flat sandbox. Returns the settings used, every ability event (tick, event, amount, target, status), what the simulation refused, the cast's timeline (prepare, channel, recover, impacts, statuses) and each unit's health and mana at the end. Unsaved edits play (waits for the check).",
        |shell, a: crate::encounter::EncounterArgs| shell.encounter(&a)
    ),
    later!(
        "lab_run",
        Trying,
        Later,
        never,
        "Runs a Combat Lab scenario (labs/*.lab.json) with the real simulation and returns its measures per group: alive, arrivals, unit-seconds held up and the longest hold-up, course flips, damage taken, the first swing and the most in reach at once, the worst overlap of two bodies, and the step's cost. The lab's tuning switches (approach, lead) apply to this run only; matches always play the game's.",
        |shell, a: crate::lab::LabRunArgs, reply| shell.start_lab_run(a, reply)
    ),
    now!(
        "read_skill",
        Repository,
        Now,
        never,
        "The repository's skills: without a name, every skill with what it covers; with one, its SKILL.md and the other files in its folder. canopy-editor describes the editor's workbenches and these tools; the canopy-* skills describe the content formats.",
        |shell, a: SkillArgs| shell.read_skill(a.name.as_deref())
    ),
    now!(
        "read_doc",
        Repository,
        Now,
        never,
        "Reads a file of the repository's documentation, read-only: AGENTS.md, docs/*.md (the plan, decisions, editor, campaign, story …) or a file of a skill's folder.",
        |shell, a: DocArgs| shell.read_doc(&a.path)
    ),
];

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListArgs {
    /// One editor's elements: maps, campaigns, units, abilities, effects, buildings,
    /// races, assets, atmosphere or lab. All when absent.
    pub editor: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DocumentArgs {
    /// The document's path from the package root, as `list_elements` gives it
    /// (`units/ants/warrior.json`).
    pub document: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct EditArgs {
    /// What the step does, in a few words; undo shows it.
    pub label: String,
    /// The changes, applied in order as one undo step: all or nothing. Pointers are JSON
    /// pointers into the document (`/ranks/0/damage`; `""` is the whole document).
    pub commands: Vec<Command>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SaveArgs {
    /// Save even when the check finds problems.
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UsesArgs {
    /// The id to look for.
    pub id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RenameArgs {
    /// The document of the element to rename.
    pub document: String,
    /// Its new id.
    pub new: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SkillArgs {
    /// The skill's name (`canopy-editor`); absent lists every skill with what it covers.
    pub name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DocArgs {
    /// A path from the repository's root: `AGENTS.md`, `docs/<name>.md`, or a file of a
    /// skill (`.claude/skills/<name>/<file>`).
    pub path: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_its_own_name_and_an_object_schema() {
        let mut names: Vec<&str> = TOOLS.iter().map(|t| t.name).collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count, "two tools share a name");
        for tool in TOOLS {
            assert_eq!(
                (tool.schema)().get("type"),
                Some(&json!("object")),
                "{}",
                tool.name
            );
        }
    }
}
