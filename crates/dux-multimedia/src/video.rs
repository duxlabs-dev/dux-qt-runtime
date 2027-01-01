use super::*;
use crate::session::Look;
use dux_quick::item::{self, Visual, item as base};
use std::time::{Duration, Instant};

use dux_scene::{Affine, Clip, Cmd, Color, DisplayList, ImageCmd, Rect, Sampling, TextureSource};

class! {
    pub OUTPUT "VideoOutput":item::ITEM,mod video{
        state: |_|Rc::new(Surface::default());
        props{
            MODE "fillMode":Ty::Enum("FillMode")=>Def::Num(1.);
            POLICY "endOfStreamPolicy":Ty::Enum("EndOfStreamPolicy");
            ANGLE "orientation":Ty::Int;
            MIRROR "mirrored":Ty::Bool;
            SOURCE "sourceRect":Ty::Rect,flag::READONLY;
            CONTENT "contentRect":Ty::Rect,flag::READONLY;
            SINK "videoSink":Ty::Object(""),flag::CONSTANT|flag::READONLY;
        }
        methods{"clearOutput"=>|o,_|{blank(o);Ok(Value::Undefined)};}
        enums{"FillMode"{Stretch=0,PreserveAspectFit=1,PreserveAspectCrop=2} "EndOfStreamPolicy"{ClearOutput=0,KeepLastFrame=1}}
    }
}
use self::video::*;
/// The size of a picture, and where it is.
type Shown = ((u32, u32), TextureSource);
/// The surface of a player while outputs show what is on it. Once none does, its picture isn't kept: what a GPU has of it
/// keeps that from going.
pub struct Screen(pub Rc<dyn dux_scene::VideoSurface>);
impl Screen {
    pub fn is_on(&self, surface: &Rc<dyn dux_scene::VideoSurface>) -> bool {
        Rc::ptr_eq(&self.0, surface)
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        self.0.clear()
    }
}
#[derive(Default)]
struct Surface {
    shown: RefCell<Option<Shown>>,
    look: Cell<Look>,
    /// Since when a picture is here that wasn't drawn yet.
    fresh: Cell<Option<Instant>>,
    /// The player that has more of them.
    follows: RefCell<Option<WeakObj>>,
    /// Draws the decoder's own memory, where the platform can.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    native: RefCell<Option<Rc<Screen>>>,
}
fn copied(p: Pixels) -> Shown {
    ((p.width, p.height), TextureSource::Pixels(Rc::new(p)))
}
impl Surface {
    /// Puts it on the surface of the player that it is from, which is kept for as long as it shows that.
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    fn take(&self, p: Picture, _: Option<Rc<Screen>>) -> Option<Shown> {
        Some(copied(p.0))
    }
    #[cfg(target_os = "linux")]
    fn take(&self, p: Picture, on: Option<Rc<Screen>>) -> Option<Shown> {
        let (size, p): (_, Box<dyn std::any::Any>) = match p {
            Picture::Pixels(p) => {
                // What is on it was the picture before.
                self.native.take();
                return Some(copied(p));
            }
            Picture::Memory(p) => (p.size, Box::new(p)),
            Picture::Filled(p) => (p.size, p.picture),
        };
        let s = on.filter(|s| s.0.show(p))?;
        let source = TextureSource::External(s.0.texture());
        self.native.replace(Some(s));
        Some((size, source))
    }
    #[cfg(target_os = "macos")]
    fn take(&self, p: Picture, on: Option<Rc<Screen>>) -> Option<Shown> {
        let Some(s) = on.filter(|s| s.0.show(p.native())) else {
            let copied = p.pixels().map(copied)?;
            self.native.take();
            return Some(copied);
        };
        let source = TextureSource::External(s.0.texture());
        self.native.replace(Some(s));
        Some((p.size(), source))
    }
}
/// What isn't drawn by then is out of sight, and pictures go by as if it was.
const UNSEEN: Duration = Duration::from_millis(100);

