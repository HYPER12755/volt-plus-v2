//! Nexora's title screen, in place of Horizon's while the launcher's switch
//! is on: the loading picture held at 100 %, then the logo reveal, then the
//! title itself. The title's backdrop is a looping clip drawn where Horizon
//! turns its panorama, with the logo at its top as the reveal left it; the
//! buttons sit at the lower left ([`main_buttons`]), Survival first; the
//! player's character stands at the right, turning under the finger, with
//! Customize in the menu ([`crate::nexora::customize`]).
//!
//! The clips are [`crate::nexora::frames`] players: the intro's frames go up
//! as they come, the backdrop's the same, both through the HUD's video
//! texture ([`draw_clip`]). Their sound plays through the game's mixer as raw
//! samples (`Audio::play_samples`): the title asks for it in [`Request`]s that
//! the screen's owner, which holds the `Audio`, carries out with [`apply`].
use crate::audio::Audio;
use crate::hud::{Blend, HudAtlas, HudBatch, rgba};
use crate::nexora::frames::{Clip, Player};
use crate::sound_engine::ChannelId;
use crate::title::Button;
use crate::ui_theme::Ui;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

/// The loading picture stays at 100 % this long before the reveal starts.
const FINISH_SECS: f32 = 0.7;
/// The reveal's sound, relative to the master volume.
const INTRO_VOLUME: f32 = 0.9;
/// The backdrop's sound.
const BACKGROUND_VOLUME: f32 = 0.6;
/// The Customize button's id, among the title's.
pub const CUSTOMIZE_ID: u8 = 60;
pub const BOOST_ID: u8 = 61;
pub const ANALYSIS_ID: u8 = 62;

static INTRO_SEEN: AtomicBool = AtomicBool::new(false);

pub enum Phase {
    /// The loading picture, its bar reaching 100 % from `from`.
    Finish { from: f32 },
    /// The logo reveal, from the loading screen to the title's backdrop.
    Intro,
    /// The title.
    Title,
}

/// What the title wants the owner's `Audio` to do with the clips' sound.
#[derive(Clone, Debug)]
pub enum Request {
    Play {
        clip: &'static str,
        looping: bool,
        volume: f32,
        offset: f32,
    },
    Stop(&'static str),
}

/// The mixer channels the title's sound plays on.
#[derive(Default)]
pub struct Voices {
    intro: Option<ChannelId>,
    background: Option<ChannelId>,
}

impl Voices {
    fn slot(&mut self, clip: &str) -> &mut Option<ChannelId> {
        if clip == "intro" {
            &mut self.intro
        } else {
            &mut self.background
        }
    }
}

pub struct State {
    pub phase: Phase,
    since: Instant,
    intro: Option<Player>,
    background: Option<Player>,
    pub voices: Voices,
    requests: Vec<Request>,
    /// The character's rect as last drawn, GUI pixels: a drag there turns it.
    pub avatar_rect: Cell<[f32; 4]>,
    drag_last: Cell<Option<(f32, f32)>>,
}

impl State {
    /// The title as the game comes to it: after the loading screen when it is
    /// the first title of this run (the reveal plays then, once), else the
    /// title at once.
    pub fn new() -> Self {
        let mut state = Self {
            phase: Phase::Title,
            since: Instant::now(),
            intro: None,
            background: None,
            voices: Voices::default(),
            requests: Vec::new(),
            avatar_rect: Cell::new([0.0; 4]),
            drag_last: Cell::new(None),
        };
        if INTRO_SEEN.swap(true, Ordering::Relaxed) {
            state.begin_title();
        } else {
            state.phase = Phase::Finish {
                from: crate::nexora::loading::last_fraction(),
            };
        }
        state
    }

    fn begin_intro(&mut self) {
        self.phase = Phase::Intro;
        self.since = Instant::now();
        if let Some(manifest) = crate::nexora::clips() {
            self.intro = Some(Player::start(manifest.intro()));
            self.requests.push(Request::Play {
                clip: "intro",
                looping: false,
                volume: INTRO_VOLUME,
                offset: 0.0,
            });
        } else {
            self.begin_title();
        }
    }

