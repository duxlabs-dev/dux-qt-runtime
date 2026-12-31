//! Rune queues XDND offers separately from window events. Keep the offer until the read completes.
use super::Win;
use dux_scene::{DragSpec, DropEvent, InputEvent, Point, Window, WindowEvent, WindowHandler};
use rune_window::platform::x11::{WindowExtX11, X11DndAction as Action, X11DndOfferEvent as Event};
use rune_window::window::Window as Native;
use std::cell::Cell;

#[derive(Default)]
pub(in super::super) struct Drops {
    accepted: Cell<Option<Action>>,
    next: Cell<u64>,
    reading: Cell<Option<Read>>,
}
struct Read {
    id: u64,
    at: Point,
    pending: std::vec::IntoIter<String>,
    mime: String,
    data: Vec<(String, Vec<u8>)>,
    left: usize,
    action: Action,
}

fn qt(a: Option<Action>) -> u32 {
    match a {
        Some(Action::Move) => 2,
        Some(Action::Link) => 4,
        _ => 1,
    }
}

fn name(mime: &str) -> &str {
    if mime == "UTF8_STRING" || rune_transfer::clipboard::is_plain_text_mime(mime) { "text/plain" } else { mime }
}

fn finish(action: Action, answer: u32) -> Option<Action> {
    // A source may delete the original on Move. Only confirm what the handler actually did.
    match answer {
        1 => Some(Action::Copy),
        a if a == qt(Some(action)) => Some(action),
        _ => None,
    }
}

impl Drops {
    fn next(&self, w: &Native, win: &Win, mut read: Read) {
        for mime in read.pending.by_ref() {
            if read.data.iter().any(|(n, _)| n == name(&mime)) {
                continue;
            }
            if read.left == 0 {
                break;
            }
            read.id = self.next.get().wrapping_add(1);
            self.next.set(read.id);
            w.request_x11_dnd_offer_read(read.id, &mime, read.left);
            read.mime = mime;
            self.reading.set(Some(read));
            return;
        }
        let done = if read.data.is_empty() {
            win.handler.input(InputEvent::Drop(DropEvent::Leave));
            None
        } else {
            let event = DropEvent::Drop { pos: read.at, data: read.data, action: qt(Some(read.action)) };
            win.handler.input(InputEvent::Drop(event)).then(|| finish(read.action, win.handler.drop_action())).flatten()
        };
        w.finish_x11_dnd_offer(done);
    }

    pub(in super::super) fn hear(&self, w: &Native, win: &Win) -> bool {
        let send = |event| win.handler.input(InputEvent::Drop(event));
        let point = |(x, y): (i32, i32)| {
            let origin = w.inner_position().unwrap_or_default();
            Point::new(
                (f64::from(x) - f64::from(origin.x)) / win.scale(),
                (f64::from(y) - f64::from(origin.y)) / win.scale(),
            )
        };
        let events = w.take_x11_dnd_offer_events();
        if events.is_empty() {
            return false;
        }
        for event in events {
            let (over, action) = match event {
                Event::Enter { root_pos, mimes, action } => {
                    let mut formats = Vec::new();
                    for mime in &mimes {
                        let n = name(mime);
                        if !formats.iter().any(|f| f == n) {
                            formats.push(n.to_owned());
                        }
                    }
                    (DropEvent::Enter { pos: point(root_pos), formats, actions: qt(action) }, action)
                }
                Event::Move { root_pos, action } => {
                    (DropEvent::Move { pos: point(root_pos), actions: qt(action) }, action)
                }
                Event::Leave => {
                    self.accepted.take();
                    self.reading.take();
                    send(DropEvent::Leave);
                    continue;
                }
                Event::Drop { root_pos, mimes, .. } => {
                    if let Some(action) = self.accepted.take() {
                        self.next(
                            w,
                            win,
                            Read {
                                id: 0,
                                at: point(root_pos),
                                action,
                                pending: mimes.into_iter(),
                                mime: String::new(),
                                data: Vec::new(),
                                left: rune_transfer::clipboard::MAX_FORMAT_BYTES,
                            },
                        );
                    } else {
                        w.finish_x11_dnd_offer(None);
                        send(DropEvent::Leave);
                    }
                    continue;
                }
                Event::ReadResult { read_id, result } => {
                    let Some(mut read) = self.reading.take() else { continue };
                    if read.id != read_id {
                        self.reading.set(Some(read));
                        continue;
                    }
                    if let Ok(bytes) = result {
                        read.left = read.left.saturating_sub(bytes.len());
                        read.data.push((name(&read.mime).to_owned(), bytes));
                    }
                    self.next(w, win, read);
                    continue;
                }
                _ => continue,
            };
            let generation = w.x11_dnd_feedback_gen();
            let accepted = if send(over) && win.handler.drop_action() & qt(action) != 0 {
                Some(match action {
                    Some(a @ (Action::Move | Action::Link)) => a,
                    _ => Action::Copy,
                })
            } else {
                None
            };
            self.accepted.set(accepted);
            w.set_x11_dnd_feedback_action_for_gen(accepted, generation);
        }
        true
    }
}

