# Audio

`canopy-audio` (`crates/audio`) plays every sound of the game: the sound events content names (D97: effects, units, buildings, voices, alerts, ambience, music, dialogue), interface sounds and music. Decisions: [D29](decisions.md), [D97](decisions.md). Content and authoring: skill `canopy-sounds`.

## Sound events (D97)

Content names **sound events** (`sounds/<folders>/<name>.json`, `canopy_content::sounds`), never clips. `Audio::bind` compiles them into a `SoundBank` (`events.rs`): each event's clips found in the library (`<asset>/audio.wav|mp3|ogg`), its volume and pitch ranges, distances, cooldown, limit and fade. `play_event(event, at)` picks a clip (never the previous one again when the event has more), a volume and a pitch in its ranges (a generator of its own: presentation only), honours the cooldown and plays it in the event's category. Events bound later replace those of the same id, so a match's layered content binds over the game's (the base's and every campaign's, bound when the menus first need a sound).

- **Held sounds** (`hold(group, [(key, event, at)])`): a group (`Bodies`, `Ambience`) is named whole every tick; new keys start, named ones move, the rest fade out with their event's fade. A held one-shot plays once (it is not started again when it ends) and is cut, fading, when its key goes.
- **One at a time**: a `voice` (a unit answering) or `dialogue` sound ends the one before it with a short fade.
- **What plays them** (game side): the scene reports units' and buildings' `presentation.sounds` per tick (`canopy_scene::sounds`: state loops, clip events, and the moments spawn, complete, death, impact) and the effects' Sound nodes (docs/effect-graph.md: each particle of a layer ending in a Sound holds its sound event while it lives, keyed by its cue and particle; the effect director that times every effect cue times them, D113); `game/src/play/sounds.rs` plays them, the answers and alerts `Play` raises (selection, orders, annoyance after four quick selections; every fact by its text key, and "under attack" when an own unit or building is hurt off screen, at most every 20 s), the map's or race's music, the biome's ambience by the hour, a mission line's voice (`sound.<line key>`; the simulation keeps the line up at least as long as its clip, from the `seconds` its `asset.json` records) and the victory or defeat sting. The menus play `rules/sounds.json` (menu music, `click` on every click), campaign step music and page narration.

## What the old game does

The old game's only sounds were effect sound layers; since 2026-11-24 effects sound through their graphs' Sound nodes and sound events of category `effect`, converted from those layers (their volume, pitch, distances and fade-out kept). The behaviour reference is `src/render/audio/effectSound.ts`, `src/render/abilities/effectPlayer.ts`, `abilityEffects.ts` and `src/shared/settings/audio.ts` in the old repository.

- **Only effect sounds.** The only sounds are `shape: "sound"` layers of ability effects (two shipped clips, used by four effects). No music, no interface, unit, combat or building sounds.
- **One setting**: "Spell effect volume", 0–1, default 0.65, a linear gain.
- **Listener**: the camera's focus point on the ground; panning along the camera's right vector. Distance is measured on the ground, so zoom does not change what is heard.
- **Attenuation**: full volume up to the layer's `referenceDistance`, then `(1 − (d − ref)/(max − ref))²` to silence at `maxDistance`; at or beyond `maxDistance` the voice stops.
- **Pan**: `clamp(lateral / max(ref, d), −1, 1)` through a Web Audio stereo panner (equal power).
- **Gain**: `volume × effectVolume × attenuation × fadeIn × fadeOut`, glided with a 12 ms time constant (pan 20 ms).
- **Timeline**: every frame the sound is *sampled* from the game tick: offset `= age × pitch`, rate `= pitch × game speed`; a voice more than 0.12 s off its timeline restarts at the right offset. One-shots never replay after their sample ends; `sound.loop` loops the sample; a looping parent effect repeats one-shots each period.
- **Pause** (or game speed 0) stops effect sounds; a hidden tab suspends audio.
- **24 voices** in total, first come, first served.

## Library: kira

kira 0.12 on its cpal backend (`default-features = false, features = ["cpal"]`).

