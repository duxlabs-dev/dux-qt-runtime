use super::*;

class! {
    pub(super) ECHO "Echo": ITEM, mod echo {
        state: |_| Mount::<Echo>::create();
        props {
            FIRST "first": Ty::Bool;
            SECOND "second": Ty::Bool;
            REMOVE "removeNow": Ty::Bool;
        }
    }
}

struct Echo(Vec<Slot>);

impl View for Echo {
    fn new(_: &Obj) -> Self {
        Self(Vec::new())
    }

    fn view(&self, _: &mut Cx<Self>) -> El {
        el()
    }

    fn changed(&mut self, o: &Obj, slot: Slot) {
        self.0.push(slot);
        match slot {
            echo::FIRST => o.set(echo::SECOND, true),
            echo::REMOVE => o.destroy(),
            _ => {}
        }
    }
}

fn open() -> (Engine, Obj) {
    let (engine, _, root) = scene(&Offscreen::default(), "import QtQuick\nimport Test.Native\nEcho {}");
    (engine, root)
}

#[test]
fn changed_writes_another_property() {
    let (engine, root) = open();
    root.set(echo::FIRST, true);
    let mount = Mount::<Echo>::of(&root);
    assert!(!mount.failed.get());
    assert_eq!(mount.tree.borrow().as_ref().unwrap().state().0, [echo::FIRST, echo::SECOND]);
    root.destroy();
    engine.shut_down();
}

#[test]
fn changed_destroys_its_view() {
    let (engine, root) = open();
    let mount = Mount::<Echo>::of(&root);
    root.set(echo::REMOVE, true);
    assert!(root.is_destroyed());
    assert!(!mount.failed.get());
    assert!(mount.tree.borrow().is_none());
    engine.shut_down();
}

#[test]
fn update_writes_back_to_the_view() {
    let (engine, root) = open();
    assert!(Mount::<Echo>::update(&root, |_, _| root.set(echo::FIRST, true)));
    let mount = Mount::<Echo>::of(&root);
    assert!(!mount.failed.get());
    assert_eq!(mount.tree.borrow().as_ref().unwrap().state().0, [echo::FIRST, echo::SECOND]);
    root.destroy();
    engine.shut_down();
}

#[test]
fn row_read_replaces_itself_and_drop_reads_the_model() {
    use dux_engine::{Atom, model::Model};

    struct Entry(std::rc::Weak<Rows<Entry>>);

    impl Row for Entry {
        type Key = ();
        fn key(&self) -> &() {
            &()
        }

        fn roles() -> Vec<Atom> {
            vec![Atom::new("title")]
        }

        fn data(&self, _: Atom) -> Value {
            self.0.upgrade().unwrap().replace(Vec::new()).unwrap();
            Value::str("last")
        }

        fn changed(&self, _: &Self) -> Vec<Atom> {
            Vec::new()
        }
    }

    impl Drop for Entry {
        fn drop(&mut self) {
            if let Some(model) = self.0.upgrade() {
                let _ = model.count();
            }
        }
    }

    let rows = Rc::new(Rows::default());
    for _ in 0..2 {
        rows.replace(vec![Entry(Rc::downgrade(&rows))]).unwrap();
    }
    assert_eq!(&*rows.data(0, Atom::new("title")).text(), "last");
    assert_eq!(rows.count(), 0);
}

#[test]
fn update_can_call_a_sibling() {
    let (engine, first) = open();
    let second = Obj::of(&engine, &ECHO);
    let mut accepted = false;
    assert!(Mount::<Echo>::update(&first, |_, _| {
        accepted = Mount::<Echo>::update(&second, |_, _| first.set(echo::FIRST, true));
    }));
    assert!(accepted);
    let mount = Mount::<Echo>::of(&first);
    assert_eq!(mount.tree.borrow().as_ref().unwrap().state().0, [echo::FIRST, echo::SECOND]);
    first.destroy();
    second.destroy();
    engine.shut_down();
}