/// Rune exposes the XDND target here, but keeps the source in its application host.
/// The press already grabs the pointer, so a pane can still drag to another pane of the same window.
#[derive(Default)]
pub(in super::super) struct Local {
    pressed: Cell<bool>,
    drag: Cell<Option<DragSpec>>,
    over: Cell<Option<u32>>,
}

impl Local {
    pub(in super::super) fn start(&self, drag: DragSpec) -> bool {
        if !self.pressed.get() {
            return false;
        }
        self.drag.set(Some(drag));
        true
    }

    pub(in super::super) fn motion(&self, view: &dyn WindowHandler, pos: Point) -> bool {
        let Some(drag) = self.drag.take() else { return false };
        let actions = drag.actions;
        let event = if self.over.get().is_some() {
            DropEvent::Move { pos, actions }
        } else {
            DropEvent::Enter { pos, actions, formats: drag.data.iter().map(|(n, _)| n.clone()).collect() }
        };
        self.drag.set(Some(drag));
        let used = view.input(InputEvent::Drop(event));
        self.over.set(Some(if used { view.drop_action() & actions } else { 0 }));
        true
    }

    pub(in super::super) fn button(
        &self,
        view: &dyn WindowHandler,
        pressed: bool,
        pos: Option<Point>,
    ) -> Option<WindowEvent> {
        self.pressed.set(pressed);
        if pressed {
            return None;
        }
        let drag = self.drag.take()?;
        let Some(action) = self.over.take() else { return Some(WindowEvent::DragFinished(0)) };
        let mut done = 0;
        if let Some(pos) = pos.filter(|_| action != 0) {
            if view.input(InputEvent::Drop(DropEvent::Drop { pos, action, data: drag.data })) {
                done = view.drop_action() & drag.actions;
            }
        } else {
            view.input(InputEvent::Drop(DropEvent::Leave));
        }
        Some(WindowEvent::DragFinished(done))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dragging_between_panes_requires_a_press_and_an_accepted_target() {
        #[derive(Default)]
        struct Pane(Cell<bool>);
        impl WindowHandler for Pane {
            fn frame(&self, _: std::time::Instant) -> Option<dux_scene::Frame> {
                None
            }
            fn event(&self, _: WindowEvent) {}
            fn input(&self, event: InputEvent) -> bool {
                if let InputEvent::Drop(DropEvent::Drop { data, .. }) = event {
                    self.0.set(data[0].1 == b"row");
                }
                true
            }
            fn drop_action(&self) -> u32 {
                1
            }
        }
        let local = Local::default();
        let pane = Pane::default();
        let drag = || DragSpec {
            actions: 3,
            data: vec![("text/plain".into(), b"row".to_vec())],
            image: None,
            hot_spot: Point::default(),
        };
        assert!(!local.start(drag()));
        for end in [None, Some(Point::default())] {
            local.button(&pane, true, None);
            assert!(local.start(drag()));
            assert!(local.motion(&pane, Point::default()));
            let result = local.button(&pane, false, end);
            assert_eq!(result, Some(WindowEvent::DragFinished(u32::from(end.is_some()))));
            assert_eq!(pane.0.get(), end.is_some());
        }
    }

    #[test]
    fn a_copy_never_tells_the_source_to_remove_the_original() {
        assert_eq!(finish(Action::Move, 1), Some(Action::Copy));
        assert_eq!(finish(Action::Move, 0), None);
        assert_eq!(finish(Action::Copy, 2), None);
        assert_eq!(finish(Action::Move, 2), Some(Action::Move));
    }
}
