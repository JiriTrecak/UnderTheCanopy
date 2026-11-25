# Campaigns

Agreed with Jiri, 2026-10-21 (D85). The mockups are the canvas [Campaign Mockups](https://claude.ai/artifact/CbzEBp3GQZB5wqcrxA6aBT). Built so far: the campaign runtime (the format, progress, tech, carried heroes, the screens and the straight-through flow; see "The runtime" below). The campaign AI is built too (below). Not yet: the cinematic player and the editor's Campaigns view.

Campaigns are linear, Warcraft III style, with heroes as the stars of the show. About twelve missions per race are planned. The research behind the design (how Warcraft III and StarCraft II build, script and present campaigns) is summarised at the end.

## The campaign package

A campaign is a `.utcc` package (D53) holding everything it needs:

```
vanguard.utcc/
  package.json       id, name, version, depends on base
  campaign.json      the campaign: identity, background, race, the steps
  missions/          its maps: missions, later cinematic scenes (each a normal .utcm)
  units/ abilities/ items/ …   campaign-only content and overrides of base, same files as base
  assets/            loading art, story art, the campaign's background, music, later voice
```

`campaign.json` holds the name, the race the player plays, the background image of the campaign screen (later perhaps an animated 3D scene), the card art for choosing a campaign, and **one linear list of steps**. The order of missions lives here and nowhere else: maps no longer name their campaign, their order or the next mission.

## Steps

| Step | In the game | Holds |
|---|---|---|
| **Chapter** | A title card | Title, art, music |
| **Story** | Full-screen pages of art and text, Continue | Pages (one image and some text each), optional narration and music |
| **Mission** | Its loading screen, then the playable map | The map in `missions/`; the loading art, chapter line, title, story text; heroes arriving and leaving; tech; hero level cap |
| **Cinematic** | For now a placeholder card ("cinematic here later"), then on | Title and a note of what it will show; later its scene and the cinematic player |
| **Early access line** | The end card: "You have reached the end of early access. The story continues later." | Nothing of its own: one in the whole game (D110) |

**Drafts and the early access line** (D110). Any step (and a whole campaign) can be a **draft**: it has only its outline, never plays, and never ships. The **early access line** is one step in all the shipped campaigns, which play in a fixed `order`: a release ships what comes before it and nothing after it. Players who reach it see its end card and wait there; their progress remembers the step before the line, so when an update moves the line on they go on from where they were (`Progress::before_line`). The line trims only what a release ships: the cook's release staging drops the shipped campaigns ordered after the line's, and the steps after it, from the base it packages. The game itself plays every campaign it finds and every step that is not a draft; in the game, the line ends early access only inside the campaign that holds it.

**Player campaigns.** Players install a campaign by putting its `.utcc` folder in the user folder's `campaigns/` (beside their progress files; the game creates the folder at start). The line belongs to the shipped campaigns alone: player campaigns are listed after every shipped one (by their own `order`, then id), are never cut, and play in full; a player campaign that holds an `earlyAccess` step plays without it, with a warning in the log. A player campaign whose id a shipped campaign (or another installed one) already has is left out with a warning, since progress is kept by campaign id. One function lists them for the game, `canopy check` and the headless tools: `canopy_content::campaign::installed`. A player campaign layers exactly as a shipped one; its own art does not reach the cooked pack yet, so it uses the base's art.

**Outlines** (D110), after Blizzard's mission briefs (David Fried's Warcraft III documents: a synopsis, three pillars, beats before, during and after the mission): every step can have `outlines/<step id>.json` in its campaign package (`canopy_content::outline`). Every kind: what the step is for, its cast (characters by unit or hero definition, each on stage, mentioned, joining, leaving or not decided), threads it opens, carries and closes, tension 1–5 and notes. A mission adds its kinds (hero walk, base, defend, timed, escort, dungeon, stealth, race, hold points, split forces), pitch, pillars (play, character, story), objectives and secrets, length, story beats (before, during, after; speaker, trigger, scene or line, words) and a **sketch**: shapes (pen, high ground, forest, water, main road, side path, attack) and stamps (start, amber, camp of n, hero, objective, optional, secret, beat, shop, spring, words) in map cells on a square of the map's size. A cinematic adds where, how it is made (in-engine scene, rendered film, a story card for now) and its shots (framing, action, speaker, line, seconds). A story's pages are its own. Any step's outline can hold **pictures** to think with (D111): concept images in the campaign's `outlines/images/`, listed in its `images` (file, caption, prompt, model, the pictures it started from), painted by the editor's assistant. Outlines are working documents in plain words, never text keys; releases leave them out, pictures and all.

There is no branching, no side missions and no continuing into another campaign. The player chooses a difficulty on the campaign screen (D105); every level plays alike for now. A mission script may set campaign variables that later missions read, which changes what happens inside them but never the order.

## Playing a campaign

- The campaign plays straight through. Winning a mission saves the progress and loads the next step at once: a mission's loading screen, a cinematic playing, a story's pages, a chapter's card. Losing offers Retry or going back to the campaign screen.
- **The campaign screen** is where a campaign is started, resumed (Continue) and replayed. Over the campaign's background it lists only the steps already reached, grouped under their chapters, each with what fits it (Play, Watch, Read), and the next step highlighted. Nothing ahead of it shows: not its titles, not a count.
- **The mission loading screen** is designed anew: the mission's illustration full-bleed, the chapter line, title and a few paragraphs of story on it, one gold loading bar and nothing else (no tips, stage or file counts). When loading is done the bar gives way to "Click or press any key to begin" and the screen waits. Skirmish and multiplayer keep starting at once.
- **A mission map needs no player starts.** A player with a start gets its race's base and starting units as in a skirmish (player 1's race is the campaign's); a player without one begins with only the units and buildings the map places for it. In a mission, losing every building ends nothing by itself: the script decides with `Match.Win()` / `Match.Lose()`.

## What carries over

- **Heroes**, with their level, experience, learned abilities, items and permanent bonuses (the old game's company). Every hero of the player is saved when a mission is won; the map places each hero as usual and the campaign swaps in the carried hero's progress, so a map stays playable on its own (in the editor, or on a fresh start).
- **Campaign variables** that mission scripts set and read.

## Tech

What the player may build, train and research in a mission is the campaign's race's tech, step by step:

- **New**: unlocked from this mission on, for the rest of the campaign. Unlocks accumulate down the steps.
- **Blocked**: taken away in this mission only (a mission without fliers).
- **Available**: unlocked by an earlier mission. **Locked**: not unlocked yet.

A unit the player only uses for one mission is placed on the map for them (placed units need no tech), or allowed by the mission's script (`Campaign.Allow` / `Campaign.Forbid`, which also unlock things mid-mission).

## Campaign AI

The skirmish AI is far too strong for a campaign. Campaign opponents are a separate, simpler AI, set per computer player in each mission, running inside the simulation like the skirmish AI (deterministic, in replays and saves):

| Behaviour | What it does |
|---|---|
| **Passive** | Holds its ground; nothing is trained or rebuilt |
| **Base** | Keeps its defenders at full strength and rebuilds its buildings, never attacks |
| **Waves** | A base that also sends scripted attack waves |
| **Skirmish** | The skirmish AI, held back: the mission's tech, an army cap, a slower pace, an income handicap |

- **Waves** are data: the first at a time, then every so often, or only once a script starts them; a list of units that can grow every few waves and change later in the mission; the hero joins while alive. By default a wave is **trained at the AI's own buildings**, so destroying its production stops the pressure; a wave can instead **arrive at a region** (reinforcements, an army marching in from the map's edge). A wave goes to the player's main base, the nearest of the player's units, or a region or unit the script names.
- **Nothing costs these AIs resources**: waves come on their timer, defenders and buildings are rebuilt free. Only the Skirmish behaviour mines and pays, as the skirmish AI does.
- **Allies**: every computer player has a team, so any behaviour serves the player's side as well as the enemy's. An allied Base holds its ground, allied Waves march on the enemy (the nearest enemy base by default), a dormant ally arrives to the rescue. Allies share their vision with the player by default (set per player), and scripts can hand an ally's units to the player (`unit:SetOwner(Player.Get(1))`) or have them follow a hero (`unit:IssueFollow(hero)`).
- **Dormant players**: a computer player can start a mission with nothing and be brought in by the script, arriving at a region with an army and then playing its behaviour: allies coming to the rescue, or a new enemy.
- **Scripts** pause and resume waves, send the next wave now, change the target, wake dormant players and switch a player's behaviour.
- The wave format leaves room for numbers per difficulty; scripts read the campaign's level with `Match.GetDifficulty()` (D105).

