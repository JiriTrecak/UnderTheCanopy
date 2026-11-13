//! The game's audio: one value the main thread owns and drives once per frame.

use crate::{
    Category, EffectSounds, SoundId, SoundLibrary,
    effects::TICK_SECONDS,
    events::{EventId, SoundBank},
    limits::{Limits, Request, Selector},
    music::{Music, Playlist},
    output::Output,
    settings::{AudioSettings, Bus},
    sources::{Clocks, Handle, PlayOptions, Sources},
    spatial::{At, Listener},
};
use canopy_assets::Pack;
use canopy_content::{Content, sounds::Sounds};
use canopy_sim::{abilities::AbilityEvent, view::View};
use std::collections::BTreeMap;

/// What the frame looks like to the ears.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// Wall-clock seconds since the previous frame.
    pub real_dt: f32,
    /// The renderer's fractional simulation tick (game time).
    pub render_tick: f64,
    /// Game speed: 1 normally, 0 while paused (game sounds stop), above 1 when fast.
    pub speed: f32,
    pub listener: Listener,
}

/// Voices and sources, for the debug overlay.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    /// Requests that got a voice, per [`Category`].
    pub voices: [u16; 7],
    /// Requests that wanted a voice and got none.
    pub virtual_voices: u16,
    /// Voices kira is playing.
    pub playing: u16,
    pub sources: u16,
    pub effect_cues: u16,
}

/// Every sound of the game.
///
/// ```ignore
/// // Loading:
/// let mut audio = Audio::new(settings.audio);
/// audio.load(&pack)?;
/// audio.bind(&content);
/// // Each new simulation view (once per tick):
/// audio.observe(&view);
/// // Each rendered frame:
/// audio.update(&Frame { real_dt, render_tick, speed, listener });
/// ```
pub struct Audio {
    output: Option<Output>,
    library: SoundLibrary,
    settings: AudioSettings,
    limits: Limits,
    background: bool,
    clocks: Clocks,
    sources: Sources,
    effects: EffectSounds,
    music: Music,
    keys: u64,
    requests: Vec<Request>,
    granted: Vec<usize>,
    selector: Selector,
    stats: Stats,
    /// A cinematic plays: the world's sounds step back (music and voices keep theirs).
    ducked: bool,
    /// The effects bus's gain from ducking, eased towards its target.
    duck: f32,
    /// The music bus's gain under a spoken line, eased.
    music_duck: f32,
    bank: SoundBank,
    /// Loops held by what plays them, by group and key: the event and its source.
    loops: BTreeMap<(LoopGroup, u64), (EventId, Handle)>,
    /// The sound playing in each exclusive category (a unit's answer, a line).
    exclusive: BTreeMap<Category, Handle>,
}

/// Who holds a set of loops ([`Audio::hold`]): each group is replaced whole every call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LoopGroup {
    /// Units and buildings in a state that sounds (a forge at work, wings in flight).
    Bodies,
    /// The place: the biome's air, streams and falls.
    Ambience,
}

/// The effects bus's gain while a cinematic plays, and how fast it eases there (s).
pub const DUCK_GAIN: f32 = 0.3;
const DUCK_SECONDS: f32 = 0.4;
/// The world's and the music's gains while a line is spoken.
pub const LINE_DUCK: (f32, f32) = (0.6, 0.5);
/// Above this summed gain the world's voices (effects and world sounds) are turned down
/// together, by the square root of the excess, so a great battle is full, not deafening.
pub const CROWD: f32 = 3.0;
/// A unit's answer or a line cut short by the next fades this fast (s).
const CUT: f32 = 0.08;

impl Audio {
    /// Audio on the default output device. Without one (or if it cannot be opened)
    /// everything still runs and nothing is heard; the reason is logged.
    pub fn new(settings: AudioSettings) -> Self {
        let limits = Limits::default();
        let output = match Output::device(&limits) {
            Ok(output) => Some(output),
            Err(e) => {
                tracing::warn!("audio: no output device ({e}); the game runs silent");
                None
            }
        };
        Self::with_output(output, settings, limits)
    }

    /// The whole mixer without an audio device (tests, CI, tools).
    pub fn headless(settings: AudioSettings) -> Self {
        let limits = Limits::default();
        let output = Output::headless(&limits).ok();
        Self::with_output(output, settings, limits)
    }