| | kira | cpal + own mixer |
|---|---|---|
| Platforms | macOS (CoreAudio), Windows (WASAPI) through cpal | same |
| Audio thread | allocation-free by design: fixed-capacity arenas, lock-free command queues, finished sounds dropped on the main thread (verified by our `no_alloc` test) | ours to write and verify |
| Device loss, default device changes | handled (stream restarted) | ours to write |
| Resampling, playback rate, tweens, tracks | built in | ours to write |
| Streaming compressed music later | built in (symphonia) | ours to write |
| Headless testing | mock backend runs the full mixer without a device | ours to write |
| Control over the model | we compute gain and pan ourselves on the main thread, so the old model is exact | full |

kira's own spatial tracks are not used: their model differs from the old game's, and computing gain and pan per voice on the main thread costs nothing. kira's pan law (`sqrt`) differs from Web Audio's (`cos`/`sin`): mono sounds are stored at −3 dB and the pan is passed as `sin(p·π/2)`, which reproduces the old channel gains exactly for every pan (tested).

## Architecture

```
Sources (play / play_event / hold) ─┬─ requests ─▶ Selector (budgets) ─▶ Output (kira)
Music (playlist)                    ┘   offset, rate, gain, pan          granted voices
```

Each frame `Audio::update` asks every source what it wants to be heard: the offset into the sound, the rate, the gain (volume, fades, distance) and the pan. The selector grants voices; the output reconciles kira's playing sounds with the granted requests: new voices start at their offset with a 12 ms fade-in, kept voices glide to the new gain, pan and rate over 20 ms and seek back to their timeline when they drift more than 0.12 s, lost voices fade out over 30 ms. Sources without a voice are *virtual*: their timeline continues, so a voice won later starts at the right offset.

Two clocks: effect and world sounds follow game time (`render_tick`, scaled by game speed, silent while paused); interface sounds and music follow the wall clock.

Sounds come from the pack as 16-bit PCM ([D26](decisions.md)) and are converted once to kira's stereo frames (`SoundLibrary::from_pack`); sound events find their clips by asset id.

## Wiring it into the game

```rust
// Loading (after the pack and content):
let mut audio = canopy_audio::Audio::new(settings.audio);   // silent if there is no device
audio.load(&pack)?;
audio.bind(&content);
// Every simulation view the game builds for the player (once per tick):
audio.observe(&view);
// Every rendered frame:
audio.update(&canopy_audio::Frame {
    real_dt,                      // wall-clock seconds since the last frame
    render_tick,                  // the renderer's fractional tick
    speed,                        // 0 while paused (menu pause too)
    listener: Listener::new(focus_x, focus_y, right_x, right_y), // cells, camera right on the ground
});
// Window hidden or minimised:
audio.set_background(hidden);
// New match or loaded game:
audio.clear_game();
```

`AudioSettings` is serde-ready (camelCase, missing fields take defaults) for the game's settings file; `apply_settings` takes effect within a frame. `Audio::stats` feeds the debug overlay. Game code plays its own sounds with `play(sound, At::ground(x, y))`, `play_interface(sound)` and `play_with(sound, at, PlayOptions { … })`; loops return a `Handle` for `stop` and `set_at`. Sound ids come from data (`Audio::sound(<pack entry name>)` or `SoundLibrary::find_published`), never from names in code.

## Effect sounds

