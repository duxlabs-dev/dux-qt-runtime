use dux_quick::window::scene_of;
use dux_scene::{Button, DragSpec, DropEvent, InputEvent, Modifiers};
use rune::drag_out::{DragImage, DragItem, DragOperation, DragOutcome};

use super::*;

#[derive(Default, QmlView)]
#[qml(instant)]
struct Shelf {
    has_image: bool,
    has_broken_image: bool,
    #[qml(local)]
    is_dragged: bool,
    #[qml(local)]
    ends: Vec<DragOutcome>,
}

fn shelf(shelf: &Shelf) -> El {
    let book = el()
        .size(20., 10.)
        .fill(if shelf.is_dragged { Color::WHITE } else { Color::srgb_u8(255, 0, 0) })
        .drag_out(|s: &Shelf| Some(s.book()))
        .on_drag_start(|s: &mut Shelf, _| s.is_dragged = true)
        .on_drag_end(|s: &mut Shelf, end, _| {
            s.is_dragged = false;
            s.ends.push(end);
        });
    rune::col().items_start().child(el().size(20., 6.)).child(book)
}

impl Shelf {
    fn render(&self, _: &mut Cx<Self>) -> El {
        shelf(self)
    }

    fn book(&self) -> DragItem {
        let book = DragItem::new().file("/books/a b.txt").text("a book").data("x-shelf/number", b"7".as_slice());
        let book = book.allow(DragOperation::Move);
        if self.has_broken_image {
            return book.image(DragImage::png(b"no picture".to_vec()));
        }
        match self.has_image {
            true => {
                book.image(DragImage::rgba(2, 2, &[0, 0, 255, 255].repeat(4)).unwrap().size(8., 6.).hotspot(1., 2.))
            }
            false => book,
        }
    }
}

const WINDOW: &str = r#"
    import QtQuick
    import Test.Native
    Window {
        visible: true; width: 80; height: 30
        property string log
        CHILD
        DropArea {
            x: 40; width: 40; height: 30
            onDropped: drop => {
                log = `${drop.text}, ${drop.urls}, ${drop.getDataAsString("x-shelf/number")}, ${drop.source.objectName}`;
                drop.accept(Qt.MoveAction);
            }
        }
    }
"#;

struct Room {
    engine: Engine,
    desktop: Rc<Desktop>,
    scene: Scene,
    window: Obj,
}

impl Room {
    fn new(child: &str, register: impl FnOnce(&Engine)) -> Self {
        let off = Rc::new(Offscreen::default());
        let desktop = Desktop::with_renderer(off.text(), 1., GraphicsApi::Unknown);
        desktop.draw_with(move |frame, scale| off.render(frame, scale));
        let engine = Engine::new(Document(WINDOW.replace("CHILD", child).leak()));
        engine.provide(Rc::new(Host::new(desktop.clone())));
        dux_quick::register(&engine);
        register(&engine);
        let window = engine.create("file:///Main.qml").unwrap();
        let room = Self { scene: scene_of(&window).unwrap(), engine, desktop, window };
        room.turn();
        room
    }

