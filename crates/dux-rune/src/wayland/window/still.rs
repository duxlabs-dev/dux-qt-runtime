//! What a window shows while nothing in it moves: one buffer of ours, in place of the three or four images a driver
//! keeps for each surface. At 4K that is 33 MB of the GPU's memory and not 130.

use std::time::{Duration, Instant};

use dux_scene::{Frame, Window};
use rune_wayland::protocol::{wl_buffer::WlBuffer, wl_shm::Format};

use super::super::RunePlatform;
use super::super::client::Shows;
use super::super::link::Link;
use super::{Canvas, Live, WlWindow};
use crate::render::Region;

/// How long after a frame a window counts as still, at first.
pub(super) const CALM: Duration = Duration::from_secs(1);
/// And at most: one that moves again and again soon after isn't worth it.
const RESTLESS: Duration = Duration::from_secs(64);
/// A rest that was worth it.
const WORTH: Duration = Duration::from_secs(10);
/// Windows with fewer pixels keep their images, but for a process that is to stay small.
const LARGE: u64 = 1 << 19;

fn is_large((width, height): (u32, u32)) -> bool {
    u64::from(width) * u64::from(height) >= LARGE || crate::small::is_small()
}

#[derive(Default)]
pub(super) enum Still {
    #[default]
    No,
    /// The compositor looks at a buffer with the last frame, or with one that isn't the last any more.
    Asked { stale: bool, picture: Option<Box<Frame>> },
    /// The first picture of a window, to go with the next commit.
    First(WlBuffer),
    /// It shows it, since then, or for no telling how long if a lost GPU ends that.
    Shown(WlBuffer, Option<Instant>, Option<Box<Frame>>),
}

impl Still {
    /// To call when another frame is drawn.
    pub fn spoil(&mut self) {
        if let Self::Asked { stale, .. } = self {
            *stale = true;
        }
    }

    /// To call when the next frame is only drawn because the GPU was lost, not because something moves.
    pub fn excuse(&mut self) {
        if let Self::Shown(_, since, _) = self {
            *since = None;
        }
    }

    pub fn take_first(&mut self) -> Option<WlBuffer> {
        let Self::First(buffer) = self else { return None };
        let buffer = buffer.clone();
        *self = Self::Shown(buffer.clone(), None, None);
        Some(buffer)
    }

    pub fn is_first_shown(&self) -> bool {
        matches!(self, Self::Shown(_, None, _))
    }

    pub fn drop_first(&mut self) -> bool {
        let is_first = matches!(self, Self::First(_));
        if is_first {
            self.end();
        }
        is_first
    }

    pub fn end(&mut self) -> Option<Instant> {
        match std::mem::take(self) {
            Self::Shown(buffer, since, _) => {
                buffer.destroy();
                since
            }
            Self::First(buffer) => {
                buffer.destroy();
                None
            }
            other => {
                *self = other;
                None
            }
        }
    }
}

impl WlWindow {
    /// Whether the first picture can do without a driver's images: memory for those can take longer than anyone waits.
    pub(super) fn can_open_on_one_buffer(&self) -> bool {
        let Some(platform) = self.platform.upgrade() else { return false };
        let free = self.with(|live, _| matches!((&live.canvas, &live.still), (Canvas::None, Still::No)));
        if free != Some(true) || !platform.can_share_pictures(!self.transparent) {
            return false;
        }
        let max = platform.draw.with(|painter| painter.gpu.max_texture());
        max.is_ok_and(|max| is_large(self.buffer_size(self.logical_size(), max)))
    }

    /// Draws `frame` into the buffer that [`WlWindow::deliver`] shows. Gives what of other processes can be seen in it, or
    /// `None` if there is no buffer.
    pub(super) fn open_on_one_buffer(
        &self,
        platform: &RunePlatform,
        link: &Link,
        live: &mut Live,
        frame: &Frame,
        size: (u32, u32),
    ) -> Option<Shows> {
        let mut problems = Err("the GPU is gone".to_owned());
        let mut shows = Shows::new();
        let kept = &mut live.kept;
        let made = platform.share_picture_now(link, size, !self.transparent, live.of, |texture, done| {
            let view = texture.create_view(&Default::default());
            problems = platform.draw.with(|painter| {
                painter.prepare(frame, self.scale(), size);
                painter.compare(kept, size, frame.clear);
                self.external.borrow_mut().clone_from(painter.external_used());
                shows = platform.clients.drawn(platform, painter);
                let problems = painter.draw(Some((&view, &Region::whole(size))), done);
                kept.show();
                if painter.restless() {
                    self.repaint.set(true);
                }
                problems
            });
        });
        let fault = match (made, problems) {
            (Some(Ok(buffer)), Ok(problems)) if !platform.draw.notice_loss() => {
                problems.iter().for_each(|p| platform.complain(p));
                live.still = Still::First(buffer);
                live.pixels = size;
                live.made = platform.draw.times_lost();
                return Some(shows);
            }
            (Some(Ok(buffer)), problems) => {
                buffer.destroy();
                problems.err()
            }
            (made, _) => made.and_then(Result::err),
        };
        if let Some(e) = fault {
            platform.complain(&format!("a window opens on several images: {e}"));
        }
        live.kept = Default::default();
        None
    }