/// Whether the picture that an output has is seen.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    Already,
    Soon,
    Never,
}
pub fn seen(o: &Obj) -> Seen {
    match o.state::<Surface>().and_then(|s| s.fresh.get()) {
        None => Seen::Already,
        Some(since) if since.elapsed() < UNSEEN => Seen::Soon,
        Some(_) => Seen::Never,
    }
}
/// Has the player go on once the picture that comes or is there is drawn.
pub fn follow(o: &Obj, player: &Obj) {
    if let Some(s) = o.state::<Surface>() {
        s.follows.replace(Some(player.downgrade()));
    }
}
/// What draws pictures where the decoder wrote them, if the platform can.
pub fn surface(o: &Obj) -> Option<Rc<dyn dux_scene::VideoSurface>> {
    dux_quick::host::platform(o.engine()).and_then(|p| p.video_surface())
}
fn rotated(o: &Obj) -> bool {
    let own = o.state::<Surface>().map_or(0, |s| s.look.get().angle);
    (o.num(ANGLE) as i32 + own).rem_euclid(180) == 90
}
/// False if it can neither be drawn nor copied. The one before stays then.
pub fn show(o: &Obj, (p, look): (Picture, Look), on: Option<Rc<Screen>>) -> bool {
    let Some(s) = o.state::<Surface>() else { return true };
    let shown = s.take(p, on);
    let done = shown.is_some();
    if done {
        put(o, s, shown, look)
    }
    done
}
fn put(o: &Obj, s: &Surface, shown: Option<Shown>, look: Look) {
    let size = shown.as_ref().map_or_else(Rect::default, |(size, _)| {
        let (w, h) = look.size(*size);
        Rect::new(0., 0., w.into(), h.into())
    });
    s.fresh.set(shown.is_some().then(Instant::now));
    s.shown.replace(shown);
    let turned = s.look.replace(look) != look;
    o.set(SOURCE, Value::rect(size));
    if turned {
        fit(o, true)
    }
    item::update(o)
}
fn blank(o: &Obj) {
    let Some(s) = o.state::<Surface>() else { return };
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    s.native.take();
    put(o, s, None, Look::default())
}
pub fn clear(o: &Obj) {
    if o.is_class(&OUTPUT) && o.num(POLICY) == 0. {
        blank(o)
    }
}
impl Native for Surface {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Draw);
        let sink = Obj::of(o.engine(), &dux_engine::builtin::QT_OBJECT);
        sink.set_parent(Some(o));
        o.set(SINK, sink);
    }
    fn filter(&self, _: &Obj, s: Slot, v: Value) -> Option<Value> {
        if s == ANGLE && v.number() % 90. != 0. {
            return None;
        }
        Some(v)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if matches!(s, SOURCE | ANGLE | MODE | base::WIDTH | base::HEIGHT) {
            fit(o, matches!(s, SOURCE | ANGLE))
        } else if s == MIRROR {
            item::update(o)
        }
    }
    /// What still refers to it doesn't keep the picture.
    fn leaving(&self, _: &Obj) {
        self.shown.take();
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        self.native.take();
    }
}
/// Places the picture. `resized` when it has another size, or is turned another way.
fn fit(o: &Obj, resized: bool) {
    let Value::Rect(src) = o.get(SOURCE) else { return };
    let (w, h) = if rotated(o) { (src.h, src.w) } else { (src.w, src.h) };
    if resized {
        item::set_implicit_size(o, w, h)
    }
    let r = item::local_rect(o);
    let d = if w > 0. && h > 0. && o.num(MODE) != 0. {
        let (x, y) = (r.w / w, r.h / h);
        let scale = if o.num(MODE) == 1. { x.min(y) } else { x.max(y) };
        Rect::new((r.w - w * scale) / 2., (r.h - h * scale) / 2., w * scale, h * scale)
    } else {
        r
    };
    o.set(CONTENT, Value::rect(d));
    item::update(o)
}
/// Clockwise, and then mirrored.
fn turn(mirrored: bool, angle: f64) -> Affine {
    Affine::scale(if mirrored { -1. } else { 1. }, 1.).then_inner(Affine::rotate(angle))
}
struct Draw;
impl Visual for Draw {
    fn paint(&self, o: &Obj, l: &mut DisplayList) {
        let s = o.state::<Surface>().unwrap();
        s.fresh.set(None);
        if let Some(player) = s.follows.take() {
            o.engine().later(move || {
                if let Some(player) = player.upgrade() {
                    player::next(&player)
                }
            })
        }
        let Some((size, source)) = s.shown.borrow().clone() else { return };
        let (look, Value::Rect(d)) = (s.look.get(), o.get(CONTENT)) else { return };
        if d.is_empty() {
            return;
        }
        let (w, h) = if rotated(o) { (d.h, d.w) } else { (d.w, d.h) };
        let transform = Affine::translate(d.x + d.w / 2., d.y + d.h / 2.)
            .then_inner(turn(o.flag(MIRROR), o.num(ANGLE)))
            .then_inner(turn(look.mirrored, look.angle.into()));
        l.cmds.push(Cmd::PushClip(Clip { rect: item::local_rect(o), radii: [0.; 4] }));
        l.cmds.push(Cmd::Save { transform, opacity: 1. });
        l.cmds.push(Cmd::from(ImageCmd {
            source,
            src: Rect::new(0., 0., size.0.into(), size.1.into()),
            dst: Rect::new(-w / 2., -h / 2., w, h),
            radii: [0.; 4],
            sampling: Sampling::default(),
            tint: Color::WHITE,
        }));
        l.cmds.push(Cmd::Restore);
        l.cmds.push(Cmd::PopClip);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::platform::Filled;
    use dux_scene::{Dmabuf, DmabufPlane, Planar, VideoMemory, VideoSurface, YuvMatrix};

    /// Takes so many pictures.
    struct Takes(Cell<u32>);
    impl VideoSurface for Takes {
        fn texture(&self) -> u64 {
            5
        }
        fn show(&self, picture: Box<dyn std::any::Any>) -> bool {
            assert!(picture.is::<Dmabuf>() || picture.is::<&str>());
            let left = self.0.get();
            self.0.set(left.saturating_sub(1));
            left > 0
        }
    }

    struct Nothing;
    impl VideoMemory for Nothing {
        fn fill(&self, _: &Planar) -> Option<Box<dyn std::any::Any + Send>> {
            None
        }
    }

    fn memory(lease: &Arc<()>) -> Picture {
        let plane = || DmabufPlane { file: std::fs::File::open("/dev/null").unwrap().into(), offset: 0, stride: 8 };
        Picture::Memory(Dmabuf {
            size: (8, 4),
            ten_bits: false,
            modifier: 0,
            planes: [plane(), plane()],
            matrix: YuvMatrix::Bt709,
            full_range: false,
            hdr: None,
            device: None,
            lease: Box::new(lease.clone()),
        })
    }

    #[test]
    fn turned_pictures_stand_upright() {
        // Where the corner at the top left goes, right and down of the middle.
        let corner = |a: Affine| {
            let p = a.map(dux_scene::Point { x: -1., y: -1. });
            (p.x.round(), p.y.round())
        };
        assert_eq!([0., 90., 180., 270.].map(|a| corner(turn(false, a))), [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)]);
        assert_eq!([0., 90.].map(|a| corner(turn(true, a))), [(1., -1.), (-1., -1.)]);
        // The output's own angle comes on top.
        assert_eq!(corner(turn(false, 90.).then_inner(turn(false, 90.))), (1., 1.));
    }

