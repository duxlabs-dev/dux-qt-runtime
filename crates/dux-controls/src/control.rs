//! Control geometry, padding inheritance and the native Basic style.
use crate::{
    child,
    hovering::{self, Hovering},
    inherited_font, inherited_locale, register_types,
};
use dux_engine::{Engine, Native, Obj, ObjList, SigId, Slot, Value, WeakObj, class};
use dux_quick::{
    attached,
    item::{self, Change, ITEM, item as i},
};
use dux_scene::{Cmd, Color, DisplayList, Paint, Rect, RectCmd};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub fn register(e: &Engine) {
    register_types!(
        e,
        &[
            ("Control", &CONTROL),
            ("Pane", &PANE),
            ("Page", &PAGE),
            ("Frame", &FRAME),
            ("ToolBar", &TOOL_BAR),
            ("GroupBox", &GROUP_BOX),
        ],
    );
}

class! {
    pub CONTROL "Control": ITEM, mod c {
        state: |_| Rc::new(Control::default());
        props {
            FONT "font": Ty::Font, flag::RESET | flag::FINAL;
            AVAILABLE_W "availableWidth": Ty::Real, flag::READONLY | flag::FINAL;
            AVAILABLE_H "availableHeight": Ty::Real, flag::READONLY | flag::FINAL;
            PADDING "padding": Ty::Real, flag::RESET | flag::FINAL;
            TOP "topPadding": Ty::Real, flag::RESET | flag::FINAL;
            LEFT "leftPadding": Ty::Real, flag::RESET | flag::FINAL;
            RIGHT "rightPadding": Ty::Real, flag::RESET | flag::FINAL;
            BOTTOM "bottomPadding": Ty::Real, flag::RESET | flag::FINAL;
            SPACING "spacing": Ty::Real, flag::RESET | flag::FINAL;
            LOCALE "locale": Ty::Var, flag::COMPUTED | flag::RESET | flag::FINAL;
            MIRRORED "mirrored": Ty::Bool, flag::READONLY | flag::FINAL;
            FOCUS_REASON "focusReason": Ty::Int, flag::FINAL => Def::Num(7.);
            VISUAL_FOCUS "visualFocus": Ty::Bool, flag::READONLY | flag::COMPUTED | flag::FINAL;
            HOVER_ENABLED "hoverEnabled": Ty::Bool, flag::RESET | flag::FINAL;
            HOVERED "hovered": Ty::Bool, flag::READONLY | flag::FINAL;
            WHEEL "wheelEnabled": Ty::Bool, flag::FINAL;
            BACKGROUND "background": Ty::Object("Item"), flag::FINAL | flag::DELAYED;
            CONTENT "contentItem": Ty::Object("Item"), flag::FINAL | flag::DELAYED;
            H_PADDING "horizontalPadding": Ty::Real, flag::RESET | flag::FINAL;
            V_PADDING "verticalPadding": Ty::Real, flag::RESET | flag::FINAL;
            IMPLICIT_CONTENT_W "implicitContentWidth": Ty::Real, flag::READONLY | flag::FINAL;
            IMPLICIT_CONTENT_H "implicitContentHeight": Ty::Real, flag::READONLY | flag::FINAL;
            IMPLICIT_BG_W "implicitBackgroundWidth": Ty::Real, flag::READONLY | flag::FINAL;
            IMPLICIT_BG_H "implicitBackgroundHeight": Ty::Real, flag::READONLY | flag::FINAL;
            TOP_INSET "topInset": Ty::Real, flag::RESET | flag::FINAL;
            LEFT_INSET "leftInset": Ty::Real, flag::RESET | flag::FINAL;
            RIGHT_INSET "rightInset": Ty::Real, flag::RESET | flag::FINAL;
            BOTTOM_INSET "bottomInset": Ty::Real, flag::RESET | flag::FINAL;
        }
    }
}

class! {
    pub PANE "Pane": CONTROL, mod pane {
        default: "contentData";
        props {
            W "contentWidth": Ty::Real, flag::RESET | flag::FINAL;
            H "contentHeight": Ty::Real, flag::RESET | flag::FINAL;
            DATA "contentData": Ty::List(""), flag::COMPUTED | flag::FINAL;
            CHILDREN "contentChildren": Ty::List("Item"), flag::COMPUTED | flag::FINAL;
        }
    }
}

class! {
    pub PAGE "Page": PANE, mod page {
        props {
            TITLE "title": Ty::String, flag::RESET | flag::FINAL;
            HEADER "header": Ty::Object("Item"), flag::FINAL;
            FOOTER "footer": Ty::Object("Item"), flag::FINAL;
            HEADER_W "implicitHeaderWidth": Ty::Real, flag::READONLY | flag::FINAL;
            HEADER_H "implicitHeaderHeight": Ty::Real, flag::READONLY | flag::FINAL;
            FOOTER_W "implicitFooterWidth": Ty::Real, flag::READONLY | flag::FINAL;
            FOOTER_H "implicitFooterHeight": Ty::Real, flag::READONLY | flag::FINAL;
        }
    }
}

class! {
    pub TOOL_BAR "ToolBar": PANE, mod bar {
        props {
            POSITION "position": Ty::Int, flag::FINAL;
        }
        enums {
            "Position" { Header = 0, Footer = 1 }
        }
    }
}

class! {
    pub FRAME "Frame": PANE, mod frame {}
}

class! {
    pub GROUP_BOX "GroupBox": FRAME, mod group_box {
        props {
            TITLE "title": Ty::String, flag::FINAL;
            LABEL "label": Ty::Object("Item"), flag::FINAL | flag::DELAYED;
            LABEL_W "implicitLabelWidth": Ty::Real, flag::FINAL;
            LABEL_H "implicitLabelHeight": Ty::Real, flag::FINAL;
        }
    }
}

