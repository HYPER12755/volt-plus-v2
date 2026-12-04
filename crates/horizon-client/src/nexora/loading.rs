//! Nexora's loading screen, over the one Horizon draws while the resources
//! load: the picture from the assets (`loading.png`, the "SOMETHING DEMONIC IS
//! LOADING" artwork without its bar) and a bar that fills with the loading's
//! progress to 100 %, where the picture's own bar sat. The title screen holds
//! the last frame at 100 % for a moment before the logo reveal
//! ([`crate::nexora::title`]).
use crate::hud::{Blend, HudAtlas, HudBatch, rgba};
use crate::ui_theme::Ui;
use std::cell::Cell;
use std::sync::{Arc, Mutex, OnceLock};

/// The switch's size in GUI pixels, and its distance from the top-right corner.
const PILL: [f32; 2] = [96.0, 24.0];
const PILL_MARGIN: f32 = 10.0;
/// A finger may land a few pixels beside the pill and still count.
const PILL_SLACK: f32 = 4.0;

pub struct Screen {
    /// The picture, decoded once.
    image: Option<(u32, u32, Arc<Vec<u8>>)>,
    /// The bar and the percentage on the picture, as fractions of it.
    bar: [f32; 4],
    label: [f32; 4],
    /// The picture is on the GPU: uploaded once per renderer.
    uploaded: Cell<bool>,
    /// The fraction shown so far: the bar never goes back.
    shown: Cell<f32>,
}

fn screen() -> &'static Mutex<Option<Screen>> {
    static SCREEN: OnceLock<Mutex<Option<Screen>>> = OnceLock::new();
    SCREEN.get_or_init(|| {
        let spec = crate::nexora::clips().map(|m| (m.loading.bar, m.loading.label));
        Mutex::new(spec.map(|(bar, label)| Screen {
            image: None,
            bar,
            label,
            uploaded: Cell::new(false),
            shown: Cell::new(0.0),
        }))
    })
}

fn with<R>(f: impl FnOnce(&mut Screen) -> R) -> Option<R> {
    let mut guard = screen().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.as_mut().map(f)
}

/// The fraction shown last, for the title's last look at 100 %.
pub fn last_fraction() -> f32 {
    with(|s| s.shown.get()).unwrap_or(1.0)
}

/// The renderer was rebuilt (`Loading::set_ui`): the picture, and the clips'
/// last frames, go up again.
pub fn reset_upload() {
    let _ = with(|s| s.uploaded.set(false));
    crate::nexora::frames::reset_upload();
}

/// Draws the screen over the whole window with the bar at `fraction`.
pub fn draw(batch: &mut HudBatch, atlas: &HudAtlas, fraction: f32) {
    draw_screen(batch, atlas, fraction, true);
}

/// The same screen while a world is opening, in place of the level loading
/// screens: the bar follows `fraction` from the start, and the switch is not
/// there (the run's Nexora was chosen on the loading screen already).
pub fn draw_join(batch: &mut HudBatch, atlas: &HudAtlas, fraction: f32) {
    draw_screen(batch, atlas, fraction, false);
}

