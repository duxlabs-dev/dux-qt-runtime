//! What of AppKit has no safe way: the casts between Rune's bindings and objc2's, and the calls that trust the caller
//! with a type or a lifetime. Everything else goes through objc2's safe methods.

#![allow(unsafe_code)]

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ffi::c_void;
use std::ptr::{NonNull, null_mut};
use std::sync::Once;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, Imp, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationDidChangeScreenParametersNotification, NSApplicationWillFinishLaunchingNotification,
    NSBitmapImageFileType, NSBitmapImageRep, NSControl, NSDeviceRGBColorSpace, NSDragOperation, NSDraggingContext,
    NSDraggingInfo, NSDraggingItem, NSDraggingSession, NSDraggingSource, NSEvent, NSEventMask, NSEventModifierFlags,
    NSFontWeight, NSFontWeightRegular, NSImage, NSMenuItem, NSSavePanel, NSView, NSWindow, NSWindowOrderingMode,
    NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
};
#[cfg(test)]
use objc2_core_foundation::{CFDictionary, CFRetained, CFString, CFType};
use objc2_core_video::CVPixelBuffer;
use objc2_foundation::{
    NSAppleEventDescriptor, NSAppleEventManager, NSData, NSDictionary, NSKeyValueObservingOptions, NSNotification,
    NSNotificationCenter, NSNotificationName, NSObject, NSObjectNSKeyValueObserverRegistration, NSPoint, NSRect,
    NSRunLoop, NSRunLoopCommonModes, NSString,
};
use objc2_quartz_core::{CADisplayLink, CAMetalLayer};
use rune_a11y::macos::Adapter;
use rune_media_surface::native_surface::macos::{CFRetained as RuneRetained, CVPixelBuffer as RuneBuffer};
use rune_window::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rune_window::window::Window as RuneWindow;

pub(crate) fn view(w: &RuneWindow) -> Option<Retained<NSView>> {
    MainThreadMarker::new()?;
    let RawWindowHandle::AppKit(h) = w.window_handle().ok()?.as_raw() else { return None };
    // SAFETY: the handle holds the window's live view, and this is the main thread.
    unsafe { Retained::retain(h.ns_view.as_ptr().cast()) }
}

/// The layer in the form `rune_gpu::with_layer` lends it.
pub(crate) fn metal_layer(layer: &rune_objc::AnyObject) -> &CAMetalLayer {
    // SAFETY: that is what the function lends, and both types stand for the object behind the pointer.
    unsafe { &*(&raw const *layer).cast() }
}

/// A decoded picture as Rune knows it. The decoder's pool only takes it back once nothing holds it any more.
pub(crate) fn rune_buffer(buffer: &CVPixelBuffer) -> Option<RuneRetained<RuneBuffer>> {
    // SAFETY: the reference is to a live buffer, which the call retains, and `VideoSurface::show` has it stay as it is.
    unsafe { RuneRetained::from_get_rule((&raw const *buffer).cast()) }
}

