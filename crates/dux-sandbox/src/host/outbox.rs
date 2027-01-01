//! What a worker did and the user interface has yet to take.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::host::{Event, Taken};
use crate::window::{Area, Content, Frame, Key, Memory, WindowEvent};

/// With more than this nothing is read from the worker until half of it was taken.
const MAX_EVENTS: usize = 1024;
const MAX_BYTES: usize = 16 << 20;
/// What is taken at once.
const TURN_EVENTS: usize = 64;
const TURN_BYTES: usize = 1 << 20;
/// Areas of damage that are worth telling apart.
const MAX_DAMAGE: usize = 64;

#[derive(Default)]
pub struct Outbox {
    /// By a number that goes up with each, with about what it takes in memory.
    events: BTreeMap<u64, (Event, usize)>,
    bytes: usize,
    last: u64,
    /// The newest contents of each surface, which newer ones replace if they weren't taken.
    newest: HashMap<Key, u64>,
    /// The surface of each window.
    surfaces: HashMap<Key, Key>,
    /// There was a wake since something was last taken.
    woken: bool,
    /// Nothing is read from the worker.
    held: bool,
    /// Nobody takes anything any more, or the worker has ended.
    closed: bool,
}

impl Outbox {
    /// Whether to wake the user interface, and what to drop once this isn't locked: that can call back.
    pub fn push(&mut self, mut event: Event, bytes: usize) -> (bool, Option<Event>) {
        if self.closed {
            return (false, Some(event));
        }
        let mut replaced = None;
        self.last += 1;
        match &mut event {
            Event::Window(
                WindowEvent::Toplevel { window, surface, .. }
                | WindowEvent::Layer { window, surface, .. }
                | WindowEvent::Popup { window, surface, .. },
            ) => drop(self.surfaces.insert(*window, *surface)),
            // What was committed before one of these has to stay before it.
            Event::Window(WindowEvent::Mapped { window, .. }) => {
                if let Some(surface) = self.surfaces.get(window) {
                    self.newest.remove(surface);
                }
            }
            Event::Window(WindowEvent::Gone { window }) => {
                if let Some(surface) = self.surfaces.remove(window) {
                    self.newest.remove(&surface);
                }
            }
            Event::Window(WindowEvent::SurfaceGone { surface }) => drop(self.newest.remove(surface)),
            Event::Window(WindowEvent::Content { surface, content }) => {
                let before = self.newest.insert(*surface, self.last).and_then(|number| self.events.remove(&number));
                if let Some((before, bytes)) = before {
                    self.bytes -= bytes;
                    if let Event::Window(WindowEvent::Content { content: before, .. }) = &before {
                        add_up(before, content);
                    }
                    replaced = Some(before);
                }
            }
            Event::Ended { .. } => self.closed = true,
            _ => {}
        }
        // Each takes some memory, however little is in it.
        let bytes = bytes + size_of::<(Event, usize)>();
        self.bytes += bytes;
        self.events.insert(self.last, (event, bytes));
        (!std::mem::replace(&mut self.woken, true), replaced)
    }

    /// Whether the worker has to wait. It is told of by [`Outbox::take`] when that is over.
    pub fn is_full(&mut self) -> bool {
        self.held |= self.events.len() > MAX_EVENTS || self.bytes > MAX_BYTES;
        self.held
    }

    /// Also says whether the worker has waited and can go on.
    pub fn take(&mut self) -> (Taken, bool) {
        let (mut taken, mut bytes) = (Taken::default(), 0);
        while let Some(next) = self.events.first_entry() {
            let size = next.get().1;
            // A large one comes alone.
            if !taken.events.is_empty() && (taken.events.len() >= TURN_EVENTS || bytes + size > TURN_BYTES) {
                break;
            }
            bytes += size;
            taken.events.push(next.remove().0);
        }
        self.bytes -= bytes;
        taken.more = !self.events.is_empty();
        self.woken = taken.more;
        let goes_on = self.held && self.events.len() <= MAX_EVENTS / 2 && self.bytes <= MAX_BYTES / 2;
        self.held &= !goes_on;
        (taken, goes_on)
    }

    /// Returns what was there, to be dropped once this isn't locked.
    pub fn close(&mut self) -> impl Sized + use<> {
        self.closed = true;
        self.bytes = 0;
        std::mem::take(&mut self.events)
    }
}

