//! Loads thumbnails in the background for the tiles on screen.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::SystemTime;

use adw::prelude::*;
use adw::{gdk, gio, glib};

use crate::library::{self, Thumbnail};

/// Twice the height of a tile, so that it stays sharp on a scaled display.
const TILE_SIZE: u32 = 384;
/// Decoding large images takes much memory, so only a few at once.
const WORKERS: usize = 4;
/// Enough for several screens of tiles, without holding a whole library.
const CACHED: usize = 200;

/// The modification time makes an edited file a new entry.
pub(super) type Key = (PathBuf, Option<SystemTime>);

/// `None` when the image cannot be read.
type Loaded = Option<gdk::Texture>;
type Receiver = Box<dyn FnOnce(Loaded)>;

#[derive(Clone, Default)]
pub(super) struct Thumbnails(Rc<RefCell<Inner>>);

#[derive(Default)]
struct Inner {
    cache: HashMap<Key, Loaded>,
    /// The cached keys, oldest first.
    cached: VecDeque<Key>,
    queue: VecDeque<Key>,
    /// Who waits for each queued or loading image.
    waiting: HashMap<Key, Receiver>,
    running: usize,
}

impl Thumbnails {
    /// Give `receiver` the thumbnail, now or once it is loaded. A later request
    /// for the same file replaces the receiver.
    pub(super) fn request(&self, key: Key, receiver: impl FnOnce(Loaded) + 'static) {
        let cached = self.0.borrow().cache.get(&key).cloned();
        if let Some(texture) = cached {
            receiver(texture);
            return;
        }
        {
            let mut inner = self.0.borrow_mut();
            if inner
                .waiting
                .insert(key.clone(), Box::new(receiver))
                .is_none()
            {
                inner.queue.push_back(key);
            }
        }
        self.work();
    }

    /// The tile is gone, so do not decode what nobody will see.
    pub(super) fn forget(&self, key: &Key) {
        self.0.borrow_mut().waiting.remove(key);
    }

    fn work(&self) {
        loop {
            let key = {
                let mut inner = self.0.borrow_mut();
                if inner.running >= WORKERS {
                    return;
                }
                // Newest first: after scrolling, these are the visible tiles.
                let Some(key) = inner.queue.pop_back() else {
                    return;
                };
                if !inner.waiting.contains_key(&key) {
                    continue;
                }
                inner.running += 1;
                key
            };
            let thumbnails = self.clone();
            glib::spawn_future_local(async move {
                let texture = load(key.0.clone(), TILE_SIZE).await;
                let receiver = {
                    let mut inner = thumbnails.0.borrow_mut();
                    inner.running -= 1;
                    inner.cache.insert(key.clone(), texture.clone());
                    inner.cached.push_back(key.clone());
                    if inner.cached.len() > CACHED
                        && let Some(oldest) = inner.cached.pop_front()
                    {
                        inner.cache.remove(&oldest);
                    }
                    inner.waiting.remove(&key)
                };
                if let Some(receiver) = receiver {
                    receiver(texture);
                }
                thumbnails.work();
            });
        }
    }
}

/// Decode one thumbnail on a worker thread.
pub(super) async fn load(path: PathBuf, size: u32) -> Loaded {
    // A failure is shown as an icon in place of the image, so its text is not
    // needed here.
    let thumbnail = gio::spawn_blocking(move || library::thumbnail(&path, size).ok())
        .await
        .ok()
        .flatten()?;
    Some(texture(thumbnail))
}

fn texture(thumbnail: Thumbnail) -> gdk::Texture {
    let stride = thumbnail.width as usize * 4;
    gdk::MemoryTexture::new(
        // Bounded by the thumbnail size, so these cannot overflow.
        thumbnail.width as i32,
        thumbnail.height as i32,
        gdk::MemoryFormat::R8g8b8a8,
        &glib::Bytes::from_owned(thumbnail.pixels),
        stride,
    )
    .upcast()
}