/// A square picture of one colour, in BGRA or else of Y, U and V in two planes, for tests. Only a shared one has an IOSurface.
#[cfg(test)]
pub(crate) fn filled_buffer(format: u32, side: usize, color: [u8; 4], shared: bool) -> CFRetained<CVPixelBuffer> {
    use objc2_core_video::{
        CVPixelBufferCreate, CVPixelBufferGetBaseAddress, CVPixelBufferGetBaseAddressOfPlane,
        CVPixelBufferGetBytesPerRow, CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferIsPlanar,
        CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
        kCVPixelBufferIOSurfacePropertiesKey,
    };
    let empty = CFDictionary::<CFString, CFType>::empty();
    // SAFETY: the key is a constant of the framework, and what is written is within the rows it reports, locked.
    unsafe {
        let wants = CFDictionary::<CFString, CFDictionary<CFString, CFType>>::from_slices(
            &[kCVPixelBufferIOSurfacePropertiesKey],
            &[&*empty],
        );
        let mut made = null_mut();
        let status =
            CVPixelBufferCreate(None, side, side, format, shared.then(|| wants.as_opaque()), NonNull::from(&mut made));
        assert_eq!(status, 0);
        let buffer = CFRetained::from_raw(NonNull::new(made).unwrap());
        CVPixelBufferLockBaseAddress(&buffer, CVPixelBufferLockFlags(0));
        let fill = |base: *mut c_void, stride: usize, rows: usize, texel: &[u8]| {
            for i in 0..rows * side {
                *base.cast::<u8>().add(i / side * stride + i % side) = texel[i % side % texel.len()];
            }
        };
        if CVPixelBufferIsPlanar(&buffer) {
            for (plane, texel) in [&color[..1], &color[1..3]].into_iter().enumerate() {
                let base = CVPixelBufferGetBaseAddressOfPlane(&buffer, plane);
                fill(base, CVPixelBufferGetBytesPerRowOfPlane(&buffer, plane), side >> plane, texel);
            }
        } else {
            for x in 0..4 {
                let base = CVPixelBufferGetBaseAddress(&buffer).cast::<u8>().add(x * side);
                let texel: [u8; 4] = std::array::from_fn(|i| color[(x * side + i) % 4]);
                fill(base.cast(), CVPixelBufferGetBytesPerRow(&buffer), side, &texel);
            }
        }
        CVPixelBufferUnlockBaseAddress(&buffer, CVPixelBufferLockFlags(0));
        buffer
    }
}

type Act = Box<dyn Fn(Option<&AnyObject>)>;

define_class!(
    /// Runs a closure when a control, a menu item or a display link sends its action.
    // SAFETY: `NSObject` asks nothing of subclasses, and there is no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Act]
    pub(crate) struct Target;

    impl Target {
        #[unsafe(method(act:))]
        fn act(&self, sender: Option<&AnyObject>) {
            // Senders don't hold their targets, and the closure may drop the last other reference.
            let _held = self.retain();
            (self.ivars())(sender);
        }

        #[unsafe(method(event:reply:))]
        fn event(&self, event: Option<&AnyObject>, _: Option<&AnyObject>) {
            let _held = self.retain();
            (self.ivars())(event);
        }

        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn changed(&self, _: Option<&AnyObject>, _: Option<&AnyObject>, _: Option<&AnyObject>, _: *mut c_void) {
            (self.ivars())(None);
        }
    }
);

impl Target {
    pub fn new(mtm: MainThreadMarker, act: impl Fn(Option<&AnyObject>) + 'static) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Box::new(act));
        // SAFETY: `NSObject`'s `init`.
        unsafe { msg_send![super(this), init] }
    }
}

/// A paused link that calls `target` at each refresh of the screen the view is on. `None` before macOS 14.
pub(crate) fn display_link(view: &NSView, target: &Target) -> Option<Retained<CADisplayLink>> {
    if !view.respondsToSelector(sel!(displayLinkWithTarget:selector:)) {
        return None;
    }
    // SAFETY: `act:` takes the link. The run loop is the main thread's own, and its common modes go on during a
    // resize or an open menu.
    unsafe {
        let link = view.displayLinkWithTarget_selector(target, sel!(act:));
        link.setPaused(true);
        link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes);
        Some(link)
    }
}

pub(crate) fn png(image: &NSBitmapImageRep) -> Option<Retained<NSData>> {
    // SAFETY: without any properties, none has a wrong type.
    unsafe { image.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }
}

/// Transparent, with four bytes a pixel.
pub(crate) fn bitmap(width: u32, height: u32) -> Option<Retained<NSBitmapImageRep>> {
    let (w, h) = (width as isize, height as isize);
    // SAFETY: without planes it makes its own.
    unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), null_mut(), w, h, 8, 4, true, false, NSDeviceRGBColorSpace, w * 4, 32,
        )
    }
}

pub(crate) fn regular_weight() -> NSFontWeight {
    // SAFETY: a constant of AppKit.
    unsafe { NSFontWeightRegular }
}