#[derive(Default)]
struct Control {
    explicit: Cell<u64>,
    /// Those the style has no say in any more, even after a reset.
    written: Cell<u64>,
    locale: inherited_locale::Kept,
    custom_part: Cell<bool>,
    own_label: Cell<bool>,
    custom_label: Cell<bool>,
    writing: Cell<Option<Slot>>,
    busy: Cell<bool>,
    /// Its parts, made last, were there when it was completed.
    ready: Cell<bool>,
    /// The number of the watcher that tells of other `contentChildren`, while someone listens.
    children_watch: Cell<u64>,
    /// The `contentChildren` that someone saw before it was completed.
    early: RefCell<Option<Vec<Obj>>>,
    /// Where the background and the content were put. Each may bind its own size, so nothing but another place, or
    /// one of the control's own sizes changing, gives it that again.
    placed: [Cell<Option<Rect>>; 2],
    /// What of a background's x, y, width and height this gave it: the rest is its own.
    given: Cell<[Option<f64>; 4]>,
    /// The only item in a pane, whose implicit size is the pane's content's.
    only: RefCell<Option<Box<(WeakObj, u64)>>>,
    hovering: Hovering,
}
pub(crate) fn hovering(o: &Obj) -> Option<&Hovering> {
    o.state::<Control>().map(|c| &c.hovering)
}
/// What the style's own file declares neither part for.
fn is_bare(o: &Obj) -> bool {
    matches!(o.ty().class.name, "Control" | "Container" | "AbstractButton" | "StackView")
}
impl Control {
    fn default_label(&self, o: &Obj) {
        if crate::parts::styled(o) && o.obj(group_box::LABEL).is_none() && !self.custom_label.get() {
            o.set(group_box::LABEL, child(o, &dux_quick::text::TEXT));
            self.own_label.set(true);
        }
    }
    fn default_part(&self, o: &Obj, slot: Slot) {
        let styled = o.state::<crate::Styled>().is_some();
        if !(styled || slot == c::CONTENT && o.is_class(&PANE))
            || self.explicit.get() & Self::bit(slot) != 0
            || o.obj(slot).is_some()
        {
            return;
        }
        let menu = o.is_class(&crate::popup::MENU) && styled && crate::style::of(o) == crate::Style::Basic;
        let part = match slot {
            c::CONTENT if menu => crate::popup::menu_view(o),
            c::CONTENT if crate::editing::is_editable(o) => crate::editing::make_field(o),
            _ => child(o, &PART),
        };
        self.writing.set(Some(slot));
        o.set(slot, part);
    }
    fn bit(s: Slot) -> u64 {
        1u64.checked_shl((s - i::IMPLICIT_WIDTH) as u32).unwrap_or(0)
    }
    fn put(&self, o: &Obj, s: Slot, v: f64) {
        // Most layouts change one thing of all.
        if self.explicit.get() & Self::bit(s) == 0 && o.binding(s).is_none() && o.num(s).to_bits() != v.to_bits() {
            self.writing.set(Some(s));
            o.set(s, v);
            self.writing.set(None)
        }
    }
    fn place(&self, which: usize, part: &Obj, r: Rect) {
        if self.placed[which].replace(Some(r)) != Some(r) {
            item::set_geometry(part, r)
        }
    }
    /// A background that has a place or a size of its own along an axis keeps both, unless an inset is set there. A
    /// binding of its size stays in any case.
    fn place_background(&self, part: &Obj, r: Rect) {
        if part.is_class(&PART) {
            return self.place(0, part, r);
        }
        if self.placed[0].replace(Some(r)) == Some(r) {
            return;
        }
        let mut given = self.given.get();
        let axes = [
            (i::X, i::WIDTH, r.x, r.w, item::has_width(part), [c::LEFT_INSET, c::RIGHT_INSET]),
            (i::Y, i::HEIGHT, r.y, r.h, item::has_height(part), [c::TOP_INSET, c::BOTTOM_INSET]),
        ];
        let mut to = [part.num(i::X), part.num(i::Y), part.num(i::WIDTH), part.num(i::HEIGHT)];
        for (n, (at, size, start, length, is_sized, insets)) in axes.into_iter().enumerate() {
            let bound = part.binding(size).is_some();
            let is_own = |slot, given: Option<f64>| given != Some(part.num(slot));
            let places = part.binding(at).is_some() || to[n] != 0. && is_own(at, given[n]);
            let sizes = bound || is_sized && is_own(size, given[n + 2]);
            if (places || sizes) && insets.iter().all(|s| self.explicit.get() & Self::bit(*s) == 0) {
                continue;
            }
            if part.binding(at).is_none() {
                (to[n], given[n]) = (start, Some(start));
            }
            if !bound {
                (to[n + 2], given[n + 2]) = (length, Some(length));
            }
        }
        self.given.set(given);
        let slots = [i::X, i::Y, i::WIDTH, i::HEIGHT];
        for n in 0..4 {
            if given[n] == Some(to[n]) && part.num(slots[n]) != to[n] {
                part.set(slots[n], to[n])
            }
        }
    }
    fn follow(&self, o: &Obj, only: &Obj) {
        if self.only.borrow().as_ref().is_some_and(|w| w.0.is(only)) {
            return;
        }
        let owner = o.downgrade();
        let id = item::watch(only, move |child, change| {
            if matches!(change, Change::ImplicitWidth | Change::ImplicitHeight)
                && let Some(o) = owner.upgrade()
                && let Some(c) = o.state::<Control>()
                && c.only.borrow().as_ref().is_some_and(|w| w.0.is(child))
                && !o.is_ending()
            {
                c.layout(&o)
            }
        });
        if let Some(old) = self.only.replace(Some(Box::new((only.downgrade(), id))))
            && let Some(child) = old.0.upgrade()
        {
            item::unwatch(&child, old.1)
        }
    }
    /// Has `contentChildrenChanged` follow the content, while someone listens. A container sends it for its own list.
    fn tell_children(&self, o: &Obj, old: Option<Obj>) {
        let id = self.children_watch.take();
        if id != 0
            && let Some(old) = old
        {
            item::unwatch(&shown_in(o, old), id)
        }
        if o.is_class(&PANE)
            && !o.is_class(&crate::navigation::CONTAINER)
            && (o.is_listened(SigId::changed(pane::CHILDREN)) || o.is_read(pane::CHILDREN))
            && let Some(content) = o.obj(c::CONTENT)
        {
            let weak = o.downgrade();
            self.children_watch.set(item::watch(&shown_in(o, content), move |_, change| {
                if matches!(change, Change::Children)
                    && let Some(o) = weak.upgrade().filter(|o| !o.is_ending())
                    && o.state::<Self>().is_some_and(|c| c.ready.get())
                    && crate::scroll::is_ready(&o)
                {
                    o.announce(pane::CHILDREN)
                }
            }));
        }
    }
    fn padding(&self, o: &Obj) {
        for (slot, parent) in [
            (c::H_PADDING, c::PADDING),
            (c::V_PADDING, c::PADDING),
            (c::LEFT, c::H_PADDING),
            (c::RIGHT, c::H_PADDING),
            (c::TOP, c::V_PADDING),
            (c::BOTTOM, c::V_PADDING),
        ] {
            let mut value = o.num(parent);
            if self.written.get() & Self::bit(slot) == 0 && o.state::<crate::Styled>().is_some() {
                value = crate::style::padding(o, slot, value)
            }
            self.put(o, slot, value)
        }
    }
    /// What a pane's content would like, or else the only item in it.
    fn content_size(&self, o: &Obj, content: &Obj) -> (f64, f64) {
        let (w, h) = (content.num(i::IMPLICIT_WIDTH), content.num(i::IMPLICIT_HEIGHT));
        let Some(only) = item::only_child(content) else { return (w, h) };
        self.follow(o, &only);
        let or = |own, slot| if own == 0. { only.num(slot) } else { own };
        (or(w, i::IMPLICIT_WIDTH), or(h, i::IMPLICIT_HEIGHT))
    }
    /// Whether the item that came into the content, or left it, gives the pane another size. Most of many don't.
    fn is_resized(&self, o: &Obj) -> bool {
        let Some(content) = o.obj(c::CONTENT) else { return true };
        let (w, h) = self.content_size(o, &content);
        let differs = |s, size| self.explicit.get() & Self::bit(s) == 0 && o.binding(s).is_none() && o.num(s) != size;
        differs(pane::W, w) || differs(pane::H, h)
    }
    fn layout(&self, o: &Obj) {
        if self.busy.replace(true) {
            return;
        }
        if o.is_class(&GROUP_BOX) {
            use dux_quick::text::{TEXT, text};
            let label = o.obj(group_box::LABEL);
            if let Some(l) = &label
                && l.is_class(&TEXT)
                && self.own_label.get()
            {
                l.set(text::FONT, o.get(c::FONT));
                l.set(text::TEXT, o.get(group_box::TITLE));
            }
            o.set(group_box::LABEL_W, label.as_ref().map_or(0., |l| l.num(i::IMPLICIT_WIDTH)));
            o.set(group_box::LABEL_H, label.as_ref().map_or(0., |l| l.num(i::IMPLICIT_HEIGHT)));
        }
        o.set(c::MIRRORED, attached::mirrored(o));
        self.padding(o);
        let n = |s| o.num(s);
        let dx = n(c::LEFT) + n(c::RIGHT);
        let dy = n(c::TOP) + n(c::BOTTOM);
        let ix = n(c::LEFT_INSET) + n(c::RIGHT_INSET);
        let iy = n(c::TOP_INSET) + n(c::BOTTOM_INSET);
        let content = o.obj(c::CONTENT);
        let bg = o.obj(c::BACKGROUND);
        let (bw, bh, cw, ch) = sizes(o);
        if let Some(bg) = &bg
            && bg.is_class(&PART)
        {
            item::set_implicit_size(bg, bw, bh)
        }
        if let Some(part) = &content
            && part.is_class(&PART)
        {
            // The menu lays out its entries and supplies the content size itself.
            if !o.is_class(&crate::popup::MENU) {
                item::set_implicit_size(part, cw, ch)
            }
        }
        let implicit = |c: &Option<Obj>, s| c.as_ref().map_or(0., |child| child.num(s));
        let mut cw = implicit(&content, i::IMPLICIT_WIDTH);
        let mut ch = implicit(&content, i::IMPLICIT_HEIGHT);
        if o.is_class(&PANE) {
            if o.is_class(&crate::scroll::VIEW)
                && let Some(sizes) = crate::scroll::content_size(o)
            {
                (cw, ch) = sizes;
            } else if o.is_class(&crate::navigation::SWIPE) {
                // As large as its current page.
                let page = o.obj(crate::navigation::container::ITEM);
                if let Some(page) = &page {
                    self.follow(o, page)
                }
                (cw, ch) = (implicit(&page, i::IMPLICIT_WIDTH), implicit(&page, i::IMPLICIT_HEIGHT));
            } else if let Some(content) = &content {
                (cw, ch) = self.content_size(o, content)
            }
            self.put(o, pane::W, cw);
            self.put(o, pane::H, ch);
            cw = n(pane::W);
            ch = n(pane::H);
        }
        let bw = implicit(&bg, i::IMPLICIT_WIDTH);
        let bh = implicit(&bg, i::IMPLICIT_HEIGHT);
        o.set_together(&[
            (c::IMPLICIT_CONTENT_W, cw.into()),
            (c::IMPLICIT_CONTENT_H, ch.into()),
            (c::IMPLICIT_BG_W, bw.into()),
            (c::IMPLICIT_BG_H, bh.into()),
        ]);
        if crate::parts::styled(o) && o.is_class(&crate::ranges::SLIDER) && !o.is_class(&crate::ranges::DIAL) {
            let handle = o.obj(crate::ranges::slider::HANDLE);
            if o.flag(crate::ranges::slider::VERTICAL) {
                cw = cw.max(implicit(&handle, i::IMPLICIT_WIDTH))
            } else {
                ch = ch.max(implicit(&handle, i::IMPLICIT_HEIGHT))
            }
        }
        if crate::parts::styled(o) && o.is_class(&crate::combo::COMBO) {
            ch = ch.max(implicit(&o.obj(crate::combo::cb::INDICATOR), i::IMPLICIT_HEIGHT))
        }
        let (mut header, mut footer) = (0., 0.);
        let mut region_width: f64 = 0.;
        if let Some(regions) = regions(o) {
            for (region, height) in regions.iter().zip([&mut header, &mut footer]) {
                let shown = o.obj(region.item).filter(item::wants_visible);
                let wide = implicit(&shown, i::IMPLICIT_WIDTH);
                o.set(region.width, wide);
                o.set(region.height, implicit(&shown, i::IMPLICIT_HEIGHT));
                region_width = region_width.max(wide);
                *height = shown.map_or(0., |r| r.num(i::HEIGHT) + n(c::SPACING))
            }
        }
        if o.state::<crate::Styled>().is_some() {
            let mut width = (bw + ix).max(cw + dx).max(region_width);
            let mut height = (bh + iy).max(ch + dy + header + footer);
            if let Some(vertical) = crate::style::slider_vertical(o) {
                use crate::ranges::*;
                let handle = if o.is_class(&RANGE) {
                    o.group(range::FIRST).and_then(|n| n.obj(node::HANDLE))
                } else {
                    o.obj(slider::HANDLE)
                };
                if vertical {
                    width = width.max(implicit(&handle, i::IMPLICIT_WIDTH) + dx);
                } else {
                    height = height.max(implicit(&handle, i::IMPLICIT_HEIGHT) + dy);
                }
            }
            if o.is_class(&GROUP_BOX) {
                width = width.max(n(group_box::LABEL_W) + dx);
            }
            if o.is_class(&crate::buttons::ABSTRACT) {
                height = height.max(crate::parts::beside_label(o).1 + dy);
            }
            self.put(o, i::IMPLICIT_WIDTH, width);
            self.put(o, i::IMPLICIT_HEIGHT, height);
        }
        if self.own_label.get()
            && let Some(l) = o.obj(group_box::LABEL)
        {
            item::set_position(&l, dux_scene::Point::new(n(c::LEFT), 0.));
        }
        let (w, h) = (n(i::WIDTH), n(i::HEIGHT));
        let (aw, ah) = ((w - dx).max(0.), (h - dy).max(0.));
        o.set_together(&[(c::AVAILABLE_W, aw.into()), (c::AVAILABLE_H, ah.into())]);
        if let Some(bg) = bg {
            let r = Rect::new(n(c::LEFT_INSET), n(c::TOP_INSET), w - ix, h - iy);
            self.place_background(&bg, crate::style::background(o, r))
        }
        if o.is_class(&crate::scroll::BAR) {
            crate::scroll::layout(o);
        } else if o.is_class(&crate::popup::BOX) && basic(o, c::CONTENT) {
            crate::popup::arrange(o)
        } else if let Some(content) = content {
            self.place(1, &content, Rect::new(n(c::LEFT), n(c::TOP) + header, aw, (ah - header - footer).max(0.)))
        }
        for (at, region) in regions(o).iter().flatten().enumerate() {
            if let Some(r) = o.obj(region.item) {
                item::set_position(&r, dux_scene::Point::new(0., if at == 0 { 0. } else { h - r.num(i::HEIGHT) }));
                r.set(i::WIDTH, w);
            }
        }
        crate::parts::update(o);
        self.busy.set(false);
        item::update(o)
    }
}