    #[test]
    fn a_refused_picture_goes_back_and_pixels_take_over() {
        let (s, lease) = (Surface::default(), Arc::new(()));
        let one = Rc::new(Screen(Rc::new(Takes(Cell::new(1)))));
        let shown = s.take(memory(&lease), Some(one.clone()));
        assert!(matches!(shown, Some(((8, 4), TextureSource::External(5)))));
        assert!(s.take(memory(&lease), Some(one.clone())).is_none());
        assert_eq!(Arc::strong_count(&lease), 1, "the decoder has both back");
        let pixels = Pixels { width: 2, height: 1, rgba: vec![255; 8].into() };
        let shown = s.take(Picture::Pixels(pixels), Some(one.clone()));
        assert!(matches!(shown, Some(((2, 1), TextureSource::Pixels(_)))));
        assert_eq!(Rc::strong_count(&one), 1, "nothing keeps what was on the surface");
        assert!(s.take(memory(&lease), None).is_none());
        let filled = Filled { size: (6, 2), picture: Box::new("planes"), by: Arc::new(Nothing) };
        let shown = s.take(Picture::Filled(filled), Some(Rc::new(Screen(Rc::new(Takes(Cell::new(1)))))));
        assert!(matches!(shown, Some(((6, 2), TextureSource::External(5)))));
    }
}