    fn begin_title(&mut self) {
        self.phase = Phase::Title;
        self.since = Instant::now();
        self.intro = None;
        self.requests.push(Request::Stop("intro"));
        if let Some(manifest) = crate::nexora::clips() {
            self.background = Some(Player::start(manifest.background()));
            self.requests.push(Request::Play {
                clip: "background",
                looping: true,
                volume: BACKGROUND_VOLUME,
                offset: 0.0,
            });
        }
    }

    /// The startup menu's audio device is replaced at handoff. Restart the
    /// current track on the game's mixer, without replaying the intro visually.
    pub fn audio_handoff(&mut self) {
        self.voices = Voices::default();
        self.requests.clear();
        match self.phase {
            Phase::Intro => self.requests.push(Request::Play { clip: "intro", looping: false, volume: INTRO_VOLUME, offset: self.since.elapsed().as_secs_f32() }),
            Phase::Title => self.requests.push(Request::Play { clip: "background", looping: true, volume: BACKGROUND_VOLUME, offset: self.since.elapsed().as_secs_f32() }),
            Phase::Finish { .. } => {}
        }
    }

    /// The title screen ended: both clips' sound stops. The owner carries the
    /// requests out before dropping the state.
    pub fn leave(&mut self) {
        self.requests.push(Request::Stop("intro"));
        self.requests.push(Request::Stop("background"));
        self.intro = None;
        self.background = None;
    }

    /// Leaves the reveal for the title at once (a click while it plays).
    pub fn skip(&mut self) {
        if matches!(self.phase, Phase::Intro) {
            self.begin_title();
        }
    }

    /// Whether the reveal is playing: a click then skips it.
    pub fn introducing(&self) -> bool {
        matches!(self.phase, Phase::Intro)
    }

    /// The sound the title asked for since last; the owner carries them out
    /// with [`apply`] and clears them with [`State::clear_requests`].
    pub fn requests(&self) -> &[Request] {
        &self.requests
    }

    pub fn clear_requests(&mut self) {
        self.requests.clear();
    }

    /// Draws what sits behind the title's buttons: the phase's clip, or the
    /// character at the right in the title. The buttons are the title's own.
    pub fn draw(&mut self, batch: &mut HudBatch, atlas: &HudAtlas, cursor: (f32, f32), player: &str, show_avatar: bool) {
        let (w, h) = (batch.width, batch.height);
        match self.phase {
            Phase::Finish { from } => {
                let t = (self.since.elapsed().as_secs_f32() / FINISH_SECS).clamp(0.0, 1.0);
                let eased = 1.0 - (1.0 - t).powi(3);
                crate::nexora::loading::draw(batch, atlas, from + (1.0 - from) * eased);
                if t >= 1.0 {
                    self.begin_intro();
                }
            }
            Phase::Intro => {
                let t = self.since.elapsed().as_secs_f32();
                let (clip, frame, finished) = match self.intro.as_mut() {
                    Some(player) => (Some(player.clip().clone()), player.frame(t), player.clip().finished(t)),
                    None => (None, None, true),
                };
                match clip {
                    Some(clip) => {
                        let duration = clip.duration();
                        draw_clip(batch, atlas, &clip, frame, w, h);
                        // The reveal can be cut short; the hint says so after a moment.
                        if t > 1.0 && t < duration - 1.0 {
                            let hint = "Click to skip";
                            let tw = HudBatch::text_width(atlas, hint);
                            batch.text(atlas, hint, w - tw - 4.0, h - 12.0, rgba(190, 190, 190, 150), true);
                        }
                    }
                    None => batch.fill(atlas, 0.0, 0.0, w, h, rgba(0, 0, 0, 255)),
                }
                if finished {
                    self.begin_title();
                }
            }
            Phase::Title => {
                let t = self.since.elapsed().as_secs_f32();
                match self.background.as_mut() {
                    Some(player) => {
                        let frame = player.frame(t);
                        let clip = player.clip().clone();
                        draw_clip(batch, atlas, &clip, frame, w, h);
                    }
                    None => batch.fill(atlas, 0.0, 0.0, w, h, rgba(0, 0, 0, 255)),
                }
                draw_horror_effects(batch, atlas, w, h, t);
                if show_avatar {
                    self.draw_character(atlas, batch, cursor, w, h, player);
                }
            }
        }
    }