/// `target` is held weakly: it has to be kept for as long as the item can be chosen.
pub(crate) fn wire_item(item: &NSMenuItem, target: &Target) {
    // SAFETY: `act:` takes the sender, and the property doesn't outlive the target.
    unsafe {
        item.setTarget(Some(target));
        item.setAction(Some(sel!(act:)));
    }
}

/// An item for whoever in the chain of responders answers to an action of AppKit's own.
pub(crate) fn standard_item(
    mtm: MainThreadMarker,
    title: &str,
    action: Sel,
    key: &str,
    held: NSEventModifierFlags,
) -> Retained<NSMenuItem> {
    let item = NSMenuItem::new(mtm);
    item.setTitle(&NSString::from_str(title));
    item.setKeyEquivalent(&NSString::from_str(key));
    item.setKeyEquivalentModifierMask(held);
    // SAFETY: the actions in `menu.rs` are all of the usual kind, which takes the sender.
    unsafe { item.setAction(Some(action)) };
    item
}

/// The same view by the other bindings.
pub(crate) fn same_view(a: &NSView, b: &rune_objc::app_kit::NSView) -> bool {
    std::ptr::addr_eq(a, b)
}

/// As [`wire_item`].
pub(crate) fn wire_control(control: &NSControl, target: &Target) {
    // SAFETY: as above.
    unsafe {
        control.setTarget(Some(target));
        control.setAction(Some(sel!(act:)));
    }
}

pub(crate) fn click(control: &NSControl) {
    // SAFETY: a click without a sender.
    unsafe { control.performClick(None) }
}

pub(crate) fn cancel(panel: &NSSavePanel) {
    // SAFETY: as above.
    unsafe { panel.cancel(None) }
}

/// Runs `f` from the main run loop, outside whatever runs now, once the loop is awake.
pub(crate) fn soon(_: MainThreadMarker, f: impl Fn() + 'static) {
    // SAFETY: the block is made and run on the main thread, so nothing in it is sent anywhere.
    unsafe { NSRunLoop::mainRunLoop().performBlock(&RcBlock::new(f)) }
}

/// A watch on input events, until it is dropped.
pub(crate) struct Monitor(Retained<AnyObject>);

impl Monitor {
    /// Events of this app, ahead of their windows. Those `f` says no to go no further.
    pub fn local(mask: NSEventMask, f: impl Fn(&NSEvent) -> bool + 'static) -> Option<Self> {
        // SAFETY: AppKit passes a live event, and gets it or nil back.
        let f = RcBlock::new(move |e: NonNull<NSEvent>| if f(unsafe { e.as_ref() }) { e.as_ptr() } else { null_mut() });
        // SAFETY: see above.
        unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &f) }.map(Self)
    }

    /// Events that go to other apps.
    pub fn global(mask: NSEventMask, f: impl Fn() + 'static) -> Option<Self> {
        let f = RcBlock::new(move |_: NonNull<NSEvent>| f());
        NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &f).map(Self)
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        // SAFETY: made by one of the calls that add monitors, and removed once.
        unsafe { NSEvent::removeMonitor(&self.0) }
    }
}

/// A watch on a notification, until it is dropped.
pub(crate) struct Notified(Retained<NSNotificationCenter>, Retained<ProtocolObject<dyn NSObjectProtocol>>);

impl Notified {
    pub fn new(_: MainThreadMarker, name: &NSNotificationName, f: impl Fn() + 'static) -> Self {
        Self::at(NSNotificationCenter::defaultCenter(), name, f)
    }

    /// When the display options of the accessibility settings change.
    pub fn display_options(_: MainThreadMarker, f: impl Fn() + 'static) -> Self {
        // SAFETY: a constant, as below.
        let name = unsafe { NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification };
        Self::at(NSWorkspace::sharedWorkspace().notificationCenter(), name, f)
    }

    fn at(center: Retained<NSNotificationCenter>, name: &NSNotificationName, f: impl Fn() + 'static) -> Self {
        let f = RcBlock::new(move |_: NonNull<NSNotification>| f());
        // SAFETY: AppKit posts its notifications on the main thread, where the block was made.
        let watch = unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &f) };
        Self(center, watch)
    }
}