Effects sound like everything else: a layer ending in a **Sound** node names a sound event (category `effect`: placed, game time, 24 voices that start late rather than not at all, as the old effect player's). The scene's effect director (`canopy_scene::effects`) times every cue, sounds included, from the ability events, statuses, deliveries and returns it sees; for each live cue it reports, every tick, the sound of each particle of its Sound layers alive then, keyed by cue and particle (`EffectDirector::take_sounds`, into `presentation.sounds`). The game holds them in the `Bodies` group: a sound starts as its particle is born and fades out with its event's `fade` when it dies, so a layer as long as the old one cuts its sound where the old layer ended. Aura statuses pulse their cues every 5 seconds, sounds with them; a `cancelled` event ends the cast's cues. Scripted and standalone effects sound too; the scenery's looping effects do not (they play only on screen, on the render thread).

## Voice limiting

Requests compete within their **category**; the most audible win (gain × priority), subject to the category's budget and a per-sound cap. A playing voice keeps its place unless a newcomer is 25% louder, so near-equal sources do not flap. Inaudible requests (below −60 dB) and requests on a muted bus never take a voice.

| Category | Bus | Clock | Voices | Per sound | Retrigger merge | Late start |
|---|---|---|---|---|---|---|
| Effect (effects' Sound nodes) | effects | game | 24 (old cap) | 6 | none | any time (old behaviour) |
| World (sounds the game plays) | effects | game | 16 | 4 | 40 ms | until 0.15 s in |
| Interface | interface | wall | 8 | 2 | 30 ms | until 0.1 s in |
| Music | music | wall | 2 (crossfades) | 2 | none | any time |
| Voice (units answering) | voice | wall | 2 (one, and the one fading) | 2 | none | until 0.25 s in |
| Ambience | effects | wall (it breathes on while paused) | 8 | 3 | none | any time |
| Dialogue (lines, narration) | voice | wall | 2 | 1 | none | any time |

- **Per-sound cap**: 400 units striking at once play the 4 nearest copies of the hit sound, not 400. An event's `limit` caps its copies across all its clips.
- **Crowd**: when the granted world voices (effects, world, ambience) sum above a gain of 3, they are turned down together by the square root of the excess, so a great battle is full rather than deafening.
- **Zoom**: the listener stays the camera's ground focus, but sounds on the ground lose up to 35% as the camera zooms out (`zoom_gain`), so a battle seen from afar steps back without falling silent.
- **Retrigger merge**: a world or interface one-shot of the same sound started within the window of another is dropped; simultaneous copies only add loudness and phasing.
- **Late start**: a world one-shot that never got a voice in its first 0.15 s is dropped instead of starting mid-transient.

Budgets are `Limits` and can be tuned with measurements; bus capacities in kira are twice the budgets so fading voices never block new ones.

## Buses and settings

| Setting | Default | Notes |
|---|---|---|
| `master` | 1.0 | main track |
| `effects` | 0.65 | the old "Spell effect volume" and its default; effect and world sounds |
| `interface` | 0.7 | new |
| `music` | 0.5 | new |
| `voice` | 0.8 | units answering, dialogue and narration (D97) |
| `muteInBackground` | true | the old game suspended audio in a hidden tab |

Volumes are linear amplitudes multiplied together (master × bus × sound), as the old effect volume was. While a cinematic plays the effects bus ducks to 0.3; while a line is spoken it ducks to 0.6 and the music to 0.5.

## Music

`Playlist { tracks, shuffle, repeat, crossfade, volume }` plays tracks in order or shuffled (each round a new order, never the same track twice in a row) with equal-power crossfades between tracks and when a new playlist takes over; `stop_music(fade)` fades everything out. `Audio::playlist(events)` makes a shuffled playlist of music events' clips. No music ships yet.

**Streaming** (D97): music and voice stay compressed in the pack (the cooker passes `.mp3` and `.ogg` outputs through as data) and stream through kira's symphonia decoder (features `mp3`, `ogg`, `vorbis`); short effects stay PCM. A streamed clip must say how long it is (an MP3's Xing header; the authoring tool's pick remuxes for it), or the library leaves it out with a warning.

## Tests

Without an audio device (CI): attenuation and pan maths, the pan law against Web Audio's, settings, the selector (crowds, budgets, hold, mute, late starts), sources (clocks, pause, retriggers, fades, stops), music (crossfade power, playlist end and repeat, shuffle), held sounds (loops kept, one-shots not restarted), the headless pipeline on kira's mock backend (pack loading, crowd voice counts, pause, bus and background mute, music, stops), and a check that kira's renderer never allocates while sounds start, play, move, fade and stop.

Manual: `cargo run -p canopy-audio --example play_pack` plays every sound of the cooked pack centred, swept left to right and moving out of range (`--volume`, `--headless`).

## Deferred

- **Water emitters**: streams and falls placed in the world as ambience loops (D97) wait for the first water sounds; the biome's day and night beds play now.
- **The editor's Sounds library** with playback (D97); agents already have the MCP tools.
- **Settings screen and persistence** in `game/` (M4 settings), and calling `set_background` from window events.
- **A device that appears after launch**: without a device at start the game runs silent until restarted. After start, kira restarts the stream when the device is lost; on macOS it does not follow a change of the default device while the old one remains (kira avoids querying CoreAudio during playback).
- **Budgets measured** on the reference machine in a full battle; `audio_update` and `audio_observe` have tracing spans.