    /// The player's character at the right: the launcher's portrait when it
    /// renders one ([`crate::nexora::platform`]), else the head from the skin.
    fn draw_character(
        &self,
        atlas: &HudAtlas,
        batch: &mut HudBatch,
        cursor: (f32, f32),
        w: f32,
        h: f32,
        player: &str,
    ) {
        let rect = avatar_rect(w, h);
        self.avatar_rect.set(rect);
        let [x, y, aw, ah] = rect;
        let platform = crate::nexora::platform::platform();
        match platform.and_then(|p| p.avatar()) {
            Some(avatar) => {
                let scale = batch.scale;
                let mut ui = Ui::new(atlas, batch, cursor);
                // The portrait, as large as the rect allows in its own shape.
                // The title's rect is in GUI pixels, the `Ui` lays out in dp:
                // a dp is `scale / density` GUI pixels.
                let k = scale / ui.density.max(0.001);
                let (rw, rh) = (aw * k, ah * k);
                let (bw, bh) = (avatar.width.max(1) as f32, avatar.height.max(1) as f32);
                let s = (rw / bw).min(rh / bh);
                let (dw, dh) = (bw * s, bh * s);
                let (dx, dy) = (x * k + (rw - dw) / 2.0, y * k + (rh - dh) / 2.0);
                ui.scene_avatar(avatar.width, avatar.height, &avatar.rgba, avatar.revision, dx, dy, dw, dh);
                ui.finish();
            }
            None => draw_head(batch, atlas, x, y, aw, ah, player),
        }
    }

    /// A drag on the title: over the character, it turns.
    pub fn drag(&mut self, cursor: (f32, f32)) {
        let [x, y, w, h] = self.avatar_rect.get();
        let inside = cursor.0 >= x && cursor.0 < x + w && cursor.1 >= y && cursor.1 < y + h;
        let last = self.drag_last.get();
        self.drag_last.set(Some(cursor));
        if !inside {
            return;
        }
        if let Some((lx, ly)) = last
            && let Some(platform) = crate::nexora::platform::platform()
        {
            platform.avatar_orbit(cursor.0 - lx, cursor.1 - ly);
        }
    }

