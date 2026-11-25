# Content reference

Generated from the content types' schemas by `just script-docs`; do not edit. Every document a package may hold, with its fields (**bold** ones are required), then every type they name. How packages layer and override is in [packages.md](packages.md); the map script API is in [scripting-reference.md](scripting-reference.md).

## `units/<id>.json`, `buildings/<id>.json`, `items/<id>.json`, `resources/<id>.json`

A unit, building, item or resource after behaviour sets are resolved.

| Field | Type | |
|---|---|---|
| **`id`** | [Id](#id) |  |
| `garrison` | [Garrison](#garrison)? |  |
| `requires` | [[Id](#id)]? |  |
| `upgrade` | [Upgrade](#upgrade)? |  |
| `category` | [Id](#id)? |  |
| **`name`** | string |  |
| **`description`** | string |  |
| **`model`** | [Id](#id) | The model asset (or a piece of scenery) it is drawn with. |
| **`icon`** | [Id](#id) |  |
| `presentation` | [DefinitionPresentation](#definitionpresentation)? | How this definition shows its model, beyond the model's own display. |
| `displayOrder` | integer? |  |
| `hero` | boolean? |  |
| `heroCapacity` | integer? | Maximum distinct colony heroes, provided by the highest completed hall. |
| `unitNature` | [UnitNature](#unitnature)? |  |
| `dimensions` | [Dimensions](#dimensions)? |  |
| `modelScale` | number? | Presentation only; never changes movement, collision or weapon range. |
| `supplyCost` | integer? |  |
| `maxOwned` | integer? | At most this many living or in training per player (a unit: one Juggernaut). |
| `supplyProvided` | integer? |  |
| `level` | integer? |  |
| `experienceYield` | integer? |  |
| `itemTier` | integer? |  |
| `itemEffect` | [ItemEffect](#itemeffect)? |  |
| `recipe` | [[Id](#id)]? | The hero items that make this one (D198, Warcraft III maps' recipes): a hero holding all of them (an id twice needs two) has them replaced by this item at once. |
| `selectable` | boolean? |  |
| `selectionClass` | [SelectionClass](#selectionclass)? |  |
| `vision` | integer? |  |
| `body` | [Body](#body)? |  |
| `footprint` | [Footprint](#footprint)? |  |
| `entrance` | [Entrance](#entrance)? |  |
| `stackLimit` | integer? |  |
| `yield` | integer? |  |
| `resourceVisuals` | [ResourceVisuals](#resourcevisuals)? |  |
| `felling` | [Felling](#felling)? |  |
| `harvesting` | [Harvesting](#harvesting)? |  |
| `gatheringUnitCollision` | boolean? |  |
| `collisionRadius` | number? | Movement-only blocking disc (cells, before appearance scale) around a standing resource, so neighbouring forest trees join into a wall. |
| `currency` | boolean? |  |
| `regrowthTicks` | integer? |  |
| `constructionClearance` | integer? |  |
| `placementNear` | [PlacementNear](#placementnear)? |  |
| `network` | [Network](#network)? | Sources and nodes of the power network (D66). |
| `power` | [Power](#power)? | Buildings that only work inside the power network (D66). |
| `placementOn` | [PlacementOn](#placementon)? |  |
| `income` | [Income](#income)? | Goods the building makes by itself while it stands complete. |
| `bounty` | [[Cost](#cost)]? | Warcraft III's bounty: currencies its killer's owner gains when an enemy kills it (a supply cart spills its amber for whoever breaks it). |
| `tunnel` | [Tunnel](#tunnel)? | A tunnel mound: its owner's units travel underground between such buildings when that is faster than walking (the ants' tunnels). |
| `underground` | boolean? | Whether this unit may travel through its owner's tunnels (default true; flyers never do). The ants' mutated castes are too big for them. |
| `breakable` | [Breakable](#breakable)? | A neutral crate, barrel or rubble: attacked only when ordered, drops loot. |
| `restoration` | [Restoration](#restoration)? | A spring that restores the health and mana of units near it. |
| `shop` | [Shop](#shop)? | A neutral shop where heroes buy items. |
| `creation` | [Creation](#creation)? |  |
| **`behaviors`** | [Behaviors](#behaviors) |  |
| `command` | {category, hidden, priority, hotkey} |  |

## `races/<id>.json`

| Field | Type | |
|---|---|---|
| **`id`** | string |  |
| **`name`** | string |  |
| **`description`** | string |  |
| `hud` | [RaceHud](#racehud)? |  |
| `construction` | [ConstructionPresentation](#constructionpresentation)? |  |
| `startingSetup` | [StartingSetup](#startingsetup)? |  |
| **`roster`** | [[Id](#id)] |  |
| `sounds` | [RaceSounds](#racesounds)? | Its spoken alerts and skirmish music (D97). |

## `research/<id>.json`

| Field | Type | |
|---|---|---|
| **`id`** | string |  |
| **`name`** | string |  |
| **`description`** | string |  |
| **`icon`** | [Id](#id) |  |
| **`priority`** | integer |  |
| `requires` | [[Id](#id)]? |  |
| `follows` | [Id](#id)? | The previous level of a research chain (Plating I before Plating II). The command card shows a chain one level at a time in its first level's slot: this level stays hidden until the previous one is queued, under way or done, then takes its place (disabled until the previous one is done). It must also be in `requires`. |
| **`items`** | [[Cost](#cost)] |  |
| **`workTicks`** | integer |  |
| **`effects`** | [[ResearchEffect](#researcheffect)] |  |

## `loot-pools/<id>.json`

| Field | Type | |
|---|---|---|
| **`id`** | string |  |
| **`rolls`** | integer |  |
| `maxTier` | integer? |  |
| **`entries`** | [[LootEntry](#lootentry)] |  |

## `abilities/<id>.json`

A spell or passive. Numbers that vary by rank are [`Amount`]s naming a rank parameter.

| Field | Type | |
|---|---|---|
| **`id`** | [Id](#id) |  |
| **`name`** | string |  |
| `description` | string |  |
| **`activation`** | [Activation](#activation) |  |
| `weaponCast` | [WeaponCast](#weaponcast)? |  |
| `combatModifiers` | [CombatModifiers](#combatmodifiers)? |  |
| `piercesSpellImmunity` | boolean? |  |
| `persistent` | [Persistent](#persistent)? |  |
| `delivery` | [Delivery](#delivery)? |  |
| `aura` | [Aura](#aura)? |  |
| `autocast` | [Autocast](#autocast)? |  |
| **`ranks`** | [{name: integer}] |  |
| **`targeting`** | [Targeting](#targeting) |  |
| **`cast`** | [Cast](#cast) |  |
| `statuses` | [[Owned](#owned)]? | Reusable status templates, applied only by explicit reference. |
| `innate` | [[Owned](#owned)]? | Statuses its holder keeps on itself while it has the ability learned, at its rank (D215): a hero's resistance, range, size or always-on concealment, the passive half of an active ability. |
| **`onRelease`** | [[Operation](#operation)] |  |
| `triggers` | [[Trigger](#trigger)]? |  |
| **`presentation`** | [Presentation](#presentation) | How it looks and sounds (never read by the simulation). |

## `effects/<id>.json`

A named effect: layers on a shared timeline of `duration_ticks`.

| Field | Type | |
|---|---|---|
| **`id`** | [Id](#id) | Starts with `effect.`. |
| **`name`** | string |  |
| `description` | string |  |
| **`durationTicks`** | integer |  |
| `loop` | boolean |  |
| `layers` | [[Layer](#layer)] | Effect graphs (D113, docs/effect-graph.md): particle systems built from nodes, compiled by the cooker. |

## `sounds/<id>.json`

One sound event.

| Field | Type | |
|---|---|---|
| **`id`** | [Id](#id) |  |
| `note` | string? | What it should sound like, for authors and the generation tool; never shown. |
| **`category`** | [SoundCategory](#soundcategory) |  |
| **`clips`** | [[Id](#id)] | Audio assets; each start picks one at random, never the one before when it has more. |
| `volume` | [Range](#range) | Gain, 0–2, or a `[min, max]` range each start picks in (default 1). |
| `pitch` | [Range](#range) | Playback rate, 0.25–4, or a range (default 1). |
| `loop` | boolean | Loops until what plays it ends (a building's work, a stream, a track). |
| `distance` | [Distance](#distance)? | How far a world or ambience sound carries; the category's default without it. |
| `cooldown` | number | Least seconds between two starts of this event anywhere (0: none). |
| `limit` | integer? | Most copies heard at once; the category's default without it. |
| `fade` | number? | Seconds a loop fades in, and any of its sounds fades out when what plays it stops (default 0.25). |

## `rules/game.json`, `rules/combat.json`

| Field | Type | |
|---|---|---|
| `bodySizes` | {huge, large, medium, small} | The body classes' sizes (D102). |
| `armorTypes` | {name: [ArmorType](#armortype)} |  |
| `maxUnits` | integer |  |
| `maxSupply` | integer |  |
| `supplyIcon` | [Id](#id) |  |
| `maxBuildings` | integer |  |
| `constructionHpPermille` | integer |  |
| `constructionRefundPermille` | integer |  |
| `repairTicks` | integer |  |
| `armorCoefficient` | number |  |
| `damageTypes` | {name: [DamageType](#damagetype)} |  |
| `damageMultipliers` | {name: {name: integer}} |  |
| `defaultRace` | string | The race of seats and maps that name none. |
| `defaultBiome` | string | The biome of maps that name none, and of tools that need one (D194). |
| `itemEffects` | [[StateEffect](#stateeffect)] | Effects every item lying on the ground plays whose own `presentation.effects` declares none (D90): what marks dropped loot. States: `always`. |
| `levelUp` | [LevelUp](#levelup)? | What a hero gaining a level plays where it stands (it follows the hero). |
| `fightEffects` | [FightEffects](#fighteffects) | What fights look like beyond their units (D46): the effects played where blows land, along swung blades and on damaged buildings. |

## `rules/experience.json`

| Field | Type | |
|---|---|---|
| **`unitRewards`** | [integer] |  |
| **`heroRewards`** | [integer] |  |
| **`neutralLevelCap`** | integer |  |
| **`neutralMultipliersPermille`** | [integer] |  |
| **`summonMultiplierPermille`** | integer |  |
| **`globalFallback`** | boolean |  |
| **`soloHeroTierBonusPermille`** | [integer] |  |
| `deny` | [Deny](#deny)? | Denies (Dota's): a unit killed by its own side. Absent: a friendly unit may be attacked at any time and its death pays its foes nothing (Warcraft III). |

## `rules/commands.json`

| Field | Type | |
|---|---|---|
| **`navigation`** | [Navigation](#navigation) |  |
| `categories` | {name: [CategoryMeta](#categorymeta)} |  |
| **`actions`** | {name: [ActionMeta](#actionmeta)} |  |

## `rules/sounds.json`

`rules/sounds.json`: the game's own sounds.

| Field | Type | |
|---|---|---|
| `menu` | [[Id](#id)] | The main menu's music, shuffled. |
| `victory` | [Id](#id)? | Stings when a match is won or lost. |
| `defeat` | [Id](#id)? |  |
| `interface` | {name: [Id](#id)} | Interface sounds by what they mark: `click`, `refused`, `objective`, `message`… |

## `assets/<folder>/asset.json`

`asset.json`: what an asset is and how to read its files.

| Field | Type | |
|---|---|---|
| **`id`** | [AuthoringId](#authoringid) |  |
| **`name`** | string |  |
| **`kind`** | [AssetKind](#assetkind) |  |
| `tags` | [string] |  |
| `race` | string? | The race a model belongs to (team colour expected). |
| **`resources`** | [[AssetFile](#assetfile)] | The asset's files, each `<role>[_<index>].<format>` in its folder. |
| `transform` | [ModelTransform](#modeltransform)? | How a model's geometry is oriented and scaled when cooked. |
| `materials` | [any] |  |
| `capabilities` | [Capabilities](#capabilities)? |  |
| `textures` | [[TextureBinding](#texturebinding)] | Textures a model's materials take from another asset (a kit's texture set) instead of the images its geometry embeds. |
| `lods` | [[AuthoredLod](#authoredlod)] | Hand-made levels of detail of a model, finest first: drawn instead of the levels the cooker would make. |
| `display` | [Display](#display)? | How a model is shown wherever it is used. |
| `shading` | [AssetShading](#assetshading)? | Building shading for structures; props otherwise. |
| `terrain` | [GroundTexture](#groundtexture)? | A ground texture's projection, atlas and channels. |
| `modelClass` | string? |  |
| `seconds` | number? | An audio clip's length in seconds (written when it is picked): a spoken line stays at least this long (D97). |
| `license` | string? |  |

## `scenery/<id>.json`

A placeable piece of scenery (`scenery/`): a model with its placement rules.

| Field | Type | |
|---|---|---|
| **`id`** | [AuthoringId](#authoringid) | `scenery.<name>`. |
| **`name`** | string |  |
| **`category`** | [SceneryCategory](#scenerycategory) |  |
| **`type`** | [SceneryType](#scenerytype) |  |
| **`model`** | [AuthoringId](#authoringid) | The model asset. |
| `editorHidden` | boolean? | Retired pieces keep gameplay geometry but cannot be placed as new art. |
| `deck` | [Deck](#deck)? |  |
| `light` | [Light](#light)? | The light it always gives. |
| `effects` | [[SceneryEffect](#sceneryeffect)]? | Looping effects it plays while on screen. |
| `blocker` | [Blocker](#blocker)? |  |
| `blockers` | [[Blocker](#blocker)]? |  |
| `harvesting` | [SceneryHarvesting](#sceneryharvesting)? | Placed on playable ground, it becomes this resource. |

## `landscape/water/<id>.json`

`landscape/water/`: the look of a body of water.

| Field | Type | |
|---|---|---|
| **`id`** | [AuthoringId](#authoringid) |  |
| **`name`** | string |  |
| **`water`** | [WaterProfile](#waterprofile) |  |

## `landscape/weather/<id>.json`

A weather: its motes, at most one set of each kind.

| Field | Type | |
|---|---|---|
| **`id`** | string | `weather.<name>`. |
| **`name`** | string |  |
| **`motes`** | [[Mote](#mote)] |  |

## `landscape/scatter/<id>.json`

One scatter set.

| Field | Type | |
|---|---|---|
| **`id`** | string | `scatter.<name>`. |
| **`name`** | string | What the brush's picker calls it. |
| **`pieces`** | [[ScatterPiece](#scatterpiece)] | The scenery it lays, each as often as its weight against the others'. |
| `scale` | [number]? | The scale each piece is laid at, picked between the two (default 0.7–1.3); a piece with its own `scale` takes that instead. |
| `onClosed` | boolean? | Lays on closed ground too (rock, the frame's tops), never on water or the void: a set for decorating what nobody walks on. |

## `landscape/patches/<id>.json`

One patch recipe.

| Field | Type | |
|---|---|---|
| **`id`** | string | `patch.<name>`. |
| **`name`** | string | What the Patch tool's picker calls it. |
| **`bands`** | [[Band](#band)] | The pieces it lays, by distance from the edge. |
| `ground` | [[GroundBand](#groundband)] | The biome's ground details it lays under itself, by distance from the edge. |
| `soil` | [Soil](#soil)? | A soil it paints under itself, cell by cell, from a depth in; the soil's own fade (the biome's) carries it softly out to the edge. |
| `wander` | number? | How far, in metres, the bands' borders wander in and out (default 3). |
| `fade` | number? | Over how many metres from the edge everything thins out to nothing (default 2). |

## `landscape/atmospheres/<id>.json`

An atmosphere: its light, bloom, fog and default weather.

| Field | Type | |
|---|---|---|
| **`id`** | string | `atmosphere.<name>`. |
| **`name`** | string |  |
| `description` | string? |  |
| `base` | string? | The atmosphere it derives from (D124): this file holds only its differences, merged over the base's document (objects field by field, `null` removes). |
| **`light`** | [Light](#light) |  |
| `bloom` | [Bloom](#bloom)? | Bloom of highlights (added before the exposure); none when absent. |
| `fog` | [Fog](#fog)? | Distance and height fog over the whole world; none when absent. |
| `weather` | string? | The weather of maps that set none (`weather.<name>`). |

## `<map>.utcm/map.json`

A map: `map.json`, its package's name and description, and its scenery and terrain.

| Field | Type | |
|---|---|---|
| **`size`** | integer | Cells per side ([`valid_size`]). |
| `biome` | string? | A biome of the map's packages (`landscape/biomes/<id>.json`); the rules' default when absent ([`crate::Content::biome_of`]). |
| `music` | [[Id](#id)]? | Music events, shuffled, played in a match on the map over the player's race's (D97). |
| `mission` | [Mission](#mission)? |  |
| `sandbox` | boolean | Local, fully revealed testbed: authored entities only, no opponents or victory rules. |
| `initialExploration` | [Exploration](#exploration)? |  |
| `bases` | [[Base](#base)] | The map's bases (D167), each a hall spot and its fruit. Loading adds each main base's start to `player_starts` and every base's fruit site to `entities` ([`UtcMap::expand_bases`]); [`UtcMap::authored`] takes them out again. |
| `playerStarts` | [[PlayerStart](#playerstart)] | Starts without a base: older maps' and tests' (D167 moved the maps' starts into `bases`). After loading, also every main base's start. |
| **`entities`** | [[Placement](#placement)] |  |
| **`camps`** | [[Camp](#camp)] |  |
| `landscape` | [Landscape](#landscape)? |  |
| `playable` | [Playable](#playable)? | The part of the map play happens in, when it is not the whole map: the cells around it are scenery (Warcraft III's map margins), seen but never entered. |

## `<campaign>.utcc/campaign.json`

`campaign.json`.

| Field | Type | |
|---|---|---|
| **`race`** | string | The race the player plays (`races/`). |
| `background` | [Id](#id)? | The campaign screen's background image. |
| `card` | [Id](#id)? | The card art of the campaign selection. |
| `order` | integer? | Where it plays among the campaigns, lowest first (then by id). |
| `draft` | boolean | Only outlined: never played and never shipped. |
| **`steps`** | [[Step](#step)] | The campaign, step by step; played straight through. |

## `<campaign>.utcc/outlines/<id>.json`

`outlines/<step id>.json`.

| Field | Type | |
|---|---|---|
| `purpose` | string? | What this step is for in the campaign. |
| `notes` | string? | Free notes and open questions. |
| `cast` | [[Cast](#cast)] | Who is on stage: characters by their unit or hero definition. |
| `threads` | [[Thread](#thread)] | The story threads it opens, carries and closes. |
| `tension` | integer? | How tense it is, 1 (calm) to 5 (the peak), for the read-through. |
| `kinds` | [string] | A mission's kinds (`defend`, `timed`…; [`MISSION_KINDS`]). |
| `pitch` | string? | A mission's pitch: a line or two. |
| `pillars` | [Pillars](#pillars)? | A mission's three pillars: what it plays, the character it grows, the story it tells. |
| `objectives` | [[Objective](#objective)] |  |
| `minutes` | integer? | About how long it plays, in minutes. |
| `beats` | [[Beat](#beat)] | A mission's story beats, in order. |
| `sketch` | [Sketch](#sketch)? | A mission's map, sketched. |
| `location` | string? | A cinematic's (or a mission's) place. |
| `madeAs` | string? | How a cinematic is made: `scene` (in-engine), `film` or `card`. |
| `shots` | [[Shot](#shot)] | A cinematic's shots, in order. |
| `images` | [[Picture](#picture)] | Pictures to think with, newest last: concept images in `outlines/images/`. |

## Types

### AbilityAi

| Field | Type | |
|---|---|---|
| `intent` | [AiIntent](#aiintent)? |  |
| **`preference`** | [AiPreference](#aipreference) |  |
| **`intervalTicks`** | integer |  |
| `threatRadius` | integer? | Self buffs and statuses are worth casting only with an enemy this close (cells, default 24): a brace or a shield wall waits until the fight is at hand. |

### AbilityBinding

One ability a unit has, and who may use it.

| Field | Type | |
|---|---|---|
| **`id`** | string |  |
| **`ability`** | [Id](#id) |  |
| **`initialRank`** | integer | 0 when the ability must be learned first. |
| **`controls`** | [[Control](#control)] |  |
| `command` | [AbilityCommand](#abilitycommand)? |  |
| `learning` | [Learning](#learning)? |  |
| `ai` | [AbilityAi](#abilityai)? |  |
| `upgrades` | [[BindingUpgrade](#bindingupgrade)]? | The ability cast instead while the unit has an upgrade (an item's `upgrades`); the first that applies wins. |

### AbilityCaster

`behaviors.abilities`: the unit's mana pool and abilities.

| Field | Type | |
|---|---|---|
| **`maxMana`** | integer |  |
| **`manaRegenPerSecond`** | number |  |
| **`bindings`** | [[AbilityBinding](#abilitybinding)] |  |

### AbilityCommand

A command card button for the ability.

| Field | Type | |
|---|---|---|
| **`hotkey`** | string |  |
| **`column`** | integer | 1–4. |
| `icon` | [Id](#id)? |  |

### AbilityCondition

A condition on the caster and aim, used by targeting and release branches.

One of:

- {kind, of, resource, measure, comparison, value}: Compares a health or mana pool of the caster or target with a value.
- {kind, of, is}
- {kind, of, to, is}: The target's relation to the caster.
- {kind, of, relations, filter}
- {kind, query, filter, comparison, value}: How many units a recipient query finds, compared with a value (D215); release and trigger programs' branches only, where the world is at hand.
- {kind, id, stat, comparison, value}: A result an earlier operation of the program recorded (`record`), compared with a value (D215): did the blow kill, how many it hit. Branches only.
- {kind, conditions}: Every condition holds.
- {kind, conditions}: At least one condition holds.

### ActionMeta

| Field | Type | |
|---|---|---|
| `category` | [Id](#id)? |  |
| **`name`** | string |  |
| **`description`** | string |  |
| **`icon`** | [Id](#id) |  |
| **`priority`** | integer |  |
| `placement` | [ActionPlacement](#actionplacement)? |  |
| `hotkey` | string? |  |

### ActionOverride

| Field | Type | |
|---|---|---|
| `category` | [Id](#id)? | `null` removes the category; absent keeps it. |
| `hidden` | boolean? |  |
| `priority` | integer? |  |
| `hotkey` | string? |  |

### ActionPlacement

`"banner"` | `"bottom-row"`

### Activation

`"targeted"` | `"passive"`

### Aggression

`"players"` | `"passive"`

### AiIntent

`"utility"` | `"escape"` | `"reinforce"` | `"scout"`

### AiPreference

`"wounded-ally"` | `"enemy"`

### AllLost

`"kill"` | `"return"`

### AmbientOcclusion

Unreal's ambient occlusion settings (its post-process volume's), as the occlusion passes take them. Its quality picks the levels and the sample set: above 70 three levels (quarter, half, the picture's own), else two; above 75 six directions at the picture's own level, else three (the lower levels always take six).

| Field | Type | |
|---|---|---|
| **`intensity`** | number |  |
| **`radius`** | number | Its radius, in the 400ths of the depth Unreal counts it in. |
| **`power`** | number |  |
| **`bias`** | number |  |
| **`fadeDistance`** | number | Centimetres. |
| **`fadeRadius`** | number |  |
| **`mipBlend`** | number |  |
| **`mipScale`** | number |  |
| **`mipThreshold`** | number |  |
| `quality` | number | Unreal's quality, 0 to 100 (the volume's; the player's setting caps it). 100 when absent. |

### Amount

integer | {rankParameter}

### AmountScale

Adds `floor(stat × permille / 1000)` to an amount, capped at one million. `Target` is the primary aim, `Recipient` the current recipient; results come from an earlier `record` in the same program.

One of:

- {source, stat, permille, ticks}
- {source, stat, permille}: The item whose use is cast (none outside an item's use: nothing is added).
- {source, stat, permille, ticks}
- {source, stat, permille, ticks}
- {source, id, stat, permille}
- {source, permille}: World units from where the spell set out (the caster as it released, a delivery's launch point) to the recipient (D215).
- {source, status, permille}: The recipient's stacks of a status of this ability (D215).
- {source, of, stat, permille}: One of the map's stats (D206) of a unit (D215).

### Anchor

A fixed point or actor an operation is anchored to.

`"point"` | `"caster"` | `"target"`

### Animation

| Field | Type | |
|---|---|---|
| **`semantic`** | [AuthoringId](#authoringid) |  |
| **`clip`** | string |  |
| **`loop`** | boolean |  |
| `nominalSpeed` | number? |  |
| **`events`** | [[AnimationEvent](#animationevent)] |  |

### AnimationEvent

| Field | Type | |
|---|---|---|
| **`name`** | [AuthoringId](#authoringid) |  |
| **`time`** | number | Seconds into the clip. |

### Animations

| Field | Type | |
|---|---|---|
| **`prepare`** | string |  |
| **`release`** | string |  |
| **`recover`** | string |  |
| **`fallback`** | string |  |
| `channel` | string? |  |

### Appearance

| Field | Type | |
|---|---|---|
| `asset` | [Id](#id)? |  |
| `scale` | number? |  |

### ArmorType

| Field | Type | |
|---|---|---|
| **`name`** | string |  |
| **`icon`** | [Id](#id) |  |

### AssetFile

A file of an asset.

| Field | Type | |
|---|---|---|
| **`role`** | [FileRole](#filerole) |  |
| **`index`** | integer | 1-based. |
| **`format`** | string |  |
| `colorSpace` | string? | How an image's colour channels are encoded, when not by its role. |

### AssetKind

`ASSET_KINDS`.

`"unit"` | `"creature"` | `"building"` | `"tree"` | `"foliage"` | `"prop"` | `"bridge"` | `"terrain-material"` | `"water-profile"` | `"icon"` | `"interface"` | `"texture"` | `"audio"` | `"map"` | `"data"`

### AssetShading

`"building"`

### AtRelease

The literal `"release"`.

`"release"`

### Atlas

| Field | Type | |
|---|---|---|
| **`columns`** | integer |  |
| **`rows`** | integer |  |
| **`fullTiles`** | [integer] |  |
| `corners` | [integer?]? | 16 entries, one per corner mask; `None` has no tile. |

### Attachment

A named attachment point on a model node.

| Field | Type | |
|---|---|---|
| **`name`** | [AuthoringId](#authoringid) |  |
| **`node`** | string |  |
| **`offset`** | [number] |  |

### AttackBonus

| Field | Type | |
|---|---|---|
| `status` | string? | Status template applied on a damaging weapon hit, before death resolution. |
| **`amount`** | [Amount](#amount) |  |
| **`manaCost`** | [Amount](#amount) |  |
| **`weapon`** | [WeaponFilter](#weaponfilter) |  |
| `blockedBySilence` | boolean |  |
| `filter` | [TargetFilter](#targetfilter)? |  |
| `fromBehindDegrees` | number? | The bonus applies only when the attacker stands inside the victim's rear arc of this many degrees (a backstab, D215). |
| `scale` | [AmountScale](#amountscale)? | Adds a scale of the attacker to the bonus (`caster` stats or a map stat, D215). |

### AttackTiming

| Field | Type | |
|---|---|---|
| **`windupTicks`** | integer |  |
| **`recoveryTicks`** | integer |  |
| **`rangeBuffer`** | number |  |

### Aura

| Field | Type | |
|---|---|---|
| **`radius`** | number |  |
| **`meleeOnly`** | boolean |  |

### AuthoredLod

A hand-made level of detail: a further `geometry` file of the asset.

| Field | Type | |
|---|---|---|
| **`geometry`** | integer | Index of the `geometry` file (2 or more). |
| `screenSize` | number? | Drawn while the model covers less than this share of the view's height (0–1); without it, by its deviation from the full model, measured when cooked, like a cooked level. Every level sets it or none does. |

### AuthoredObject

A placed scenery object (trees, rocks, props), in world units.

| Field | Type | |
|---|---|---|
| **`id`** | string |  |
| **`asset`** | string | Landscape catalogue asset id. |
| **`x`** | number |  |
| **`z`** | number |  |
| `elevation` | number |  |
| `yaw` | number | Radians. |
| `scale` | number |  |
| `heightMode` | [HeightMode](#heightmode) |  |
| `visible` | boolean |  |
| `locked` | boolean |  |
| `pitch` | number | Lean in radians around world X, at most a quarter turn (shown only: blockers and pathing keep to `yaw`). The model turns by `Rz(roll)·Rx(pitch)·Ry(yaw)`. |
| `roll` | number | Lean in radians around world Z, at most a quarter turn (shown only). |
| `tint` | string? | `#rrggbb` multiplying the model's colour (white keeps it). |
| `light` | [LightChange](#lightchange)? | Changes to its scenery's light, or a light of its own. |
| `effects` | [[SceneryEffect](#sceneryeffect)]? | Looping effects it plays besides its scenery's. |
| `patch` | string? | The patch that made it (D169, [`super::patch`]): it goes when the patch is made again or deleted. Moved or turned by hand, it leaves the patch. |

### AuthoringId

string

### Autocast

| Field | Type | |
|---|---|---|
| **`intervalTicks`** | integer |  |
| **`enabledByDefault`** | boolean |  |

### Backdrop

A named, coloured frame on the canvas.

| Field | Type | |
|---|---|---|
| **`name`** | string |  |
| **`colour`** | string | `#rrggbb`. |
| **`rect`** | [number] | Left, top, width, height in canvas units. |

### Band

Pieces laid between two distances from the edge.

| Field | Type | |
|---|---|---|
| `from` | number | Metres in from the edge where it begins. |
| `to` | number? | Metres in from the edge where it ends (none: all the way in). |
| `blend` | number? | Over how many metres each end blends in (default 4). |
| `pieces` | [[ScatterPiece](#scatterpiece)] | Its scenery, each as often as its weight against the others'. |
| `set` | string? | Or a scatter set's pieces (`scatter.<name>`), with the set's own scale unless the band names one. |
| **`cover`** | number | How much of the ground its pieces' footprints cover where it is whole, 0–1. |
| `scale` | [number]? | The scale its pieces are laid at (default the set's, else 0.7–1.3). |
| `grow` | number? | 0–1: how much the scale follows the depth into the band (small at its start, large at its end) rather than chance. |
| `clump` | number? | 0–1: how much its pieces gather in clumps, with clearings between. |
| `groups` | number? | Metres: neighbours within about this share one kind of piece (none: each its own). |

### Barrier

A curved field pane `radius` world units in front of its holder, `arcDegrees` wide, centred on the holder's facing.

| Field | Type | |
|---|---|---|
| **`radius`** | number |  |
| **`arcDegrees`** | number |  |

### Base

One base of a map.

| Field | Type | |
|---|---|---|
| **`id`** | string | Unique among the map's placements: its fruit site's placement id. |
| **`kind`** | [BaseKind](#basekind) |  |
| `player` | integer? | A main base's player, 1 to 32; an expansion has none. |
| **`x`** | number | The hall spot's middle in cells, on the building lattice. |
| **`z`** | number |  |
| **`turn`** | [Turn](#turn) | Which side of the hall the fruit sits on. |
| **`fruit`** | [Id](#id) | The fruit site: a definition with gnaw spots (`harvesting.spots`). |
| `nectar` | integer? | Nectar it holds; the fruit kind's `yield` when absent. |
| `decal` | [BaseDecal](#basedecal)? | The ground detail under its hall spot; none when absent. |
| `team` | integer? | A main base's lobby team (1 to 4), locked; the lobby's choice when absent (D198). |
| `locked` | boolean? | The map editor's Lock (D175): a click there passes over it. Nothing else reads it. |

### BaseDecal

A ground detail drawn under a base's hall spot (D167): a piece of one of the biome's detail sets (`landscape/details/<set>.json`, D133), sized to the hall spot and turned with the base. Shown only.

| Field | Type | |
|---|---|---|
| **`set`** | string |  |
| **`piece`** | string |  |

### BaseGathering

| Field | Type | |
|---|---|---|
| **`item`** | [Id](#id) |  |
| **`radius`** | number |  |

### BaseKind

Main base or expansion.

One of:

- `"main"`: A player's start.
- `"expansion"`: Nobody's: a place to build another hall.

### Beat

A story beat: who says what, when.

| Field | Type | |
|---|---|---|
| `phase` | [Phase](#phase) |  |
| `speaker` | string? | A unit or hero definition; none for narration or a note. |
| `trigger` | string? | What sets it off: "Start", "Wave 3", "Found the crack"… |
| `mode` | [BeatMode](#beatmode) |  |
| **`text`** | string |  |

### BeatMode

One of:

- `"scene"`: Letterboxed, the battle held.
- `"line"`: Spoken in play, with a portrait.

### Behaviors

Resolved behaviours of a definition, after behaviour sets are merged.

| Field | Type | |
|---|---|---|
| `research` | [ResearchQueue](#researchqueue)? |  |
| `movement` | [Movement](#movement)? |  |
| `playerControl` | [Enabled](#enabled)? |  |
| `combat` | [Combat](#combat)? |  |
| `work` | [Work](#work)? |  |
| `storage` | [Storage](#storage)? |  |
| `production` | [Production](#production)? |  |
| `campDefense` | [Enabled](#enabled)? |  |
| `progression` | [Progression](#progression)? |  |
| `inventory` | [Inventory](#inventory)? |  |
| `abilities` | [AbilityCaster](#abilitycaster)? |  |
| `revival` | [Revival](#revival)? |  |

### Behaviour

How the campaign AI plays a computer player.

One of:

- `"passive"`: Holds its ground: units defend where they stand; nothing is trained or rebuilt.
- `"base"`: Keeps its defenders at full strength and rebuilds its buildings; never attacks.
- `"waves"`: A base that also sends attack waves.
- `"skirmish"`: The skirmish AI, held back by `skirmish`.

### BindingAnchor

`"caster"` | `"target"`

### BindingLifetime

One of:

- `"finite"`
- `"status"`: Lasts as long as the applied status; needs a target `statusApplied` binding.

### BindingUpgrade

An upgraded ability of a binding.

| Field | Type | |
|---|---|---|
| **`by`** | string |  |
| **`ability`** | [Id](#id) |  |

### Block

| Field | Type | |
|---|---|---|
| **`chancePermille`** | [Amount](#amount) |  |
| **`amount`** | [Amount](#amount) |  |
| `of` | [BlockOf](#blockof) |  |
| `over` | [Amount](#amount)? | Only a blow of more than this much is blocked. |

### BlockOf

What a [`Block`] takes damage off.

One of:

- `"attacks"`: Weapon blows.
- `"spells"`: Damage dealt other than by attacks.

### Blocker

Ground-plane collision in asset-local metres, independent of the visual mesh.

| Field | Type | |
|---|---|---|
| **`width`** | number |  |
| **`depth`** | number |  |
| `shape` | [BlockerShape](#blockershape)? |  |
| `x` | number? |  |
| `z` | number? |  |
| `yaw` | number? |  |

### BlockerShape

`"ellipse"`

### Bloom

Bloom of highlights over `threshold` (linear light), added before the exposure. An atmosphere without `bloom` has none.

| Field | Type | |
|---|---|---|
| **`strength`** | number |  |
| **`threshold`** | number |  |
| **`knee`** | number |  |
| **`radius`** | number |  |

### Body

| Field | Type | |
|---|---|---|
| **`maxHp`** | integer |  |
| **`armor`** | integer |  |
| **`armorType`** | [Id](#id) |  |

### BodySize

The four body classes units come in (D102), small to huge.

`"small"` | `"medium"` | `"large"` | `"huge"`

### BodySizeRule

A body class's size, in cells.

| Field | Type | |
|---|---|---|
| **`radius`** | number |  |
| **`formationSpacing`** | number |  |

### Branch

Runs `then` when the condition holds for the caster and aim, otherwise `else`.

| Field | Type | |
|---|---|---|
| **`op`** | [BranchOp](#branchop) |  |
| **`condition`** | [AbilityCondition](#abilitycondition) |  |
| **`then`** | [[Effect](#effect)] |  |
| **`else`** | [[Effect](#effect)] |  |

### BranchOp

The literal `"branch"`.

`"branch"`

### Breakable

A breakable object (Warcraft III's crates and barrels; also rubble that closes a path): a neutral building any unit may attack when ordered to, which no unit attacks by itself. When it breaks it drops what it holds: the items its placement put in it (`initialState.inventory`), else a roll of its placement's `lootPool`, else a roll of this pool, else these `drops`. Its footprint blocks the ground until it breaks.

| Field | Type | |
|---|---|---|
| `lootPool` | [Id](#id)? | The loot pool rolled when the placement names no items or pool of its own. |
| `drops` | [[Id](#id)]? | Items dropped when neither the placement nor `lootPool` names any. |

### Brush

What a stroke draws.

One of:

- `"pen"`: A plain line.
- `"high"`: The rim of high ground (an area).
- `"forest"`: Trees (an area).
- `"water"`: Water (an area).
- `"road"`: The main road, with an arrow.
- `"path"`: A side path, dashed.
- `"attack"`: Where enemies come from, dashed, with an arrow.

### Camp

A neutral camp: placed members that guard a home point and drop loot.

| Field | Type | |
|---|---|---|
| **`id`** | string |  |
| `mapKnowledge` | [MapKnowledge](#mapknowledge)? |  |
| **`members`** | [string] | Placement ids. |
| **`home`** | [Point](#point) |  |
| **`aggroRange`** | integer |  |
| **`leash`** | integer |  |
| **`aggression`** | [Aggression](#aggression) |  |
| `lootPool` | [Id](#id)? |  |
| `fixedDrops` | [[Id](#id)]? |  |
| `legendary` | boolean? |  |

### CancelPolicy

The literal `"refund"`.

`"refund"`

### Capabilities

| Field | Type | |
|---|---|---|
| `dimensions` | [Dimensions](#dimensions)? |  |
| `wind` | [Wind](#wind)? |  |
| `teamColor` | [TeamColor](#teamcolor)? |  |
| `animations` | [[Animation](#animation)]? |  |
| `sockets` | [[Attachment](#attachment)]? |  |
| `blocker` | [ModelBlocker](#modelblocker)? |  |
| `vegetationClearance` | number? |  |
| `canopy` | [True](#true)? |  |
| `groundContact` | [GroundContact](#groundcontact)? |  |
| `walkable` | [Walkable](#walkable)? |  |
| `harvesting` | [HarvestingCapability](#harvestingcapability)? |  |
| `materials` | [[MaterialOverride](#materialoverride)]? | Per-material overrides of the model's own (glTF) materials: blending, faces, emissive pulse, texture scroll (D118). |

### Cascades

Unreal's cascaded shadow maps for its directional light (the renderer's `shadow::cascades`): two cascades, the split at 1 / (1 + `exponent`) of the dynamic shadow distance.

| Field | Type | |
|---|---|---|
| **`resolution`** | integer | Texels across each cascade's map. |
| **`exponent`** | number | Unreal's `CascadeDistributionExponent`. |
| **`transition`** | number | The share of the near cascade's length it crosses into the far one over. |

### Cast

| Field | Type | |
|---|---|---|
| **`prepareTicks`** | integer |  |
| **`recoverTicks`** | integer |  |
| `channel` | [Channel](#channel)? |  |
| **`cost`** | [Cost](#cost) |  |
| **`cooldown`** | [Cooldown](#cooldown) |  |
| **`cancelBeforeRelease`** | [CancelPolicy](#cancelpolicy) |  |
| **`revalidateAtRelease`** | [RevalidateAtRelease](#revalidateatrelease) |  |

### CasterSubject

The literal `"caster"`.

`"caster"`

### CategoryMeta

| Field | Type | |
|---|---|---|
| **`name`** | string |  |
| **`description`** | string |  |
| **`icon`** | [Id](#id) |  |
| **`priority`** | integer |  |
| `placement` | [ActionPlacement](#actionplacement)? |  |
| `slot` | integer? | A fixed cell of the command card (1–12, row by row) the category's button keeps on every page; other commands flow around it. |
| `hotkey` | string? |  |
| `parent` | [Id](#id)? |  |

### Channel

| Field | Type | |
|---|---|---|
| **`waves`** | [Amount](#amount) |  |
| **`intervalTicks`** | [Amount](#amount) |  |
| `tetherRange` | number? |  |

### Charge

| Field | Type | |
|---|---|---|
| **`minRange`** | integer |  |
| **`maxRange`** | integer |  |
| **`cooldownTicks`** | integer |  |
| **`durationTicks`** | integer |  |
| **`speedPermille`** | integer |  |
| **`damagePermille`** | integer |  |

### Cleave

| Field | Type | |
|---|---|---|
| **`damagePermille`** | [Amount](#amount) |  |
| **`radius`** | [Amount](#amount) |  |
| **`arcDegrees`** | number |  |
| **`maxTargets`** | integer |  |
| `includeBuildings` | boolean |  |
| `filter` | [TargetFilter](#targetfilter)? |  |

### Combat

| Field | Type | |
|---|---|---|
| **`damage`** | integer |  |
| **`damageType`** | [Id](#id) |  |
| `targets` | [[Locomotion](#locomotion)]? | Allowed target locomotion; ground for melee and siege, both for missiles when absent. |
| **`range`** | number | Weapon reach beyond body edges, in world units. |
| `minRange` | number? | Targets closer than this (body edges, world units) cannot be hit: siege weapons that are weak up close. |
| **`cooldownTicks`** | integer |  |
| `attack` | [AttackTiming](#attacktiming) |  |
| **`aggroRange`** | integer |  |
| `projectile` | [Projectile](#projectile)? |  |
| `chain` | [WeaponChain](#weaponchain)? | Missiles only: each hit jumps on to further enemies. |
| `shell` | [Shell](#shell)? |  |
| `charge` | [Charge](#charge)? |  |

### CombatModifiers

Ranked weapon policies, shared by learned passives and timed status grants.

| Field | Type | |
|---|---|---|
| `attackBonus` | [AttackBonus](#attackbonus)? |  |
| `critical` | [Critical](#critical)? |  |
| `evasionPermille` | [Amount](#amount)? |  |
| `cleave` | [Cleave](#cleave)? |  |
| `block` | [Block](#block)? | Takes `amount` off a weapon blow its holder receives, before armour, with `chancePermille` (Dota's damage block, D210). |
| `split` | [SplitShot](#splitshot)? | A ranged weapon's shot also flies at up to `targets` more enemies within `radius` of its target, each dealing `damagePermille` of the blow. |
| `fromBehind` | [FromBehind](#frombehind)? | Damage whose source stands inside the holder's rear arc is scaled (D215). |
| `missPermille` | [Amount](#amount)? | The holder's weapon attacks miss with this chance (a blinding cloud, D215). |
| `trueStrike` | boolean? | The holder's weapon attacks cannot be evaded (D215). |

### Comparison

`"lt"` | `"lte"` | `"eq"` | `"gte"` | `"gt"`

### Computers

Who plays a map's computer seats: the lobby's seats a computer takes.

One of:

- `"skirmish"`: The engine's skirmish AI.
- `"script"`: The map's script: it orders the seats' units itself, and the engine's AI leaves them alone (Defense of the Forest's hero bots are its Lua).

### Concealment

| Field | Type | |
|---|---|---|
| **`fadeTicks`** | integer |  |
| **`breakOnAttack`** | boolean |  |
| **`breakOnCast`** | boolean |  |
| `attackBonus` | [Amount](#amount) |  |
| `regainTicks` | integer? | An attack or cast that reveals the holder leaves the status on: it hides again this many ticks after the last one (always-on concealment, D215). |

### ConditionLeaf

A single test; groups combine these, never other groups.

One of:

- {kind, of, resource, measure, comparison, value}: Compares a health or mana pool of the caster or target with a value.
- {kind, of, is}
- {kind, of, to, is}: The target's relation to the caster.
- {kind, of, relations, filter}
- {kind, query, filter, comparison, value}: How many units a recipient query finds, compared with a value (D215); release and trigger programs' branches only, where the world is at hand.
- {kind, id, stat, comparison, value}: A result an earlier operation of the program recorded (`record`), compared with a value (D215): did the blow kill, how many it hit. Branches only.

### Connector

| Field | Type | |
|---|---|---|
| **`name`** | [AuthoringId](#authoringid) |  |
| **`position`** | [number] |  |
| **`width`** | number |  |

### ConstructionPresentation

| Field | Type | |
|---|---|---|
| **`scaffold`** | [Id](#id) |  |
| **`padding`** | number |  |
| **`revealAt`** | number |  |
| **`retractUntil`** | number |  |
| **`dustEffect`** | [Id](#id) |  |
| **`dustIntervalTicks`** | integer |  |

### ContainLifetime

`"duration"` | `"untilDeath"`

### Control

`"player"` | `"ai"` | `"scenario"`

### ControlKind

`"stun"` | `"root"` | `"silence"` | `"disarm"` | `"itemBlocked"` | `"moveSlow"` | `"attackSlow"` | `"taunt"`

### Controller

`"player"` | `"neutral"`

### Cooldown

The cooldown starts at release and belongs to the ability.

| Field | Type | |
|---|---|---|
| **`ticks`** | [Amount](#amount) |  |
| **`start`** | [AtRelease](#atrelease) |  |
| **`scope`** | [CooldownScope](#cooldownscope) |  |

### CooldownScope

The literal `"ability"`.

`"ability"`

### CooldownsOf

Which cooldowns a [`CooldownChange`] shortens.

One of:

- `"ability"`: This ability's.
- `"others"`: Every other ability and item use of the recipient (a refresher never refreshes itself).

### CorpseOrder

`"nearest"` | `"strongest"`

### CorpseQuery

| Field | Type | |
|---|---|---|
| **`radius`** | [Amount](#amount) |  |
| **`relations`** | [[CorpseRelation](#corpserelation)] |  |
| `filter` | [TargetFilter](#targetfilter)? |  |
| `order` | [CorpseOrder](#corpseorder) |  |

### CorpseRelation

`"ally"` | `"enemy"` | `"neutral"`

### Cost

| Field | Type | |
|---|---|---|
| **`item`** | [Id](#id) |  |
| **`amount`** | integer |  |

### CostResource

The literal `"mana"`.

`"mana"`

### CourierTask

What a courier's order does (D214).

One of:

- `"deliver"`: Fetch the owner's stash at the nearest shop with one, carry everything to the owner's hero, come home.
- `"home"`: Walk back to the nearest shop with a stash.

### Creation

How a definition comes into being.

{method, workAnimation, items, workTicks} | {method, items, workTicks, count} | {method, workAnimation, items, source, sources, amount, impactTick, animationTicks, workTicks} | {method, items, workTicks}

### Critical

| Field | Type | |
|---|---|---|
| **`chancePermille`** | [Amount](#amount) |  |
| **`multiplierPermille`** | [Amount](#amount) |  |

### Curve

A curve of 1–4 components over 0–1 (usually a particle's life), Hermite between keys with each key's incoming and outgoing tangents (PopcornFX's curves, so imported effects keep their shape). Missing tangents make the curve linear between keys.

| Field | Type | |
|---|---|---|
| **`keys`** | [[CurveKey](#curvekey)] |  |

### CurveKey

| Field | Type | |
|---|---|---|
| **`t`** | number | Position, 0–1, increasing. |
| **`v`** | [number] | The value, as many components as the curve has. |
| `in` | [number]? | Tangents scaled by the neighbouring segment's length (Hermite); absent: linear. |
| `out` | [number]? |  |

### Curves

The curves of a map besides its outlines.

| Field | Type | |
|---|---|---|
| `lakes` | [[Lake](#lake)] |  |
| `ramps` | [[EdgeRamp](#edgeramp)] |  |
| `rivers` | [[River](#river)] |  |
| `hills` | [[Hill](#hill)] |  |

### DamageType

| Field | Type | |
|---|---|---|
| **`name`** | string |  |
| **`appliesArmor`** | boolean |  |

### Deck

Walkable deck of a bridge, in asset-local metres.

| Field | Type | |
|---|---|---|
| **`width`** | number |  |
| **`depth`** | number |  |
| **`height`** | number |  |
| **`arch`** | number |  |
| `thickness` | number? |  |
| `rise` | number? |  |
| **`level`** | integer | Navigation level, 1–31. |
| `connections` | [DeckConnections](#deckconnections)? |  |

### DeckConnections

| Field | Type | |
|---|---|---|
| `start` | integer? |  |
| `end` | integer? |  |

### DefinitionPresentation

What a definition adds to its model's display: weapon visuals, cast timing, effects, sounds, and the model's health bar height or whether it is an animated character when they differ for this use.

| Field | Type | |
|---|---|---|
| `character` | boolean? |  |
| `healthHeight` | number? |  |
| `projectile` | [Id](#id)? | Visual effect of its missiles. |
| `projectileSocket` | string? | Model node missiles leave from. |
| `impactEffect` | [Id](#id)? | Visual effect where its shells and missiles land, and where its melee blows strike. |
| `launchEffect` | [Id](#id)? | Visual effect played from the projectile socket as each missile or shell leaves (muzzle flash, steam, a beam to the target), lasting the flight. |
| `castContact` | number? | Share of the cast animation at which a spell lands. |
| `effects` | [[StateEffect](#stateeffect)]? | A building's effects at work (D65): smoke while it works, sparks on a strike. |
| `color` | string? | An item's colour (`#rrggbb`) where amounts of it show in the world: the floating text of a delivery. |
| `sounds` | [[SoundBinding](#soundbinding)]? | Sounds it makes (D97): loops in a state, one-shots on clip events and moments. |
| `voice` | [Voice](#voice)? | How a unit answers its commanding player. |
| `push` | number? | How hard a body its weapon kills is thrown along the blow (D114): world units per second at the top of the body; the game's default without. |

### Delivery

How the release reaches its recipients.

One of:

- {kind, speed, maxTicks}: The grounded caster runs at a unit; release operations apply only on contact.
- {kind, count, durationTicks, speed, radius, launchIntervalTicks, attackIntervalTicks, maxPerTarget, returnThreshold, returnPermille, maxHitsPerTrip, returnTimeoutTicks, filter, includeBuildings}: Self-cast seekers that run the release program on visible enemies.
- {kind, speed}
- {kind, skipFullHealth, bounces, radius, intervalTicks, retentionPermille, repeatTargets}
- {kind, speed, length, width, maxTargets, retentionPermille}

### Deny

How denying works (D221).

| Field | Type | |
|---|---|---|
| **`belowPermille`** | integer | A friendly unit can be attacked only below this share of its health (permille). |
| **`experiencePermille`** | integer | The share of its experience its foes near it still earn when it is denied (permille); nobody earns its bounty. |

### Detail

A ground detail (D133): one piece of a detail set of the map's biome pressed flat onto the ground, a stone, a pebble trail, a stain. Shown only: no rule reads it. Later details lie over earlier ones of their group.

| Field | Type | |
|---|---|---|
| **`set`** | string | The detail set (one of the biome's `details`). |
| **`piece`** | string | The set's piece. |
| **`x`** | number | Its centre, world units. |
| **`z`** | number |  |
| `yaw` | number | Radians. |
| **`size`** | number | How wide it lies, metres. |
| `patch` | string? | The patch that made it (D169): its soft ground, gone with it. |

### Digestion

| Field | Type | |
|---|---|---|
| **`intervalTicks`** | integer |  |
| **`damage`** | [Amount](#amount) |  |
| **`damageType`** | string |  |

### Dimensions

| Field | Type | |
|---|---|---|
| `size` | [BodySize](#bodysize)? | The unit's body class (D102): the rules' `bodySizes` give its radius and formation spacing, filled in on load. Units that never move (towers' guns) give their own. |
| **`radius`** | number |  |
| **`height`** | number |  |
| **`formationSpacing`** | number |  |

### Direction

Which way a ramp on an outline falls.

One of:

- `"out"`: Down out of the outline (a plateau's way down).
- `"in"`: Down into it (a hollow's way in).

### DispelPolarity

`"all"` | `"positive"` | `"negative"`

### Display

How a model is shown: scale, whether it is an animated character, health bar height, a glow of its own and, when the automatic framing misses its face, what its close dialogue portrait shows. A definition may override the health bar height and the character for its own use (the placeholder model stands in for many).

| Field | Type | |
|---|---|---|
| `scale` | number? |  |
| `character` | boolean | An animated character: gameplay states drive its clips (gaits, attacks, casts, work poses). |
| `healthHeight` | number? |  |
| `portrait` | [PortraitFrame](#portraitframe)? |  |
| `glow` | [ModelGlow](#modelglow)? | Light the model gives off where its colour says (old deposit glow). |

### Distance

Full volume up to `reference` cells from the listener, silent at `max` (the old game's quadratic falloff, D29).

| Field | Type | |
|---|---|---|
| **`reference`** | number |  |
| **`max`** | number |  |

### DistanceFog

Fog by distance from the eye.

| Field | Type | |
|---|---|---|
| `style` | [FogStyle](#fogstyle) |  |
| `from` | [FogOrigin](#fogorigin) |  |
| **`color`** | [Hex](#hex) |  |
| `start` | number | Metres from the eye where the fog begins. |
| `end` | number | Linear: metres from the eye where the fog is full. |
| `density` | number | Exponential styles: thickness per metre past `start` (about 3 / the distance where it reaches 95% for exponential, 1.7 / it for exponential squared). |
| `max` | number | Most fog (0–1): what the farthest surfaces and the sky take. |

### DrainResource

`"health"` | `"mana"`

### EdgeRamp

A ramp (D160) on an outline's edge.

| Field | Type | |
|---|---|---|
| **`outline`** | string | The outline it stands on. |
| **`along`** | number | Where along the curve: control point `floor(along)` and the fraction of the way to the next (2.5 lies halfway from point 2 to point 3). |
| **`width`** | integer | Metres across ([`LEAST`] to [`MOST`]). |
| **`length`** | integer | Metres along its fall ([`LEAST`] to [`MOST`]); a level needs [`ramp::CELLS_PER_LEVEL`]. |
| `cut` | integer | Metres of its length cut into the higher side. |
| `edges` | [Edges](#edges) |  |
| `direction` | [Direction](#direction) |  |

### Edges

A ramp's sides.

One of:

- `"straight"`: Hard sides: walls, no spill.
- `"natural"`: A hill: sand spilling past its middle on both sides.

### Effect

One operation, by `op`.

One of:

- {op, target, query, filter, amount, scale, record}
- {op, target, query, filter, amount, scale, record, damageType}
- {op, target, query, filter, id, amount, heroDuration, polarity, dispel, controlImmunity, ethereal, damageTakenPermille, combatModifiers, stacking, sourceAttackBonus, modifiers, rankedModifiers, taunt, stun, disarm, silence, itemBlocked, breakOnDamage, shield, onShieldDepleted, concealment, detectionRadius, form, lifetime, manaShield, immunity, spellImmunity, periodic, barrier, scale, freezeCooldowns, fear, minimapHidden}: A timed (or instance- or life-bound) state on a unit: modifiers, controls, shields, forms and periodic damage. `amount` is the duration in ticks.
- {op, target, query, filter, amount, damageType, polarity}: Removes dispellable statuses; `amount` damages units that lose one.
- {op, target, query, amount, definition, durationTicks, endsWithCaster, maxActive, replace, radius, grants, corpses, line, endsWithChannel}: Creates `amount` units of a definition.
- {op, id, target, amount, members, radius, returnHealthPermille, returnManaPermille, onAllLost}: Splits the caster into linked member units for `amount` ticks.
- {op, ownership, durationTicks, grants, target, query, amount, corpses, healthPermille, manaPermille, placementRadius, supply}: Raises corpses as units.
- {op, id, target, query, amount, healthPermille, manaPermille, placementRadius, placementWaitTicks}: Returns the fallen holder after `amount` ticks; runs from a death trigger.
- {op, target, query, filter, amount, scale, record, resource, restoreCaster, damageType, damagePerDrainedPermille}
- {op, target, query, filter, amount, scale, record}: Restores mana.
- {op, target, query, filter, amount, destination, preserveOffset, behind}: Moves recipients; `amount` is the arrival clearance search radius.
- {op, target, query, filter, amount, toward, minDistance, away, durationTicks}: Drags recipients toward an anchor, as a vortex does: `amount` is the distance per application in hundredths of a world unit. Recipients never come closer than `minDistance` (world units) and never cross ground they could not stand on.
- {op, id, target, query, amount, radius, ignoreTerrain, detectInvisible, endsWithCaster}: A temporary vision source; `amount` is its lifetime in ticks.
- {op, target, query, filter, amount, supply}
- {op, id, target, query, filter, shareVision, amount, lifetime, capacity, digestion}: Carries recipients inside the caster for up to `amount` ticks.
- {op, target, query, filter, amount}
- {op, target, query, filter, amount, record}: Kills an owned non-hero unit other than the caster, bypassing mitigation.
- {op, target, building, consume}: Raises a finished building of the caster's owner: where the caster stands, or at the aim point (the building lattice point nearest it whose ground allows the building). `consume` uses the caster up, as an Alate settles into the mound it founds.
- {op, target, amount, into}: The item whose use cast the program becomes another item in the same slot, keeping its charges (a toggled armlet, boots that switch attribute). Outside an item's use it does nothing.
- {op, target, query, filter, amount, durationTicks, damageDealtPermille, damageTakenPermille, radius}: `amount` images of each recipient for `durationTicks`: units of its definition, level, health and items under the caster's control that deal `damageDealtPermille` and take `damageTakenPermille` of damage, give no bounty and vanish when they die.
- {op, target, amount}: Adds `amount` charges to the carried item whose abilities include this one (D213), up to its most: a passive's trigger filling its own item. Outside an item it does nothing.
- {op, target, amount, task}: Sends the caster, a unit with an inventory, on a courier's round (D214).
- {op, target, query, filter, amount, statuses}: Ends statuses of this ability on the recipients (D215).
- {op, target, query, filter, amount, scope}: Takes `amount` ticks off the recipients' cooldowns (D215): 144000 resets them.

### EffectBinding

Plays an effect when an ability event happens.

| Field | Type | |
|---|---|---|
| **`id`** | string |  |
| **`effect`** | [Id](#id) |  |
| `statusId` | string? |  |
| **`event`** | [EffectEvent](#effectevent) |  |
| **`anchor`** | [BindingAnchor](#bindinganchor) |  |
| `lifetime` | [BindingLifetime](#bindinglifetime) |  |
| `durationFrom` | [FromDelivery](#fromdelivery)? | A travelling layer flies as long as the delivery does. |

### EffectEvent

The ability event an effect plays on.

`"splitStarted"` | `"splitEnded"` | `"returned"` | `"interval"` | `"accepted"` | `"released"` | `"healed"` | `"damaged"` | `"cancelled"` | `"waveStarted"` | `"wave"` | `"finished"` | `"projectile"` | `"impact"` | `"statusApplied"` | `"dispelled"` | `"summoned"` | `"drained"` | `"manaRestored"` | `"teleported"` | `"visionCreated"` | `"criticalStrike"` | `"evaded"` | `"cleaved"` | `"weaponEnhanced"` | `"enhancedHit"` | `"weaponRelease"` | `"weaponOrdered"` | `"weaponOrderCancelled"` | `"death"` | `"kill"` | `"resurrected"` | `"revivalStarted"` | `"revived"` | `"revivalCancelled"` | `"converted"` | `"contained"` | `"releasedContained"` | `"digested"` | `"sacrificed"`

### EmissivePulse

A looping change of a material's emission (an additive material's whole colour): its strength runs from `min` to `max` and back over `period` seconds, along `curve` when given (evenly spaced 0–1 values over one period, looped) or a sine.

| Field | Type | |
|---|---|---|
| **`period`** | number | Seconds per cycle. |
| **`min`** | number |  |
| **`max`** | number |  |
| `curve` | [number]? | 2–8 values 0–1 (0 is `min`, 1 `max`), evenly spaced over the period. |
| `sync` | boolean? | Every placement pulses in step; by default each starts at its own point. |

### Enabled

A behaviour with no settings; its presence switches it on.

object

### Entrance

Offset of a building's entrance from its centre, in half navigation cells.

| Field | Type | |
|---|---|---|
| **`x`** | number |  |
| **`y`** | number |  |

### EnvironmentConditions

The only environment values a map owns; its look comes from the biome.

| Field | Type | |
|---|---|---|
| **`hour`** | number | 0 to 24. |
| **`playing`** | boolean |  |
| `weather` | string? | What drifts through its air (`weather.<name>`, `landscape/weather/`); its atmosphere's default when absent. |
| `dayMinutes` | number? | Minutes of match time a whole day takes while time passes ([`DAY_MINUTES`] when absent): a mission that turns slowly from dusk to night sets a long day. |
| `atmosphere` | string? | The atmosphere the map is seen in (`atmosphere.<name>`, D118); its biome's default when absent. |
| `water` | string? | The water its water takes (`water.<name>`, a profile of `landscape/water/`: still pond, breezy lake, D171); its biome's when absent. |
| `fog` | [MapFog](#mapfog)? | Fog fields over the atmosphere's (`max: 0` turns a fog off). |

### Exactly1

`1`

### Executor

The literal `"statusSource"`: a death trigger on a status runs for its applier.

`"statusSource"`

### Experience

| Field | Type | |
|---|---|---|
| **`unitRewards`** | [integer] |  |
| **`heroRewards`** | [integer] |  |
| **`neutralLevelCap`** | integer |  |
| **`neutralMultipliersPermille`** | [integer] |  |
| **`summonMultiplierPermille`** | integer |  |
| **`globalFallback`** | boolean |  |
| **`soloHeroTierBonusPermille`** | [integer] |  |
| `deny` | [Deny](#deny)? | Denies (Dota's): a unit killed by its own side. Absent: a friendly unit may be attacked at any time and its death pays its foes nothing (Warcraft III). |

### Exploration

Terrain knowledge at match start; never grants current sight of enemies.

`"explored"` | `"hidden"`

### Fall

The way a ramp falls (downhill), north being `z = 0`.

`"n"` | `"ne"` | `"e"` | `"se"` | `"s"` | `"sw"` | `"w"` | `"nw"`

### Felling

| Field | Type | |
|---|---|---|
| **`maxHp`** | integer |  |
| **`fallTicks`** | integer |  |
| **`decayTicks`** | integer |  |

### FightEffects

The effects the scene plays at moments of a fight (D46). Each is played at the moment's place, turned along it (a blow's swing, its direction from the striker) and scaled by its strength (a blow's power, a fire's size).

| Field | Type | |
|---|---|---|
| `hitSpark` | [Id](#id)? | Where a blow lands on a unit or building. |
| `hitDust` | [Id](#id)? | Where a melee blow lands, blown along the swing. |
| `bladeTrail` | [Id](#id)? | Along a swung blade's tip (it travels with it). |
| `burning` | [Id](#id)? | On each fire point of a damaged building while it burns. |

### FileRole

What a file of an asset is for; its file name spells it in snake case ([`package::AssetFile::name`]).

`"geometry"` | `"source"` | `"recipe"` | `"build"` | `"image"` | `"albedo"` | `"normal"` | `"roughness"` | `"metalness"` | `"occlusion"` | `"height"` | `"opacity"` | `"team_mask"` | `"emissive"` | `"wind"` | `"animation"` | `"collision"` | `"walkable"` | `"preview"` | `"reference"` | `"data"` | `"grading"` | `"audio"` | `"generation"`

### FinishLook

The passes after the tone mapper (`shaders/finish.wgsl`): Unreal's FXAA on the display colour, then a luma sharpen.

| Field | Type | |
|---|---|---|
| **`sharpenIntensity`** | number |  |
| **`sharpenClamp`** | number |  |
| **`sharpenRelaxation`** | number |  |
| **`sharpenDepthThreshold`** | number | Centimetres of depth between neighbours at which the sharpening is still whole. |

### Fog

A biome's or a map's fog: distance fog, height fog, either or both.

| Field | Type | |
|---|---|---|
| `distance` | [DistanceFog](#distancefog)? |  |
| `height` | [HeightFog](#heightfog)? |  |
| `blend` | [FogBlend](#fogblend) | How surfaces mix with the fog (display values when absent, D121). |

### FogBlend

How a surface's colour mixes with the fog's.

One of:

- `"linear"`: In linear light, as light scatters: a little dark fog over black lifts it a lot (a quarter of `#3c463c` over black shows as `#1a1c1a`), which washes dark places out (D120). Kept as an option.
- `"display"`: In display values, as Warcraft III mixes it (the default, D121): black takes the fog's share of the fog's displayed colour (a quarter of `#3c463c` shows as `#0f120f`), so a fogged dark place stays dark while distant ground still sinks into the fog's colour.

### FogOfWarLook

The fog of war (a post-process material before the tone mapper): out of sight the scene's light becomes saturate(0.8 x light + 0.1) x `color`, a quarter desaturated.

| Field | Type | |
|---|---|---|
| **`color`** | [number] |  |
| **`ring`** | number | Metres between the 16 rings the sight's edge is blurred over. |
| **`noiseTile`** | number | Metres one repeat of the edge's drifting noise covers. |
| **`strengthMultiplier`** | number | The fog's strength multiplier and sum: the scene's own share is saturate(multiplier x the display-encoded sight + sum). |
| **`strengthSum`** | number |  |

### FogOrigin

Where distance fog counts its distances from.

One of:

- `"eye"`: The eye, as Warcraft III does: zooming out fogs more of the view.
- `"focus"`: The camera's focus (the default): `start` and `end` count from the eye's distance to what it looks at, so the view at its focus fogs the same at every zoom.

### FogStyle

How distance fog thickens with distance (Warcraft III's fog styles).

One of:

- `"linear"`: From none at `start` to full at `end`.
- `"exponential"`: `1 − exp(−density · x)`: thick near, a long tail.
- `"exponentialSquared"`: `1 − exp(−(density · x)²)`: clear near, then a wall.

### Footprint

| Field | Type | |
|---|---|---|
| **`width`** | integer |  |
| **`depth`** | integer |  |
| `round` | boolean? | Blocks the ground as the disc (ellipse) inside its square, not the square itself (a fruit site, D167). Placement keeps to the square. |

### Form

Temporary model, scale and movement class; body clearance stays unchanged.

| Field | Type | |
|---|---|---|
| `movement` | [FormMovement](#formmovement)? |  |
| `opacity` | number |  |
| `asset` | [Id](#id)? |  |
| `combatProfile` | [Id](#id)? | Unit definition supplying weapon damage, range, timing and projectile policy. |
| `scale` | number |  |

### FormMovement

| Field | Type | |
|---|---|---|
| **`locomotion`** | [Locomotion](#locomotion) |  |
| `flightHeight` | number? |  |

### Forward

`"+Z"` | `"-Z"`

### FromBehind

Damage taken from behind: sources inside the rear arc of `arcDegrees` (centred on the holder's back) deal `damageTakenPermille` of their damage.

| Field | Type | |
|---|---|---|
| **`arcDegrees`** | number |  |
| **`damageTakenPermille`** | [Amount](#amount) |  |

### FromDelivery

The literal `"delivery"`.

`"delivery"`

### Garrison

| Field | Type | |
|---|---|---|
| **`capacity`** | integer | Always 1. |
| **`accepts`** | [[Id](#id)] |  |
| **`height`** | number |  |
| `lookoutRadius` | number? |  |
| `crew` | [Id](#id)? | A tower's own gunner: this unit stands in the lookout whenever the building is complete, cannot leave or take orders, and goes with the building. |

### GlowTerm

One term of a [`ModelGlow`]: how far the albedo weighed by `weights` lies from `from` to `to` (it ends after it starts).

| Field | Type | |
|---|---|---|
| **`weights`** | [number] |  |
| **`from`** | number |  |
| **`to`** | number |  |

### GnawSpot

One place a worker gnaws a fruit site from (D167): `x`, `y` in cells from the site's middle in its own frame, where +y faces its hall (turned with the site), and how long one load takes there.

| Field | Type | |
|---|---|---|
| **`x`** | number |  |
| **`y`** | number |  |
| **`workTicks`** | integer |  |

### GradeLut

| Field | Type | |
|---|---|---|
| **`intensity`** | number |  |
| **`rgb`** | string | 4096 `rrggbb` entries, red fastest. |

### Graph

One layer's graph: a particle system whose spawners, values, writers and renderers are nodes, connected by wires.

| Field | Type | |
|---|---|---|
| **`nodes`** | [[Node](#node)] |  |
| `wires` | [[Wire](#wire)] |  |
| `backdrops` | [[Backdrop](#backdrop)] | Named frames grouping nodes on the canvas; the game ignores them. |

### Grid

string

### GridOffset

| Field | Type | |
|---|---|---|
| **`x`** | integer |  |
| **`y`** | integer |  |

### GroundBand

Ground details laid between two distances from the edge.

| Field | Type | |
|---|---|---|
| **`set`** | string | The detail set (one of the map's biome's `details`); a biome without it lays none. |
| **`group`** | string | The set's group whose pieces it lays, mixed. |
| `from` | number |  |
| `to` | number? |  |
| `blend` | number? |  |
| **`cover`** | number | How much of the ground the details cover where it is whole, 0–1 (they may lie over each other: stains are soft). |
| `size` | [number]? | Their size against the pieces' own range, 0 the smallest to 1 the largest (default [0, 1]); details near the edge lie smaller. |

### GroundContact

| Field | Type | |
|---|---|---|
| **`mode`** | [GroundContactMode](#groundcontactmode) |  |
| `underlay` | [ResourceRef](#resourceref)? |  |
| `ambientRadius` | number? |  |

### GroundContactMode

`"pivot"` | `"terrain"` | `"water"` | `"free"`

### GroundTexture

A ground material. Atlas tiles count row-major from the top-left; corner bits are NW=1, NE=2, SW=4, SE=8.

| Field | Type | |
|---|---|---|
| **`tileWorldSize`** | number |  |
| `projection` | [Projection](#projection)? |  |
| **`reflectance`** | number |  |
| `shading` | [Shading](#shading)? |  |
| **`sourceIds`** | [string] |  |
| **`albedo`** | [ResourceRef](#resourceref) |  |
| **`normal`** | [ResourceRef](#resourceref) |  |
| **`occlusion`** | [ResourceRef](#resourceref) |  |
| **`roughness`** | [ResourceRef](#resourceref) |  |
| **`metalness`** | [ResourceRef](#resourceref) |  |
| **`thumbnail`** | [ResourceRef](#resourceref) |  |
| `runtime` | [RuntimeTextures](#runtimetextures)? |  |
| **`atlas`** | [Atlas](#atlas) |  |

### Grow

`count` more of `unit` after every `every` waves sent.

| Field | Type | |
|---|---|---|
| **`every`** | integer |  |
| **`unit`** | [Id](#id) |  |
| **`count`** | integer |  |

### Harvesting

| Field | Type | |
|---|---|---|
| **`activeWorkers`** | integer |  |
| **`recommendedWorkers`** | integer |  |
| **`searchRadius`** | number |  |
| `needsBuilding` | boolean? | Gathered only through a completed building placed on it (`placementOn`), and only by that building's owner's workers (D62: a Substance Well on its deposit). |
| `endless` | boolean? | Never runs out: loads leave its amount as it is (D62). |
| `spots` | [[GnawSpot](#gnawspot)] | Gnaw spots (D167): the places workers work it from, each holding one worker at a time with its own queue. Without them, `activeWorkers` work it from anywhere round. |

### HarvestingCapability

A harvestable model is replaced by `replacement` once felled.

| Field | Type | |
|---|---|---|
| **`replacement`** | [AuthoringId](#authoringid) |  |
| `definition` | [AuthoringId](#authoringid)? |  |

### HeightFog

Fog lying low: densest at and below `top`, thinning upward.

| Field | Type | |
|---|---|---|
| `color` | [Hex](#hex)? | Its colour; the distance fog's when absent. |
| **`top`** | number | World height (metres) at and below which it is densest. Ground at cliff level n stands at 3n metres. |
| **`falloff`** | number | Metres above `top` over which its density falls to a third. |
| **`density`** | number | Thickness per metre of view where densest. |
| `max` | number | Most fog (0–1). |

### HeightMode

One of:

- `"terrain"`: Stands on the terrain, `elevation` above it.
- `"absolute"`: `elevation` is the absolute height.

### Hex

string

### Hill

A hill: a closed curve raising (or, below zero, sinking) the shape inside it.

| Field | Type | |
|---|---|---|
| **`id`** | string |  |
| **`points`** | [[number]] | Control points in world metres (x, z), a closed loop. |
| `sharp` | [integer] |  |
| **`height`** | number | How far it raises the ground inside, metres (±6, D122's range). |
| **`falloff`** | number | How far in from its curve it reaches its height, metres. |

### Id

string

### Immunity

`"spell"` | `"physical"`

### Income

Goods a building makes by itself (D62: a Substance Well pumps its deposit): while it stands complete (and powered, when it needs power, D66) it adds `amount` of `item` to its owner's stock every `intervalTicks`. The item is a currency.

| Field | Type | |
|---|---|---|
| **`item`** | [Id](#id) |  |
| **`amount`** | integer |  |
| **`intervalTicks`** | integer |  |

### InitialConstruction

`"complete"`

### InitialState

| Field | Type | |
|---|---|---|
| `health` | integer? |  |
| `experience` | integer? |  |
| `construction` | [InitialConstruction](#initialconstruction)? |  |
| `amount` | integer? |  |
| `inventory` | {name: integer}? | Goods a building starts with; the items a breakable drops. |
| `quantity` | integer? |  |
| `lootPool` | [Id](#id)? | A breakable's loot pool, rolled when the match starts (its definition's otherwise). |
| `wares` | [[Ware](#ware)]? | A shop's wares in place of its definition's. |

### Inventory

| Field | Type | |
|---|---|---|
| **`slots`** | integer |  |
| **`pickupRange`** | number |  |
| `stashOnDeath` | boolean | What it carries goes to its owner's stash when it dies, instead of to the ground (a courier, D214). |

### ItemEffect

{type, damage, armor, maxHp, modifiers, abilities, ai, upgrades, charges, maxCharges, chargeCost, spendAllCharges, regainTicks, stacks} | {type, modifiers, permanent, onPickup, abilities, charges, ai, maxCharges, chargeCost, spendAllCharges, regainTicks, stacks}

### ItemModifiers

Stat changes an item, aura or item status applies.

| Field | Type | |
|---|---|---|
| `maxHp` | integer? |  |
| `maxMana` | integer? |  |
| `damage` | integer? |  |
| `armor` | integer? |  |
| `healthRegenPerSecond` | number? |  |
| `manaRegenPerSecond` | number? |  |
| `damagePermille` | integer? |  |
| `attackSpeedPermille` | integer? |  |
| `moveSpeedPermille` | integer? |  |
| `cooldownReductionPermille` | integer? |  |
| `lifestealPermille` | integer? |  |
| `meleeReflectionPermille` | integer? |  |
| `spellLifestealPermille` | integer? | Thousandths of the damage its holder deals other than by attacks returned as health (Dota's spell lifesteal, D209). |
| `attackRange` | number? | Extra reach of a ranged weapon, world units (a melee weapon's stays). |
| `castRange` | number? | Extra range of its holder's aimed spells and item uses, world units. |
| `areaPermille` | integer? | Thousandths by which the areas of its holder's spells grow. |
| `rooted` | boolean? |  |
| `controlImmune` | boolean? |  |
| `invulnerable` | boolean? |  |

### ItemStat

What an item's scale reads of the item whose use is cast (D213).

One of:

- `"charges"`: The charges it held when the use was released, before it spent them.

### Kind

`"unit"` | `"building"` | `"item"` | `"resource"`

### Lake

The free water of an outline of kind `water`.

| Field | Type | |
|---|---|---|
| **`outline`** | string | The outline's id. |
| **`surface`** | number | The water's surface, metres. |
| **`depth`** | number | How deep its bed lies under the surface, metres. |

### Landscape

Saved landscape appearance. Generator inputs (`strokes`, `cover`, rivers, imported terrain) never belong in a saved map.

| Field | Type | |
|---|---|---|
| **`environment`** | [EnvironmentConditions](#environmentconditions) |  |

### Layer

A layer: where and when it plays, and its graph.

| Field | Type | |
|---|---|---|
| **`id`** | string | Unique among the effect's layers. |
| `name` | string? |  |
| `enabled` | boolean |  |
| `startTick` | integer | Ticks after the effect starts before this layer's clock starts. |
| `anchor` | [LayerAnchor](#layeranchor) |  |
| `follow` | boolean? | Particles move with the bound actor (default) rather than stay where it was. |
| `offset` | [Vec3](#vec3)? | Metres from the anchor (y up). |
| `sustain` | boolean | Plays as long as its cue lasts (a status, a finite binding's end) rather than the effect's duration. |
| `space` | [Space](#space) | `world`: the emitter moves through a still world, so particles stay where they are born as it moves on (a trail behind a walking unit); `local` (default): they move with it. |
| `travel` | [Travel](#travel)? | The emitter travels from the caster to the target. |
| **`graph`** | [Graph](#graph) |  |

### LayerAnchor

`"source"` | `"target"`

### Learning

Hero level required for each rank.

| Field | Type | |
|---|---|---|
| **`requiredLevels`** | [integer] |  |

### Level

| Field | Type | |
|---|---|---|
| **`experience`** | integer |  |
| **`maxHp`** | integer |  |
| **`damage`** | integer |  |
| **`armor`** | integer |  |
| **`cooldownTicks`** | integer |  |
| **`maxMana`** | integer |  |
| **`healthRegenPerSecond`** | number |  |
| **`manaRegenPerSecond`** | number |  |

### LevelUp

A hero's level-up as players see and hear it.

| Field | Type | |
|---|---|---|
| **`effect`** | [Id](#id) |  |
| `sound` | [Id](#id)? | A world sound event. |

### Light

A point light a piece of scenery always gives (a torch, a lantern, a glowing pool). `x, y, z` is its offset in model metres from the model's origin, or from `socket`, turned and scaled with the placement ([`scenery_look`]).

| Field | Type | |
|---|---|---|
| **`x`** | number |  |
| **`y`** | number |  |
| **`z`** | number |  |
| **`color`** | string | `#rrggbb`. |
| **`intensity`** | number | 0 to 64: the light at its centre (`warcraft`: 1 lights a surface facing it as brightly as its own colour; `linear`), or its strength over the distance squared (`physical`). |
| **`range`** | number | Metres, above 0 and at most 48 (times the placement's scale): where it reaches nothing. |
| `falloff` | [LightFalloff](#lightfalloff)? | How it fades with distance: `warcraft` (the default, Warcraft III's tight pools in display values, D121), `linear` (broad, soft pools in light) or `physical` (the spells' windowed inverse square). |
| `socket` | string? | A model socket (or node) the offset starts from. |
| `flicker` | [LightFlicker](#lightflicker)? |  |

### LightChange

A placement's change to its scenery's light: each field it gives replaces the definition's (`intensity: 0` puts the light out). Without a definition light it adds one, and then needs `color`, `intensity` and `range`.

| Field | Type | |
|---|---|---|
| `x` | number? |  |
| `y` | number? |  |
| `z` | number? |  |
| `color` | string? | `#rrggbb`. |
| `intensity` | number? |  |
| `range` | number? |  |
| `falloff` | [LightFalloff](#lightfalloff)? |  |
| `socket` | string? |  |
| `flicker` | [LightFlicker](#lightflicker)? |  |

### LightFalloff

How a scenery light fades with distance `d` up to its `range`.

One of:

- `"linear"`: `intensity · (1 − d / range)` in light: full at the centre, fading evenly to nothing at the range; broad, soft pools (D118's default until D121).
- `"physical"`: `intensity · window(d) / d²`: the windowed inverse square of spells and effects.
- `"warcraft"`: Warcraft III's lighting, scenery's default (D121): `intensity · colour · (1 − d / range) · N·L` in display values, so intensity 1 lights a surface facing it as brightly as its own colour, and the Warcraft lights on a surface together light it at most that brightly. A tight pool with a bright, yellower heart; the intensities of Warcraft's light records as they are.

### LightFlicker

How a light wavers like a flame: its intensity dips by up to `amount` (0–1), about `rate` times a second (0.1–30). Shown only, never simulated; each placement wavers on its own.

| Field | Type | |
|---|---|---|
| **`amount`** | number |  |
| **`rate`** | number |  |

### Locomotion

Ground units path around obstacles; air units ignore them and collide only with air.

`"ground"` | `"air"`

### LootEntry

| Field | Type | |
|---|---|---|
| `item` | [Id](#id)? | `None` is an empty roll. |
| **`weight`** | integer |  |

### LootPool

| Field | Type | |
|---|---|---|
| **`rolls`** | integer |  |
| `maxTier` | integer? |  |
| **`entries`** | [[LootEntry](#lootentry)] |  |

### ManaShield

| Field | Type | |
|---|---|---|
| **`damagePerMana`** | number |  |
| **`absorbPermille`** | integer |  |

### MapCamera

A saved camera. Yaw 0 puts the eye due south of the target looking north, as the game's own camera; positive yaw turns the eye clockwise seen from above (towards the east).

| Field | Type | |
|---|---|---|
| **`id`** | string | Unique among the mission's cameras; scripts name it. |
| **`x`** | number | What it looks at, navigation cells (fractions allowed). |
| **`y`** | number |  |
| `height` | number? | The target's lift above the ground under it, world units (0 when absent). |
| **`distance`** | number | Eye-to-target distance, world units (2 to 400; the game's camera stands 117 away). |
| **`pitch`** | number | Angle of attack, degrees below the horizon (−30 to 89; the game's is 56). |
| **`yaw`** | number | Rotation round the target, degrees (any; 0 looks north). |
| **`fov`** | number | Vertical field of view, degrees (10 to 100; the game's is 34.3 at 16:9). |
| `roll` | number? | Roll, degrees (−90 to 90; 0 when absent). |

### MapDistanceFog

| Field | Type | |
|---|---|---|
| `style` | [FogStyle](#fogstyle)? |  |
| `from` | [FogOrigin](#fogorigin)? |  |
| `color` | string? | `#rrggbb`. |
| `start` | number? | Metres from the eye where it begins. |
| `end` | number? | Linear: metres from the eye where it is full. |
| `density` | number? | Exponential styles: thickness per metre past `start`. |
| `max` | number? | Most fog, 0–1 (0 turns it off). |

### MapFog

The map's fog fields over its atmosphere's.

| Field | Type | |
|---|---|---|
| `distance` | [MapDistanceFog](#mapdistancefog)? | Fog by distance from the eye. |
| `height` | [MapHeightFog](#mapheightfog)? | Fog lying low: densest at and below a height, thinning upward. |

### MapHeightFog

| Field | Type | |
|---|---|---|
| `color` | string? | `#rrggbb`. |
| `top` | number? | World height (metres) at and below which it is densest; cliff level n stands at 3n metres. |
| `falloff` | number? | Metres above `top` over which its density falls to a third. |
| `density` | number? | Thickness per metre of view where densest. |
| `max` | number? | Most fog, 0–1 (0 turns it off). |

### MapKnowledge

`"public"` | `"hidden"`

### MapOption

A choice the map offers before the match (D204), such as a game mode: the host picks it in the lobby (the first choice by default) and the script reads it with `Match.GetOption(id)`.

| Field | Type | |
|---|---|---|
| **`id`** | string | `A–Z a–z 0–9 . _ -`, at most 64 characters (the match server's rule). |
| **`name`** | string | A text key of the map's text library. |
| **`choices`** | [[OptionChoice](#optionchoice)] | At least one; the first is the default. |

### MapStat

A stat of the map's own (D206), shown for a selected unit beside its damage and armour; the script sets each unit's value with `Unit.SetStat(unit, id, value, bonus)`.

| Field | Type | |
|---|---|---|
| **`id`** | string | As an option's id. |
| **`name`** | string | A text key of the map's text library. |
| `icon` | [Id](#id)? | An image asset; the name's first letters without one. |
| `description` | string? | A text key: the tooltip's body. |

### Mark

What a stamp marks.

One of:

- `"start"` | `"amber"` | `"secret"` | `"shop"` | `"spring"`
- `"camp"`: A camp; `count` its size.
- `"hero"`: A hero; `who` its definition.
- `"objective"`: A main objective; `label` its number.
- `"optional"`: An optional objective; `label` its letter.
- `"beat"`: A story beat; `label` its number.
- `"text"`: Words on the map; `label`.

### MaterialBlend

How a material covers what is behind it.

One of:

- `"opaque"`: Solid.
- `"cutout"`: Alpha-tested at `alphaCutoff` (glTF `MASK`).
- `"alpha"`: Alpha-blended over the scene (glTF `BLEND`).
- `"additive"`: Adds its colour × alpha to the scene, unlit: glow cards, light shafts.
- `"modulate"`: Multiplies the scene by its colour (faded to white by alpha), unlit: stains, shade.
- `"drop"`: A water drop (D227): the scene behind it seen through it as through a lens, the sky reflected at its rim; its colour tints what shows through, its emission glows.

### MaterialOverride

One material's overrides, by its glTF material name. Unset fields keep the glTF's.

| Field | Type | |
|---|---|---|
| **`material`** | string | The glTF material's name. |
| `blend` | [MaterialBlend](#materialblend)? |  |
| `alphaCutoff` | number? | Alpha below which a cutout material is cut, 0–1. |
| `doubleSided` | boolean? |  |
| `castsShadow` | boolean? | Whether the material casts a shadow (blended materials never do). |
| `emissivePulse` | [EmissivePulse](#emissivepulse)? |  |
| `uvScroll` | [number]? | Texture lengths per second every texture of the material scrolls, along U and V. |

### Measure

`"current"` | `"missing"` | `"fractionPermille"`

### Mission

A mission: objectives, regions and the Lua scenario script. Its campaign, its place in it, its presentation, the player's race and the hero level cap are the campaign's (`campaign.json`, docs/campaign.md); a mission map plays on its own too.

| Field | Type | |
|---|---|---|
| `victory` | [Victory](#victory)? | How the match ends (D198): `script` (the script's `win` and `lose` alone, the default: a campaign mission) or `skirmish` (players are out as in a skirmish, by their vital buildings or their last building, and the script may end it too). |
| `objectives` | [[Objective](#objective)]? |  |
| **`regions`** | [[Region](#region)] |  |
| `players` | [[MissionPlayer](#missionplayer)] | The computer players and the campaign AI that plays them (`players`). |
| `cameras` | [[MapCamera](#mapcamera)]? | Saved cameras scenes cut and blend to (`camera.rs`). |
| `interface` | {name: string} | The map's own interface (D202): layout documents in the game's layout format (`ui/<name>.json`, docs/ui.md) by name, as their JSON text. The script shows them and sets their nodes (`UI`); the game builds them beside its own screens. |
| `options` | [[MapOption](#mapoption)] | Choices the map offers before the match (D204). |
| `stats` | [[MapStat](#mapstat)] | Stats of the map's own, shown for selected units (D206). |
| `computers` | [Computers](#computers)? | Who plays the lobby's computer seats (`skirmish` when absent). |

### MissionPlayer

One computer player of a mission. Players the mission lists nowhere stay out of the match; a listed player needs no player start (its units and buildings are what the map places for it).

| Field | Type | |
|---|---|---|
| **`player`** | integer | 2 to [`MAX_PLAYERS`] (player 1 is the campaign's player). On a skirmish map, a seat no start offers, so the lobby never seats anyone else there. |
| `race` | string? | A race id; the rules' default race when absent. |
| **`team`** | [Team](#team) | `ally` joins player 1's team and every `enemy` shares the other team (a mission); a number joins that lobby team (a skirmish map, D198). |
| `vision` | boolean? | An ally shares its sight with player 1 (the default for allies). Enemies never do. |
| `color` | string? | Its team colour over its slot's: a player colour's name ([`COLOR_NAMES`]) or `#rrggbb` (a feral brood's sickly tint). |
| `ai` | [PlayerAi](#playerai) |  |

### ModelBlocker

| Field | Type | |
|---|---|---|
| **`shape`** | [ModelBlockerShape](#modelblockershape) |  |
| **`size`** | [number] |  |
| **`offset`** | [number] |  |

### ModelBlockerShape

`"box"` | `"ellipse"`

### ModelGlow

A colour-keyed glow added to a model's emission (old deposit glow): `color · strength · Π smoothstep(from, to, weights · albedo)` over its three terms.

| Field | Type | |
|---|---|---|
| **`color`** | [number] | Linear colour. |
| **`strength`** | number | 0–8. |
| **`terms`** | [[GlowTerm](#glowterm)] |  |

### ModelTransform

The authored transform; placement scale and rotation apply outside it.

| Field | Type | |
|---|---|---|
| **`scale`** | number |  |
| **`pivot`** | [number] |  |
| **`up`** | [Up](#up) |  |
| **`forward`** | [Forward](#forward) |  |

### Moment

Moments of a unit's or building's life a sound can mark.

One of:

- `"spawn"`: It appears: trained, summoned, revived, or a building placed as a site.
- `"complete"`: A building's construction or upgrade is finished.
- `"death"`: It dies, or a building falls.
- `"impact"`: Its blow or missile lands on its target (heard at the target).

### Mote

Motes of one kind round the view.

| Field | Type | |
|---|---|---|
| **`kind`** | [MoteKind](#motekind) |  |
| **`count`** | integer | How many drift in the field round the view, 1 to [`MAX_MOTES`]. |
| **`color`** | [number] | Linear colour: what snow and rain tint the light falling on them by, and the glow of fireflies (their cores run whiter). |

### MoteKind

What a mote is and how it moves.

One of:

- `"snow"`: Soft flakes drifting down, swaying in a breeze.
- `"rain"`: Thin streaks falling fast, slanted by the wind.
- `"fireflies"`: Sparks wandering low over the ground in loose swarms, blinking (D92).

### Movement

| Field | Type | |
|---|---|---|
| **`speed`** | number |  |
| `walkSpeed` | number? |  |
| `turnRate` | integer |  |
| `idleWander` | boolean? |  |
| `locomotion` | [Locomotion](#locomotion)? |  |
| `flightHeight` | number? | Height above terrain, water or walk deck for air units; 3 when absent. |

### Navigation

| Field | Type | |
|---|---|---|
| **`back`** | [NavigationMeta](#navigationmeta) |  |

### NavigationMeta

| Field | Type | |
|---|---|---|
| **`name`** | string |  |
| **`description`** | string |  |
| **`icon`** | [Id](#id) |  |
| **`priority`** | integer |  |
| `placement` | [ActionPlacement](#actionplacement)? |  |
| `hotkey` | string? |  |

### Network

A building's part in its owner's power network (D66): the disc of `radius` cells around its centre is powered while it is complete and, for a node, powered itself.

| Field | Type | |
|---|---|---|
| **`role`** | [NetworkRole](#networkrole) |  |
| **`radius`** | integer | Cells from the building's centre; research may add to it (`networkRadius`). |

### NetworkRole

What a building does in its race's power network (D66).

One of:

- `"source"`: Powers the ground around it whenever it stands complete (a main hall, a well).
- `"node"`: Extends the network around it, but only while it stands inside the network itself: a chain of nodes must reach back to a source.

### Node

A node: an instance of a catalogue entry ([`crate::catalogue`]) with its unwired inputs' values.

| Field | Type | |
|---|---|---|
| **`id`** | string | Unique within the graph; wires name pins as `<node id>.<pin>`. |
| **`kind`** | string | The catalogue entry, e.g. `random`, `curve`, `billboard`. |
| `name` | string? | A label shown instead of the catalogue's title. |
| `at` | [number] | Where the node sits on the canvas (canvas units; the game ignores it). |
| `inputs` | {name: [Value](#value)} | Values of inputs that no wire feeds; a missing input takes the catalogue default. |
| `atBirth` | boolean | Evaluate once when each particle is born and keep the result, even when the inputs change over the particle's life (sample a curve once, not every step). |
| `collapsed` | boolean | The editor shows the node without its preview. |

### Objective

| Field | Type | |
|---|---|---|
| **`id`** | string |  |
| **`title`** | string |  |
| **`description`** | string |  |
| `optional` | boolean |  |

### ObjectiveKind

`"main"` | `"optional"` | `"secret"` | `"easterEgg"`

### Operation

[Effect](#effect) | [Branch](#branch)

### OptionChoice

| Field | Type | |
|---|---|---|
| **`id`** | string | As an option's id. |
| **`name`** | string | A text key of the map's text library. |

### OutOfRange

The literal `"reject"`.

`"reject"`

### Outline

One outline, as the map stores it.

| Field | Type | |
|---|---|---|
| **`id`** | string |  |
| **`points`** | [[number]] | Control points in world metres (x, z), a closed loop: the last joins the first. |
| `sharp` | [integer] | The points that are corners: the curve passes through them with no tangent continuity. Every other point is smooth. |
| **`level`** | integer | The block level its inside takes (0–15). |
| **`kind`** | [OutlineKind](#outlinekind) |  |
| `settings` | object | Per control point (its index), what holds from it on along the curve. |

### OutlineKind

What an outline's inside is.

One of:

- `"ground"`: Walkable ground at its level.
- `"closed"`: Solid rock (the frame): nothing walks or builds there.
- `"void"`: A bottomless chasm.
- `"water"`: A lake (D191): water with a free surface and depth ([`super::curves::Lake`]); without one, deep water at its level as painted water lies (D141).

### Owned

One of:

- {op, target, query, filter, id, amount, heroDuration, polarity, dispel, controlImmunity, ethereal, damageTakenPermille, combatModifiers, stacking, sourceAttackBonus, modifiers, rankedModifiers, taunt, stun, disarm, silence, itemBlocked, breakOnDamage, shield, onShieldDepleted, concealment, detectionRadius, form, lifetime, manaShield, immunity, spellImmunity, periodic, barrier, scale, freezeCooldowns, fear, minimapHidden}: A timed (or instance- or life-bound) state on a unit: modifiers, controls, shields, forms and periodic damage. `amount` is the duration in ticks.

### Owner

string

### Ownership

`"original"` | `"caster"`

### Page

A story page: one image and some text.

| Field | Type | |
|---|---|---|
| `art` | [Id](#id)? |  |
| **`text`** | string |  |
| `narration` | [Id](#id)? | A voice reading the page: a dialogue sound event (D97). |

### PaintLayer

One ground material painted over the terrain.

| Field | Type | |
|---|---|---|
| **`material`** | string |  |
| **`weights`** | [Grid](#grid) | `f32` blend weight per paint sample ([`super::paint::side`]²), 0 to 1. |

### Patch

One patch of a map.

| Field | Type | |
|---|---|---|
| **`id`** | string | Unique among the map's patches; the scenery and details it made carry it as their `patch`. |
| **`recipe`** | string | The recipe it is made from (`patch.<name>`). |
| `seed` | integer | What its chances come from: the same outline, recipe, density and seed make the same pieces. |
| `density` | number | How dense it is against its recipe (1), 0.1–3. |
| **`outline`** | [[[number]]] | Its outline: rings of world points (x, z), filled even-odd, so a ring inside another is a hole. |
| `painted` | [[integer]] | The ground cells it painted with its recipe's soil and what each held before, so the paint goes with it: runs of `[z, x, length, value]` in world cells. The editor writes it. |

### PeriodicDamage

| Field | Type | |
|---|---|---|
| **`intervalTicks`** | integer |  |
| **`damage`** | [Amount](#amount) |  |
| **`damageType`** | string |  |
| `scale` | [AmountScale](#amountscale)? | Adds a scale of the holder (`source: recipient`) to each pulse (D215). |

### PermanentBonuses

| Field | Type | |
|---|---|---|
| `maxHp` | integer? |  |
| `damage` | integer? |  |
| `armor` | integer? |  |
| `maxMana` | integer? |  |
| `upgrades` | [string]? | Ability upgrades the hero keeps for good (as equipment's `upgrades`). |

### Persistent

A lasting instance that runs the release program every `interval_ticks`.

| Field | Type | |
|---|---|---|
| **`durationTicks`** | [Amount](#amount) |  |
| **`intervalTicks`** | [Amount](#amount) |  |
| **`anchor`** | [PersistentAnchor](#persistentanchor) |  |
| `endsWithCaster` | boolean |  |
| `tetherRange` | number? |  |
| `upkeepMana` | [Amount](#amount) |  |
| `toggle` | boolean |  |
| `delayTicks` | integer | Ticks between the release and the instance's first run: a warning before the blow lands. The duration counts from that first run, which reports an `impact`. |
| `pulse` | [[Operation](#operation)]? | The program of every later pulse; the release program pulses again without one. |

### PersistentAnchor

`"point"` | `"caster"` | `"target"`

### Phase

One of:

- `"during"`
- `"before"`: The opening scene.
- `"after"`: The closing scene.

### Picture

A picture of an outline: a file in the campaign's `outlines/images/`, with what it shows and how it was made, so the next one can build on it.

| Field | Type | |
|---|---|---|
| **`file`** | string | Its file name in `outlines/images/`. |
| `caption` | string? | What it shows, or what it is for. |
| `prompt` | string? | The prompt it was generated from. |
| `model` | string? | The image model that made it. |
| `references` | [string] | The pictures it was made from (files of `outlines/images/`, or art asset ids). |

### Pillars

| Field | Type | |
|---|---|---|
| `play` | string? |  |
| `character` | string? |  |
| `story` | string? |  |

### Placement

| Field | Type | |
|---|---|---|
| `activation` | [Activation](#activation)? |  |
| **`id`** | string |  |
| `mapKnowledge` | [MapKnowledge](#mapknowledge)? |  |
| **`definition`** | [Id](#id) |  |
| **`position`** | [Point](#point) |  |
| `rotation` | number |  |
| **`owner`** | [Owner](#owner) |  |
| `initialState` | [InitialState](#initialstate)? |  |
| `appearance` | [Appearance](#appearance)? |  |
| `locked` | boolean? | The map editor's Lock (D175): a click there passes over it. Nothing else reads it. |
| `vital` | boolean? | A building its owner's team cannot lose (D198): on a map that marks any, a team is out once every vital building of its players has fallen (a Heart, a throne), and a player without buildings is not out while its team has one standing. |

### PlacementNear

| Field | Type | |
|---|---|---|
| **`source`** | [Id](#id) |  |
| **`radius`** | integer |  |

### PlacementOn

A building placed exactly on a standing resource of `source` (a refinery on its geyser): it snaps to the resource, covers its footprint, and leaves it intact when it is gone (D62).

| Field | Type | |
|---|---|---|
| **`source`** | [Id](#id) |  |

### Playable

A rectangle of cells: `x`, `z` its first cell, `width` and `height` cells across.

| Field | Type | |
|---|---|---|
| **`x`** | integer |  |
| **`z`** | integer |  |
| **`width`** | integer |  |
| **`height`** | integer |  |

### PlayerAi

| Field | Type | |
|---|---|---|
| `behaviour` | [Behaviour](#behaviour) |  |
| `dormant` | boolean | Present but inactive until the script wakes it (`Ai.Start`): its placements marked `activation: "script"` appear then, and its behaviour starts. |
| `rebuild` | boolean? | Base and Waves rebuild destroyed buildings the map placed (default true). |
| `waves` | [[WaveLine](#waveline)] | Wave lines, played by the Waves behaviour (kept for a script that switches to it). |
| `skirmish` | [SkirmishLimits](#skirmishlimits)? | The Skirmish behaviour's limits. |

### PlayerStart

Where a player's fort stands. `x`/`z` are navigation cells on half-cell steps.

| Field | Type | |
|---|---|---|
| **`player`** | integer | 1 to 32 ([`crate::placement::MAX_PLAYERS`]). |
| **`x`** | number |  |
| **`z`** | number |  |
| `rotation` | integer? | Degrees: 0, 90, 180 or 270. |
| `setup` | string | Starting setup id (`rules.startingSetup` or a race's setup); any when empty. |
| `mainFort` | string | Placement id of the fort whose loss defeats the player; empty when its setup has no fort (a start of only units, D198). |
| `team` | integer? | The lobby team (1 to 4) this seat plays on, locked; the lobby's choice when absent (D198). |

### Point

A navigation-cell address. Placements of static foundations may sit on half cells.

| Field | Type | |
|---|---|---|
| **`x`** | number |  |
| **`y`** | number |  |
| `surface` | string? |  |

### PointSettings

What a control point sets for the curve from it on, until a later point sets the same.

| Field | Type | |
|---|---|---|
| `seed` | integer? | The rock kit's rocks along the walls there (D193): another seed, other rocks. |
| `skirt` | boolean? | Whether the walls there wear their skirt (D193: a rock kit's face rocks and rubble); without it the wall is its plain sheet under the lip. Absent: they do. |

### Polarity

`"positive"` | `"negative"`

### PoolResource

`"health"` | `"mana"`

### PortraitFrame

What a model's close dialogue portrait frames (asset.json `display.portrait`), in the model's own space (its metres, before its display scale): a cube of side `size` round `focus`, for a model whose automatic framing misses its face; `turn` turns the model that many degrees about its vertical axis (default −18, a little to the viewer's left), for a face its gear hides from the front.

| Field | Type | |
|---|---|---|
| **`focus`** | [number] |  |
| **`size`** | number |  |
| `turn` | number? |  |

### Power

What a building needs from its owner's power network (D66).

One of:

- `"required"`: Placed only where its centre is powered, and its work (training, research, upgrades, revival, a lookout's shots) pauses while it is not.

### Presence

How a cast member stands in a step.

One of:

- `"on"`: On stage.
- `"mentioned"`: Named but not seen.
- `"joins"`: First playable here.
- `"leaves"`: Leaves the story here.
- `"open"`: Not decided.

### Presentation

How an ability looks and sounds: caster animations, icon and visual effects by event.

| Field | Type | |
|---|---|---|
| `icon` | [Id](#id)? |  |
| **`animations`** | [Animations](#animations) |  |
| **`effects`** | [[EffectBinding](#effectbinding)] |  |
| `push` | number? | How hard a body its damage kills is thrown along the blow, from where it came to where it landed (D114): world units per second at the top of the body; the game's default without. |

### PresentationState

What a model is doing, as its presentation effects and sounds name it (D65, D97).

One of:

- `"walk"` | `"run"` | `"charge"` | `"attack"` | `"hit"` | `"carry"` | `"carry_walk"` | `"carry_run"` | `"build"` | `"chop"`
- `"always"`: Whenever it stands in sight (a building complete).
- `"move"`: A unit walking, running, carrying or charging.
- `"cast"`: A unit in any cast.
- `"idle"`: A unit's animation states.
- `"work"`: A building training, researching, upgrading, reviving, earning or gathered from.
- `"spawn"`: A building's trained unit leaving, once per unit.

### Production

| Field | Type | |
|---|---|---|
| **`mode`** | [ProductionMode](#productionmode) |  |
| **`outputs`** | [[Id](#id)] |  |
| **`workerSlots`** | integer | 0 or 1. |
| `queueCapacity` | integer? |  |
| `workRadius` | integer? |  |
| `jobName` | string? |  |

### ProductionMode

`"automatic"` | `"queued"`

### Progression

| Field | Type | |
|---|---|---|
| **`levels`** | [[Level](#level)] |  |
| **`experienceRadius`** | integer |  |

### Projectile

| Field | Type | |
|---|---|---|
| **`speed`** | integer |  |

### Projection

Cliff overlays project vertically and never replace top paint.

{type, verticalWorldSize, startSlope, fullSlope}

### Race

| Field | Type | |
|---|---|---|
| **`name`** | string |  |
| **`description`** | string |  |
| `hud` | [RaceHud](#racehud)? |  |
| `construction` | [ConstructionPresentation](#constructionpresentation)? |  |
| `startingSetup` | [StartingSetup](#startingsetup)? |  |
| **`roster`** | [[Id](#id)] |  |
| `sounds` | [RaceSounds](#racesounds)? | Its spoken alerts and skirmish music (D97). |

### RaceHud

Optional interface art; absent pieces keep the UI theme's default.

| Field | Type | |
|---|---|---|
| `frame` | [Id](#id)? |  |
| `resources` | [Id](#id)? |  |

### RaceSounds

A race's sounds: its spoken alerts and its music in skirmish.

| Field | Type | |
|---|---|---|
| `alerts` | {name: [Id](#id)} | What a player of the race hears when a message reaches them, by the message's text key (`message.research-completed`, `alert.under-attack`). |
| `music` | [[Id](#id)] | Music events, shuffled, for the race's player in a skirmish. |

### Ramp

One ramp, as the map stores it.

| Field | Type | |
|---|---|---|
| **`x`** | integer | Where it meets the cliff: the middle of its opening on the cliff's edge, in world cells. |
| **`z`** | integer |  |
| **`fall`** | [Fall](#fall) | The way it falls: straight out from the cliff. |
| **`width`** | integer | Cells across, [`LEAST`] to [`MOST`], even (its sides on the cells' edges). |
| **`length`** | integer | Cells along its fall, [`LEAST`] to [`MOST`]. |
| `cut` | integer | Cells of its length cut into the plateau: 0 lies all before the cliff, `length` all in a notch. |
| `edges` | [Edges](#edges) |  |

### Range

A fixed value or a `[min, max]` range.

number | [number]

### RankedReference

[Id](#id) | {byRank}

### RecipientOrder

One of:

- `"nearest"` | `"lowest-health"`
- `"random"`: A seeded random order (D215).

### RecipientQuery

Units around a centre that an operation applies to instead of the aim itself.

| Field | Type | |
|---|---|---|
| **`center`** | [Anchor](#anchor) |  |
| **`radius`** | [Amount](#amount) |  |
| **`relations`** | [[Relation](#relation)] |  |
| `allowSelf` | boolean |  |
| `includeBuildings` | boolean |  |
| `excludePrimary` | boolean |  |
| `maxTargets` | integer |  |
| `order` | [RecipientOrder](#recipientorder) |  |
| `arcDegrees` | number? | Only units inside this arc of the aim direction, seen from the centre (a cone, D215). |
| `width` | number? | Only units within this many world units of the ray from the centre along the aim direction, ahead of it (a strip, D215). |

### Region

A named circle scripts refer to.

| Field | Type | |
|---|---|---|
| **`id`** | string |  |
| **`x`** | integer | Navigation cell, 0 to 2047. |
| **`y`** | integer |  |
| **`radius`** | number | Above 0, at most 64. |

### Relation

How a unit stands to the caster's owner.

`"ally"` | `"enemy"`

### Research

| Field | Type | |
|---|---|---|
| **`name`** | string |  |
| **`description`** | string |  |
| **`icon`** | [Id](#id) |  |
| **`priority`** | integer |  |
| `requires` | [[Id](#id)]? |  |
| `follows` | [Id](#id)? | The previous level of a research chain (Plating I before Plating II). The command card shows a chain one level at a time in its first level's slot: this level stays hidden until the previous one is queued, under way or done, then takes its place (disabled until the previous one is done). It must also be in `requires`. |
| **`items`** | [[Cost](#cost)] |  |
| **`workTicks`** | integer |  |
| **`effects`** | [[ResearchEffect](#researcheffect)] |  |

### ResearchEffect

| Field | Type | |
|---|---|---|
| **`units`** | [[Id](#id)] |  |
| `maxHp` | integer? |  |
| `armor` | integer? |  |
| `damagePermille` | integer? |  |
| `treeWorkRate` | integer? |  |
| `splashRadius` | number? |  |
| `splashSlowPermille` | integer? |  |
| `chargeCooldownPermille` | integer? |  |
| `attackSpeedPermille` | integer? | Faster weapon cycles: 250 makes 25% more attacks. |
| `moveSpeedPermille` | integer? | Faster movement: 200 is 20% faster. |
| `abilityRanks` | {name: integer}? | Ability bindings (by binding id) raised to at least this rank: 1 unlocks an ability the unit trains without (`initialRank` 0), 2 strengthens it. |
| `networkRadius` | integer? | Cells added to the network radius of the listed buildings (D66); `units` then lists buildings with a `network`. |
| `tunnelThroughputPermille` | integer? | More units a second through the listed tunnel mounds: 500 lets 50% more through. |

### ResearchQueue

| Field | Type | |
|---|---|---|
| **`outputs`** | [[Id](#id)] |  |
| **`queueCapacity`** | integer |  |

### ResourceRef

A file of an asset by role and 1-based index.

| Field | Type | |
|---|---|---|
| **`role`** | [FileRole](#filerole) |  |
| **`index`** | integer | 1–1024. |

### ResourceStage

| Field | Type | |
|---|---|---|
| **`remaining`** | number |  |
| **`asset`** | [Id](#id) |  |

### ResourceVisuals

Full alternatives and shared depletion models, chosen by remaining/initial amount.

| Field | Type | |
|---|---|---|
| **`variants`** | [[Id](#id)] |  |
| **`stages`** | [[ResourceStage](#resourcestage)] |  |
| `cargo` | [Id](#id)? | The model a worker carries home from it (a chunk of fruit, D167), in place of the harvested item's own model. |

### Restoration

A spring (Warcraft III's Fountain of Health and Fountain of Mana): every `intervalTicks` every living unit within `radius` cells of its footprint, of any owner, regains `health` plus `healthPermille` of its maximum health, and `mana` plus `manaPermille` of its maximum mana.

| Field | Type | |
|---|---|---|
| **`radius`** | number | Cells from the footprint's edge. |
| **`intervalTicks`** | integer |  |
| `health` | integer? |  |
| `healthPermille` | integer? |  |
| `mana` | integer? |  |
| `manaPermille` | integer? |  |

### ResultStat

One of:

- `"applied"` | `"count"` | `"health"` | `"maxHealth"` | `"mana"` | `"maxMana"`
- `"kills"`: Recipients the operation killed (D215).

### ResurrectTarget

`"caster"` | `"point"`

### RevalidateAtRelease

`["caster","target","range","visibility","relationship"]`

### Revival

| Field | Type | |
|---|---|---|
| **`items`** | [[Cost](#cost)] |  |
| **`itemsPerLevel`** | [[Cost](#cost)] |  |
| **`workTicks`** | integer |  |
| **`workTicksPerLevel`** | integer |  |
| **`queueCapacity`** | integer |  |

### River

A river: an open curve with a surface height, a width and a depth at each control point (a shorter list repeats its last value), interpolated along the curve.

| Field | Type | |
|---|---|---|
| **`id`** | string |  |
| **`points`** | [[number]] | Control points in world metres (x, z), from one end to the other. |
| `sharp` | [integer] | The points that are corners. |
| **`surface`** | [number] | The water's surface at each control point, metres. |
| **`width`** | [number] | Its width at each control point, metres. |
| **`depth`** | [number] | How deep its bed lies under the surface at each control point, metres. |

### RuntimeTextures

Packed runtime textures (`data` resources).

| Field | Type | |
|---|---|---|
| **`albedoRoughness`** | [ResourceRef](#resourceref) |  |
| **`normalOpacity`** | [ResourceRef](#resourceref) |  |
| **`occlusionMetalness`** | [ResourceRef](#resourceref) |  |

### SavedScene

The saved scene: committed terrain plus placed objects. Procedural layers are editor-only and never part of a saved map.

| Field | Type | |
|---|---|---|
| **`terrain`** | [TerrainData](#terraindata) |  |
| **`objects`** | [[AuthoredObject](#authoredobject)] |  |
| `details` | [[Detail](#detail)] | Ground details (D133), in placement order. |
| `patches` | [[Patch](#patch)] | The editor's patches (D169): what made the scenery and details tagged with them. |

### ScaleSubject

Whose map stat a scale reads.

`"caster"` | `"target"` | `"recipient"`

### ScatterPiece

One piece of a set.

| Field | Type | |
|---|---|---|
| **`scenery`** | string | A scenery id. |
| `weight` | number? | How often it is picked against the set's others (default 1). |
| `radius` | number? | How far, in metres at scale 1, other pieces keep from its middle (default: half the widest side of its largest blocker, or 1 m without any). |
| `scale` | [number]? | The scale this piece is laid at, picked between the two, in place of the set's. |

### SceneryCategory

`"units"` | `"foliage"` | `"terrain"` | `"water"` | `"landmark"` | `"resource"` | `"other"`

### SceneryEffect

A looping effect a piece of scenery plays while it is on screen (a torch's flame, a brazier's fire): `effect` from a model socket (or node), else the model's origin, offset by `x, y, z` model metres.

| Field | Type | |
|---|---|---|
| **`effect`** | [AuthoringId](#authoringid) | An effect id (`effect.…`). |
| `socket` | string? |  |
| `x` | number? |  |
| `y` | number? |  |
| `z` | number? |  |

### SceneryHarvesting

| Field | Type | |
|---|---|---|
| **`definition`** | [AuthoringId](#authoringid) |  |

### SceneryType

`prop` sits on dry land, `span` (bridges) and `ground` anywhere.

`"prop"` | `"span"` | `"ground"`

### SelectionClass

`"army"` | `"worker"`

### Shading

`"physical"` | `"painted"`

### Shape

A stroke: `points` in map cells `[x, z]`.

| Field | Type | |
|---|---|---|
| **`brush`** | [Brush](#brush) |  |
| **`points`** | [[number]] |  |

### Shell

| Field | Type | |
|---|---|---|
| **`flightTicks`** | integer |  |
| **`radius`** | number |  |
| **`slowPermille`** | integer |  |
| **`slowTicks`** | integer |  |

### ShieldDepletion

One of:

- `"retain"`: Keep the status until its ordinary lifetime ends.
- `"remove"`: End the whole status after absorbing the final point.

### Shop

A shop (Warcraft III's Goblin Merchant): a player buys one of its wares for a hero of theirs standing within `range` cells of its footprint, with goods from their stock. The item goes straight into the hero's inventory. A placement may sell other wares (`initialState.wares`).

| Field | Type | |
|---|---|---|
| **`range`** | number | Cells from the footprint's edge. |
| **`wares`** | [[Ware](#ware)] |  |
| `stash` | integer? | A stash of this many slots per player (D214): what a player buys here with none of their carriers in range waits in it, and a unit of theirs with an inventory near any shop with a stash takes it. |

### Shot

A cinematic's shot.

| Field | Type | |
|---|---|---|
| `framing` | string? | `wide`, `medium`, `close`, `two-shot`, `over`… |
| **`action`** | string |  |
| `speaker` | string? |  |
| `line` | string? |  |
| `seconds` | number? |  |

### Sketch

A map sketched on the tabletop: shapes and stamps in map cells, on a square of `size`.

| Field | Type | |
|---|---|---|
| **`size`** | integer | Cells per side (a map size). |
| `shapes` | [[Shape](#shape)] |  |
| `stamps` | [[Stamp](#stamp)] |  |

### SkirmishLimits

How the Skirmish behaviour is held back.

| Field | Type | |
|---|---|---|
| `style` | string? | `standard`, `rush`, `expand` or `tech`; drawn from the match seed when absent. |
| `armyCap` | integer? | Most fighters it fields. |
| `pace` | number? | Decision intervals multiplied by this (1 to 10; 2 plays at half speed). |
| `income` | number? | Gathered goods multiplied by this (0 to 4; 0.5 halves its income). |

### Soil

The soil a patch paints.

| Field | Type | |
|---|---|---|
| **`texture`** | string | A ground texture of the map's biome (its layer's `albedo`, `asset.terrain.<name>`); a biome without it paints none. |
| `from` | number | Metres in from the edge where the painted cells begin (the depth wanders as the bands' does). |

### SoundBinding

A sound a unit or building makes: looping while it is in `state` (the states of D65's effects), once whenever its clip crosses the animation `event`, or once at a moment `on`. Exactly one of the three. It sounds from the model's origin.

| Field | Type | |
|---|---|---|
| **`sound`** | [Id](#id) |  |
| `state` | [PresentationState](#presentationstate)? |  |
| `event` | string? |  |
| `on` | [Moment](#moment)? |  |

### SoundCategory

What kind of sound, which decides its bus, its clock, whether it is placed in the world and its voice budget.

One of:

- `"world"`: Placed in the world: steps, blows, buildings at work, deaths (game time).
- `"effect"`: Played by an effect's Sound node: spells, impacts, auras (placed, game time; its own voices, which start late rather than not at all).
- `"voice"`: A unit answering its commanding player: not placed, one at a time (game time).
- `"interface"`: The interface and a race's spoken alerts (wall clock).
- `"ambience"`: Loops of the place: a biome's air, streams and falls (game time).
- `"music"`: Tracks of a playlist, streamed (wall clock).
- `"dialogue"`: Spoken story: a dialogue line's voice, a page's narration (wall clock, streamed).

### SoundRules

`rules/sounds.json`: the game's own sounds.

| Field | Type | |
|---|---|---|
| `menu` | [[Id](#id)] | The main menu's music, shuffled. |
| `victory` | [Id](#id)? | Stings when a match is won or lost. |
| `defeat` | [Id](#id)? |  |
| `interface` | {name: [Id](#id)} | Interface sounds by what they mark: `click`, `refused`, `objective`, `message`… |

### Space

Where a layer's particles live as its emitter moves.

One of:

- `"local"`: They move with it.
- `"world"`: They stay where they are born as it moves on (a trail).

### SpellImmunity

`"hostile"` | `"all"`

### SplitShot

| Field | Type | |
|---|---|---|
| **`targets`** | [Amount](#amount) |  |
| **`radius`** | [Amount](#amount) |  |
| **`damagePermille`** | [Amount](#amount) |  |
| `includeBuildings` | boolean |  |

### StackScope

`"source"` | `"ability"`

### Stacking

Reapplication refreshes all stacks; additive numeric modifiers scale per stack.

| Field | Type | |
|---|---|---|
| **`max`** | integer |  |
| **`scope`** | [StackScope](#stackscope) |  |
| `lossOnDeathPermille` | integer? | `lifetime: permanent` only: the share of its stacks the holder loses at each death. |

### Stamp

| Field | Type | |
|---|---|---|
| **`mark`** | [Mark](#mark) |  |
| **`x`** | number |  |
| **`z`** | number |  |
| `label` | string? |  |
| `count` | integer? |  |
| `who` | string? |  |

### StartingGathering

| Field | Type | |
|---|---|---|
| **`item`** | [Id](#id) |  |
| **`workers`** | integer |  |
| **`radius`** | integer |  |

### StartingHero

| Field | Type | |
|---|---|---|
| **`default`** | [Id](#id) |  |
| **`choices`** | [[Id](#id)] |  |
| **`offset`** | [GridOffset](#gridoffset) |  |

### StartingSetup

| Field | Type | |
|---|---|---|
| **`id`** | [Id](#id) |  |
| `fort` | [Id](#id)? | The hall a start gets; none: the start is only its units (a hero, a selector, D198). |
| `hero` | [StartingHero](#startinghero)? |  |
| `gathering` | [[StartingGathering](#startinggathering)]? |  |
| **`inventory`** | {name: integer} |  |
| **`units`** | [[StartingUnit](#startingunit)] |  |

### StartingUnit

| Field | Type | |
|---|---|---|
| **`definition`** | [Id](#id) |  |
| **`offset`** | [GridOffset](#gridoffset) |  |

### StateEffect

An effect a building, unit or item plays from one of its model's sockets: looping for as long as it is in `state` (one of its kind's [`PresentationState::of`]), or once whenever its clip crosses the animation event `event`. Exactly one of `state` and `event`.

| Field | Type | |
|---|---|---|
| **`effect`** | [Id](#id) |  |
| `state` | [PresentationState](#presentationstate)? |  |
| `event` | string? |  |
| `socket` | string? | Socket name (`capabilities.sockets`) or a model node named `socket*`; the model's origin without one. |

### StatusLifetime

One of:

- `"duration"` | `"untilDeath"`
- `"instance"`: Ends with the persistent instance that applied it.
- `"permanent"`: Kept through the holder's death and revival; never expires (D215).

### Step

One step of a campaign.

One of:

- {kind, id, title, art, music, draft}: A title card.
- {kind, id, title, pages, music, draft}: Full-screen pages of art and text.
- {kind, id, map, title, chapterLine, art, story, heroLevelCap, tech, music, draft}: A playable map.
- {kind, id, title, note, music, draft}: A cinematic; for now a placeholder card with a note of what it will show.
- {kind, id}: Where early access ends: one in all the campaigns. Players get the end card here, and a release leaves out everything after it.

### Storage

| Field | Type | |
|---|---|---|
| **`capacity`** | integer |  |
| **`accepts`** | [[Id](#id)] |  |
| `dropoff` | boolean? |  |
| `gathering` | [BaseGathering](#basegathering)? | Resource-site workforce shown above this base (not a worker cap). |

### Subject

The two actors of a cast.

`"target"` | `"caster"`

### SummonCorpseQuery

A corpse query that also limits how many corpses a summon consumes.

| Field | Type | |
|---|---|---|
| **`radius`** | [Amount](#amount) |  |
| **`relations`** | [[CorpseRelation](#corpserelation)] |  |
| `filter` | [TargetFilter](#targetfilter)? |  |
| `order` | [CorpseOrder](#corpseorder) |  |
| **`maxTargets`** | [Amount](#amount) | `amount` summons are created per consumed corpse. |

### SupplyPolicy

`"require"` | `"allow-over-cap"`

### TargetFilter

Restricts which units qualify; every present criterion must hold. Units without a level count as level 1.

| Field | Type | |
|---|---|---|
| `locomotion` | [[Locomotion](#locomotion)]? |  |
| `heroes` | boolean? |  |
| `summoned` | boolean? |  |
| `natures` | [[UnitNature](#unitnature)]? |  |
| `minLevel` | integer? |  |
| `maxLevel` | integer? |  |
| `buildings` | boolean? | `true` buildings only, `false` units only (repairs that also mend structures). |

### TargetSubject

The literal `"target"`.

`"target"`

### Targeting

What the ability may be aimed at.

| Field | Type | |
|---|---|---|
| `condition` | [AbilityCondition](#abilitycondition)? |  |
| `filter` | [TargetFilter](#targetfilter)? |  |
| `includeBuildings` | boolean? |  |
| **`kind`** | [TargetingKind](#targetingkind) |  |
| `radius` | [Amount](#amount)? | Area radius of point aims. |
| `maxTargets` | integer? |  |
| **`alive`** | [True](#true) |  |
| **`visible`** | boolean |  |
| **`relations`** | [[Relation](#relation)] |  |
| **`allowSelf`** | boolean |  |
| **`range`** | [Amount](#amount) |  |
| **`outOfRange`** | [OutOfRange](#outofrange) |  |

### TargetingKind

One of:

- `"unit"` | `"point"`
- `"self"`: `"self"`.

### Team

`"ally"` | `"enemy"` | integer

### TeamColor

| Field | Type | |
|---|---|---|
| **`mode`** | [TeamColorMode](#teamcolormode) |  |
| **`slots`** | [string] | Material slots that take the player colour. |
| `mask` | [ResourceRef](#resourceref)? |  |

### TeamColorMode

`"material"` | `"mask"`

### Tech

What a mission changes in the campaign race's tech.

| Field | Type | |
|---|---|---|
| `new` | [[Id](#id)] | Unlocked from this mission on, for the rest of the campaign. |
| `blocked` | [[Id](#id)] | Taken away in this mission only. |

### TerrainData

Committed terrain samples, as stored.

| Field | Type | |
|---|---|---|
| **`size`** | integer | Playable cells per side; equals the map size. |
| **`heights`** | [Grid](#grid) | `f32` ground height per vertex, [`HEIGHT_MIN`] to [`HEIGHT_MAX`]. |
| **`waterHeights`** | [Grid](#grid) | `f32` water surface per vertex, [`DRY_WATER_HEIGHT`] to [`HEIGHT_MAX`]. |
| **`waterFlow`** | [Grid](#grid) | [`WaterFlow`] per cell. |
| **`paint`** | [[PaintLayer](#paintlayer)] |  |
| `blocked` | [Grid](#grid)? | `u8` per cell (halo included), nonzero where the ground is closed: nothing walks or builds there. Optional (`terrain/blocked.grid`). |
| `blocks` | [Grid](#grid)? | The blockout the heights, water and closed cells were made from (D80, D190), 4 bytes per cell, halo included ([`super::blocks`]). Optional (`terrain/blocks.grid`); the simulation never reads it. |
| `weights` | [Grid](#grid)? | The painted ground (D188): `u8` weights of the biome's ground layers after the base, two samples per cell along each side, one slice of rows per layer ([`super::paint`]). Optional (`terrain/paint.grid`). |
| `walls` | [Grid](#grid)? | The walls' texture painted cell by cell, `u8` per cell (halo included): 0 is the biome's wall, n its wall n (`blocks.walls`, from 1). A wall takes the cell at its top (D125). Optional (`terrain/walls.grid`). |
| `grassCover` | [Grid](#grid)? | Grass painted cell by cell, `u8` per cell (halo included): 0 none, n the biome's grass kind n (its `grass` list, from 1). Render only: drawn as blades, never seen by the simulation. Optional (`terrain/grass-cover.grid`). |
| `shape` | [Grid](#grid)? | The sculpted ground (D122, D190): `i16` centimetres per cell corner (`(span + 1)²`, halo included) over the level, so hills, slopes and hollows shape the ground within a level ([`super::shape`]). Optional (`terrain/shape.grid`); absent means flat levels. |
| `ramps` | [[Ramp](#ramp)] | The ramps placed over the blocks (D160, [`super::ramp`]): each one object the ground is made from. Optional (`terrain/ramps.json`). |
| `outlines` | [[Outline](#outline)] | The outlines laid over the blocks (D191, [`super::outline`]): curves at a level, stacked, the last on top. Optional (`terrain/outlines.json`). |
| `curves` | [Curves](#curves) | The lakes, ramps on outlines, rivers and hills (D191, [`super::curves`]). Optional (`terrain/curves.json`). |
| `blocksBase` | [Grid](#grid)? | The base layer under the outlines: the blocks as the cell tools painted them, 4 bytes per cell as `blocks`, which holds what the outlines made of it. Present while the map has outlines or rivers (`terrain/blocks-base.grid`). |

### TextureBinding

Textures of a model's material from another asset: each slot names an image of `asset` by its file stem (`albedo`, `normal_2`).

| Field | Type | |
|---|---|---|
| **`asset`** | [AuthoringId](#authoringid) | The asset holding the images: a `texture` asset (a kit's texture set). |
| `material` | string? | The glTF material it textures; absent, every material without a binding of its own. |
| `baseColor` | string? |  |
| `normal` | string? |  |
| `metallicRoughness` | string? | glTF layout: g = roughness, b = metalness. |
| `occlusion` | string? |  |
| `emissive` | string? |  |
| `overlayMask` | string? | A layered rock's overlay mask (metallic, roughness, occlusion, blend height). |

### Thread

| Field | Type | |
|---|---|---|
| `mark` | [ThreadMark](#threadmark) |  |
| **`text`** | string |  |

### ThreadMark

`"opens"` | `"carries"` | `"closes"`

### Travel

An emitter travelling from the caster to the target over `duration_ticks` (a delivery's flight when the binding takes its duration from it), `arc_height` metres high at the middle, or falling onto the target from `drop_height` metres above it; a delivery in flight carries it where the missile is.

| Field | Type | |
|---|---|---|
| **`durationTicks`** | integer |  |
| `arcHeight` | number? |  |
| `dropHeight` | number? |  |

### Trigger

Operations run when an event happens to the holder.

| Field | Type | |
|---|---|---|
| **`id`** | string |  |
| **`event`** | [TriggerEvent](#triggerevent) |  |
| `intervalTicks` | [Amount](#amount)? | Interval triggers only; the first pulse comes after this many ticks. |
| `weapon` | [TriggerWeapon](#triggerweapon)? |  |
| `blockedBySilence` | boolean? |  |
| `includeBuildings` | boolean? |  |
| `filter` | [TargetFilter](#targetfilter)? | For kill or weaponRelease: filters the hostile victim. |
| `executor` | [Executor](#executor)? |  |
| `cooldownTicks` | [Amount](#amount)? |  |
| `whileStatus` | string? |  |
| `chancePermille` | integer |  |
| `every` | integer |  |
| `manaCost` | [Amount](#amount) |  |
| `radius` | number? | `nearbyCast` and `nearbyDeath` only: how far from the holder, world units. |
| `condition` | [AbilityCondition](#abilitycondition)? | Fires only while this holds, the holder as caster and the other unit as target (hit, damage, targeted and cast triggers); checked before the cooldown starts. |
| `block` | boolean? | Targeted triggers only: the spell does nothing to the holder. |
| `reflect` | boolean? | Targeted triggers only: the spell is cast back at its caster. |
| `threshold` | [Amount](#amount)? | Damage triggers only: fires once the damage taken since it last fired reaches this much (D215). |
| `itemCharges` | integer? | Item abilities only: charges of the item that gives the ability each firing spends; it fires only while the item holds them, and a consumable is gone with its last. |
| **`operations`** | [[Operation](#operation)] |  |

### TriggerEvent

One of:

- `"interval"` | `"weaponRelease"` | `"weaponHit"` | `"meleeDamaged"` | `"damaged"` | `"death"` | `"kill"`
- `"targeted"`: An enemy's spell aimed at the holder reaches it; the operations' target is the spell's caster.
- `"cast"`: The holder releases a spell aimed at an enemy unit; the operations' target is it.
- `"nearbyCast"`: An enemy hero releases a spell within the trigger's `radius` of the holder; the operations' target is that hero (D213).
- `"nearbyDeath"`: An enemy hero dies within the trigger's `radius` of the holder; the operations run at the holder (D213).
- `"released"`: The holder releases a spell of its own, any aim, not an item's use; the target is the aimed unit, else the holder (D215).
- `"weaponDamaged"`: A weapon blow, melee or ranged, hurts the holder; the target is the attacker (D215).
- `"expired"`: The `whileStatus` status ran out on its holder (D215); like death, at a point.
- `"lethal"`: Damage would kill the holder: the first such trigger that fires saves it. It lives on at 1 health and the operations run on it at once (an item's rescue).

### TriggerWeapon

`"melee"` | `"projectile"` | `"siege"`

### True

`true`

### Tunnel

A tunnel mound (`Definition::tunnel`). Units ordered far away walk to their nearest mound, go under one at a time (one every `interval_ticks`; research makes it faster), travel at `speed` cells a second and come up at the mound nearest their destination.

| Field | Type | |
|---|---|---|
| **`intervalTicks`** | integer |  |
| **`speed`** | integer |  |

### Turn

Which side of its hall spot a base's fruit sits on: eight directions, north towards z = 0 (as ramps fall).

`"n"` | `"ne"` | `"e"` | `"se"` | `"s"` | `"sw"` | `"w"` | `"nw"`

### UnitNature

Spell-targeting classification; never changes armour or movement.

`"organic"` | `"undead"` | `"mechanical"`

### UnitStat

One of:

- `"health"` | `"maxHealth"` | `"missingHealth"` | `"mana"` | `"maxMana"` | `"missingMana"`
- `"attackDamage"`: Its weapon damage now (D215).
- `"damageTaken"`: The health it lost in the last `ticks` ticks (D215).

### UnrealWater

Unreal's Single Layer Water (D182), in metres.

| Field | Type | |
|---|---|---|
| **`absorption`** | [number] | Light absorbed per metre of water, linear red, green, blue. |
| **`scattering`** | [number] | Light scattered per metre of water. |
| **`anisotropy`** | number | How much of the scattered sun keeps going forwards (−1 to 1). |
| **`refractionNear`** | number | The refraction index near, far, and the metres of depth it moves between them over. |
| **`refractionFar`** | number |  |
| **`refractionDistance`** | number |  |
| **`roughness`** | number |  |
| **`fresnelRoughness`** | number | The roughness towards grazing. |
| **`specular`** | number | Unreal's specular (0.5: 4 % reflected head on). |
| **`ripples`** | string | The ripples' normal map: `<asset id>/<file>`. |
| **`rippleNear`** | number | The ripples' tile near and far, metres, where far starts and how far it comes in over. |
| **`rippleFar`** | number |  |
| **`rippleFarStart`** | number |  |
| **`rippleFarLength`** | number |  |
| **`rippleStrength`** | number | The ripples' strength near the eye; the distant normal's strength head on and at a slant, and the power of that slant. |
| **`distantStrength`** | [number] |  |
| **`distantPower`** | number |  |
| **`rippleSpeed`** | number | How fast the ripples drift. |
| **`bend`** | number | How far the normals bend towards the view's forward axis (0–1). |
| `glow` | [WaterGlow](#waterglow)? | Light the water gives off itself, brightest at its banks and fading with depth (D195); none when absent. |

### Up

`"Y"`

### Upgrade

| Field | Type | |
|---|---|---|
| **`target`** | [Id](#id) |  |
| **`items`** | [[Cost](#cost)] |  |
| **`workTicks`** | integer |  |

### Value

An input's value: a number, a vector or colour as 2–4 numbers, text (an enum choice, an asset id, `#rrggbb`), or a curve.

number | [number] | string | [Curve](#curve)

### Vec3

A point, direction or rotation in effect space.

| Field | Type | |
|---|---|---|
| **`x`** | number |  |
| **`y`** | number |  |
| **`z`** | number |  |

### Victory

How a map with a `mission` section ends.

One of:

- `"script"`: The script's `win` and `lose` decide (a campaign mission).
- `"skirmish"`: As a skirmish: a player is out when its vital buildings or, on maps that mark none, its last building fall, and the match ends when one team is left.

### Voice

How a unit answers its commanding player, as Warcraft III's units do: each names a voice event whose clips are its lines.

| Field | Type | |
|---|---|---|
| `select` | [Id](#id)? | Selected. |
| `order` | [Id](#id)? | Ordered to move, gather, build or follow. |
| `attack` | [Id](#id)? | Ordered to attack. |
| `annoyed` | [Id](#id)? | Selected again and again in quick succession. |
| `ready` | [Id](#id)? | Trained or revived. |

### Walkable

| Field | Type | |
|---|---|---|
| **`surface`** | [ResourceRef](#resourceref) |  |
| **`connectors`** | [[Connector](#connector)] |  |

### Ware

One kind of item a shop sells: its price, the most it holds, and how long it takes to grow back by one after a sale. A shop starts with every ware fully stocked. `item` may name a unit too: a hire (a tavern's hero, a mercenary, D198), which appears by the shop for a unit of the buyer's standing near it.

| Field | Type | |
|---|---|---|
| **`item`** | [Id](#id) |  |
| **`price`** | [[Cost](#cost)] |  |
| **`stock`** | integer |  |
| **`restockTicks`** | integer | Ticks until one more is in stock; 0 never restocks (a tavern's unique hero). |
| `tab` | string? | The shop panel's tab it shows under (D207), `<group>.<tab>` to sit in a labelled row of tabs (`shop-group.<group>`, D220); its label is the text `shop-tab.<tab>`. A shop with tabbed wares opens its panel instead of the command card. |
| `hidden` | boolean | Never listed: bought only as a part of an item bought whole (a recipe's scroll, D208). |

### WaterGlow

The light a water gives off (D195): its colour at the bank, fading to a third over every `depth` metres of water under the surface, so shallows glow and deep water stays dark.

| Field | Type | |
|---|---|---|
| **`color`** | string | `#rrggbb`. |
| **`intensity`** | number | Its brightness (a multiplier of the colour). |
| **`depth`** | number | Metres of water it falls to a third over. |

### WaterProfile

Appearance of a body of water (D182): Unreal's Single Layer Water; course and elevation belong to map instances. The surface only reflects; under it what lies behind is refracted, dimmed through the water's depth and lit by the sun scattered in it.

| Field | Type | |
|---|---|---|
| **`unreal`** | [UnrealWater](#unrealwater) |  |

### WaveLine

A line of attack waves. Times are seconds since the player became active (match start, or when the script woke it). Room is left for per-difficulty numbers.

| Field | Type | |
|---|---|---|
| `after` | number? | The first wave; absent: the line waits until the script turns waves on (`Ai.SetWaves(player, true)`), which sends its first wave at once. |
| `every` | number? | Seconds between waves; absent: one wave only. |
| `until` | number? | The line sends nothing from this time on (a later line can take over). |
| **`units`** | [[WaveUnit](#waveunit)] |  |
| `grow` | [Grow](#grow)? | More units every few waves. |
| `hero` | boolean | The player's living heroes join each wave (heroes revive at their altar). |
| `from` | [WaveSource](#wavesource) |  |
| `path` | [string] | Regions the wave walks through in turn, fighting on its way (a lane), before it heads for its target (D198). Empty: straight to the target. |
| `target` | [WaveTarget](#wavetarget) |  |

### WaveSource

Where a wave comes from: `"trained"` or `{"region": "<id>"}`.

One of:

- `"trained"`: Trained, free, at the player's own buildings that train each unit; a unit no building can train is skipped, so destroying production stops the waves.
- {region}: Arrives at a mission region (reinforcements, an army marching in).

### WaveTarget

Where a wave goes: `"base"`, `"nearest"` or `{"region": "<id>"}`.

One of:

- `"base"`: The nearest enemy main base (for allies, the enemy's).
- `"nearest"`: The nearest enemy units.
- {region}: A mission region.

### WaveUnit

| Field | Type | |
|---|---|---|
| **`unit`** | [Id](#id) |  |
| **`count`** | integer |  |

### WeaponCast

A single enhanced normal weapon attack, using weapon timing and the cast's mana and cooldown.

| Field | Type | |
|---|---|---|
| **`bonus`** | [Amount](#amount) |  |
| **`weapon`** | [WeaponFilter](#weaponfilter) |  |
| `status` | string? |  |

### WeaponChain

A missile that jumps on from each victim to the nearest other enemy (arcs).

| Field | Type | |
|---|---|---|
| **`bounces`** | integer | Further victims after the first, 1–8. |
| **`radius`** | number | How far from a victim the next one may stand, world units. |
| **`retentionPermille`** | integer | Damage each jump keeps of the one before, permille. |

### WeaponFilter

`"melee"` | `"projectile"` | `"any"`

### Wind

| Field | Type | |
|---|---|---|
| **`mode`** | [WindMode](#windmode) |  |
| **`strength`** | number |  |
| **`speed`** | number |  |
| **`stiffness`** | number |  |

### WindMode

`"tree"` | `"foliage"` | `"grass"`

### Wire

A wire from an output pin to an input pin, each written `<node id>.<pin>`.

| Field | Type | |
|---|---|---|
| **`from`** | string |  |
| **`to`** | string |  |

### Work

| Field | Type | |
|---|---|---|
| **`carryCapacity`** | integer |  |
| **`builds`** | [[Id](#id)] |  |
| `harvests` | [[Id](#id)]? |  |

### WorkAnimation

`"build"` | `"chop"`