    /// No output at all.
    pub fn silent(settings: AudioSettings) -> Self {
        Self::with_output(None, settings, Limits::default())
    }

    fn with_output(output: Option<Output>, settings: AudioSettings, limits: Limits) -> Self {
        Self {
            output,
            library: SoundLibrary::new(),
            settings,
            limits,
            background: false,
            clocks: Clocks {
                game: 0.0,
                real: 0.0,
                speed: 1.0,
            },
            sources: Sources::default(),
            effects: EffectSounds::new(),
            music: Music::default(),
            keys: 0,
            requests: Vec::new(),
            granted: Vec::new(),
            selector: Selector::default(),
            stats: Stats::default(),
            ducked: false,
            duck: 1.0,
            music_duck: 1.0,
            bank: SoundBank::default(),
            loops: BTreeMap::new(),
            exclusive: BTreeMap::new(),
        }
    }

    /// Whether sound reaches a device (or the mock backend, when headless).
    pub fn has_output(&self) -> bool {
        self.output.is_some()
    }

    /// Runs the mixer for `blocks` blocks of 128 frames, as the audio thread would, when
    /// built with [`Audio::headless`] (tests); does nothing otherwise.
    pub fn render_headless(&mut self, blocks: usize) {
        if let Some(output) = &mut self.output {
            output.render_headless(blocks);
        }
    }

    /// Loads every sound of the pack; returns how many.
    pub fn load(&mut self, pack: &Pack) -> Result<usize, canopy_assets::Error> {
        self.library.load_pack(pack)
    }

    pub fn library(&self) -> &SoundLibrary {
        &self.library
    }

    pub fn library_mut(&mut self) -> &mut SoundLibrary {
        &mut self.library
    }

    /// A sound by pack entry name (`<asset id>/audio.wav`).
    pub fn sound(&self, name: &str) -> Option<SoundId> {
        self.library.find(name)
    }

    /// Binds the effect sound layers of `content` to ability events and its sound events
    /// to the library's clips (over those bound before: a match's content layers the
    /// game's). Call after [`Audio::load`]; ends any effect cues.
    pub fn bind(&mut self, content: &Content) {
        self.effects.bind(content, &self.library);
        self.bank.bind(&content.sounds, &self.library);
    }

    /// Binds more sound events (a campaign's or a map's own) over those bound.
    pub fn bind_sounds(&mut self, sounds: &Sounds) {
        self.bank.bind(sounds, &self.library);
    }

    pub fn bank(&self) -> &SoundBank {
        &self.bank
    }

    /// A bound sound event by id.
    pub fn event(&self, id: &str) -> Option<EventId> {
        self.bank.find(id)
    }

    /// Starts a sound event: one of its clips, at a volume and pitch in its ranges, in its
    /// category. `None` while its cooldown runs or when the sound is dropped. A unit's
    /// answer or a spoken line ends the one before it.
    pub fn play_event(&mut self, event: EventId, at: At) -> Option<Handle> {
        self.play_event_with(event, None, at)
    }

    /// Starts a sound event with its clip number `index` (counted round its clips), as
    /// [`Self::play_event`]: for clips heard in order.
    pub fn play_event_clip(&mut self, event: EventId, index: usize, at: At) -> Option<Handle> {
        self.play_event_with(event, Some(index), at)
    }

    fn play_event_with(&mut self, event: EventId, index: Option<usize>, at: At) -> Option<Handle> {
        let category = self.bank.category(event);
        let now = self.clocks.now(category);
        let start = match index {
            Some(index) => self.bank.start_clip(event, index, now),
            None => self.bank.start(event, now),
        }?;
        if category.exclusive()
            && let Some(before) = self.exclusive.remove(&category)
        {
            self.stop(before, Some(CUT));
        }
        let handle = self.play_with(start.sound, at, start.options)?;
        if category.exclusive() {
            self.exclusive.insert(category, handle);
        }
        Some(handle)
    }

    /// Whether a sound of an exclusive category plays (a unit answering, a line spoken).
    pub fn speaking(&self, category: Category) -> bool {
        self.exclusive
            .get(&category)
            .is_some_and(|&h| self.sources.is_live(h))
    }

    /// Ends the sound of an exclusive category, fading over `fade` seconds (a page's voice
    /// when the story is left).
    pub fn hush(&mut self, category: Category, fade: f32) {
        if let Some(handle) = self.exclusive.remove(&category) {
            self.stop(handle, Some(fade));
        }
    }