    /// Whether the compositor has all that it is to show until something changes.
    pub fn needs_no_gpu(&self) -> bool {
        let live = self.live.borrow();
        live.as_ref().is_none_or(|live| {
            let shown = live.on_pixel || matches!(live.still, Still::Shown(..));
            shown && matches!(live.canvas, Canvas::None) && live.drawn.is_none() && !self.is_due(live)
        })
    }

    /// What it shows stays as it is without the GPU that drew it.
    pub fn outlives_the_gpu(&self, times_lost: u64) {
        if let Some(live) = self.live.borrow_mut().as_mut() {
            // The next GPU counts its textures from the start again.
            (live.made, live.kept) = (times_lost, Default::default());
        }
    }

    pub(super) fn keep_still(&self, frame: &Frame) -> bool {
        let mut live = self.live.borrow_mut();
        let Some(live) = live.as_mut() else { return false };
        let Still::Shown(_, Some(_), Some(shown)) = &live.still else { return false };
        if !matches!(live.canvas, Canvas::None)
            || self.framed.get()
            || !self.external.borrow().is_empty()
            || shown.size != frame.size
            || shown.clear != frame.clear
            || !shown.list.same_contents(&frame.list)
        {
            return false;
        }
        self.unchanged(live, self.logical_size(), self.density.get());
        true
    }

    /// Notes that a new frame was sent off.
    pub(super) fn stirred(&self, live: &mut Live, link: &Link) {
        let now = Instant::now();
        if let Some(since) = live.still.end() {
            let longer = self.calm.get().map(|c| if now - since < WORTH { (c * 4).min(RESTLESS) } else { CALM });
            self.calm.set(longer);
        }
        if live.clear {
            self.rests.set(Some(now + CALM));
        } else if is_large(live.pixels)
            && let (Some(calm), Some(p)) = (self.calm.get(), self.platform.upgrade())
        {
            p.ask_layouts(link);
            self.rests.set(Some(now + calm));
        }
    }

    /// Begins to swap the images for one buffer if the window has been still for long enough, and says when to ask
    /// again otherwise.
    pub fn rest(&self, now: Instant) -> Option<Instant> {
        let at = self.rests.get()?;
        if now < at {
            return Some(at);
        }
        self.rests.set(None);
        let platform = self.platform.upgrade()?;
        let (link, last) = (platform.link()?, self.last.borrow());
        let edged = last.as_ref().and_then(|f| self.with_edges(&platform, f));
        let frame = edged.as_ref().or(last.as_ref())?;
        let mut live = self.live.borrow_mut();
        let live = live.as_mut()?;
        if live.drawn.is_some() || !matches!(live.canvas, Canvas::Ready(_)) || !matches!(live.still, Still::No) {
            return None;
        }
        if live.clear
            && let Some(pixel) = Live::pixel(&link, Format::Argb8888)
        {
            live.canvas = Canvas::None;
            live.kept = Default::default();
            live.show_pixel(pixel);
            return None;
        }
        let (size, scale) = (live.pixels, self.scale());
        let mut drawn = Ok(());
        let mut picture = None;
        let asked = platform.share_picture(&link, size, !self.transparent, live.of, |texture, done| {
            let view = texture.create_view(&Default::default());
            drawn = platform.draw.with(|painter| {
                painter.prepare(frame, scale, size);
                let problems = painter.draw(Some((&view, &Region::whole(size))), done);
                if edged.is_none() && !painter.restless() && problems.is_empty() && painter.external_used().is_empty() {
                    picture = Some(Box::new(frame.clone()));
                }
            });
        });
        match asked.map(|a| a.and(drawn)) {
            Some(Ok(())) => {
                live.still = Still::Asked { stale: false, picture };
                // The caches went before, and are back for this frame.
                if self.calm.get() > Some(CALM) {
                    platform.rest_drawing();
                }
            }
            Some(Err(e)) => {
                platform.complain(&format!("a window at rest keeps all its images: {e}"));
                self.calm.set(None);
            }
            None => self.calm.set(None),
        }
        None
    }

    /// The compositor's answer: a buffer with the last frame, unless it can't read that.
    pub fn pictured(&self, buffer: Option<WlBuffer>) {
        // With the GPU lost since, nothing was drawn into it. The window is drawn anew then.
        let platform = self.platform.upgrade();
        let lost = platform.is_none_or(|p| p.draw.notice_loss());
        let live = &mut *self.live.borrow_mut();
        let asked = live.as_mut().map(|l| (std::mem::take(&mut l.still), l));
        match (asked, buffer) {
            (Some((Still::Asked { stale: false, picture }, live)), Some(buffer)) if !lost => {
                // First, as a driver may insist on more than a buffer in each commit for as long as it has the surface.
                live.drawn = None;
                live.canvas = Canvas::None;
                live.surface.attach(Some(&buffer), 0, 0);
                live.surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
                live.commit();
                live.still = Still::Shown(buffer, Some(Instant::now()), picture);
            }
            (_, Some(buffer)) => buffer.destroy(),
            (_, None) => self.calm.set(None),
        }
    }
}