/// What is in one of these, without the pictures, which have a limit of their own.
pub fn bytes(event: &WindowEvent) -> usize {
    let areas = |areas: Option<&Arc<[Area]>>| areas.map_or(0, |areas| size_of_val(&**areas));
    match event {
        WindowEvent::Toplevel { title, .. } | WindowEvent::Title { title, .. } => title.len(),
        WindowEvent::Layer { layer, .. } | WindowEvent::LayerChanged { layer, .. } => {
            layer.namespace.len() + layer.screen.as_ref().map_or(0, String::len)
        }
        WindowEvent::Content { content, .. } => {
            let damage = match content.frame.as_ref().map(|frame| &frame.memory) {
                Some(Memory::Pixels { damage, .. }) => damage.as_ref(),
                _ => None,
            };
            areas(content.input.as_ref()) + areas(damage)
        }
        _ => 0,
    }
}

/// Makes up for contents that nobody saw.
fn add_up(before: &Content, now: &mut Content) {
    now.wants_presented |= before.wants_presented;
    let Some(Frame { size, format, memory: Memory::Pixels { damage, .. }, .. }) = &mut now.frame else { return };
    let before = before.frame.as_ref().filter(|before| before.size == *size && before.format == *format);
    let all = match (before.map(|before| &before.memory), &damage) {
        (Some(Memory::Pixels { damage: Some(before), .. }), Some(now)) => Some([&before[..], &now[..]].concat()),
        _ => None,
    };
    *damage = all.filter(|all| all.len() <= MAX_DAMAGE).map(Arc::from);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::{Lease, Pixels};

    const WINDOW: Key = Key(1);
    const SURFACE: Key = Key(2);

    fn content(commit: u64, damage: Option<i32>) -> Event {
        let bytes = Arc::new(Pixels { bytes: Vec::new(), charge: Lease::new(|| {}) });
        let damage = damage.map(|x| Arc::from([Area { x, y: 0, width: 1, height: 1 }]));
        let memory = Memory::Pixels { bytes, damage };
        let content = Content {
            commit,
            frame: Some(Frame { serial: commit, size: (9, 9), format: 0, memory }),
            size: (9, 9),
            source: [0., 0., 9., 9.],
            transform: 0,
            input: None,
            wants_presented: commit == 1,
        };
        Event::Window(WindowEvent::Content { surface: SURFACE, content })
    }

    fn mapped(mapped: bool) -> Event {
        Event::Window(WindowEvent::Mapped { window: WINDOW, mapped })
    }

    /// What comes out: the commits with the left edges of their damage, and -1 for a window that is mapped or not.
    fn taken(events: impl IntoIterator<Item = Event>) -> Vec<(i64, Option<Vec<i32>>)> {
        let mut outbox = Outbox::default();
        let (title, minimum, maximum) = (String::new(), (0, 0), (0, 0));
        let window = WindowEvent::Toplevel { window: WINDOW, surface: SURFACE, title, minimum, maximum };
        outbox.push(Event::Window(window), 0);
        events.into_iter().for_each(|event| drop(outbox.push(event, 0)));
        let taken = outbox.take().0.events.into_iter().skip(1);
        taken
            .map(|event| match event {
                Event::Window(WindowEvent::Content { content, .. }) => {
                    assert!(content.wants_presented);
                    let Some(Memory::Pixels { damage, .. }) = content.frame.map(|frame| frame.memory) else { panic!() };
                    (content.commit as i64, damage.map(|damage| damage.iter().map(|area| area.x).collect()))
                }
                _ => (-1, None),
            })
            .collect()
    }

    #[test]
    fn of_pictures_nobody_took_only_the_last_is_shown_with_all_that_changed() {
        assert_eq!(taken([content(1, Some(3)), content(2, Some(5))]), [(2, Some(vec![3, 5]))]);
        assert_eq!(taken([content(1, None), content(2, Some(5))]), [(2, None)]);
    }

    #[test]
    fn a_picture_from_before_a_window_was_hidden_is_not_shown_after_it() {
        let events = [content(1, None), mapped(false), content(1, None), mapped(true)];
        assert_eq!(taken(events), [(1, None), (-1, None), (1, None), (-1, None)]);
    }

    #[test]
    fn a_worker_that_does_too_much_waits_until_half_of_it_was_taken() {
        let mut outbox = Outbox::default();
        let mut count = 0;
        while !outbox.is_full() {
            outbox.push(Event::Log("x".into()), 1 << 10);
            count += 1;
        }
        assert!((MAX_EVENTS..MAX_EVENTS + 2).contains(&count));
        while !outbox.take().1 {
            assert!(outbox.is_full());
        }
        assert!(!outbox.is_full());
        assert!(outbox.events.len() <= MAX_EVENTS / 2);
    }
}
