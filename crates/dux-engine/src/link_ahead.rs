//! Links what is likely to be made later while there is nothing else to do.

use std::collections::VecDeque;

use crate::engine::Engine;
use crate::link::Doc;

/// Objects of documents, by url and number.
pub type Planned = Vec<(String, Vec<u32>)>;

pub struct LinkAhead {
    documents: VecDeque<(String, Vec<u32>)>,
    /// What is left of the first of them.
    now: Option<(Doc, VecDeque<u32>)>,
}

impl LinkAhead {
    pub fn new(what: Planned) -> Self {
        Self { documents: what.into(), now: None }
    }

    /// Goes on for as long as `more` holds. Says whether anything is left.
    pub fn go_on(&mut self, engine: &Engine, more: impl Fn() -> bool) -> bool {
        while self.now.is_some() || !self.documents.is_empty() {
            if !more() {
                return true;
            }
            if let Some((doc, objects)) = &mut self.now {
                match objects.pop_front() {
                    Some(object) => doc.plan_ahead(object),
                    None => self.now = None,
                }
                continue;
            }
            let Some((url, objects)) = self.documents.pop_front() else { break };
            // The mistakes of any other would be told of whatever the config loads next.
            if engine.trusts(&url) {
                self.now = engine.doc(&url).ok().map(|doc| (doc, objects.into()));
            }
        }
        false
    }
}

impl Engine {
    /// What was planned since the last call.
    pub fn take_planned(&self) -> Planned {
        let mut all: Planned = self
            .linked()
            .iter()
            .map(|doc| (doc.url().to_string(), doc.take_planned()))
            .filter(|(_, objects)| !objects.is_empty())
            .collect();
        all.sort_unstable();
        all
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::sync::Arc;

    use dux_qml::unit::Unit;

    use super::*;
    use crate::{Error, builtin};

    const URL: &str = "file:///Ahead.qml";

    const TEXT: &str = "import QtQml
        QtObject {
            property Component cell: QtObject { property QtObject child: QtObject {} }
            property Component spare: QtObject {}
        }";

    /// Whether the document is known to be good.
    struct Only(bool);

    impl crate::Source for Only {
        fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>> {
            if url != URL {
                return Err(vec![Error::new("gone")]);
            }
            Ok(Arc::new(dux_qml::compile(url, TEXT).unwrap()))
        }

        fn trusts(&self, _url: &str) -> bool {
            self.0
        }
    }

    fn engine(good: bool) -> Engine {
        let engine = Engine::new(Only(good));
        engine.on_warning(|e| panic!("{e}"));
        engine
    }

    fn planned(engine: &Engine) -> Vec<u32> {
        let doc = engine.doc(URL).unwrap();
        (0..4).filter(|i| doc.cached_plan(*i).is_some()).collect()
    }

    #[test]
    fn validation_alone_does_not_request_idle_work() {
        let e = engine(false);
        e.load(URL).unwrap();
        assert!(!planned(&e).is_empty());
        assert!(e.take_planned().is_empty());
        let made = e.create(URL).unwrap();
        assert_eq!(e.take_planned(), [(URL.to_owned(), vec![0])]);
        made.destroy();
        e.shut_down();
    }

    #[test]
    fn what_was_used_is_linked_ahead_and_stays() {
        let first = engine(true);
        let root = first.create(URL).unwrap();
        assert_eq!(first.take_planned(), [(URL.to_owned(), planned(&first))]);
        let cell = root.get_named("cell").unwrap().as_object().unwrap();
        builtin::make(&cell, None, |_| {}).unwrap().destroy();
        let used = first.take_planned();
        assert_eq!((used.len(), used[0].1.len()), (1, 2));
        assert_eq!(first.take_planned(), []);
        root.destroy();
        let want = used[0].1.clone();
        first.shut_down();

        let next = engine(true);
        let gone = ("file:///Gone.qml".to_owned(), vec![0]);
        let odd = (URL.to_owned(), vec![99]);
        let mut ahead = LinkAhead::new([gone, odd].into_iter().chain(used).collect());
        assert!(ahead.go_on(&next, || false));
        let steps = Cell::new(0);
        while ahead.go_on(&next, || steps.replace(steps.get() + 1) % 2 == 0) {}
        assert!(steps.get() > 3, "in small steps");
        assert_eq!(planned(&next), want);
        next.release_unused();
        assert_eq!(planned(&next), want);
        next.shut_down();

        let doubtful = engine(false);
        assert!(!LinkAhead::new(vec![(URL.to_owned(), want)]).go_on(&doubtful, || true));
        assert!(doubtful.linked().is_empty(), "its mistakes are for who loads it");
        doubtful.shut_down();
    }
}