    pub fn release(&mut self) {
        self.drag_last.set(None);
    }
}

/// Atmospheric effects over the existing video, not a replacement backdrop.
fn draw_horror_effects(batch: &mut HudBatch, atlas: &HudAtlas, w: f32, h: f32, time: f32) {
    batch.fill(atlas, 0.0, 0.0, w, h, rgba(35, 0, 4, 48));
    // Low crimson bloom behind the player, while leaving the video visible.
    for layer in (1..=6).rev() {
        let spread = layer as f32;
        let bw = w * (0.10 + spread * 0.025);
        let bh = h * (0.35 + spread * 0.025);
        batch.fill(atlas, w * 0.82 - bw / 2.0, h * 0.58 - bh / 2.0,
            bw, bh, rgba(130, 0, 10, (9 - layer) as u8));
    }
    // A layered vignette keeps the centre and existing NEXORA logo readable.
    for i in 0..8 {
        let d = i as f32;
        let alpha = (28.0 - d * 2.6) as u8;
        let band = (w.min(h) * 0.018).max(2.0);
        batch.fill(atlas, d * band, 0.0, band, h, rgba(3, 0, 2, alpha));
        batch.fill(atlas, w - (d + 1.0) * band, 0.0, band, h, rgba(3, 0, 2, alpha));
        batch.fill(atlas, 0.0, d * band, w, band, rgba(3, 0, 2, alpha / 2));
        batch.fill(atlas, 0.0, h - (d + 1.0) * band, w, band, rgba(3, 0, 2, alpha));
    }
    // Wisps and looping embers are deterministic, so they never pop at reset.
    for i in 0..16 {
        let seed = i as f32;
        let x = ((seed * 79.3 + (time * 0.18 + seed).sin() * 8.0) % w.max(1.0)).abs();
        let y = h - ((time * (5.0 + seed % 5.0) + seed * 47.0) % (h + 24.0));
        let flicker = (0.5 + 0.5 * (time * 4.0 + seed * 2.1).sin()).clamp(0.0, 1.0);
        batch.fill(atlas, x - 2.0, y - 2.0, 5.0, 5.0, rgba(190, 8, 8, (15.0 * flicker) as u8));
        batch.fill(atlas, x, y, 1.2, 1.2, rgba(255, 55, 29, (110.0 * flicker) as u8));
    }
    for i in 0..5 {
        let phase = time * 0.14 + i as f32 * 1.7;
        let x = w * (0.25 + i as f32 * 0.13) + phase.sin() * 12.0;
        let y = h * 0.65 + (phase * 0.7).cos() * 12.0;
        batch.fill_gradient(atlas, (x, y, w * 0.12, 30.0), rgba(100, 70, 70, 0), rgba(90, 52, 52, 10));
    }
}

/// The head from the player's skin, the 8 x 8 face with its hat layer, each
/// texel a flat quad: what shows when the launcher gives the title no portrait.
pub fn draw_head(batch: &mut HudBatch, atlas: &HudAtlas, x: f32, y: f32, aw: f32, ah: f32, player: &str) {
    let Some(head) = crate::skin_head::head(player) else {
        return;
    };
    // `HeadSkin` keeps 0xRRGGBB (the hat with its alpha on top); the batch
    // wants ABGR.
    let cell = (aw / 8.0).min(ah / 8.0);
    let (ox, oy) = (x + (aw - cell * 8.0) / 2.0, y + (ah - cell * 8.0) / 2.0);
    for (layer, with_alpha) in [(&head.front, false), (&head.hat, true)] {
        for (py, row) in layer.iter().enumerate() {
            let mut px = 0;
            while px < 8 {
                let color = row[px];
                if with_alpha && color >> 24 == 0 {
                    px += 1;
                    continue;
                }
                let start = px;
                px += 1;
                while px < 8 && row[px] == color {
                    px += 1;
                }
                let alpha = if with_alpha { (color >> 24) as u8 } else { 255 };
                batch.fill(
                    atlas,
                    ox + start as f32 * cell,
                    oy + py as f32 * cell,
                    (px - start) as f32 * cell,
                    cell,
                    rgba((color >> 16) as u8, (color >> 8) as u8, color as u8, alpha),
                );
            }
        }
    }
}

/// The character's place on the title: the right column between the logo and
/// the Customize button, in the portrait's 4:5 shape.
pub fn avatar_rect(w: f32, h: f32) -> [f32; 4] {
    let top = h * 0.22;
    let bottom = h - 12.0 - 20.0 - 8.0;
    let wanted = (w * 0.19).clamp(84.0, 168.0);
    let ah = (wanted * 1.25).min(bottom - top).max(40.0);
    let aw = ah / 1.25;
    [w - 16.0 - aw, top + ((bottom - top) - ah) / 2.0, aw, ah]
}

/// A single, consistently sized column at the far left. All entries retain
/// their existing action IDs, including keyboard navigation and narration.
pub(crate) fn main_buttons(w: f32, h: f32, allows_multiplayer: bool) -> Vec<Button> {
    let width = 160.0_f32.min((w * 0.4).max(80.0));
    let rows = [
        ("Survival".to_owned(), true, 1),
        (crate::lang::get_or("menu.multiplayer", "Multiplayer"), allows_multiplayer, 4),
        (crate::lang::get_or("menu.online", "Minecraft Realms"), false, 0),
        (crate::lang::get_or("gui.friends.open", "Friends"), true, 5),
        (crate::lang::get_or("options.language", "Language"), true, 6),
        (crate::lang::get_or("options.accessibility", "Accessibility"), true, 7),
        (if horizon_protocol::connection::active_vpn().is_some() { "VPN: ON" } else { "VPN" }.to_owned(), true, 8),
        ("Nexora Boost".to_owned(), true, BOOST_ID),
        ("Analysis".to_owned(), true, ANALYSIS_ID),
        (crate::lang::get_or("menu.options", "Options"), true, 3),
        (crate::lang::get_or("menu.quit", "Quit Game"), true, 2),
    ];
    let step = ((h - 20.0) / (rows.len() - 1) as f32).clamp(20.0, 22.0);
    let top = (h - (rows.len() - 1) as f32 * step - 20.0 - 2.0).max(0.0);
    rows.into_iter().enumerate().map(|(i, (label, enabled, id))| Button {
        x: 2.0, y: top + i as f32 * step, w: width,
        label, enabled, id, icon: None, trailing: None,
    }).collect()
}

/// Draws a clip's `frame` (RGBA, the clip's size; `None` keeps the last one on
/// the GPU) over the window, the whole clip visible and centred: the clips are
/// 16:9 like the screens they were made for, so the letterbox is a black edge.
pub fn draw_clip(batch: &mut HudBatch, atlas: &HudAtlas, clip: &Clip, frame: Option<Vec<u8>>, w: f32, h: f32) {
    batch.fill(atlas, 0.0, 0.0, w, h, rgba(0, 0, 0, 255));
    let (cw, ch) = (clip.width.max(1) as f32, clip.height.max(1) as f32);
    let scale = (w / cw).min(h / ch);
    let (dw, dh) = (cw * scale, ch * scale);
    let (x, y) = ((w - dw) / 2.0, (h - dh) / 2.0);
    if let Some(rgba) = frame {
        batch.patches.push(crate::font::Patch {
            x: u32::MAX,
            y: u32::MAX,
            width: clip.width,
            height: clip.height,
            rgba,
        });
    }
    let start = batch.vertices.len();
    batch.quad(
        [[x, y], [x + dw, y], [x + dw, y + dh], [x, y + dh]],
        [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        u32::MAX,
    );
    batch.blend_since(start, Blend::Video);
}

/// Carries the title's [`Request`]s out on the game's `Audio`: a clip's sound
/// is mono `f32` samples in the assets, read once and kept.
pub fn apply(requests: &[Request], audio: Option<&mut Audio>, voices: &mut Voices) {
    let Some(audio) = audio else {
        return;
    };
    for request in requests {
        match request {
            Request::Play { clip, looping, volume, offset } => {
                let slot = voices.slot(clip);
                if slot.is_some_and(|channel| audio.samples_playing(channel)) {
                    continue;
                }
                let Some((samples, rate)) = clip_audio(clip) else {
                    continue;
                };
                let mut samples = Arc::try_unwrap(samples).unwrap_or_else(|shared| (*shared).clone());
                if !samples.is_empty() {
                    let at = (*offset * rate as f32).max(0.0) as usize;
                    if *looping {
                        let start = at % samples.len();
                        samples.rotate_left(start);
                    } else {
                        samples.drain(..at.min(samples.len()));
                    }
                }
                *slot = audio.play_samples_looping(samples, rate, *volume, *looping);
            }
            Request::Stop(clip) => {
                if let Some(channel) = voices.slot(clip).take() {
                    audio.stop_samples(channel);
                }
            }
        }
    }
}

/// A clip's sound from the assets: the samples and their rate.
fn clip_audio(clip: &str) -> Option<(Arc<Vec<f32>>, u32)> {
    static SAMPLES: OnceLock<Mutex<std::collections::HashMap<String, (Arc<Vec<f32>>, u32)>>> =
        OnceLock::new();
    let cache = SAMPLES.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
    let mut cache = cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(cached) = cache.get(clip) {
        return Some((cached.0.clone(), cached.1));
    }
    let manifest = crate::nexora::clips()?;
    let spec = match clip {
        "intro" => &manifest.intro,
        "background" => &manifest.background,
        _ => return None,
    };
    let path = crate::nexora::assets_dir()?.join(spec.audio.as_ref()?);
    let rate = spec.audio_rate;
    if rate == 0 {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    let samples: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .filter(|sample| sample.is_finite())
        .collect();
    if samples.is_empty() {
        log::warn!("Nexora: {} has no sound", path.display());
        return None;
    }
    let samples = Arc::new(samples);
    cache.insert(clip.to_owned(), (samples.clone(), rate));
    Some((samples, rate))
}

#[cfg(test)]
mod horror_layout_tests {
    use super::*;

    #[test]
    fn title_actions_are_a_single_equal_width_column() {
        for (w, h) in [(960.0, 523.0), (480.0, 320.0), (427.0, 240.0)] {
            let buttons = main_buttons(w, h, true);
            assert_eq!(buttons.len(), 11);
            assert!(buttons.iter().all(|b| b.x == 2.0 && b.w == buttons[0].w));
            for pair in buttons.windows(2) {
                assert!(pair[0].y + 20.0 <= pair[1].y);
            }
            assert!(buttons.last().unwrap().y + 20.0 <= h);
            assert!(buttons.iter().any(|b| b.id == BOOST_ID));
            assert!(buttons.iter().any(|b| b.id == ANALYSIS_ID));
        }
    }
}
