use dux_quick::{drag, image::decode_icon};
use dux_scene::TextureSource;
use dux_scene::{Affine, Cmd, Color, DisplayList, DragSpec, Frame, ImageCmd, Pixels, Point, Rect, Sampling, Size};
use rune::drag_out::{DragImage, DragItem, DragOutStart, DragOutcome};

use super::input::ACTIONS;
use super::*;

impl<S: View> Mount<S> {
    /// Lets the desktop carry what an element with `drag_out` or a text field gives away.
    pub(super) fn give_away(&self, o: &Obj, start: DragOutStart) {
        if !start.item.promises().is_empty() {
            o.warn("A promised file can't be dragged out of a native view");
        }
        let (image, origin) = picture(o, &start).map_or((None, start.press), |(image, at)| (Some(Rc::new(image)), at));
        let hot_spot = Point::new((start.press.0 - origin.0).into(), (start.press.1 - origin.1).into());
        let what = DragSpec { data: data(&start.item), image, hot_spot, actions: actions(&start.item) };
        let owner = o.downgrade();
        drag::give(o, what, move |action| {
            if let Some(o) = owner.upgrade() {
                Self::of(&o).drag_ended(&o, start.path, action);
            }
        });
    }

    fn drag_ended(&self, o: &Obj, path: String, action: u32) {
        let outcome = match action {
            1 => DragOutcome::Copied,
            2 => DragOutcome::Moved,
            4 => DragOutcome::Linked,
            0x8002 => DragOutcome::MovedInferred,
            _ => DragOutcome::Cancelled,
        };
        self.with_tree(o, |tree| tree.dispatch(|rt, _| rt.drag_end_sink().borrow_mut().push((path, outcome))));
        self.schedule(o);
    }
}

fn actions(item: &DragItem) -> u32 {
    ACTIONS.into_iter().filter(|(_, operation)| item.offers(*operation)).fold(0, |all, (action, _)| all | action)
}

fn data(item: &DragItem) -> Vec<(String, Vec<u8>)> {
    let mut urls: Vec<_> = item.paths().iter().map(|path| url(path)).collect();
    urls.extend(item.url_str().map(str::to_owned));
    let text = item.plain_text().or(item.url_str()).map(|text| text.as_bytes().to_vec());
    let urls = (!urls.is_empty()).then(|| urls.iter().flat_map(|url| [url, "\r\n"]).collect::<String>().into_bytes());
    let known = [("text/uri-list", urls), ("text/plain", text), ("image/png", item.png_data().map(<[u8]>::to_vec))];
    let mut data: Vec<_> = item.custom_data().map(|(mime, bytes)| (mime.to_owned(), bytes.to_vec())).collect();
    for (mime, bytes) in known {
        if let Some(bytes) = bytes.filter(|_| item.data_for(mime).is_none()) {
            data.push((mime.to_owned(), bytes));
        }
    }
    data
}

fn url(path: &std::path::Path) -> String {
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || b"/-._~:%".contains(&byte);
    let escape = |byte: u8| if is_plain(byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") };
    crate::url_of(path).bytes().map(escape).collect()
}

/// The app's own image, or the element as it is drawn, and where that starts in the view.
fn picture(o: &Obj, start: &DragOutStart) -> Option<(Pixels, (f32, f32))> {
    let (drawn, at) = match start.item.drag_image() {
        Some(image) => own_picture(o, image, start)?,
        None => {
            let [x, y, ..] = start.rect;
            let transform = Affine::translate((-x).into(), (-y).into());
            (vec![Cmd::Save { transform, opacity: 1. }, Cmd::List(item::tree(o)), Cmd::Restore], start.rect)
        }
    };
    let scale = scene::of(o)?.scale();
    let size = Size::new((f64::from(at[2]) * scale).round(), (f64::from(at[3]) * scale).round());
    if size.w < 1. || size.h < 1. {
        return None;
    }
    let mut cmds = vec![Cmd::Save { transform: Affine::scale(scale, scale), opacity: 1. }];
    cmds.extend(drawn);
    cmds.push(Cmd::Restore);
    let clear = start.item.backing().map_or(Color::TRANSPARENT, |backing| {
        let [r, g, b, a] = backing.premul_srgb(1.);
        Color { r, g, b, a }
    });
    let frame = Frame { list: Rc::new(DisplayList { cmds }), size, clear };
    let pixels = host::platform(o.engine())?.render(&frame, 1.).map_err(|why| o.warn(&why)).ok()?;
    Some((pixels, (at[0], at[1])))
}

fn own_picture(o: &Obj, image: &DragImage, start: &DragOutStart) -> Option<(Vec<Cmd>, [f32; 4])> {
    let pixels = decode_icon(image.png_data(), None, u32::MAX, u32::MAX);
    let pixels = pixels.map_err(|why| o.warn(&format!("the drag image can't be read: {why}"))).ok()?;
    let at = image.frame(start.bounds, start.press, (pixels.width as f32, pixels.height as f32));
    let cmd = ImageCmd {
        src: Rect::new(0., 0., pixels.width.into(), pixels.height.into()),
        dst: Rect::new(0., 0., at[2].into(), at[3].into()),
        source: TextureSource::Pixels(Rc::new(pixels)),
        radii: [0.; 4],
        sampling: Sampling::default(),
        tint: Color::WHITE,
    };
    Some((vec![cmd.into()], at))
}