    /// Holds the loops of `group`: each `(key, event, at)` plays (started the first time
    /// its key is seen, moved after that), and every loop of the group not named any more
    /// fades out. Call once per tick or frame with the whole group.
    pub fn hold(&mut self, group: LoopGroup, wanted: impl IntoIterator<Item = (u64, EventId, At)>) {
        let mut seen = std::collections::BTreeSet::new();
        for (key, event, at) in wanted {
            seen.insert(key);
            match self.loops.get(&(group, key)) {
                Some(&(playing, handle)) if playing == event && self.sources.is_live(handle) => {
                    self.sources.set_at(handle, at);
                }
                held => {
                    if let Some(&(_, handle)) = held {
                        self.stop(handle, None);
                    }
                    match self.play_event(event, at) {
                        Some(handle) => {
                            self.loops.insert((group, key), (event, handle));
                        }
                        None => {
                            self.loops.remove(&(group, key));
                        }
                    }
                }
            }
        }
        let gone: Vec<(LoopGroup, u64)> = self
            .loops
            .keys()
            .filter(|(g, k)| *g == group && !seen.contains(k))
            .copied()
            .collect();
        for key in gone {
            if let Some((_, handle)) = self.loops.remove(&key) {
                self.stop(handle, None);
            }
        }
    }

