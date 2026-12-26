//! `Accessible` data for VoiceOver, through Rune's accessibility bridge.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use dux_scene::AccessTree;
use objc2_app_kit::NSView;
use rune_a11y::macos::{Adapter, QueryContext};
use rune_a11y::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};
use rune_objc::foundation::{NSArray, NSObject};
use rune_objc::{NSPoint, Retained};
use rune_window::platform::macos::{MacosA11yQuery, MacosA11yViewHandler};

use super::ffi;
use super::window::MacWindow;
use crate::access;

/// Costs nothing until something asks for the tree.
pub(crate) struct Access {
    adapter: RefCell<Adapter>,
    tree: RefCell<Rc<AccessTree>>,
    window: Weak<MacWindow>,
    asked: Cell<bool>,
    key: Cell<bool>,
    focused: Cell<bool>,
}

impl Access {
    pub fn new(view: &NSView, window: Weak<MacWindow>) -> Rc<Self> {
        let act = Act(window.clone());
        let adapter = RefCell::new(ffi::accessibility(view, false, act));
        let key = view.window().is_some_and(|w| w.isKeyWindow());
        let (asked, focused) = Default::default();
        Rc::new(Self { adapter, tree: RefCell::default(), window, asked, key: key.into(), focused })
    }

    pub fn tree(&self) -> Rc<AccessTree> {
        self.tree.borrow().clone()
    }

    pub fn set(&self, tree: Rc<AccessTree>) {
        let old = self.tree.replace(tree);
        if old != *self.tree.borrow() {
            self.update();
            self.update_focus();
        }
    }

    /// Also after a change of scale: Rune takes pixels.
    pub fn update(&self) {
        let events = self.adapter.borrow_mut().update_if_active(|| self.build());
        // After the borrow: it can ask for the tree at once.
        if let Some(events) = events {
            Adapter::raise_events(events);
        }
    }

    pub fn set_focused(&self, on: bool) {
        self.key.set(on);
        self.update_focus();
    }

    /// Without a focus in the tree Rune takes the root as focused, and would show it as a group around everything.
    fn update_focus(&self) {
        let on = self.key.get() && access::focus(&self.tree.borrow()).is_some();
        if self.focused.replace(on) == on {
            return;
        }
        let events = self.adapter.borrow_mut().update_view_focus_state(on);
        if let Some(events) = events {
            Adapter::raise_events(events);
        }
    }

    fn build(&self) -> TreeUpdate {
        access::update(&self.tree.borrow(), self.window.upgrade().map_or(1.0, |w| dux_scene::Window::scale(&*w)), None)
    }

    fn query(&self) -> Option<QueryContext> {
        struct Now<'a>(&'a Access);
        impl ActivationHandler for Now<'_> {
            fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
                Some(self.0.build())
            }
        }
        // Before the borrow: it reads properties, and that can run code of the page.
        if !self.asked.replace(true)
            && let Some(tree) = self.window.upgrade().and_then(|w| w.handler.accessibility())
        {
            self.tree.replace(tree);
            self.update_focus();
        }
        self.adapter.try_borrow_mut().ok()?.begin_ax_query(&mut Now(self))
    }
}

impl MacosA11yViewHandler for Access {
    fn accessibility_children(&self, _: &rune_objc::app_kit::NSView) -> MacosA11yQuery<Retained<NSArray>> {
        self.query().map_or(MacosA11yQuery::FallbackToSuper, |q| MacosA11yQuery::Handled(Some(q.view_children())))
    }

    fn accessibility_focused_ui_element(&self, _: &rune_objc::app_kit::NSView) -> MacosA11yQuery<Retained<NSObject>> {
        self.query().map_or(MacosA11yQuery::FallbackToSuper, |q| MacosA11yQuery::Handled(q.focus()))
    }

    fn accessibility_hit_test(
        &self,
        view: &rune_objc::app_kit::NSView,
        at: NSPoint,
    ) -> MacosA11yQuery<Retained<NSObject>> {
        let Some(q) = self.query() else { return MacosA11yQuery::FallbackToSuper };
        // Where nothing is, the window is the answer.
        let hit = q.hit_test(view, at).or_else(|| view.window().map(ffi::window_object));
        MacosA11yQuery::Handled(hit)
    }
}

struct Act(Weak<MacWindow>);

impl ActionHandler for Act {
    fn do_action(&mut self, r: ActionRequest) {
        let Some(w) = self.0.upgrade() else { return };
        if let Some(event) = w.access_tree().and_then(|tree| access::asked(r, &tree)) {
            w.later(event);
        }
    }
}
