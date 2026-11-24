//! Release gallery images (What's new, D43): the bundled copy (`releases/media/` in the
//! data folder, Git LFS) first, else the release host's, read and decoded off the window
//! thread into a thumbnail and the full image. Binding them into the UI is the release
//! screen's (`screens/releases.rs`).

use super::http::Http;
use canopy_release::{BASE_URL, ReleaseImage, Version};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;

/// Thumbnails are this wide at most (the full image shows enlarged).
const THUMB_WIDTH: u32 = 1000;

/// An image's pixels as (width, height, RGBA).
pub type Pixels = (u32, u32, Vec<u8>);

/// A gallery image read: its thumbnail and full pixels, `None` when it is missing.
pub struct Image {
    pub file: String,
    pub pixels: Option<[Pixels; 2]>,
}

struct Decoded {
    image: Image,
    /// Where to try next when the bundled copy is missing (the release host).
    fallback: Option<String>,
}

pub struct Gallery {
    media: PathBuf,
    tx: mpsc::Sender<Decoded>,
    rx: mpsc::Receiver<Decoded>,
    /// The updater's network thread; none when it did not start.
    http: Option<Arc<Http>>,
    /// Never reach the release host (captures).
    pub offline: bool,
}

fn decode(bytes: &[u8]) -> Option<[Pixels; 2]> {
    let full = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = full.dimensions();
    let thumb = if w > THUMB_WIDTH {
        let th = (h as f32 * THUMB_WIDTH as f32 / w as f32).round().max(1.0) as u32;
        image::imageops::resize(
            &full,
            THUMB_WIDTH,
            th,
            image::imageops::FilterType::Triangle,
        )
    } else {
        full.clone()
    };
    let (tw, th) = thumb.dimensions();
    Some([(tw, th, thumb.into_raw()), (w, h, full.into_raw())])
}

impl Gallery {
    /// Images of the data folder `data`, fetched through `http` when not bundled.
    pub fn new(data: &Path, http: Option<Arc<Http>>) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            media: data.join("releases/media"),
            tx,
            rx,
            http,
            offline: false,
        }
    }

    /// Starts reading `image` of `version`; false when its file name is not a gallery
    /// file's (it is never read).
    pub fn request(&self, version: Version, image: &ReleaseImage) -> bool {
        if !ReleaseImage::valid_file(&image.file) {
            return false;
        }
        let path = self.media.join(&image.file);
        let file = image.file.clone();
        let fallback =
            (!self.offline).then(|| format!("{BASE_URL}/releases/{version}/media/{}", image.file));
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name("canopy-gallery".into())
            .spawn(move || {
                let pixels = std::fs::read(&path).ok().and_then(|b| decode(&b));
                let fallback = if pixels.is_some() { None } else { fallback };
                let _ = tx.send(Decoded {
                    image: Image { file, pixels },
                    fallback,
                });
            })
            .is_ok()
    }

    /// The images read since the last call; a missing bundled copy is fetched from the
    /// release host first and comes later.
    pub fn poll(&mut self) -> Vec<Image> {
        let mut out = Vec::new();
        while let Ok(Decoded { image, fallback }) = self.rx.try_recv() {
            match fallback {
                Some(url) if image.pixels.is_none() => {
                    if !self.fetch(&image.file, &url) {
                        out.push(image);
                    }
                }
                _ => out.push(image),
            }
        }
        out
    }

    /// Fetches `file` from `url`; false when there is no network thread.
    fn fetch(&self, file: &str, url: &str) -> bool {
        let Some(http) = &self.http else {
            return false;
        };
        let (tx, file) = (self.tx.clone(), file.to_string());
        http.get(url, Duration::from_secs(20), move |body| {
            // Decoding takes a moment: off the network thread.
            let _ = std::thread::Builder::new()
                .name("canopy-gallery".into())
                .spawn(move || {
                    let pixels = body.ok().and_then(|b| decode(&b));
                    let _ = tx.send(Decoded {
                        image: Image { file, pixels },
                        fallback: None,
                    });
                });
        });
        true
    }
}