    fn turn(&self) {
        for _ in 0..20 {
            self.engine.poll();
            self.desktop.turn();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn drag_book(&self) -> DragSpec {
        let (button, modifiers) = (Button::LEFT, Modifiers::NONE);
        self.scene.input(&InputEvent::PointerPress { pos: Point::new(4., 9.), button, modifiers, time_ms: 1 });
        for step in 1..5_u64 {
            let pos = Point::new(4. + 4. * step as f64, 9.);
            self.scene.input(&InputEvent::PointerMove { pos, modifiers, time_ms: 1 + step });
        }
        self.turn();
        self.desktop.dragged().expect("the desktop has the drag")
    }

    fn drop_on_qml(&self, drag: DragSpec) {
        let (pos, actions) = (Point::new(60., 10.), drag.actions);
        let formats = drag.data.iter().map(|(format, _)| format.clone()).collect();
        self.scene.input(&InputEvent::Drop(DropEvent::Enter { pos, formats, actions }));
        self.scene.input(&InputEvent::Drop(DropEvent::Drop { pos, data: drag.data, action: 2 }));
        self.desktop.end_drag(2);
        self.turn();
    }

    fn log(&self) -> String {
        self.window.get_named("log").unwrap().text().to_string()
    }
}

const DROPPED: &str = "a book, file:///books/a b.txt, 7, shelf";

#[test]
fn a_piece_gives_what_is_dragged_out_of_it_to_qml() {
    let room =
        Room::new(r#"Shelf { objectName: "shelf"; width: 30; height: 30 }"#, |e| Shelf::register(e, "Test.Native"));
    let shelf = item::children(room.scene.content())[0].clone();
    let state = |read: fn(&Shelf) -> usize| Mount::<Shelf>::inspect(&shelf, read).unwrap();

    let drag = room.drag_book();
    assert_eq!((drag.actions, drag.hot_spot), (3, Point::new(4., 3.)));
    let image = drag.image.clone().unwrap();
    assert_eq!((image.width, image.height), (20, 10));
    assert_eq!(pixel(&image, 5, 5), [255, 0, 0, 255]);
    assert_eq!(state(|s| s.is_dragged.into()), 1);
    room.drop_on_qml(drag);
    assert_eq!(room.log(), DROPPED);
    assert_eq!(state(|s| (s.ends == [DragOutcome::Moved] && !s.is_dragged).into()), 1);

    shelf.set(shelf.ty().slot(Atom::new("hasImage")).unwrap(), true);
    let drag = room.drag_book();
    let image = drag.image.unwrap();
    assert_eq!((image.width, image.height, drag.hot_spot), (8, 6, Point::new(1., 2.)));
    assert_eq!(pixel(&image, 4, 3), [0, 0, 255, 255]);
    room.desktop.end_drag(0);
    room.turn();
    assert_eq!(state(|s| (s.ends == [DragOutcome::Moved, DragOutcome::Cancelled]).into()), 1);
    room.engine.shut_down();
}

#[test]
fn a_drag_image_that_cant_be_read_is_told() {
    let child = r#"Shelf { width: 30; height: 30; hasBrokenImage: true }"#;
    let room = Room::new(child, |e| Shelf::register(e, "Test.Native"));
    let log = Rc::new(RefCell::new(Vec::new()));
    let heard = log.clone();
    room.engine.on_warning(move |e| heard.borrow_mut().push(e.to_string()));
    assert!(room.drag_book().image.is_none());
    let is_told = |e: &String| e.contains("Main.qml:7:") && e.contains("the drag image can't be read");
    assert!(log.borrow().iter().any(is_told), "{:?}", log.borrow());
    room.desktop.end_drag(0);
    room.turn();
    room.engine.shut_down();
}

#[test]
fn a_move_completed_by_the_target_leaves_the_original_alone() {
    let child = r#"Shelf { width: 30; height: 30; Drag.onDragFinished: action => log = String(action) }"#;
    let room = Room::new(child, |e| Shelf::register(e, "Test.Native"));
    let shelf = item::children(room.scene.content())[0].clone();

    room.drag_book();
    room.desktop.end_drag(0x8002);
    room.turn();

    assert_eq!(room.log(), "32770");
    let end = Mount::<Shelf>::inspect(&shelf, |s| (s.is_dragged, s.ends.clone())).unwrap();
    assert_eq!(end, (false, vec![DragOutcome::MovedInferred]));
    room.engine.shut_down();
}

#[cfg(feature = "surfaces")]
#[test]
fn a_window_of_a_rune_app_gives_what_is_dragged_out_of_it_to_qml() {
    use dux_native::rune::{App, AppSpec, OverlaySpec};
    let app = App::new(AppSpec::new("desk", (1., 1.), || (), |_, _| el()));
    let desk = app.handle();
    let surfaces = Surfaces::of(app);
    let child = r#"RuneSurface { objectName: "shelf"; name: "shelf"; width: 30; height: 30 }"#;
    let room = Room::new(child, |e| surfaces.register(e, "Test.Native"));
    let handle =
        desk.overlay(|| (OverlaySpec::new("shelf", (30., 30.), |s, _| shelf(s)).interactive(true), Shelf::default()));
    handle.show();
    room.turn();

    let drag = room.drag_book();
    assert_eq!(pixel(drag.image.as_ref().unwrap(), 5, 5), [255, 0, 0, 255]);
    room.drop_on_qml(drag);
    assert_eq!(room.log(), DROPPED);
    let (tell, told) = std::sync::mpsc::channel();
    handle.update(move |s, _| tell.send((s.is_dragged, s.ends.clone())).unwrap());
    room.turn();
    assert_eq!(told.try_recv().unwrap(), (false, vec![DragOutcome::Moved]));
    room.engine.shut_down();
}