impl Drop for Notified {
    fn drop(&mut self) {
        // SAFETY: the observer the center gave out.
        unsafe { self.0.removeObserver(self.1.as_ref()) }
    }
}

pub(crate) fn screens_changed() -> &'static NSNotificationName {
    // SAFETY: a constant that AppKit sets before any code of ours runs.
    unsafe { NSApplicationDidChangeScreenParametersNotification }
}

pub(crate) fn will_launch() -> &'static NSNotificationName {
    // SAFETY: as above.
    unsafe { NSApplicationWillFinishLaunchingNotification }
}

/// The class and the id of an Apple event.
pub(crate) type EventKind = ([u8; 4], [u8; 4]);

const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

fn codes(kind: EventKind) -> (u32, u32) {
    (u32::from_be_bytes(kind.0), u32::from_be_bytes(kind.1))
}

/// Sends events of `kind` to `target`, which is not retained: see [`ignore_events`].
pub(crate) fn take_events(target: &Target, kind: EventKind) {
    let (class, id) = codes(kind);
    let manager = NSAppleEventManager::sharedAppleEventManager();
    // SAFETY: `event:reply:` takes the two descriptors.
    unsafe {
        manager.setEventHandler_andSelector_forEventClass_andEventID(target, sel!(event:reply:), class, id);
    }
}

pub(crate) fn ignore_events(kind: EventKind) {
    let (class, id) = codes(kind);
    NSAppleEventManager::sharedAppleEventManager().removeEventHandlerForEventClass_andEventID(class, id);
}

#[cfg(test)]
pub(crate) fn event_about(kind: EventKind, what: &NSAppleEventDescriptor) -> Retained<NSAppleEventDescriptor> {
    let (class, id) = codes(kind);
    let event = NSAppleEventDescriptor::appleEventWithEventClass_eventID_targetDescriptor_returnID_transactionID(
        class, id, None, -1, 0,
    );
    event.setParamDescriptor_forKeyword(what, DIRECT_OBJECT);
    event
}

pub(crate) fn event_id(event: &NSAppleEventDescriptor) -> [u8; 4] {
    event.eventID().to_be_bytes()
}

/// What an Apple event is about.
pub(crate) fn direct_object(event: &NSAppleEventDescriptor) -> Option<Retained<NSAppleEventDescriptor>> {
    event.paramDescriptorForKeyword(DIRECT_OBJECT)
}

/// A watch on the app's light or dark look, until it is dropped.
pub(crate) struct LookWatch(Retained<NSApplication>, Retained<Target>);

impl LookWatch {
    pub fn new(mtm: MainThreadMarker, f: impl Fn() + 'static) -> Self {
        let (app, target) = (NSApplication::sharedApplication(mtm), Target::new(mtm, move |_| f()));
        let key = NSString::from_str("effectiveAppearance");
        // SAFETY: the target answers the observer's selector and is removed before it goes.
        unsafe {
            app.addObserver_forKeyPath_options_context(&target, &key, NSKeyValueObservingOptions(0), null_mut());
        }
        Self(app, target)
    }
}

impl Drop for LookWatch {
    fn drop(&mut self) {
        // SAFETY: added in `new`.
        unsafe { self.0.removeObserver_forKeyPath(&self.1, &NSString::from_str("effectiveAppearance")) }
    }
}

thread_local! {
    /// The windows, by address, that say no to the keyboard.
    static KEYLESS: RefCell<BTreeSet<usize>> = const { RefCell::new(BTreeSet::new()) };
}

fn address(window: &NSWindow) -> usize {
    (&raw const *window).addr()
}

/// Lets a window have the keyboard again. Also ahead of its end: another may get its address.
pub(crate) fn may_take_keys(window: &NSWindow) {
    KEYLESS.with_borrow_mut(|k| k.remove(&address(window)));
}

