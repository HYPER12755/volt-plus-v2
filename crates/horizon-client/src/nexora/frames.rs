//! Nexora's clips: frame sequences the asset tool bakes from the videos
//! (`tools/nexora_assets.py`), JPEG frames at a steady rate. A worker decodes
//! them a few ahead of the frame being shown; the title draws one a frame
//! through the HUD's video texture ([`crate::nexora::title`]).
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SyncSender};

#[derive(Clone, Debug)]
pub struct Clip {
    /// The folder of `NNNNN.jpg` frames.
    pub dir: PathBuf,
    pub fps: f32,
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    /// Starts over at the end.
    pub loop_: bool,
    /// The clip's sound: mono `f32` samples at `audio_rate` hertz.
    pub audio: Option<PathBuf>,
    pub audio_rate: u32,
}

impl Clip {
    /// The clip's length in seconds.
    pub fn duration(&self) -> f32 {
        self.frames as f32 / self.fps.max(1.0)
    }

    /// The frame shown at `t` seconds: the last one past the end, the first
    /// again from there when the clip loops.
    pub fn index_at(&self, t: f32) -> u32 {
        let frames = u64::from(self.frames.max(1));
        let at = (t.max(0.0) * self.fps) as u64;
        if self.loop_ {
            (at % frames) as u32
        } else {
            at.min(frames - 1) as u32
        }
    }

    /// A clip that does not loop, past its last frame.
    pub fn finished(&self, t: f32) -> bool {
        !self.loop_ && t >= self.duration()
    }
}

/// Frames decoded ahead of the one being shown: the worker waits past this many.
const AHEAD: usize = 4;

pub struct Player {
    clip: Clip,
    receiver: Receiver<(u32, Vec<u8>)>,
    /// Decoded frames not shown yet, by index.
    ready: HashMap<u32, Arc<Vec<u8>>>,
    /// The frame on the GPU, to put up again when the renderer was rebuilt.
    last: Option<Vec<u8>>,
    /// The upload generation `last` went up in ([`generation`]).
    uploaded_in: u64,
}

/// Counts the renderer rebuilds (`Loading::set_ui`): a clip's last frame goes
/// up again when it changes, as the new renderer has no video texture yet.
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The renderer was rebuilt: the next frame of every clip is uploaded, even
/// the one on the GPU.
pub fn reset_upload() {
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

fn generation() -> u64 {
    GENERATION.load(std::sync::atomic::Ordering::Relaxed)
}

impl Player {
    /// Starts the clip's decoder.
    pub fn start(clip: Clip) -> Self {
        let (sender, receiver) = mpsc::sync_channel(AHEAD);
        spawn(&clip, sender);
        Self {
            clip,
            receiver,
            ready: HashMap::new(),
            last: None,
            uploaded_in: 0,
        }
    }

    pub fn clip(&self) -> &Clip {
        &self.clip
    }

    /// The frame to show at `t` seconds: `Some` when it is one not shown
    /// yet, to upload; `None` keeps the last one on the GPU.
    pub fn frame(&mut self, t: f32) -> Option<Vec<u8>> {
        let expected = (self.clip.width as usize * self.clip.height as usize * 4).max(4);
        while let Ok((index, rgba)) = self.receiver.try_recv() {
            if index < self.clip.frames && rgba.len() == expected {
                self.ready.insert(index, Arc::new(rgba));
            }
        }
        let index = self.clip.index_at(t);
        // Only the frames ahead of the one shown stay: a looping worker would
        // fill the map behind it otherwise.
        let frames = self.clip.frames.max(1);
        self.ready.retain(|&i, _| {
            let ahead = if i >= index {
                i - index
            } else {
                frames - index + i
            };
            ahead as usize <= AHEAD + 1
        });
        let fresh = self.ready.remove(&index).and_then(|frame| Arc::try_unwrap(frame).ok());
        match fresh {
            Some(frame) => {
                self.last = Some(frame.clone());
                self.uploaded_in = generation();
                Some(frame)
            }
            None if self.uploaded_in != generation() => {
                self.uploaded_in = generation();
                self.last.clone()
            }
            None => None,
        }
    }
}

// `Player` dropping closes the channel: the worker's next send fails and it ends.
fn spawn(clip: &Clip, sender: SyncSender<(u32, Vec<u8>)>) {
    let clip = clip.clone();
    let spawned = std::thread::Builder::new()
        .name("Nexora frames".into())
        .spawn(move || {
            let mut index = 0u32;
            loop {
                let path = clip.dir.join(format!("{:05}.jpg", index + 1));
                let decoded = std::fs::read(&path)
                    .ok()
                    .and_then(|bytes| {
                        image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
                            .ok()
                    })
                    .map(|image| image.to_rgba8().into_raw());
                match decoded {
                    Some(rgba) => {
                        if sender.send((index, rgba)).is_err() {
                            return;
                        }
                    }
                    None => {
                        log::warn!("Nexora: frame {} is missing or unreadable", path.display());
                        // Still advance, so a bad frame skips rather than stalls.
                        if sender.send((index, Vec::new())).is_err() {
                            return;
                        }
                    }
                }
                index += 1;
                if index >= clip.frames {
                    if clip.loop_ {
                        index = 0;
                    } else {
                        return;
                    }
                }
            }
        });
    if let Err(error) = spawned {
        log::warn!("Nexora: cannot start the frame decoder: {error}");
    }
}