class! {
    pub(crate) PART "BasicPart": ITEM, mod part {}
}

struct Region {
    item: Slot,
    width: Slot,
    height: Slot,
}

/// The header and the footer of a page or a dialog.
fn regions(o: &Obj) -> Option<[Region; 2]> {
    use crate::popup::{DIALOG, dialog};
    if o.is_class(&PAGE) {
        return Some([
            Region { item: page::HEADER, width: page::HEADER_W, height: page::HEADER_H },
            Region { item: page::FOOTER, width: page::FOOTER_W, height: page::FOOTER_H },
        ]);
    }
    o.is_class(&DIALOG).then_some([
        Region { item: dialog::HEADER, width: dialog::HEADER_W, height: dialog::HEADER_H },
        Region { item: dialog::FOOTER, width: dialog::FOOTER_W, height: dialog::FOOTER_H },
    ])
}

/// The style's own content item is a field only where something can be typed.
pub(crate) fn renew_field(o: &Obj) {
    if !basic(o, c::CONTENT) {
        return crate::editing::update_own(o);
    }
    let field = crate::editing::make_field(o);
    o.state::<Control>().unwrap().writing.set(Some(c::CONTENT));
    o.set(c::CONTENT, field);
    refresh(o)
}

pub(crate) fn basic(o: &Obj, slot: Slot) -> bool {
    o.obj(slot).is_some_and(|child| child.is_class(&PART) || child.is_class(&crate::popup::MENU_VIEW))
}