/// Keeps a window from ever taking the keyboard, which rune-window's class always would.
///
/// The class gets another answer rather than the window another class, which AppKit gives it already to observe it.
pub(crate) fn never_take_keys(window: &NSWindow) {
    extern "C-unwind" fn answer(w: &NSWindow, _: Sel) -> Bool {
        Bool::new(!KEYLESS.with_borrow(|k| k.contains(&address(w))))
    }
    KEYLESS.with_borrow_mut(|k| k.insert(address(window)));
    static ONCE: Once = Once::new();
    let object: &AnyObject = window;
    ONCE.call_once(|| {
        for sel in [sel!(canBecomeKeyWindow), sel!(canBecomeMainWindow)] {
            if let Some(method) = object.class().instance_method(sel) {
                // SAFETY: both methods take nothing and return a BOOL. The one found is rune-window's own, which
                // says yes to all.
                unsafe {
                    method.set_implementation(
                        std::mem::transmute::<extern "C-unwind" fn(&NSWindow, Sel) -> Bool, Imp>(answer),
                    );
                }
            }
        }
    });
}

/// Puts `child` in front of `parent`, to move and hide with it.
pub(crate) fn add_child(parent: &NSWindow, child: &NSWindow) {
    // SAFETY: two different windows, neither of them the other's child yet.
    unsafe { parent.addChildWindow_ordered(child, NSWindowOrderingMode::Above) }
}

/// Puts `below` behind a view, in the view that holds it.
pub(crate) fn add_behind(view: &NSView, below: &NSView) {
    // SAFETY: the property doesn't keep its view alive, but the view is in it and the reference is retained at once.
    if let Some(holder) = unsafe { view.superview() } {
        holder.addSubview_positioned_relativeTo(below, NSWindowOrderingMode::Below, Some(view));
    }
}

pub(crate) fn drag_info(info: &rune_objc::AnyObject) -> &ProtocolObject<dyn NSDraggingInfo> {
    // SAFETY: AppKit's argument to the methods of `NSDraggingDestination`, all of which take this protocol.
    unsafe { &*(&raw const *info).cast() }
}

pub(crate) fn set_drag_image(item: &NSDraggingItem, frame: NSRect, image: &NSImage) {
    // SAFETY: an image is one of the contents an item takes.
    unsafe { item.setDraggingFrame_contents(frame, Some(image)) }
}

pub(crate) struct Source {
    allowed: NSDragOperation,
    ended: Box<dyn Fn(NSDragOperation)>,
}

define_class!(
    // SAFETY: `NSObject` asks nothing of subclasses, and there is no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Source]
    pub(crate) struct DragSource;

    // SAFETY: the protocol asks nothing more.
    unsafe impl NSObjectProtocol for DragSource {}

    // SAFETY: the methods have the protocol's types.
    unsafe impl NSDraggingSource for DragSource {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn allowed(&self, _: &NSDraggingSession, _: NSDraggingContext) -> NSDragOperation {
            self.ivars().allowed
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn ended(&self, _: &NSDraggingSession, _: NSPoint, operation: NSDragOperation) {
            (self.ivars().ended)(operation);
        }
    }
);

impl DragSource {
    pub fn new(
        mtm: MainThreadMarker,
        allowed: NSDragOperation,
        ended: impl Fn(NSDragOperation) + 'static,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Source { allowed, ended: Box::new(ended) });
        // SAFETY: `NSObject`'s `init`.
        unsafe { msg_send![super(this), init] }
    }
}

/// A window as what accessibility queries answer with.
pub(crate) fn window_object(
    window: rune_objc::Retained<rune_objc::app_kit::NSWindow>,
) -> rune_objc::Retained<rune_objc::foundation::NSObject> {
    // SAFETY: NSWindow is a subclass of NSObject.
    unsafe { window.cast() }
}

pub(crate) fn accessibility(view: &NSView, focused: bool, act: impl rune_a11y::ActionHandler + 'static) -> Adapter {
    // SAFETY: a live view. The adapter only keeps a weak reference.
    unsafe { Adapter::new((&raw const *view).cast_mut().cast(), focused, act) }
}