    /// A playlist of the clips of music events, shuffled; `None` when none is bound.
    pub fn playlist<'a>(&self, events: impl IntoIterator<Item = &'a str>) -> Option<Playlist> {
        let tracks: Vec<SoundId> = events
            .into_iter()
            .filter_map(|id| self.bank.find(id))
            .flat_map(|e| self.bank.clips(e).iter().copied())
            .collect();
        (!tracks.is_empty()).then(|| {
            let mut playlist = Playlist::new(tracks);
            playlist.shuffle = true;
            playlist
        })
    }

    pub fn effects(&self) -> &EffectSounds {
        &self.effects
    }

    /// The effect sounds, for feeding triggers directly.
    pub fn effects_mut(&mut self) -> &mut EffectSounds {
        &mut self.effects
    }

    /// Follows a new view of the simulation (see [`EffectSounds::observe`]).
    pub fn observe(&mut self, view: &View) {
        self.effects.observe(view);
    }

    /// Plays the effects bound to one ability event.
    pub fn ability_event(&mut self, event: &AbilityEvent) {
        self.effects.ability_event(event);
    }

    /// Ends every game sound: effect cues and world sounds (a new match, a loaded game).
    /// Interface sounds and music go on.
    pub fn clear_game(&mut self) {
        self.effects.clear();
        self.sources.clear_game();
        self.loops.clear();
    }

    /// Plays a sound at a place with the defaults of a world sound (see [`PlayOptions`]).
    pub fn play(&mut self, sound: SoundId, at: At) -> Option<Handle> {
        self.play_with(sound, at, PlayOptions::default())
    }

    /// Plays an interface sound.
    pub fn play_interface(&mut self, sound: SoundId) -> Option<Handle> {
        self.play_with(
            sound,
            At::Listener,
            PlayOptions::category(Category::Interface),
        )
    }

    /// Plays a sound. Returns `None` when it is dropped: the same one-shot started a
    /// moment ago in its category ([`crate::Budget::retrigger`]), or too many sources.
    /// One-shots end by themselves; loops play until [`Audio::stop`].
    pub fn play_with(&mut self, sound: SoundId, at: At, options: PlayOptions) -> Option<Handle> {
        if sound.index() >= self.library.len() {
            return None;
        }
        self.keys += 1;
        self.sources
            .play(self.keys, sound, at, options, &self.clocks, &self.limits)
    }

    /// Stops a sound, fading over `fade` seconds (`None`: the sound's own fade-out).
    pub fn stop(&mut self, handle: Handle, fade: Option<f32>) {
        self.sources.stop(handle, fade, &self.clocks);
    }

    /// Moves a sound (a loop on a moving unit).
    pub fn set_at(&mut self, handle: Handle, at: At) {
        self.sources.set_at(handle, at);
    }

    /// Whether a sound still plays (or waits for a voice).
    pub fn is_live(&self, handle: Handle) -> bool {
        self.sources.is_live(handle)
    }

    /// Starts a playlist, crossfading from the music playing now.
    pub fn play_music(&mut self, playlist: Playlist) {
        self.music.play(playlist, self.clocks.real, &mut self.keys);
    }

    /// The track playing (or fading in) now.
    pub fn current_music(&self) -> Option<SoundId> {
        self.music.current()
    }

    pub fn stop_music(&mut self, fade: f32) {
        self.music.stop(self.clocks.real, fade);
    }

    pub fn settings(&self) -> &AudioSettings {
        &self.settings
    }

    /// New volumes take effect within a few milliseconds.
    pub fn apply_settings(&mut self, settings: AudioSettings) {
        self.settings = settings;
    }

    /// Whether the window is hidden or minimised; with
    /// [`AudioSettings::mute_in_background`] nothing plays meanwhile.
    pub fn set_background(&mut self, background: bool) {
        self.background = background;
    }

    /// Ducks the world's sounds (the effects bus) while a cinematic plays.
    pub fn set_duck(&mut self, ducked: bool) {
        self.ducked = ducked;
    }

    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// Changes voice budgets (larger budgets need a restart to raise mixer capacity).
    pub fn set_limits(&mut self, limits: Limits) {
        self.limits = limits;
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Advances every sound to this frame and updates the voices. Main thread, once per
    /// frame.
    pub fn update(&mut self, frame: &Frame) {
        let _span = tracing::trace_span!("audio_update").entered();
        self.clocks.real += f64::from(frame.real_dt.max(0.0));
        self.clocks.game = frame.render_tick * TICK_SECONDS;
        self.clocks.speed = f64::from(frame.speed.max(0.0));
        self.requests.clear();
        self.effects.requests(
            frame.render_tick,
            self.clocks.speed,
            &frame.listener,
            &self.library,
            &mut self.requests,
        );
        self.sources.requests(
            &self.clocks,
            &frame.listener,
            &self.library,
            &mut self.requests,
        );
        self.music.requests(
            self.clocks.real,
            &self.library,
            &mut self.keys,
            &mut self.requests,
        );

        let master = if self.background && self.settings.mute_in_background {
            0.0
        } else {
            self.settings.master()
        };
        let line = self.speaking(Category::Dialogue);
        let mut target = if self.ducked { DUCK_GAIN } else { 1.0 };
        let mut music = 1.0;
        if line {
            target = target.min(LINE_DUCK.0);
            music = LINE_DUCK.1;
        }
        let ease = 1.0 - (-frame.real_dt.max(0.0) / DUCK_SECONDS).exp();
        self.duck += (target - self.duck) * ease;
        self.music_duck += (music - self.music_duck) * ease;
        let mut buses = Bus::ALL.map(|bus| self.settings.bus(bus));
        buses[Bus::Effects.index()] *= self.duck;
        buses[Bus::Music.index()] *= self.music_duck;
        let audible = |category: Category| master * buses[category.bus().index()] > 0.0;
        let output = &self.output;
        let voices = self.selector.select(
            &self.requests,
            &self.limits,
            audible,
            |key| output.as_ref().is_some_and(|o| o.is_playing(key)),
            &mut self.granted,
        );
        // A crowd of world voices is turned down together.
        let crowd: f32 = self
            .granted
            .iter()
            .map(|&i| &self.requests[i])
            .filter(|r| r.category.bus() == Bus::Effects)
            .map(|r| r.gain)
            .sum();
        if crowd > CROWD {
            let scale = (CROWD / crowd).sqrt();
            for &i in &self.granted {
                let r = &mut self.requests[i];
                if r.category.bus() == Bus::Effects {
                    r.gain *= scale;
                }
            }
        }
        if let Some(output) = &mut self.output {
            output.set_mix(master, buses);
            output.reconcile(
                self.granted.iter().map(|&i| &self.requests[i]),
                &self.library,
            );
        }
        let audible_requests = self
            .requests
            .iter()
            .filter(|r| audible(r.category) && r.gain >= crate::limits::AUDIBLE)
            .count();
        self.stats = Stats {
            voices,
            virtual_voices: audible_requests.saturating_sub(self.granted.len()) as u16,
            playing: self.output.as_ref().map_or(0, |o| o.playing() as u16),
            sources: self.sources.len() as u16,
            effect_cues: self.effects.cue_count() as u16,
        };
    }
}