### How the campaign AI plays (built)

The simulation's `ai::campaign` (`crates/sim/src/ai/campaign/`) plays every player a mission lists in `mission.players`, deterministically inside the simulation, right after the mission script each tick; its memory is saved with the state (`campaignAi`).

- **The match's players are the map's.** A mission whose map lists players seats player 1 (as the caller set it up) and exactly those players: enemies share one team, allies join player 1's; none needs a player start or a starting setup, their units and buildings are what the map places for them, and player 1 needs no start either (`canopy_sim::ai::campaign::mission_setup`, applied by `World::new`). Maps whose mission lists no players keep the setup they are given.
- **Posts.** Every unit and building the map places for a player is a post, also those the script brings in (`Unit.Activate`) and placed ones handed to it (`SetOwner`); what a script creates (`Unit.Create`, named `created.<n>`) is the script's to command and never a post (D198), so it is never walked home: units guard where they stand, buildings stand where they stood. A defender walks back home when idle and more than 3 cells away, breaks off once drawn more than 18 cells away, and joins a neighbour fighting within 10 cells. A script's move of a defender moves its home there; units on other script orders (follow, attack, patrol) are left alone.
- **Base** (and Waves): a lost defender is trained again at the player's own building that trains it (its training time, nothing paid; no such building, no replacement); a fallen hero revives at the player's altar after the altar's revival time; with `rebuild` (the default), a destroyed building rises again where it stood 30 seconds later, as a site that raises itself over its construction time, once nothing stands on its footprint. Units the script transferred away are not replaced.
- **Waves.** Wave times count from when the player became active (the start, or its waking). A line without `after` waits for `Ai.SetWaves(player, true)`; `grow` adds its units after every `every` waves sent; `until` ends the line. A trained wave is spread over the buildings that train its units, one unit after another per building, and launches when the last is out; a unit no building can train is left out, and training at a building that falls is lost. A region wave appears around the region's centre and launches at once. With `hero`, the player's living heroes march with it. A wave attack-moves to its target and keeps attacking until its units are gone; its heroes then walk home. Targets: `base` is the nearest living enemy main fort (a player start's `mainFort`, else any enemy building of a race's fort line: its starting fort and what that upgrades into), else the nearest enemy building, and an enemy unit only when the enemy has no buildings; `nearest` is each unit's nearest enemy unit; enemies are players of the other team, never neutral camps. A wave aimed at a building heads for the side of its footprint facing the wave (a building's centre is no place a route can end), and one aimed at a region whose centre a building now covers for the open ground nearest it; a unit that has arrived (within 8 cells) with nothing to fight goes for the nearest enemy within 24 cells, its defenders or the building itself.
- **Skirmish**: the skirmish AI with the player's `skirmish` limits (`style`, `armyCap` capping its army, `pace` multiplying every decision interval, `income` multiplying gathered currencies). The mission's tech reaches it through the saved tech locks: in a campaign mission a Skirmish player of the campaign's race is held to the same locked tech as player 1 (refused like player 1's; `World::limit_tech` does the same for any player), and the AI reads the locks directly. Forbidden units leave its recruits and no build, train or research command for them is issued. Switching a player to another behaviour stops the skirmish AI; switching to Skirmish starts it.
- **Heroes and casters.** Every unit of a Passive, Base or Waves player learns and casts as neutrals do and as the skirmish AI does: one decision for all computer casters (`abilities::decide`). A hero spends its points as it levels (an ability not yet known first, the latest unlocked first), and each unit casts on its bindings' `ai` intervals what does the most good among the units its side sees, keeping mana for an ultimate. Items' uses with an `ai` are cast the same way.
- **Vision.** An ally with `vision: false` keeps its sight to itself (vision treats it as a team of one); it stays an ally in everything else.
- **Script API** (`Ai`, [scripting](scripting.md); the player is a `Player` handle, `Player.Get(2)`, and must be one the mission lists, else the script stops with an error): `Ai.SetWaves(player, on)` pauses or resumes its waves (resuming starts lines without `after`; a wave due while paused is sent on resume); `Ai.SendWave(player)` sends the next wave of every running line now (if none runs, the first unfinished line's) and restarts their timers (Waves behaviour only); `Ai.SetTarget(player, target)` sends its waves from now on to `Enum.Target.Base`, `Enum.Target.Nearest` or a `Region`; `Ai.SetBehaviour(player, behaviour)` switches it to `Enum.Behaviour.Passive`, `Base`, `Waves` or `Skirmish`; `Ai.Start(player)` brings a dormant player in: its placements marked `activation: "script"` appear and its timers start; a player already awake is left as it is.

## The editor

- (Built: [editor](editor.md), "Campaigns".) **Campaigns** on the editor's rail: the library of campaigns; a campaign's steps as a list (chapters as headings, then Story, Mission and Cinematic rows, reordered by dragging, "+ Chapter / Story / Mission / Cinematic"); every step with **Play**, missions also with **Edit**, which opens the map in the Maps editor. The panel shows, with nothing selected, the campaign's settings (name, race, background, card art); with a step selected, its fields.
- **The Maps library** gets a **Campaigns** group: each campaign, under it its maps in step order. A map in a campaign's `missions/` that no step uses shows as "not in the campaign".
- **The Tech view** (U) of a campaign map in the Maps editor: the campaign race's whole tree drawn from the content (what workers build, what buildings train and research, requirements, research chains, building upgrades), laid out by hall tier with each building carrying its units and research. Each node shows its state in this mission and is clicked through Locked, New and Blocked; a blocked building marks everything that needs it unreachable; contradictions (research allowed whose building is blocked) show in red and in the check. A strip of the campaign's missions moves between them; "changes only" hides the rest. Positions are computed, never saved.
- **Players** in the map's panel: each computer player's race, team (ally or enemy), colour, shared vision and behaviour, and its waves as a list of rows of unit portraits with their timing, source and target.
- **Play from here** on any step, with the carried state fresh, as after the previous step, or edited by hand.
- The check covers campaigns: missing or broken maps, carried heroes missing from the next map, tech contradictions, variables read that nothing sets, missing art. Drafts are only outlined, so the check asks nothing of them but a readable outline.
- (Built 2026-10-28, D110.) **Draft mode**: Steps, **Outline** and **Read-through** above the campaign. Steps shows drafts dashed and the early access line as a light band; "+ Early access line" is enabled while no campaign holds it, "As drafts" adds drafts (a draft mission without a map; **Make map** gives it one). **Outline** walks every step of every campaign with previous and next: the one-pager on the left, a mission's tabletop in the middle and its story beats on the right, a story's pages, a cinematic's shots. **Read-through** lays every step of every campaign in one row, chapters over them, a lane per character of the casts, the tension curve and the line, and notes two missions of a kind back to back.

## Formats

The shapes every part builds against (2026-10-21). Field names are camelCase JSON; the Rust types in `canopy-content` define them exactly and generate their schemas.

**`campaign.json`** (in `campaigns/<id>.utcc/`):

```json
{
  "race": "ants",
  "background": "asset.interface.campaign.vanguard-background",
  "card": "asset.interface.campaign.ants",
  "steps": [
    {"kind": "chapter", "id": "prologue", "title": "campaign.vanguard.prologue.title"},
    {"kind": "story", "id": "the-hollow", "title": "campaign.vanguard.the-hollow.title",
     "pages": [{"art": "asset.interface.campaign.vanguard.story-hollow-1",
                "text": "campaign.vanguard.the-hollow.page-1"}]},
    {"kind": "mission", "id": "hollow-brood", "map": "hollow-brood",
     "title": "campaign.vanguard.hollow-brood.title",
     "chapterLine": "campaign.vanguard.hollow-brood.chapter-line",
     "art": "asset.interface.campaign.vanguard.hollow-brood",
     "story": "campaign.vanguard.hollow-brood.story", "heroLevelCap": 3,
     "tech": {"new": ["building.ants.fort", "unit.ants.settler"], "blocked": []}},
    {"kind": "cinematic", "id": "condenser-hums", "title": "campaign.vanguard.condenser-hums.title",
     "note": "campaign.vanguard.condenser-hums.note"}
  ]
}
```

- **Text** (D96): every word a player reads is a key into the text library, as in the base game. The campaign's `text/en/campaign.json` holds its steps' text, `campaign.<campaign>.<step>.<field>` (`title`, `chapter-line`, `story`, `note`, `page-<n>`), and its speakers' names, `speaker.<name>` (`speaker.aurelith`), shared by its missions. Each mission map's `text/en/mission.json` holds its objectives, `objective.<mission>.<id>.title` and `.description` (what the map's objectives name), and its script's lines, `line.<mission>.<words>` (`line.founding.here-we-start-again-and`). The game layers base, campaign and mission text, so a mission may also name base keys (`unit.ants.queen.name`). The editor's campaign view shows and edits the text, writing new keys as it goes. A field holding a dotted key no text file has is an error, and a test checks the keys every shipped mission's objectives and script name.
- Every step has an `id` unique in the campaign (progress, Play from here). Optional on every step: `music` (a music sound event, D97). Story pages may add `narration` (a dialogue sound event). Events may live in the base or in the campaign's own `sounds/`. Chapters may add `art`.
- A mission's `map` is a map id among the package's `missions/` maps. Its tech: everything listed in `new` by this mission or any before it, minus this mission's `blocked`; whatever no mission has listed is locked. A race's starting setup still places its units and buildings.
- **Drafts, order and the line** (D110): `"draft": true` on a step or on the campaign; a draft mission may lack its `map`, a draft story its pages. `"order"` places the campaign among the others (lowest first, then by id; player campaigns after every shipped one). `{"kind": "earlyAccess", "id": "early-access"}` is the line: one in all the shipped campaigns, never a draft, in no draft campaign. The game drops drafts when it loads campaigns. **Releases** stage the base documents through `canopy_content::campaign::release` (`stage_documents` in `canopy-cook`, run by every cook): draft campaigns, campaigns after the line's, draft steps and steps after the line go, with the mission maps and the `campaign.<campaign>.<step>.*` text only they had, and every `outlines/` folder; the line stays for its card. Packaging cooks with `--release`, which writes `target/cooked/release.pack` beside the pack (the package ships it as `canopy.pack`): without the art the removed steps and campaigns name that no shipped document or script still names (their staged `asset.json` goes too), and without the removed mission maps' previews. The development pack keeps everything, so the editor still shows later steps' art; `just tidy` deletes the release pack.
- **Carried heroes** need no list: when a mission is won, every hero of player 1 is saved by its definition (level, experience, learned abilities, items, permanent bonuses); when a mission starts, every hero of player 1 the map places whose definition has a saved state takes it on. `heroLevelCap` caps them.

**Progress** (the user folder, `campaigns/<campaign id>.json`): the furthest step reached, by its id (the next to play; ids survive steps being inserted), `complete` once every step is done, the saved heroes by definition, and the campaign variables (`{name: number | string | boolean}`):

```json
{
  "furthest": "condenser-hums",
  "heroes": {
    "unit.ants.queen": {"definition": "unit.ants.queen", "experience": 230,
                        "learned": {"swarm": 2, "royal-guard": 1},
                        "items": [{"item": "item.charm", "charges": 2}, null],
                        "bonuses": {"maxHp": 10, "damage": 0, "armor": 0, "maxMana": 0}}
  },
  "variables": {"rescued": 3, "ally": "moths"}
}
```

**A map's `mission` section** keeps objectives, regions and the script, and gains `players`; `campaign`, `order`, `nextMission`, `company`, `presentation`, `race`, `playerRaces` and `heroLevelCap` move to the campaign (the player's race is the campaign's):

```json
"players": [
  {"player": 2, "race": "ants", "team": "enemy", "vision": false, "color": "#8a7f96",
   "ai": {"behaviour": "waves", "dormant": false, "rebuild": true,
          "waves": [{"after": 120, "every": 90,
                     "units": [{"unit": "unit.ants.warrior", "count": 2}],
                     "grow": {"every": 3, "unit": "unit.ants.warrior", "count": 1},
                     "hero": true, "from": "trained", "target": "base"}]}},
  {"player": 3, "race": "ants", "team": "ally", "vision": true, "ai": {"behaviour": "base"}}
]
```

- `team` is `ally` (player 1's team) or `enemy`; `behaviour` one of `passive`, `base`, `waves`, `skirmish`; a wave's `from` is `"trained"` or `{"region": "<id>"}`, its `target` `"base"`, `"nearest"` or `{"region": "<id>"}`; `until` (seconds) ends a wave line, and a later line can take over. `skirmish` takes `{"style", "armyCap", "pace", "income"}`. Optional `color` is the player's team colour over its slot's, everywhere the slot's would show (team colour masks, the minimap, the world UI): a player colour by name (`red`, `blue`, `green`, `yellow`, `orange`, `purple`, `teal`, `white`, as `config/players.json` names them) or any `#rrggbb` (a feral brood's sickly violet-grey, a colour no player has); the editor's Players panel picks it (Slot, the eight swatches, or the picker). Players the map lists nowhere stay out of the match.

**Mission script additions** (the map script API, [scripting](scripting.md); every function in [the reference](scripting-reference.md)): `player:AddStock(item, amount)` adds a currency (`item.nectar`) to a player's stock, or takes it with a negative amount, never below nothing (`player:GetStock(item)` reads it); `Campaign.Get(name)`, `Campaign.Set(name, value)`; `Campaign.Allow(id)`, `Campaign.Forbid(id)` (tech, for the rest of the mission); `Match.GetDifficulty()` (the campaign's level: "easy", "normal" or "hard"); `Ai.SetWaves(player, on)`, `Ai.SendWave(player)`, `Ai.SetTarget(player, target)`, `Ai.SetBehaviour(player, behaviour)`, `Ai.Start(player)` (a dormant player arrives: its placements marked `activation: "script"` appear, then it plays its behaviour).

## The runtime

Built 2026-10-21 (`canopy-content` `campaign`, `canopy-sim` `campaign`, `game/src/campaign.rs`, `game/src/screens/campaign.rs`).

- **Loading.** Campaigns are the `.utcc` packages in `base/campaigns/`, then the player's in the user folder's `campaigns/` ("Player campaigns" above); a campaign that breaks a rule is left out with a warning. Its mission maps join the game's maps (the skirmish list leaves missions out). Its `assets/` cook into the same pack. A mission plays on the base content, or on base, campaign and map layered when the campaign or the map package carries game data of its own (units, abilities, rules…); the save and replay identity then names the campaign too.
- **Validation** (`canopy_content::campaign::validate`, and a test over every shipped campaign): the race exists; step ids are unique; a mission's map is among the package's `missions/`; tech ids are units, buildings, items or research of the campaign's race and never both new and blocked; every art asset exists (in the base or the package's own `assets/`), music and narration name music and dialogue sound events (the base's or its own `sounds/`); step texts name keys some text file holds; texts and the level cap (1–50) are in range. Unknown fields are errors. Story text and a mission's `story` are paragraphs separated by blank lines.
- **A race's tech** is its roster (units and buildings), what its roster buildings train (queued production), research and upgrade into. `Campaign::locked(content, step)` is that minus everything `new` up to the step, plus the step's `blocked`.
- **In the simulation** a mission starts with `World::new_campaign(content, map, setup, &CampaignStart)`: the locked tech for player 1, the carried heroes, the level cap and the variables. Everything then lives in the saved state (`state.campaign`, `state.tech`), so saves, restores and replays carry it (a campaign mission's replay starts from the save of its first tick). Locked tech is refused for building, training, research and building upgrades ("Not available in this mission"); the view's colony lists it and the command card leaves it out. `World::limit_tech(player, ids)` holds a computer player back the same way (the campaign AI's Skirmish behaviour).
- **Carried heroes.** When a mission of the next step is won, every hero of player 1 (fallen ones too, never summoned ones; one per definition) is saved over the earlier save of its definition. A placed hero of player 1 of a saved definition takes it on at the start: experience up to the mission's cap, items with their charges, permanent bonuses and its learned ranks, or, when its capped level no longer allows them, its initial ranks with the points to spend again; then full health and mana.
- **Variables.** `Campaign.Set` checks names and values (at most 128 variables, each a number, a boolean or text of at most 2,000 characters); a run reads its own writes and a failed run changes nothing. A mission played on its own keeps no campaign variables; its `Campaign.Allow`/`Campaign.Forbid` act on player 1.
- **Flow.** Continue runs the next step; a story or card finished, or a mission won, saves the progress and runs the step after it (a won mission shows its victory for 2.5 seconds first). Play, Read and Watch on an earlier step replay it and return to the campaign screen without changing the progress. A lost mission shows its result with Retry and Return to campaign. Reset campaign (beside Back, once something was played) asks first, then clears the campaign's progress, carried heroes and variables, as if never played. A loaded save of a campaign mission belongs to the furthest step reached that plays its map. Escape skips a story or card.
- **Screens** (`config/ui/layouts`): `campaign` (the campaigns as cards), `campaign-steps` (the campaign screen), `card` (story pages revealed paragraph by paragraph with Continue and Skip; chapter and cinematic cards that move on after a few seconds or a click or key), and the `mission-view` of `loading`. `just capture-screens --only campaign` captures them; with `CANOPY_CAPTURE_CAMPAIGNS=<folder>` the capture installs that folder's `.utcc` packages as the player's and plays the first of them (its flow expects a card after the first mission).

## Checking a mission

Built 2026-10-22 (`canopy_sim::mission::check`). **`canopy check <campaign.utcc or mission.utcm>`** runs it, with the content, map and text-key checks (scripting.md "Checking"), and exits 1 on a finding; `just check-package <path>` in a repository checkout, where `crates/sim/tests/mission_shipped.rs` runs the same over every shipped campaign in `just check`. A static check, without playing, of what cost the campaign builds days. The mission starts headless as the campaign starts it, and the simulation's own navigation judges it (terrain, scenery blockers and buildings, body by body):

- **Stranded units.** Every placed unit and scripted spawn (`activation: script`) that walks must start a route where it stands (as `Spatial::route` starts one: its cell, a neighbouring centre, or the step a body wedged against a blocker takes) and reach at least 75 cells by the route search's own steps.
- **Wave regions.** A region a wave comes from or marches to has its centre on open ground: not in a building's footprint, not on closed ground.
- **Routes.** Player 1 (its start, else its largest starting walker) to every region: reached when its smallest walker can stand anywhere inside it (scripts ask `unit:IsInRegion(region)`), with the real pathfinder (`Spatial::find_path`) to that cell. Each wave line from its sources (the region it arrives at, or the door of each building of its player that trains its units) to its target (a region, or player 1 for `base`/`nearest`), walked with its largest unit's body. Each route reports the narrowest width of its widest way (`2c − 1` cells for a clearance of `c`, steep steps never crossed) and where it lies. A region player 1's large units (radius 3, a hero twice a warrior's size) cannot enter is flagged, not failed: a secret behind a gap in the trees may be meant so.
- **Buildings as each side meets them.** Player 1 breaks the enemy's and the neutral buildings (gates, rubble, crates), so its routes and every unit's room are judged without them; waves are judged with neutral buildings (no attack-move target), and a way their own side's buildings close until they fall (a station's gate) is only noted (`walled`): the script must hold the waves until then.
- **Corridor spawns.** A scripted neutral building (a crate, rubble, a cache) spawns where the corridor is at least 7 cells wide.
- **A dry run of every scene.** For each function of the script's `Scenes` table, the mission starts, its `MatchStart` handlers run (a scene they play is skipped) and no other handler is heard, every scripted placement spawns (a scene's own `Spawn` of one then passes), the objectives start afresh (a scene that ends one no earlier scene began here begins it first), and the scene plays skipped. A store key the script names (`Store.Get("<key>")`, `Store.Set("<key>", …)`) that nothing has set yet stands in as player 1's lead unit's x (keys ending in `x`), its y (ending in `y`) or true: what handlers store before they play a scene. It must end without a script error, with cinematic mode off (unless it won or lost), and leave nobody where it cannot take a step.

Each finding is one sentence naming the map, the placement or region and the problem; a unit that cannot step names the nearest ground its body fits on. `canopy check <package> --routes` prints every route with its width, the scripted buildings' corridors and the flags (for the shipped campaigns, `cargo test -p canopy-sim --test sim mission_shipped:: -- --nocapture`).

## Scenes

In-mission cinematics, as Warcraft III builds them with triggers (D88): the mission fades in on a hero already running along a road, the bars come in, the camera cuts and blends between saved cameras, characters turn to each other and speak in the lower bar with their portrait talking, and the player gets the game back. Everything a scene changes is simulation state (`MissionState::cinema`, `crates/sim/src/mission/cinema.rs`), so saves, replays and every peer show the same scene; the picture follows that state (the camera blend and the fade are computed from their start tick and length at the tick drawn).

**Saved cameras** (`mission.cameras` in `map.json`, `canopy_content::map::MapCamera`), placed in the map editor (Place → Special → Camera, [editor](editor.md)):

```json
"cameras": [
  {"id": "over-tiv", "x": 84, "y": 112, "height": 3, "distance": 28, "pitch": 11, "yaw": 128, "fov": 32, "roll": 1.5}
]
```

`x`, `y`: the point looked at (navigation cells); `height`: its lift above the ground (default 0); `distance`: eye to that point (2–400 world units; one per cell; the game's camera stands 117 away); `pitch`: angle of attack below the horizon (−30 to 89°; the game's is 56); `yaw`: rotation round the point (0 puts the eye due south looking north, as the game's camera; 90 east); `fov`: vertical field of view (10–100°; the game's is 34.3 at 16:9); `roll` (−90 to 90°, default 0). Ids are unique; the check reports cameras outside the map or out of range.

**A scene** is a function of the script's `Scenes` table, started with `Scene.Play(name)` (the map script API, [scripting](scripting.md); every function in [the reference](scripting-reference.md)). It reads top to bottom like a Warcraft III trigger, waits included:

```lua
local QUEEN, TIV = Unit.Get("queen"), Unit.Get("raider.1")

Event.On(Enum.Event.MatchStart, function()
  Camera.FadeOut(0)                        -- black from the first frame
  Scene.Play("opening")
end)

function Scenes.opening()
  Scene.SetCinematic(true)                 -- bars in, HUD and selection rings away (the selection is kept), commands refused
  Camera.Show("road", 0)                     -- a cut
  QUEEN:IssueMove(84, 112)                 -- already running when the picture comes up
  Camera.FadeIn(2.5)
  Camera.Show("follow", 6)                   -- an eased six-second blend
  Scene.WaitArrived(QUEEN)
  QUEEN:IssueFace(90, 106)
  Scene.WaitFacing()
  Camera.Shot(Enum.Shot.Over, {QUEEN, TIV}) -- past her shoulder onto Tiv
  Unit.Say(TIV, "line.hollow-brood.my-queen-the-hollow-s", {speaker = "speaker.tiv"})
  Camera.Shot(Enum.Shot.Single, {QUEEN})
  QUEEN:PlayAnimation("spell")
  Unit.Say(QUEEN, "line.hollow-brood.then-we-go-and-ask", {speaker = "speaker.aurelith"})
  Scene.SetCinematic(false)
  Camera.Reset(1.5)                        -- back to the game's camera over the last shot
end
```

How it runs: the sandbox has no coroutines and a fresh Lua state every run, so a scene cannot be suspended. Instead **every run calls the scene's function from its top**; each call it makes to the API that is not a query is a numbered *statement*. Statements done in earlier runs are passed over (they answer nothing), the next one is done, and a wait whose time has not come ends the run there; when the function returns, the scene is over. What is saved is the scene's name, how many statements are done and when the last one was. A scene therefore must reach the same statements in the same order every run: branch on what it stored (`Store.Get`) rather than on things that change while it plays. Queries (the functions the spec, `crates/sim/src/mission/spec.rs`, marks `Q`: `Match.GetTick`, `unit:IsAlive`, `unit:GetPosition`, `Store.Get`, `Scene.GetPlaying`, …) answer every run. Statements passed over cost nothing of the run's call budget. The `Tick` handlers keep running beside a scene (`if Scene.GetPlaying() then return end` keeps one quiet).

**The skip.** Escape skips a skippable scene (`Scene.Play(name)` is; `Scene.Play(name, {skippable = false})` is not) for a player of the scene's audience (`players`, everyone by default): the player's `skipScene` command reaches the simulation, which the next tick runs the rest of the scene at once. The match server's frozen protocol (D10) does not carry the skip, so online a scene plays to its end. Walks still under way end where they lead (the unit is put there), waits pass, moves become placements, turns are made, lines and animations are dropped, cameras cut and fades jump to their end; everything else (spawns, the store, objectives, cinematic mode, `Match.Win`) happens as written. So a skipped scene leaves the world as if it had played, which is why a scene ends with what the player should find (cinematic mode off, the camera reset, the objective set). The picture covers the jump with a moment of black.

**Cinematic mode holds the battle** (D88, as Warcraft III's campaign triggers pause every unit and the computer players for a cutscene). While `Scene.SetCinematic(true)` is on, the scene owns the moment:
- **The cast acts, everyone else holds.** The units the script directs while the mode is on (`IssueMove`, `IssueAttackMove`, `IssueAttack`, `IssueFollow`, `IssueFace`, `PlayAnimation`, and a skip's placements) are the *cast* (`Cinema::actors`, at most 64, saved). Every other unit and tower stands where it is: it acquires nothing, its swing in progress is undone, a cast in progress is interrupted, cast orders and autocast wait, it neither walks nor starts work. It keeps its orders, so an attack, an attack-move or a wave's march goes on when the mode ends. A run's statements count together: a unit ordered in the same run that turns the mode on joins the cast.
- **The cast fights only when told.** A cast unit acquires no targets of its own; `IssueAttack` and `IssueAttackMove` fight as ordered. Held units never strike back.
- **The computer players wait.** The skirmish AI decides nothing, and the campaign AI's clocks stop: wave lines, free training, rebuilds and revivals fall due as many ticks later as the mode lasted, so nothing launches during a cinematic or all at once after it, and an opening cinematic delays the first waves (`after` counts from its end).
- **What still happens:** missiles and spell deliveries already in flight land, statuses and auras run their course, buildings train and research, springs pulse, and the script and its handlers run.
- **When the mode ends** (`Scene.SetCinematic(false)`, a skip that reaches it, or a script error) the cast is dismissed and every unit resumes its orders on the next tick. The hold is simulation state (`mission::held`), so saves, replays and every peer agree.

| Function | Does |
|---|---|
| `Scene.Play(name[, options])` | Starts `Scenes[name]` (skippable unless `{skippable = false}`); one scene at a time |
| `Scene.GetPlaying()` | The scene in play, or nil (query) |
| `Scene.SetCinematic(on)` | Cinematic mode: letterbox bars slide in, the HUD and the selection rings hide (the selection is kept for after), player commands are refused (the game menu and the skip still work), the world's sounds duck while music and voices keep theirs, and the battle holds: only the units the script directs act, and the computer players wait (above) |
| `Camera.Show(id[, seconds])` | Cuts (0, the default) or blends, eased, to a saved camera |
| `Camera.Shot(kind, subjects[, options])` | A shot preset on actors where they stand (below): `Camera.Shot(Enum.Shot.Single, {unit})`, `(Enum.Shot.Over, {from, to})`, `(Enum.Shot.Two, {a, b})`, `(Enum.Shot.Wide, {unit})` or `{region}`; options `{side = Enum.Side.Left\|Enum.Side.Right, distance, height, fov, roll, seconds}` |
| `Camera.Pan(x, y[, seconds])` | The current saved camera, looking at another point |
| `Camera.Reset([seconds][, x, y])` | Back to the game's camera, over the last shot's point (or `x`, `y`); the player has it again once the blend ends |
| `Camera.FadeOut([seconds][, colour])`, `Camera.FadeIn([seconds][, colour])` | A fade filter to opaque or clear from where it stands; `black` (default), `white` or `#rrggbb` |
| `unit:PlayAnimation(name[, loop])` | The unit plays its model's animation (`attack`, `cast`, any state its model has; `spell` and `victory` fall back to `cast`) once, then its own again, or held with `loop`: a looping clip loops, a one-shot stays in its last pose (`kneel`). `idle` ends it, and so does any order the unit is given afterwards (the script's `IssueMove`, `IssueAttack`, `IssueFollow`, `SetOwner`, `SetDefinition`, or the player's); walking and fighting take precedence while they last. Scene poses: `kneel` (a one-shot) and `sleep` (a loop), on the models that have them. Presentation only: `unit:SetAsleep(true)` is what keeps a sleeper out of fights |
| `unit:SetAsleep(on)` | Asleep with no order and its health whole, a unit picks no fight of its own, as Warcraft III's sleeping creeps: enemies walk past it until an order (the script's or its player's) wakes it; hurt, it fights back (UND-20) |
| `Effect.Play(key, effect, x, y[, seconds])` | Plays an effect definition (`effect.…`) on the ground at a point: a one-shot for its own length, a looping one held until `seconds` pass or the script stops it. The same `key` replaces it. A skip passes over a one-shot |
| `Effect.PlayLight(key, x, y, colour, intensity, radius[, options])` | A point light (`white` or `#rrggbb`; intensity 0–100, an effect light's is about 10–35; radius 0.5–60 cells; options `seconds`, and `height` above the ground, default 2) that eases from where the light of that `key` stands (nothing, when new) to `intensity` over `seconds`, then holds; ramped to 0 it is gone. A skip makes it jump to its end. At most four; they come before every other effect light |
| `Effect.Remove(key)` | Ends the effect and the light of that `key` at once |
| `Unit.Say(unit, line[, options])` | The unit says a line (a text key; its definition's name, `<definition>.name`, and portrait unless the `speaker` option names a `speaker.*` key); in cinematic mode a transmission in the lower bar with its live portrait. Its length is the reading time of its English text (a second plus 15 characters a second, 2.5–20 s) unless `seconds` gives it. In a scene it waits for the line to end. `Talk.Show(speaker, portrait, line[, options])` takes keys the same way (options `seconds`, `cinematic`, `actor`), its length the reading time unless given. Both take `players`, the line's audience |
| `Scene.Wait(seconds)`, `Scene.WaitArrived(unit)`, `Scene.WaitFacing([unit])`, `Scene.WaitLine()` | Scene waits: time; the unit's walk (or any order) has ended, or a scene walk has had twice its straight time at the unit's speed and three seconds (a crowd or a base in its way never hangs the scene); the turn has; the line is over |

**Shot presets** (D91): a line is framed on its speaker where the speaker actually stands, so a walk that stops short of its mark (an army in the way, a staged scene) still has its lines on the right faces. The simulation keeps only what the script asked for (`Pose::preset`: the kind, the actors' placements, a wide shot's region, the options), as deterministic as a saved camera; the picture (`game/src/play/presets.rs`) computes the camera every frame from the actors as it draws them: their position, facing, face as posed (a humanoid rig's neck and head top through its current clip, so a kneel lowers the shot) and standing height (the face's height when upright: a kneeling speaker is framed as close as a standing one).
- `single`: the unit's face, head and shoulders to the waist, from its front side (35° off its face; 30° lens), the face high between the letterbox bars, the unit placed so it looks into the frame.
- `over`: past `from`'s shoulder onto `to`'s face, `from`'s head at the picture's edge. The camera stands back far enough for that whatever their distance: a long lens from further back for a speaker across a yard, a wide one close behind for one at arm's length.
- `two`: both from the side of the line between them, from the thighs up, the lens fitting both.
- `wide`: an establishing shot of a unit (from its front side, 6.5 statures off, a little above) or of a region (from the south side, all of it in view, the picture's reveal widened to cover it).
- Options: `side` (left or right, seen from the first actor: a single's camera at the unit's left or right front, an over-the-shoulder over `from`'s left or right shoulder, a two shot on the first unit's left or right of the line, a wide shot turned round that way), `distance` (eye to the framed point, 1–400 cells), `height` (the eye above the first actor's feet, −20 to 200), `fov` (10–100°), `roll` (−90 to 90°), `seconds` (a blend, as `Camera.Show`; 0, the default, cuts). Options are a Lua table of names; the sandbox passes it sorted by name.
- **The side, when the scene leaves it open**, is the one whose view is clearer: five lines of sight across the frame are tested against scenery (the giant forest pieces), buildings and units other than the shot's own, and the camera must stand over the map. Each side is tried at its usual angle, then turned further round; the eye is brought in front of anything still in the way of a close shot. A pair keeps one side of the line between them for the whole exchange, either way round (the 180° rule), and a model whose portrait names a turn (below) is seen from that side in a single first.
- `Camera.Reset` after a preset returns over where its first actor (or its region) stands. A preset whose actors are not drawn shows the game's camera over where the first stood when the shot began.

Every other function works inside and outside scenes (`unit:IssueMove`, `unit:IssueFace`, `Talk.Show`, `unit:Activate`, …). The mission fades in from black: the picture stays black until the `MatchStart` handlers have run.

**Presentation** (`game/src/play/shots.rs`, `screens/match_ui.rs`, `config/ui/layouts/mission-hud.json`): letterbox bars of 10 % at the top and 21 % at the bottom, eased in and out over 0.65 s; the lower bar holds the transmission: the speaker's live model in a gold-framed portrait (its icon when it is not drawn), framed close: a humanoid rig (a `Neck` joint and a `HeadTop_End` or `Head` joint, with or without a prefix such as `mixamorig:`) shows head and shoulders round its head whatever its staff, wings or train span, any other model the top front of its bounds; a model whose automatic framing misses its face says what to frame in its `asset.json` (`display.portrait`: `{focus: [x, y, z], size, turn}` in the model's own space, `turn` in degrees, default −18; the ant general frames his head from his left, past his sickle). The name in warm gold Georgia, the line in Georgia 19 px; a quiet "Esc Skip" at the top bar's right while a skippable scene plays. Camera blends ease in and out (smoothstep), the distance in proportion, the rotation the short way round; a saved camera's eye keeps above the ground and water. The `@portrait` render target shows the speaker while a line plays in cinematic mode.

**Easter eggs.** Clicking a unit (selecting it) is the event `UnitClicked` while the script listens for it (the player's game sends a `clicked` command then, offline only); a mission counts the clicks itself in its `Store`. Lines when a hero walks near something are `hero:IsInRegion(region)` in a `Tick` handler. A lone creature placed for nobody outside any camp (a tree frog on a lily pad, a sleeping Alate) stays where it stands: no player fights it unprompted, it casts its own creature spells as camp creatures do but never a colony's (a neutral founds nothing, so a neutral Alate stays an Alate), takes only a forced attack, and answers a blow by attacking its striker until the striker is gone or out of its sight (a passive camp's members answer the same way).

Any mission scene, staged mid-mission when it needs to be: `just shot --play --map <mission.utcm> --scene <name>|all|list --out <folder> [--sheet] [--compare <rev>] [--set <variable>=<value>]` (`game/src/play/preview`; skill `canopy-scenes`, "Seeing it").

## Autoplay

A mission can play itself (D93): `autoplay.lua` beside `mission.lua` is a small plan that steers player 1 to victory with a player's commands. It is for checking a mission fast, headless or on screen, sped up with its scenes at normal speed.

**What it is.** The plan reads only what player 1 could know and issues ordinary commands through the normal queue, so an autoplay match is an ordinary replay (`canopy_sim::autoplay`). It runs in its own Lua sandbox, apart from the mission script: one state for the whole run, its chunk a coroutine resumed after every step; the steps that take time wait and the plan goes on when they are done. While a cinematic plays the plan waits (it never skips a scene). The plan is not part of the map's identity: adding or changing it changes no save, replay or multiplayer identity. A loaded save plays on by hand.

**The plan's API** (globals, named by the map script's grammar (scripting.md "Principles"): steps and commands are verbs, queries `GetX`/`IsX`; a placement is the map's id, `x, z` are cells):

| Steps (they take time) | Do |
|---|---|
| `Go(x, z [, how])` | The army attack-moves there (`"walk"`: a plain move; `"hero"`: the leading hero alone) and the plan waits until the leading hero arrives (10 cells, 3 alone), the army stands still near it, or 3 minutes pass. A goal nobody can reach comes nearer, 4 cells at a time, as a player clicks again; units that cannot get there are left out. Returns true on arrival |
| `Attack(id)` | The army attacks the placement until it falls (seen, or a building gone from its place with the ground in sight); unseen, it walks to where it was last seen or the map puts it |
| `Pickup([id [, unit]])` | The hero (the plan's leading one by default) walks up to the item and picks it up; without an id, every item lying in sight within 7 cells |
| `Wait(seconds)` · `WaitClock(minutes)` · `WaitUntil(test [, seconds])` · `WaitObjective(id [, seconds])` · `Mass(n [, seconds])` | Time; the mission clock; a function of the plan's own; an objective completed (false if failed or timed out); an army of `n` |

| Standing orders and commands (at once) | Do |
|---|---|
| `Hero{"queen", learn = {…}, heal = "binding", heal_below = 0.6, shield = "binding", shield_below = 0.4, potions = {"item.…"}, potion_below = 0.35, fight = {"binding", …}}` | A hero's own turn every 2 s: learns the list in order (a name twice is rank two), shields itself when hurt, heals the most wounded near it (never itself), drinks a potion when low, casts its `fight` spells at the fight near it. The first `Hero{}` leads the army |
| `Economy(on)` | The colony is the skirmish AI's, held to the mission's tech: it builds, trains, researches and defends; the plan's walks, attacks and pushes keep their units |
| `Push(x, z [, n])` / `Push()` | From now on the army attack-moves there every 2 s while it is at least `n` (between steps) |
| `Keep(unit, x, z)` / `Keep(unit)` | Holds a unit apart from the army, waiting at a point (the Queen out of an assault); badly hurt it is the AI's again |
| `Click(id [, times])` · `Train(unit [, n])` · `Research(id)` · `Build(definition, x, z)` · `Cast(unit, binding [, id | x, z])` · `UseItem(item [, unit])` · `Learn(unit, ability)` | A player's commands; each answers whether it was sent (`Train` how many) |
| `GetArmySize()` · `GetArmyCenter()` · `IsAlive(id)` · `GetPosition(id)` · `GetHealthShare(id)` · `GetLevel(id)` · `GetObjective(id)` · `GetStock(item)` · `CountUnits(definition)` · `GetScene()` · `GetClock()` | What player 1 knows: `IsAlive` is nil while it cannot tell, `GetHealthShare` a share of the most (0–1), `GetObjective` `"active"`, `"completed"` or `"failed"`, `CountUnits` its finished units or buildings of a definition, `GetClock` seconds |
| `Say(…)` | A line in the run's log |

The sandbox has the core language, `ipairs`, `select`, `type`, `tostring`, `tonumber`, `error`, `assert`, `string`, `table` and `math` without random numbers: no clock, files, `pairs` or coroutines of its own. A plan that errors stops with its line (`autoplay.lua:12: …`), and one that runs two million instructions without waiting stops too.

```lua
Hero{"queen", learn = {"living-light", "cocoon", "one-body"},
     heal = "living-light", shield = "cocoon", potions = {"item.resin-salve"}}
Attack("cache.salve")
Pickup()
Go(116, 296)
Click("frog", 10)            -- the easter egg
Go(330, 136)
Attack("rubble")
WaitObjective("survivors", 60)
Go(300, 66)
WaitObjective("ashka", 240)
```

**Headless.** `canopy autoplay <mission>` (the game's own binary; `just autoplay <mission>` in a repository checkout, which builds the same tool with the simulation alone, `canopy_headless::autoplay`) runs it, and `--help` lists its options. It plays a mission (its map or step id, or a `.utcm` path; a path inside a campaign's `missions/` plays as that campaign's step) as its campaign starts it (the tech up to it, the level cap; no carried heroes) and prints the plan's steps, the objectives, refused commands, the time and the outcome; `--talk` adds the mission's lines, `--seed`, `--minutes`, `--plan <file>` plays another plan on the map, `--verify` replays the run's commands alone and compares. `--campaign <id or .utcc path>` plays the campaign's missions in order from a fresh start, each with the heroes and campaign variables the ones before it carried on (as the game carries them, `canopy_sim::campaign::Progress`), prints what each won mission carried, and stops at the first not won. The player's installed campaigns (the user folder's `campaigns/`) are found by id like the shipped ones; any other campaign or map outside the base is found with `--package <path>` (a campaign, a map, or a folder of maps), and a named campaign wins over an installed one of its id. The first script error stops the run and exits 1; a decided match plays one more tick, so the script's `MatchEnded` handler runs, and each player's persistent store is printed after it. `--json` prints one JSON object a mission (outcome, time, objectives, events, what carried). `AUTOPLAY_COMMANDS=1` prints every command and `AUTOPLAY_WATCH=<placement>` one unit's state every 10 s. `just campaign-test` plays every shipped mission's plan with `--verify` and fails unless all win: the missions side by side, each replay alongside its run, so it takes as long as the longest mission (about 40 s; it is not part of `just check`).

**In the game.** Play with AI beside Play on the campaign screen (a mission whose map has a plan; the run's following missions play with theirs too), the editor's Test with AI beside Test in game, and `just play --map <mission> --autoplay` (a campaign's mission plays as its step). The match starts at 4× (1×, 2×, 4×, 8× at the top, or = and −); a cinematic drops it to 1× by itself and it returns after; Take over (F7) ends the plan and hands the match back at 1×. The camera follows the plan's fight, else its leading hero, else its army, until the viewer moves it (then six seconds). Refused commands show no red message while the plan plays; the plan's log goes to the game's log (`autoplay` target). Captures: `just shot --play --map <mission> --autoplay --tick <t>` plays the plan up to `t` and shows its line.

## Maps of their own: scripts, players and rules beyond a campaign (D198)

Everything a mission's map holds (a script, regions, computer players, waves, cameras) any map may hold, as Warcraft III's maps do with triggers, object data and their own players. A map is a mission only inside a campaign's `missions/`; a map of its own with a `mission` section stays in the skirmish lobby. Nothing changes for a map that uses none of this: default skirmish plays exactly as before.

**Rules.** `mission.victory`: `script` (the default, a campaign mission's: only `Match.Win` and `Match.Lose` decide) or `skirmish` (players are out as in a skirmish, and the script may end it too). On either, a placement marked **`vital: true`** (a building) judges its owner's team: a team holding vital buildings is out once all of them have fallen, whatever else its players hold, and none of its players is out while one stands, buildings or not (a hero map's players own no buildings). In a mission, player 1's team losing its vital buildings loses the mission and the enemies losing theirs wins it (`victory::Vital`).

**Players.** `mission.players[].team` is `ally`/`enemy` in a mission, or a lobby team `1`–`4` on a map of its own: the lobby's seats stay as they are and the map's players take their own seats (numbers no start offers) on their teams, playing a campaign-AI behaviour (Passive for towers and a core; Waves for data-driven waves). A start (`playerStarts[]`, or a main base) may lock its seat's lobby team with `team`; the lobby shows it fixed (`ai::campaign::mission_setup`). A wave line's **`path`** (regions) is walked in turn before its target, the wave moving on once its middle is inside each region.

**Starts without a base.** A race's starting setup may have no `fort`: the start is only its units (a hero, a tavern's selector) and its goods go straight to the player's stock. `heroCapacity` may sit on a unit (a selector's room for one hero). A map overrides its races' setups as its own game data (below).

**Game data of its own.** Any map package may carry units, buildings, items, abilities, effects, races and text, layered over the base when it is played (`GameData::content_for`): new heroes, creeps with `bounty`, a Heart, a tavern, power-ups. Shops may sell units (`wares[].item` naming a unit: a hire that appears by the shop for a unit of the buyer's near it, a hero only while the roster has room), and items may have a **`recipe`** (the hero items that make it: a hero holding them all has them replaced by it; where recipes share parts, the one with the most parts is made first).

**The script** (`mission.lua`, optional: an empty one runs nothing) is the same map script as a mission's ([scripting](scripting.md); every function in [the reference](scripting-reference.md)). What a map of its own leans on most:

| Function | Does |
|---|---|
| `Unit.Create(definition, owner, x, y[, options])` | A unit or a complete building, from the next tick, as a `Unit` handle; options `facing` and `camp` (a unit of nobody's, `Player.None()`, may join one of the map's camps). `Item.Create(definition, x, y)` lays an item on the ground |
| `unit:Remove()` | Takes it out of the match without a death |
| `Unit.Find(filter)`, `region:FindUnits(filter)`, `player:FindUnits(filter)`, `Unit.FindNearest(x, y, filter)` | The living units and buildings that match, as a list of handles (at most 1,000); the filter takes `owners`, `definitions`, `region`, `near = {x, y, radius}`, `heroes`, `kinds`, `visibleTo`, `limit`; `Unit.FindInfo(filter)` reads each match's `GetInfo` in one call |
| `player:GetHeroes()`, `unit:GetLevel()` | A player's heroes, fallen ones too (`unit:IsAlive()` tells); a hero's level |
| `unit:GetOwner()`, `unit:GetDefinition()`, `player:GetTeam()`, `Player.GetAll()`, `region:GetCenter()`, `region:GetRadius()` | Who holds it (`Player.None()` for nobody); its definition; a player's lobby team; the seated players; a region's middle and radius |
| `unit:IssueRoute({region, …})` | Attack-moves through the regions in turn (a lane), on to the next once inside one |
| `unit:Revive(x, y)` | A fallen hero stands again there, whole |
| `Timer.After(seconds, name[, data])`, `Timer.Every(seconds, name[, data])` | Waves, respawns and trickles in game time, heard as `Timer` events |
| `Match.Win(who)`, `Match.Lose(who)` | The player's (or team's) side wins or loses |

Events reach the handlers `Event.On` registers, in the run after they happen, filtered as asked: **`UnitDied`** (`unit`, `definition`, `owner`, `hero`, `killer`: a player or nil, `killerUnit`, `x`, `y`; filters `units`, `owners`, `definitions`, `heroes`) and **`ItemSold`** (`ware`: a hire's name or an item's definition, `buyer`, `shop`, `player`), among the others [scripting](scripting.md) lists. An event is kept only while a handler listens for it, at most 256 between runs.

**Computer seats.** The lobby's computer seats on a map of its own get the engine's skirmish AI, unless the map's `mission.computers` is `script`: then the engine's AI leaves them alone and the map's script plays them through the same API any script has (scripting.md, "Computer seats"). Defense of the Forest does so: its hero bots are its own Lua (`scripts/dotf/bots.lua` and `scripts/dotf/bots/`, D223): one mode per file (laning, attacking, roaming alone or with the team, farming, pushing, defending, retreating, runes, wards, items, teleports), the strongest desire deciding each time, learning and casting through the engine's one caster decision (`Unit.GetNextLearn`, `Unit.FindCast`), pickups and the courier. Anyone may change how its bots play by changing the map.

**The editor.** The map panel's Players show on any map: a mission's are allies and enemies, a map of its own's join lobby teams (and adding one makes its section, with skirmish rules and no script). The script view edits `mission.lua`.

**Starts without a fort.** When the races' setups (the map's own) have no fort, a start is a spawn: the checks ask only that it stands inside the playable area on open ground, and spawns may stand side by side.

**Everywhere it plays.** The game, `just shot`, the editor's check and its map view, and the shipped-map tests all layer a map's own data over the base. Perf tests that pick "the largest shipped map" keep to ordinary skirmish maps (no mission section).

**Watching one headless.** `canopy watch --map <id or .utcm path> [--minutes 25] [--every 60]` (the game's own binary; `just map-watch` in a repository checkout; `--help` lists its options) puts a computer player in every start (on its locked team) and prints each player's units, heroes, buildings and goods every so often, the script's lines, and the outcome once the script heard `MatchEnded`; players are numbered as scripts number them and text keys read as words. The first script error stops it and exits 1; `--package <path>` finds a map outside the base, `--json` prints one record of the whole watch. `MAP_WATCH_AI=1` adds each computer player's latest decision and every hero seat's units.

**Defense of the Forest** (`maps/skirmish/defense-of-the-forest.utcm`, `tools/maps/defense_of_the_forest.py`, dressed by `tools/maps/defense_of_the_forest_dress.py`) is the first map built on all of it.

## Research: how Warcraft III and StarCraft II do it

- **Warcraft III.** A custom campaign is one `.w3n` archive made in the Campaign Editor: `war3campaign.w3f` (name, difficulty text, author, description, race, the menu's background scene and sound, and the mission buttons: chapter, title, visible at start, which map), the maps, and campaign-wide object data and imports every map shares. The Campaign Editor packages and lays out the menu; the logic lives in each map's triggers: `SetNextLevelBJ` stores the next map and `ChangeLevel` loads it after the score screen; `SetMissionAvailable` unlocks a menu button; heroes travel through a game cache (`StoreUnit`, `SaveGameCache`, `RestoreUnit`). Cutscenes are trigger scripts in the mission map itself: saved cameras, cinematic mode, transmissions (portrait, voice, subtitle), unit animations, fades and waits. Opponents run small campaign AI scripts: defenders kept at home, attack groups (`CampaignAttackerEx`) sent after a wait (`SuicideOnPlayerEx`), every number given for Easy, Normal and Hard.
- **StarCraft II.** No campaign container: layers of data (`Liberty` → `LibertyCampaign` → `LibertyStory`, and on for each episode), mission maps depending on the campaign layer, and between missions a playable hub that is itself a map (rooms, characters, conversations, upgrades). Progress lives in banks (named key-value files per player). Missions lean on a campaign script library (transmissions, objectives, heroes, the victory sequence, values per difficulty). The Cutscene Editor is a timeline studio (models, cameras, lights, sounds, dialogue lines, bookmarks the script reacts to and jumps between, filters for variants); conversations are data (lines, choices, conditions, states remembered with the progress).
- Sources: [jassdoc](https://lep.duckdns.org/jassbot/doc/ChangeLevel), [War3Net's `war3campaign.w3f`](https://github.com/Drake53/War3Net/blob/master/src/War3Net.Build.Core/Info/CampaignInfo.cs), [Hive: making a basic campaign](https://www.hiveworkshop.com/threads/making-a-basic-campaign.6287/), [SC2 Editor guides](https://s2editor-guides.readthedocs.io/New_Tutorials/01_Introduction/013_Standard_Dependencies/), [Galaxy API reference](https://mapster.talv.space/galaxy/reference), and the Heart of the Swarm campaign maps of a community mod on Jiri's machine, read with the StarCraft importer's archive reader.