fn defaults(o: &Obj) {
    if crate::style::of(o) != crate::Style::Basic {
        return crate::style::defaults(o);
    }
    use crate::{buttons::*, navigation::CONTAINER, ranges::*, scroll::BAR};
    if o.is_class(&crate::popup::SEPARATOR) {
        o.set(c::PADDING, 2.);
    } else if o.is_class(&ABSTRACT) {
        o.set(c::PADDING, 6.);
        o.set(c::SPACING, 6.);
        if crate::style::delegate(o) && !o.is_class(&crate::popup::MENU_ITEM) {
            o.set(c::PADDING, 12.);
            let plain = o.is_class(&DELEGATE) && !o.is_class(&crate::delegates::SWIPE);
            o.set(c::SPACING, if plain { 8. } else { 12. })
        }
        if o.is_class(&DELAY) {
            o.set(c::SPACING, 0.)
        }
        if o.is_class(&crate::popup::BAR_ITEM) {
            o.set(c::LEFT, 12.);
            o.set(c::RIGHT, 16.)
        }
    } else if o.is_class(&SLIDER) && !o.is_class(&DIAL) || o.is_class(&RANGE) {
        o.set(c::PADDING, 6.)
    } else if o.is_class(&BAR) {
        o.set(c::PADDING, 2.)
    } else if o.is_class(&crate::navigation::TAB_BAR) {
        o.set(c::SPACING, 1.);
    } else if o.is_class(&crate::popup::BOX) {
        o.set(c::SPACING, 1.);
        o.set(c::PADDING, 12.);
    } else if o.is_class(&PANE)
        && !o.is_class(&TOOL_BAR)
        && !o.is_class(&CONTAINER)
        && !o.is_class(&PAGE)
        && !o.is_class(&crate::scroll::VIEW)
    {
        o.set(c::PADDING, 12.);
        if o.is_class(&GROUP_BOX) {
            o.set(c::SPACING, 6.)
        }
    }
}
fn sizes(o: &Obj) -> (f64, f64, f64, f64) {
    if o.is_class(&crate::delegates::TUMBLER) {
        return (60. + o.num(c::LEFT) + o.num(c::RIGHT), 200. + o.num(c::TOP) + o.num(c::BOTTOM), 0., 0.);
    }
    use crate::{buttons::*, combo::COMBO, ranges::*, scroll::BAR};
    if o.is_class(&ABSTRACT) {
        let mut w = 0.;
        let mut h = 0.;
        // Their label is a plain text, which is a line high when empty too.
        let label = o.is_class(&DELAY)
            || (o.is_class(&CHECK) || o.is_class(&RADIO) || o.is_class(&SWITCH)) && !crate::style::delegate(o);
        if let Some(engine) = dux_quick::host::text(o.engine())
            && (label || !o.string(b::TEXT).is_empty())
        {
            let font = o.get(c::FONT).as_font().unwrap_or_default();
            let size = engine.layout(&dux_scene::TextRequest::new(o.string(b::TEXT), (*font).clone())).size();
            w = size.w;
            h = size.h;
        }
        w += crate::parts::beside_label(o).0;
        if crate::style::of(o) != crate::Style::Basic {
            return crate::style::sizes(o, w, h);
        }
        let bg = if o.is_class(&crate::popup::MENU_ITEM) {
            200.
        } else if o.is_class(&TOOL) || o.is_class(&ROUND) || o.is_class(&crate::popup::BAR_ITEM) {
            40.
        } else if o.is_class(&BUTTON) || crate::style::delegate(o) {
            100.
        } else {
            0.
        };
        return (bg, 40., w, h);
    }
    if crate::style::of(o) != crate::Style::Basic {
        return crate::style::sizes(o, 0., 0.);
    }
    if o.is_class(&crate::popup::MENU) {
        (200., 40., 0., 0.)
    } else if o.is_class(&crate::popup::BOX) {
        let (width, height) = crate::popup::buttons_size(o);
        (0., 40., width, height)
    } else if o.is_class(&TOOL_BAR) {
        (0., 40., 0., 0.)
    } else if o.is_class(&crate::navigation::TAB_BAR) || o.is_class(&crate::popup::BAR) {
        let items = crate::navigation::items(o);
        let width = items.iter().map(|m| m.num(i::IMPLICIT_WIDTH)).sum::<f64>()
            + items.len().saturating_sub(1) as f64 * o.num(c::SPACING);
        let height = items.iter().map(|m| m.num(i::IMPLICIT_HEIGHT)).fold(0f64, f64::max);
        (0., if o.is_class(&crate::popup::BAR) { 40. } else { 0. }, width, height)
    } else if o.is_class(&crate::popup::SEPARATOR) {
        (0., 0., 188., 1.)
    } else if o.is_class(&DIAL) {
        (184., 184., 0., 0.)
    } else if o.is_class(&RANGE) || o.is_class(&SLIDER) {
        let vertical =
            if o.is_class(&RANGE) { o.num(range::ORIENTATION) == 2. } else { o.num(slider::ORIENTATION) == 2. };
        if vertical { (6., 200., 28., 0.) } else { (200., 6., 0., 28.) }
    } else if o.is_class(&PROGRESS) {
        (200., 6., 116., 6.)
    } else if o.is_class(&COMBO) {
        (140., 40., 0., line_height(o) + 12. - 2. * o.num(c::PADDING))
    } else if crate::ranges::is_spin(o) {
        (140., 40., 0., 26.)
    } else if o.is_class(&BAR) {
        let across = if o.is_class(&crate::scroll::INDICATOR) { 2. } else { 6. };
        (0., 0., across, across)
    } else {
        (0., 0., 0., 0.)
    }
}
pub(crate) fn line_height(o: &Obj) -> f64 {
    let font = o.get(c::FONT).as_font().unwrap_or_default();
    dux_quick::host::text(o.engine()).map_or(0., |t| t.metrics(&font).height.ceil())
}
pub(crate) fn locale(o: &Obj) -> Option<&inherited_locale::Kept> {
    Some(&o.state::<Control>()?.locale)
}
/// The item whose `data` is the `contentData` of a pane. The other kinds keep a list and show what they make of it.
fn body(o: &Obj) -> Option<Obj> {
    let other = [&crate::scroll::VIEW, &crate::navigation::CONTAINER, &crate::popup::MENU];
    if other.iter().any(|c| o.is_class(c)) { None } else { o.obj(c::CONTENT) }
}
/// The same for a finished pane. Until then its own list has what is declared.
fn finished(o: &Obj, s: Slot) -> Option<Obj> {
    let is = s == pane::DATA && o.is_class(&PANE) && o.state::<Control>()?.ready.get();
    if is { body(o) } else { None }
}
/// The `contentChildren` that someone saw before the control was completed.
pub(crate) fn take_early(o: &Obj) -> Option<Vec<Obj>> {
    o.state::<Control>()?.early.take()
}
/// What was declared is in its place, which only matters to who saw something else.
pub(crate) fn settle_children(o: &Obj) {
    if let Some(early) = take_early(o)
        && let Some(content) = o.obj(c::CONTENT)
        && item::children(&shown_in(o, content))[..] != early[..]
    {
        o.announce(pane::CHILDREN)
    }
}
/// The item whose children are the `contentChildren` of a pane that is no container.
fn shown_in(o: &Obj, content: Obj) -> Obj {
    let view = o.is_class(&crate::scroll::VIEW).then(|| crate::scroll::viewport_content(&content)).flatten();
    view.unwrap_or(content)
}
fn put_into(body: &Obj, part: &Obj) {
    if item::is_item(part) && !item::is_laid_out(part) {
        // A popup.
        item::set_parent_item(part, Some(body))
    }
    item::add_data(body, part)
}
pub(crate) fn refresh(o: &Obj) {
    if let Some(c) = o.state::<Control>().filter(|c| c.ready.get()) {
        c.layout(o)
    }
}
fn part_changed(o: &Obj, change: item::Change) {
    let others = [&crate::popup::MENU, &crate::popup::BOX, &crate::scroll::VIEW, &crate::navigation::SWIPE];
    if change == item::Change::Children
        && o.is_class(&PANE)
        && !others.iter().any(|kind| o.is_class(kind))
        && let Some(state) = o.state::<Control>().filter(|state| state.ready.get())
        && !state.is_resized(o)
    {
        return;
    }
    refresh(o)
}
impl Native for Control {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Basic);
        crate::input::install(o);
        item::inherits_font(o);
        if o.state::<crate::Styled>().is_some() {
            defaults(o)
        }
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if o.is_class(&GROUP_BOX) && s == group_box::LABEL {
            self.custom_label.set(true);
            self.own_label.set(false);
        }
        if s == c::HOVER_ENABLED {
            hovering::written(o)
        }
        if s == c::FONT {
            return inherited_font::filter(o, s, v);
        }
        if s == c::LOCALE {
            inherited_locale::write(o, Some(v));
            return None;
        }
        if crate::parts::slots(o).is_some_and(|(slot, _)| slot == s) {
            self.custom_part.set(true)
        }
        if self.writing.take() != Some(s)
            && (matches!(
                s,
                i::IMPLICIT_WIDTH | i::IMPLICIT_HEIGHT | c::CONTENT | c::BACKGROUND | c::TOP
                    ..=c::BOTTOM | c::H_PADDING | c::V_PADDING | c::TOP_INSET..=c::BOTTOM_INSET
            ) || o.is_class(&PANE) && matches!(s, pane::W | pane::H))
        {
            self.explicit.set(self.explicit.get() | Self::bit(s));
            self.written.set(self.written.get() | Self::bit(s))
        }
        Some(v)
    }
    fn reset(&self, o: &Obj, s: Slot) -> bool {
        if matches!(s, c::TOP..=c::BOTTOM | c::H_PADDING | c::V_PADDING) {
            self.explicit.set(self.explicit.get() & !Self::bit(s));
            self.padding(o);
            true
        } else if s == c::HOVER_ENABLED {
            hovering::reset(o);
            true
        } else if s == c::FONT {
            o.set(s, Value::Font(Rc::default()));
            true
        } else if s == c::LOCALE {
            inherited_locale::write(o, None);
            true
        } else if o.is_class(&PANE) && matches!(s, pane::W | pane::H) {
            self.explicit.set(self.explicit.get() & !Self::bit(s));
            self.put(o, s, 0.);
            self.layout(o);
            true
        } else {
            false
        }
    }
    fn changed(&self, o: &Obj, s: Slot, old: &Value) {
        if s == c::FOCUS_REASON {
            let seen = |v: &Value| dux_quick::focus::is_seen(v.number() as u32);
            if seen(old) != seen(&o.get(s)) {
                o.announce(c::VISUAL_FOCUS)
            }
        }
        if (s == i::PALETTE || s == c::FONT)
            && o.is_complete()
            && (o.is_class(&crate::combo::COMBO) || crate::ranges::is_spin(o))
        {
            crate::editing::update_own(o)
        }
        if s == i::PALETTE {
            item::update(o);
        }
        if s == c::HOVER_ENABLED {
            hovering::changed(o, s)
        }
        if s == c::FONT {
            inherited_font::changed(o)
        }
        if s == i::PARENT && o.is_complete() {
            hovering::inherit(o);
        }
        if s == i::PARENT {
            inherited_font::inherit(o);
            inherited_locale::update(o)
        }
        if crate::parts::slots(o).is_some_and(|(slot, _)| slot == s)
            || matches!(s, c::BACKGROUND | c::CONTENT)
            || regions(o).iter().flatten().any(|r| r.item == s)
            || o.is_class(&GROUP_BOX) && s == group_box::LABEL
        {
            if let Some(prev) = old.as_object()
                && item::parent_item(&prev).as_ref() == Some(o)
            {
                item::set_parent_item(&prev, None)
            }
            if let Some(part) = o.obj(s) {
                item::set_parent_item(&part, Some(o));
                inherited_font::placed(&part);
                if s == c::BACKGROUND && part.num(i::Z) == 0. {
                    part.set(i::Z, -1.)
                }
                if s == c::CONTENT && crate::ranges::is_spin(o) {
                    part.set(i::ACTIVE_FOCUS_ON_TAB, true)
                }
                let sized = o.is_class(&PAGE) && s >= page::HEADER
                    || o.is_class(&crate::buttons::ABSTRACT) && s == crate::buttons::b::INDICATOR
                    || o.is_class(&crate::combo::COMBO) && s == crate::combo::cb::INDICATOR;
                item::watch_part(&part, o, s, sized, part_changed);
            }
            if s == c::CONTENT {
                self.tell_children(o, old.as_object());
                if self.children_watch.get() != 0 && self.ready.get() && crate::scroll::is_ready(o) {
                    o.announce(pane::CHILDREN)
                }
            }
            if s == c::CONTENT && (o.is_class(&crate::combo::COMBO) || crate::ranges::is_spin(o)) {
                crate::editing::follow(o)
            }
        }
        if o.is_complete()
            && (crate::parts::slots(o).is_some_and(|(slot, _)| slot == s)
                || o.is_class(&crate::ranges::SLIDER)
                    && matches!(s, crate::ranges::value::VISUAL | crate::ranges::slider::VERTICAL))
        {
            crate::parts::update(o);
        }
        let sized = matches!(s, i::WIDTH | i::HEIGHT);
        if s == c::BACKGROUND {
            self.given.take();
        }
        if sized || s == c::BACKGROUND || (c::TOP_INSET..=c::BOTTOM_INSET).contains(&s) {
            self.placed[0].set(None)
        }
        if sized || s == c::CONTENT || (c::TOP..=c::BOTTOM).contains(&s) {
            self.placed[1].set(None)
        }
        // A popup can already have an explicit content item while its
        // delegates are completing. Size it without requesting deferred parts.
        if !o.is_complete()
            && o.is_class(&crate::popup::POPUP)
            && (sized
                || matches!(
                    s,
                    c::CONTENT | c::PADDING | c::H_PADDING | c::V_PADDING | c::LEFT | c::RIGHT | c::TOP | c::BOTTOM
                ))
            && let Some(content) = o.stored_obj(c::CONTENT)
            && !self.busy.replace(true)
        {
            self.padding(o);
            let x = o.stored_num(c::LEFT);
            let y = o.stored_num(c::TOP);
            let w = (o.stored_num(i::WIDTH) - x - o.stored_num(c::RIGHT)).max(0.);
            let h = (o.stored_num(i::HEIGHT) - y - o.stored_num(c::BOTTOM)).max(0.);
            self.place(1, &content, Rect::new(x, y, w, h));
            self.busy.set(false);
        }
        // What the pointer and the focus do to a control changes its looks, not its size.
        if (c::FOCUS_REASON..=c::WHEEL).contains(&s) {
            if o.is_complete() {
                item::update(o)
            }
            return;
        }
        // A container lays itself out where that depends on its items, and a view has the size of its page before anybody
        // hears that there is another.
        if o.is_class(&crate::navigation::CONTAINER)
            && (crate::navigation::container::COUNT..=crate::navigation::container::MODEL).contains(&s)
            && !(s == crate::navigation::container::ITEM && o.is_class(&crate::navigation::SWIPE))
        {
            return;
        }
        if o.is_complete()
            && (matches!(s, i::WIDTH | i::HEIGHT | i::ACTIVE_FOCUS)
                || s >= c::FONT && s < CONTROL.slot_count()
                || o.is_class(&PANE) && s >= pane::W
                || o.is_class(&crate::buttons::ABSTRACT)
                    && matches!(s, crate::buttons::b::TEXT | crate::buttons::b::INDICATOR)
                || crate::style::pads(o, s))
        {
            self.layout(o)
        }
    }
    fn append(&self, o: &Obj, s: Slot, part: &Obj) -> bool {
        if s == pane::CHILDREN && o.is_class(&PANE) {
            match o.obj(c::CONTENT).filter(|_| self.ready.get()) {
                Some(content) => item::set_parent_item(part, Some(&shown_in(o, content))),
                None => {
                    if let Value::List(data) = o.stored_list(pane::DATA) {
                        data.push(part.clone())
                    }
                }
            }
            return true;
        }
        finished(o, s).is_some_and(|body| {
            put_into(&body, part);
            true
        })
    }
    fn list_cleared(&self, o: &Obj, s: Slot, _: &[Obj]) {
        if let Some(body) = finished(o, s) {
            body.objects(i::DATA).iter().for_each(|part| item::take_data(&body, part))
        }
        if s == pane::CHILDREN
            && self.ready.get()
            && o.is_class(&PANE)
            && !o.is_class(&crate::navigation::CONTAINER)
            && let Some(content) = o.obj(c::CONTENT)
        {
            item::children(&shown_in(o, content)).iter().for_each(|part| item::set_parent_item(part, None))
        }
    }
    fn read(&self, o: &Obj, s: Slot) -> Value {
        if o.is_class(&PANE) && s == pane::DATA {
            return finished(o, s).map_or_else(|| o.stored_list(s), |body| body.get(i::DATA));
        }
        if s == c::VISUAL_FOCUS {
            return crate::input::has_visual_focus(o).into();
        }
        if s == c::LOCALE {
            return inherited_locale::read(o);
        }
        if o.is_class(&PANE) && s == pane::CHILDREN {
            if o.is_class(&crate::navigation::CONTAINER) {
                if !self.ready.get() {
                    let all = crate::navigation::items(o);
                    self.early.replace(Some(all.clone()));
                    return Value::List(ObjList::copied(o, s, all));
                }
                // Whoever reads it now depends on them.
                let _all = o.get(pane::DATA);
                return Value::List(ObjList::late(o, s, &crate::navigation::CHILDREN));
            }
            if self.children_watch.get() == 0 && o.is_read(s) {
                self.tell_children(o, None)
            }
            let shown = o.obj(c::CONTENT).map(|c| shown_in(o, c));
            if let Some(shown) = shown.as_ref().filter(|_| self.ready.get() && crate::scroll::is_ready(o)) {
                return shown.get(i::CHILDREN);
            }
            // What is declared goes there at the end.
            let mut all = shown.map_or_else(Vec::new, |shown| item::children(&shown).to_vec());
            all.extend(o.objects(pane::DATA).into_iter().filter(item::is_laid_out));
            self.early.replace(Some(all.clone()));
            return Value::List(ObjList::copied(o, s, all));
        }
        Value::Undefined
    }
    fn listened(&self, o: &Obj, signal: SigId, _: bool) {
        if o.is_class(&PANE) && signal == SigId::changed(pane::CHILDREN) {
            self.tell_children(o, o.obj(c::CONTENT))
        }
    }
    fn make_default(&self, o: &Obj, s: Slot) {
        if s == c::CONTENT && o.is_class(&crate::scroll::VIEW) {
            return;
        }
        if matches!(s, c::CONTENT | c::BACKGROUND) && !is_bare(o) {
            self.default_part(o, s)
        }
        if o.is_class(&GROUP_BOX) && s == group_box::LABEL {
            self.default_label(o)
        }
        if crate::parts::slots(o).is_some_and(|(slot, _)| slot == s) {
            crate::parts::install(o)
        }
    }
    fn complete(&self, o: &Obj) {
        inherited_font::inherit(o);
        if o.is_class(&GROUP_BOX) {
            self.default_label(o)
        }
        hovering::inherit(o);
        if !self.custom_part.get() {
            crate::parts::install(o)
        }
        for slot in [c::CONTENT, c::BACKGROUND] {
            // ScrollView supplies its own Flickable. A temporary BasicPart
            // would expose the wrong type to bindings on contentItem.
            if slot == c::CONTENT && o.is_class(&crate::scroll::VIEW)
                || is_bare(o)
                || crate::style::omit_part(o, slot)
                || crate::parts::styled(o)
                    && (slot == c::BACKGROUND
                        && (crate::parts::checkable(o) && !crate::style::delegate(o)
                            || o.is_class(&crate::popup::SEPARATOR)
                            || o.is_class(&crate::scroll::VIEW)
                            || o.is_class(&crate::navigation::SPLIT)
                            || o.is_class(&crate::navigation::SWIPE))
                        || slot == c::CONTENT && o.is_class(&crate::ranges::SLIDER))
            {
                continue;
            }
            self.default_part(o, slot)
        }
        if o.is_class(&PANE)
            && let Value::List(list) = o.get(pane::DATA)
        {
            let body = body(o);
            for part in list.to_vec() {
                match &body {
                    Some(body) => put_into(body, &part),
                    None if item::is_item(&part) => item::set_parent_item(&part, o.obj(c::CONTENT).as_ref()),
                    None => {}
                }
                if item::is_item(&part) {
                    inherited_font::placed(&part)
                }
            }
            if body.is_some() {
                let _moved = list.edit(std::mem::take);
            }
        }
        crate::parts::order(o);
        self.placed.iter().for_each(|p| p.set(None));
        self.ready.set(true);
        if !o.is_class(&crate::scroll::VIEW) && !o.is_class(&crate::navigation::CONTAINER) {
            settle_children(o)
        }
        self.layout(o)
    }
}
pub(crate) fn rect(list: &mut DisplayList, rect: Rect, radius: f64, rgb: u32) {
    let color = Color::from_rgb(rgb);
    list.cmds.push(Cmd::from(RectCmd {
        rect,
        radii: [radius; 4],
        fill: Paint::Solid(color),
        border: 0.,
        border_color: color,
        antialias: true,
    }))
}
struct Basic;
impl item::Visual for Basic {
    fn polish(&self, o: &Obj) {
        refresh(o)
    }
    fn mirrored(&self, o: &Obj) {
        if o.flag(c::MIRRORED) != attached::mirrored(o) {
            refresh(o)
        }
    }
    fn paint(&self, o: &Obj, list: &mut DisplayList) {
        if crate::style::of(o) != crate::Style::Basic {
            return crate::skin::paint(o, list);
        }
        use crate::{
            combo::{COMBO, cb},
            ranges::spin,
            scroll::BAR,
            skin::{palette, solid},
        };
        if crate::skin::basic_menu(o, list) {
            return;
        }
        crate::buttons::paint(o, list);
        if o.is_class(&BAR) {
            return crate::skin::scroll_bar(o, list);
        }
        if crate::ranges::is_spin(o) || o.is_class(&COMBO) {
            let spin = crate::ranges::is_spin(o);
            let w = o.num(i::WIDTH);
            let h = o.num(i::HEIGHT);
            if basic(o, c::BACKGROUND) {
                solid(list, item::local_rect(o), 2., palette(o, "button"));
                if spin {
                    solid(list, Rect::new(40., 1., (w - 80.).max(0.), (h - 2.).max(0.)), 0., palette(o, "base"))
                }
            }
            if (basic(o, c::CONTENT) || crate::editing::is_own_field(o))
                && let Some(engine) = dux_quick::host::text(o.engine())
            {
                let label = o.string(if spin { spin::DISPLAY } else { cb::DISPLAY });
                let font = o.get(c::FONT).as_font().unwrap_or_default();
                let mut draw = |text: Rc<str>, x: f64| {
                    let layout = engine.layout(&dux_scene::TextRequest::new(text, (*font).clone()));
                    let size = layout.size();
                    let origin = dux_scene::Point::new(x - size.w / 2., (h - size.h) / 2.);
                    list.cmds.push(Cmd::from(dux_scene::TextCmd {
                        layout,
                        origin,
                        color: palette(o, "text"),
                        style: Default::default(),
                        render: Default::default(),
                        selection: None,
                    }))
                };
                if spin {
                    draw("−".into(), 20.);
                    draw("+".into(), w - 20.)
                } else {
                    draw("▾".into(), w - 20.)
                }
                if !basic(o, c::CONTENT) {
                    return;
                }
                draw(label, o.num(c::LEFT) + o.num(c::AVAILABLE_W) / 2.)
            }
        }
        if basic(o, c::BACKGROUND) || o.is_class(&crate::ranges::PROGRESS) {
            crate::ranges::paint(o, list)
        }
        if basic(o, c::BACKGROUND) && o.is_class(&PANE) {
            let border = if o.is_class(&crate::popup::POPUP) { 1. } else { 0. };
            let mut within = item::local_rect(o);
            // The border of the dialog around it stays in sight.
            if o.is_class(&crate::popup::BOX) {
                within = Rect::new(1., 1., within.w - 2., within.h - 2.)
            }
            crate::skin::panel(list, within, 0., Paint::Solid(palette(o, "base")), border, palette(o, "dark"))
        }
    }
}
