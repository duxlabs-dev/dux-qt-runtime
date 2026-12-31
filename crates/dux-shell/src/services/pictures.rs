//! Keep pixels alive only while a notification or tray item refers to them.
use super::*;
use crate::icon::{self, Icons};
use dux_quick::image::{ImageData, ImageProvider, ImageReply, decode_icon, forget};
use dux_scene::{Pixels, Size};
use dux_services::icons::{IconRequest, URL_PREFIX};
use dux_services::pictures::Picture;
use dux_services::quantizer::Image;
use dux_services::tray::{IconSource, draw_icon};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

enum Source {
    Pixels(Picture),
    Png(Arc<Vec<u8>>),
    /// The theme is that of the time the icon was set, as in the original.
    Tray(IconSource, Option<IconSource>, Option<Arc<Icons>>),
}
#[derive(Default)]
struct Pictures(Mutex<BTreeMap<String, Arc<Source>>>);
impl ImageProvider for Pictures {
    fn request(&self, id: &str, size: Size, scale: f64, done: ImageReply) {
        let source = self.0.lock().unwrap().get(id).cloned();
        let picture = source.ok_or("Image is no longer available").and_then(|s| s.draw(size, scale));
        done(picture.map(ImageData::Pixels).map_err(Into::into))
    }
}
impl Source {
    // Theme lookup, file reads and compositing all run on the image worker.
    fn draw(&self, size: Size, scale: f64) -> Result<Pixels, &'static str> {
        let limit = |v: f64| (v.max(0.) * scale).round() as u32;
        let (w, h) = (limit(size.w), limit(size.h));
        Ok(match self {
            Self::Pixels(p) => pixels_of(p.clone().fit(w, h)),
            Self::Png(data) => {
                let limit = |v| if v == 0 { u32::MAX } else { v };
                decode_icon(data, None, limit(w), limit(h)).map_err(|_| "Invalid image data")?
            }
            Self::Tray(base, overlay, icons) => {
                let (w, h, factor) = icon::target(size, scale);
                let theme = |url: &str, w, h| {
                    let p =
                        icons.as_ref()?.draw(&IconRequest::parse(url.trim_start_matches(URL_PREFIX)), w, h, factor)?;
                    Some(Picture { width: p.width, height: p.height, rgba: p.rgba.into_vec() })
                };
                draw_icon(base, overlay.as_ref(), (w, h), &theme).map_or_else(|| icon::missing(w, h), pixels_of)
            }
        })
    }
}
fn pixels_of(p: Picture) -> Pixels {
    Pixels { width: p.width, height: p.height, rgba: p.rgba.into() }
}
pub(super) fn pixels(o: &Obj, slot: Slot, p: &Image) -> String {
    store(o, slot, Source::Pixels(p.into()))
}
pub(super) fn png(o: &Obj, slot: Slot, data: Arc<Vec<u8>>) -> String {
    store(o, slot, Source::Png(data))
}
pub(super) fn tray(o: &Obj, slot: Slot, base: IconSource, overlay: Option<IconSource>) -> String {
    let icons = o.engine().provided::<Arc<Icons>>().map(|i| (*i).clone());
    store(o, slot, Source::Tray(base, overlay, icons))
}
pub(super) fn clear(o: &Obj, slot: Slot) {
    let Some(cleanup) = o.attached_if(&CLEANUP) else { return };
    let Some(id) = cleanup.state::<Cleanup>().unwrap().0.borrow_mut().remove(&slot) else { return };
    if let Some(pics) = o.engine().provided::<Arc<Pictures>>() {
        pics.0.lock().unwrap().remove(&id);
        forget(&url(&id));
    }
}
fn store(o: &Obj, slot: Slot, source: Source) -> String {
    let e = o.engine();
    let pics = e.provided_or(|| {
        let pics = Arc::new(Pictures::default());
        dux_quick::image::add_image_provider(e, "qsimage", pics.clone());
        pics
    });
    let id = e.next_id().to_string();
    let mut store = pics.0.lock().unwrap();
    if let Some(old) = o.attached(&CLEANUP).state::<Cleanup>().unwrap().0.borrow_mut().insert(slot, id.clone()) {
        store.remove(&old);
        forget(&url(&old));
    }
    store.insert(id.clone(), Arc::new(source));
    url(&id)
}
fn url(id: &str) -> String {
    format!("image://qsimage/{id}")
}
class! {
    CLEANUP "ServiceImages", mod cleanup {
        state: |_| Rc::new(Cleanup::default());
    }
}
#[derive(Default)]
struct Cleanup(RefCell<BTreeMap<Slot, String>>);
impl Native for Cleanup {
    fn leaving(&self, o: &Obj) {
        if let Some(pics) = o.engine().provided::<Arc<Pictures>>() {
            let mut store = pics.0.lock().unwrap();
            for id in self.0.borrow().values() {
                store.remove(id);
                forget(&url(id));
            }
        }
    }
}

#[test]
fn draws_at_the_size_shown() {
    let pixels = |w, h| Image { width: w, height: h, pixels: vec![[200, 100, 0, 255]; (w * h) as usize] };
    let size = |source: &Source, w, h, scale| source.draw(Size { w, h }, scale).map(|p| (p.width, p.height));
    let sent = Source::Pixels((&pixels(64, 32)).into());
    assert_eq!(size(&sent, 0., 0., 2.), Ok((64, 32)));
    assert_eq!(size(&sent, 16., 16., 2.), Ok((32, 16)));
    let icon = Source::Tray(IconSource::Pixmaps(Arc::new(vec![pixels(22, 22), pixels(48, 48)])), None, None);
    assert_eq!(size(&icon, 16., 16., 1.5), Ok((24, 24)));
    let absent = Source::Tray(IconSource::Url("image://icon/absent".into()), None, None);
    assert_eq!(size(&absent, 16., 16., 1.), Ok((16, 16)));
    assert!(size(&Source::Png(Arc::new(vec![1, 2, 3])), 16., 16., 1.).is_err());
}
