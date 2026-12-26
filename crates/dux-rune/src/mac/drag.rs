//! Drag and drop, into windows and out of them.

use std::rc::{Rc, Weak};

use dux_scene::{DragSpec, DropEvent, InputEvent, Point, WindowEvent};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AllocAnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSDragOperation, NSDraggingInfo, NSDraggingItem, NSEvent, NSEventModifierFlags, NSEventType, NSPasteboardWriting,
    NSView,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize};
use rune_window::platform::macos::MacosDragDestination;

use super::ffi::{self, DragSource};
use super::window::MacWindow;
use super::{clip, image, system};

/// `Qt.DropAction` numbers and AppKit's.
const ACTIONS: [(u32, NSDragOperation); 3] =
    [(1, NSDragOperation::Copy), (2, NSDragOperation::Move), (4, NSDragOperation::Link)];

fn to_qt(ops: NSDragOperation) -> u32 {
    ACTIONS.iter().filter(|a| ops.contains(a.1)).map(|a| a.0).sum()
}

fn to_system(actions: u32) -> NSDragOperation {
    ACTIONS.iter().filter(|a| actions & a.0 != 0).fold(NSDragOperation::None, |all, a| all | a.1)
}

/// The one to take of those offered. AppKit has narrowed them down by the keys held.
fn first(actions: u32) -> u32 {
    ACTIONS.iter().map(|a| a.0).find(|a| actions & a != 0).unwrap_or(0)
}

/// What the source is told. With other keys held it may no longer offer what the window `wanted`.
fn answer(wanted: u32, offered: u32) -> u32 {
    match wanted & offered {
        _ if wanted == 0 => 0,
        0 => first(offered),
        both => first(both),
    }
}

/// Tells a window's handler of drags over it.
///
/// Handlers are never called from here, so an answer counts from the next question on, which AppKit asks many times
/// a second.
pub(crate) struct Destination {
    pub window: Weak<MacWindow>,
}

impl Destination {
    fn tell(&self, info: &ProtocolObject<dyn NSDraggingInfo>, entered: bool) -> usize {
        let Some(w) = self.window.upgrade() else { return 0 };
        let (pos, actions) = (place(&w, info), to_qt(info.draggingSourceOperationMask()));
        if entered {
            w.drop_action.set(0);
            let formats = clip::formats(&info.draggingPasteboard());
            w.input_later(InputEvent::Drop(DropEvent::Enter { pos, formats, actions }));
        } else if self.moved(&w, pos, actions) {
            w.input_later(InputEvent::Drop(DropEvent::Move { pos, actions }));
        }
        to_system(answer(w.drop_action.get(), actions)).0
    }

    fn moved(&self, w: &MacWindow, pos: Point, actions: u32) -> bool {
        w.drop_at.replace((pos, actions)) != (pos, actions)
    }
}

fn place(w: &MacWindow, info: &ProtocolObject<dyn NSDraggingInfo>) -> Point {
    let p = w.view().map_or(NSPoint::ZERO, |v| v.convertPoint_fromView(info.draggingLocation(), None));
    Point::new(p.x / system::zoom(), p.y / system::zoom())
}

impl MacosDragDestination for Destination {
    fn dragging_entered(&self, _: &rune_objc::app_kit::NSView, info: &rune_objc::AnyObject) -> usize {
        self.tell(ffi::drag_info(info), true)
    }

    fn dragging_updated(&self, _: &rune_objc::app_kit::NSView, info: &rune_objc::AnyObject) -> usize {
        self.tell(ffi::drag_info(info), false)
    }

    fn dragging_exited(&self, _: &rune_objc::app_kit::NSView, _: Option<&rune_objc::AnyObject>) {
        if let Some(w) = self.window.upgrade() {
            w.input_later(InputEvent::Drop(DropEvent::Leave));
        }
    }

    fn prepare_for_drag_operation(&self, _: &rune_objc::app_kit::NSView, _: &rune_objc::AnyObject) -> bool {
        self.window.upgrade().is_some_and(|w| w.drop_action.get() != 0)
    }

    fn perform_drag_operation(&self, _: &rune_objc::app_kit::NSView, info: &rune_objc::AnyObject) -> bool {
        let (Some(w), info) = (self.window.upgrade(), ffi::drag_info(info)) else { return false };
        let board = info.draggingPasteboard();
        // Read now: the pasteboard may be another drag's by the time the event arrives.
        let data = clip::formats(&board).into_iter().filter_map(|f| clip::read(&board, &f).map(|d| (f, d))).collect();
        let action = answer(w.drop_action.get(), to_qt(info.draggingSourceOperationMask()));
        w.input_later(InputEvent::Drop(DropEvent::Drop { pos: place(&w, info), data, action }));
        true
    }
}

/// Starts a drag from the pointer's place in the window. It ends with `DragFinished`, and takes the release of the
/// button with it. The source has to be kept until then.
pub(crate) fn start(w: &Rc<MacWindow>, view: &NSView, drag: &DragSpec) -> Option<Retained<DragSource>> {
    let (mtm, window) = (MainThreadMarker::new()?, view.window()?);
    let at = window.convertPointFromScreen(NSEvent::mouseLocation());
    let event =
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            NSEventType::LeftMouseDragged,
            at,
            NSEventModifierFlags::empty(),
            system::uptime(),
            window.windowNumber(),
            None,
            0,
            1,
            1.0,
        )?;
    let at = view.convertPoint_fromView(at, None);
    let items: Vec<_> = clip::dragged(&drag.data)
        .into_iter()
        .map(|i| {
            let writer: Retained<ProtocolObject<dyn NSPasteboardWriting>> = ProtocolObject::from_retained(i);
            NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), &writer)
        })
        .collect();
    let (scale, k) = (window.backingScaleFactor(), system::zoom());
    for (i, item) in items.iter().enumerate() {
        // AppKit refuses an empty frame.
        let mut frame = NSRect::new(at, NSSize::new(1.0, 1.0));
        if let Some(p) = drag.image.as_ref().filter(|_| i == 0) {
            frame.size = NSSize::new(f64::from(p.width) / scale, f64::from(p.height) / scale);
            frame.origin = NSPoint::new(at.x - drag.hot_spot.x * k, at.y - drag.hot_spot.y * k);
            if let Some(image) = image::image(p, frame.size) {
                ffi::set_drag_image(item, frame, &image);
                continue;
            }
        }
        item.setDraggingFrame(frame);
    }
    let from = Rc::downgrade(w);
    let source = DragSource::new(mtm, to_system(drag.actions), move |op| {
        if let Some(w) = from.upgrade() {
            w.later(WindowEvent::DragFinished(first(to_qt(op))));
        }
    });
    let session = view.beginDraggingSessionWithItems_event_source(
        &NSArray::from_retained_slice(&items),
        &event,
        ProtocolObject::from_ref(&*source),
    );
    session.setAnimatesToStartingPositionsOnCancelOrFail(true);
    Some(source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_translate() {
        assert_eq!(to_qt(to_system(7)), 7);
        assert_eq!(to_system(2), NSDragOperation::Move);
        assert_eq!((first(6), first(5), first(0)), (2, 1, 0));
    }

    #[test]
    fn the_window_chooses_among_what_is_offered() {
        assert_eq!((answer(2, 3), answer(1, 3), answer(2, 1), answer(0, 3), answer(2, 0)), (2, 1, 1, 0, 0));
    }
}