/// `remember` keeps the bar from going back, as the first loading screen's
/// does; the switch is drawn with it.
fn draw_screen(batch: &mut HudBatch, atlas: &HudAtlas, fraction: f32, remember: bool) {
    let (w, h) = (batch.width, batch.height);
    batch.fill(atlas, 0.0, 0.0, w, h, rgba(0, 0, 0, 255));
    let Some(picture) = with(|s| {
        if s.image.is_none() {
            s.image = crate::nexora::clips()
                .map(|m| m.loading_image())
                .and_then(|path| crate::hud::decode(&path).ok())
                .filter(|(pw, ph, _)| *pw > 0 && *ph > 0)
                .map(|(pw, ph, pixels)| (pw, ph, Arc::new(pixels)));
            if s.image.is_none() {
                log::warn!("Nexora: the loading picture is missing");
            }
        }
        s.image.clone()
    }).flatten() else {
        return;
    };
    let (pw, ph, pixels) = picture;
    // Stretch to the full viewport so neither the artwork nor the progress bar
    // is cropped or letterboxed on ultrawide Android devices.
    let (x, y, dw, dh) = (0.0, 0.0, w, h);
    let upload = with(|s| {
        if s.uploaded.get() {
            None
        } else {
            s.uploaded.set(true);
            Some((*pixels).clone())
        }
    })
    .flatten();
    if let Some(rgba) = upload {
        batch.patches.push(crate::font::Patch {
            x: u32::MAX,
            y: u32::MAX,
            width: pw,
            height: ph,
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
    // The bar, where the picture's was.
    let Some((bar, label, shown)) = with(|s| {
        let fraction = fraction.clamp(0.0, 1.0);
        let shown = if remember {
            let shown = fraction.max(s.shown.get());
            s.shown.set(shown);
            shown
        } else {
            fraction
        };
        (s.bar, s.label, shown)
    }) else {
        return;
    };
    let [bx, by, bw, bh] = [
        x + dw * bar[0],
        y + dh * bar[1],
        dw * (bar[2] - bar[0]),
        dh * (bar[3] - bar[1]),
    ];
    batch.fill(atlas, bx - 1.0, by - 1.0, bw + 2.0, bh + 2.0, rgba(150, 16, 28, 230));
    batch.fill(atlas, bx, by, bw, bh, rgba(24, 0, 6, 235));
    let filled = bw * shown;
    if filled > 0.0 {
        batch.fill_gradient(
            atlas,
            (bx, by, filled, bh),
            rgba(255, 130, 130, 255),
            rgba(186, 0, 22, 255),
        );
        batch.fill(atlas, bx, by, filled, 1.0, rgba(255, 215, 215, 255));
        batch.fill(atlas, bx + filled - 2.0, by, 2.0, bh, rgba(255, 230, 230, 255));
    }
    // The percentage at the bar's right, as on the picture.
    let text = format!("{}%", (shown * 100.0).round() as u32);
    let [lx, ly, lw, lh] = [
        x + dw * label[0],
        y + dh * label[1],
        dw * (label[2] - label[0]),
        dh * (label[3] - label[1]),
    ];
    let tw = HudBatch::text_width(atlas, &text);
    batch.text(atlas, &text, lx + (lw - tw) / 2.0, ly + (lh - 9.0) / 2.0, rgba(255, 70, 70, 255), true);
    if remember {
        draw_pill(batch, atlas);
    }
}

/// The "Nexora: ON" switch on the loading picture, top right: tapping it
/// turns Nexora off for this run and the game carries on with Horizon's
/// loading screen. Drawn over the picture, the bar and the percentage.
fn draw_pill(batch: &mut HudBatch, atlas: &HudAtlas) {
    let [x, y, w, h] = pill_rect(batch.width, batch.height);
    {
        // `Ui` lays out in dp: a dp is `scale / density` GUI pixels.
        let scale = batch.scale;
        let mut ui = Ui::new(atlas, batch, (0.0, 0.0));
        let k = scale / ui.density.max(0.001);
        let radius = h * k * 0.5;
        ui.rounded(x * k, y * k, w * k, h * k, radius, rgba(20, 0, 4, 215));
        ui.border(x * k, y * k, w * k, h * k, radius, rgba(255, 40, 60, 235));
        ui.finish();
    }
    let label = "Nexora: ON";
    let tw = HudBatch::text_width(atlas, label);
    batch.text(
        atlas,
        label,
        x + (w - tw) / 2.0,
        y + (h - 9.0) / 2.0,
        rgba(255, 228, 228, 255),
        true,
    );
}

/// Where the switch sits, `[x, y, w, h]` in GUI pixels of a `w x h` screen.
pub fn pill_rect(w: f32, h: f32) -> [f32; 4] {
    let pw = PILL[0].min((w - PILL_MARGIN * 2.0).max(1.0));
    let ph = PILL[1].min(h.max(1.0));
    [(w - PILL_MARGIN - pw).max(0.0), PILL_MARGIN.min((h - ph).max(0.0)), pw, ph]
}

/// Whether a tap at GUI pixel `(x, y)` is on the switch ([`draw_pill`]).
pub fn pill_hit(w: f32, h: f32, x: f32, y: f32) -> bool {
    let [px, py, pw, ph] = pill_rect(w, h);
    x >= px - PILL_SLACK && x <= px + pw + PILL_SLACK && y >= py - PILL_SLACK && y <= py + ph + PILL_SLACK
}

/// Whether the assets have a loading screen: the manifest names one and its
/// picture is there. Without it Horizon's loading screen shows.
pub fn available() -> bool {
    crate::nexora::clips()
        .is_some_and(|m| std::path::Path::new(&m.loading_image()).is_file())
}
