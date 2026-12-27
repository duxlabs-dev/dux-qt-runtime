use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

use dux_engine::{Engine, Error, Recipe};
use dux_quick::focus::TabEntry;

use super::*;

const UNKNOWN_HEIGHT: f64 = 48.;
const ROUNDS: usize = 8;
const UNMADE: usize = usize::MAX;
const AHEAD: (f32, f32) = (0.5, 0.2);

/// The rows of a list as instances of one QML file. Each is made when it comes near the view and
/// destroyed when it is far from it, as in a `ListView`.
#[derive(Clone)]
pub struct QmlRows(Rc<Held>);

/// An instance of a QML file that is made the first time its element is on the page, and kept.
#[derive(Clone)]
pub struct QmlLazy(Rc<Held>);

pub(super) struct Held {
    name: String,
    url: String,
    recipe: OnceCell<Recipe>,
    key_input: Option<String>,
    inputs: Vec<(String, Value)>,
    keys: RefCell<Rc<[Rc<str>]>>,
    made: RefCell<HashMap<Rc<str>, QmlElement>>,
    broken: RefCell<HashSet<Rc<str>>>,
    left_with: RefCell<HashMap<Rc<str>, f64>>,
    wanted: RefCell<Vec<Rc<str>>>,
}

impl QmlRows {
    /// Which rows there are, from the first to the last. A row keeps its instance with its key.
    pub fn set(&self, keys: impl IntoIterator<Item = impl Into<Rc<str>>>) -> Result<(), &'static str> {
        let keys: Rc<[Rc<str>]> = keys.into_iter().map(Into::into).collect();
        let known: HashSet<&Rc<str>> = keys.iter().collect();
        if known.len() < keys.len() {
            return Err("duplicate row key");
        }
        let gone: Vec<_> = self.0.made.borrow_mut().extract_if(|key, _| !known.contains(key)).collect();
        self.0.broken.borrow_mut().retain(|key| known.contains(key));
        self.0.left_with.borrow_mut().retain(|key, _| known.contains(key));
        drop(known);
        self.0.keys.replace(keys);
        drop(gone);
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.0.keys.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn key(&self, index: usize) -> Option<Rc<str>> {
        self.0.keys.borrow().get(index).cloned()
    }

    /// The instance of a row, if it is near the view.
    pub fn object(&self, key: &str) -> Option<Obj> {
        Some(self.0.made.borrow().get(key)?.object().clone())
    }

    /// The mean height of the rows made so far, which any other counts as.
    pub fn usual_height(&self) -> f64 {
        self.0.usual_height()
    }

    /// The height of a row, or the usual one if it was never made.
    pub fn height_of(&self, key: &str) -> f64 {
        if let Some(row) = self.0.made.borrow().get(key) {
            return row.implicit_height();
        }
        if self.0.broken.borrow().contains(key) {
            return 0.;
        }
        let left_with = self.0.left_with.borrow().get(key).copied();
        left_with.unwrap_or_else(|| self.usual_height())
    }

    /// A column for a native list, `col().scroll(…).child(rows.element().gap(8.))`.
    pub fn element(&self) -> El {
        let keys = self.0.keys.borrow().clone();
        let (count, of_row, held) = (keys.len(), keys.clone(), self.0.clone());
        let height = self.usual_height() as f32;
        rune::col()
            .key(self.0.name.clone())
            .w_full()
            .virtual_rows_erased(
                count,
                height,
                move |_, at| of_row[at].to_string().into(),
                move |_, at| held.row(&keys[at], height),
            )
            .virtual_overscan(AHEAD.0, AHEAD.1)
    }
}

impl QmlLazy {
    /// The instance, if it was on the page before.
    pub fn object(&self) -> Option<Obj> {
        Some(self.0.made.borrow().values().next()?.object().clone())
    }

    /// Follows the implicit size of the QML root, as [`QmlElement::element`].
    pub fn element(&self) -> El {
        let key = &self.0.keys.borrow()[0];
        match self.0.made.borrow().get(key) {
            Some(made) => made.element(),
            None => self.0.missing(key),
        }
    }
}

impl Held {
    fn recipe(&self, engine: &Engine) -> Result<&Recipe, Vec<Error>> {
        if let Some(recipe) = self.recipe.get() {
            return Ok(recipe);
        }
        let recipe = Recipe::Type(engine.load(&self.url)?);
        Ok(self.recipe.get_or_init(|| recipe))
    }

    fn missing(&self, key: &Rc<str>) -> El {
        if !self.broken.borrow().contains(key) {
            self.wanted.borrow_mut().push(key.clone());
        }
        rune::el()
    }

    fn row(&self, key: &Rc<str>, height: f32) -> El {
        if let Some(made) = self.made.borrow().get(key) {
            return made.element().w_full();
        }
        let missing = self.missing(key);
        if self.broken.borrow().contains(key) { missing } else { missing.w_full().h(height) }
    }

    fn wanted_now(&self) -> Vec<Rc<str>> {
        let (keys, made, broken) = (self.keys.borrow(), self.made.borrow(), self.broken.borrow());
        let mut wanted = self.wanted.take();
        wanted.retain(|key| keys.contains(key) && !made.contains_key(key) && !broken.contains(key));
        let mut seen = HashSet::new();
        wanted.retain(|key| seen.insert(key.clone()));
        wanted
    }

    /// The rows are those above the first one made, as when scrolling up.
    fn leads_to_made(&self, wanted: &[Rc<str>]) -> bool {
        let (keys, Some(last)) = (self.keys.borrow(), wanted.last()) else { return false };
        let next = keys.iter().position(|key| key == last).and_then(|at| keys.get(at + 1));
        next.is_some_and(|key| self.made.borrow().contains_key(key))
    }

    fn usual_height(&self) -> f64 {
        let (made, left_with) = (self.made.borrow(), self.left_with.borrow());
        let count = made.len() + left_with.len();
        if count == 0 {
            return UNKNOWN_HEIGHT;
        }
        let total: f64 = made.values().map(QmlElement::implicit_height).chain(left_with.values().copied()).sum();
        (total / count as f64).round().max(1.)
    }

    /// The row that Tab goes to at the list's start or end, if it isn't made: from within the list the next one, from
    /// elsewhere the first or the last.
    fn unmade(&self, end: usize, focus: Option<&Obj>) -> Option<Rc<str>> {
        let (keys, made) = (self.keys.borrow(), self.made.borrow());
        let is_made = |key: &Rc<str>| made.contains_key(key);
        let is_within = focus.is_some_and(|focus| self.holds(focus).is_some());
        let at = match (end, is_within) {
            (0, false) => 0,
            (0, true) => keys.iter().position(is_made)?.checked_sub(1)?,
            (_, false) => keys.len().checked_sub(1)?,
            (_, true) => keys.iter().rposition(is_made)? + 1,
        };
        let key = keys.get(at)?;
        (!is_made(key) && !self.broken.borrow().contains(key)).then(|| key.clone())
    }

    fn holds(&self, inner: &Obj) -> Option<Rc<str>> {
        let made = self.made.borrow();
        made.iter().find(|(_, row)| scene::is_within(inner, row.object())).map(|(key, _)| key.clone())
    }
}

impl<S: View> Mount<S> {
    /// Rows made from the file at `url`. Each gets its key as the input `key_input`, and `inputs`.
    pub fn rows(o: &Obj, url: &str, key_input: &str, inputs: &[(&str, Value)]) -> Result<QmlRows, Vec<Error>> {
        if S::SNAPSHOT || S::SNAPSHOT_BUTTON {
            return Err(vec![Error::new("QML elements require a live tree")]);
        }
        let held = Self::hold(o, url, Some(key_input), inputs, Rc::new([]));
        held.recipe(o.engine())?;
        Ok(QmlRows(held))
    }

    /// As [`Mount::component`], but for a piece that isn't always shown: nothing is loaded or made before it is.
    /// An error is a warning then.
    pub fn lazy_component(o: &Obj, key: &str, url: &str, inputs: &[(&str, Value)]) -> QmlLazy {
        QmlLazy(Self::hold(o, url, None, inputs, Rc::new([key.into()])))
    }

    fn hold(o: &Obj, url: &str, key_input: Option<&str>, inputs: &[(&str, Value)], keys: Rc<[Rc<str>]>) -> Rc<Held> {
        let lists = &Self::of(o).parts.lists;
        let held = Rc::new(Held {
            name: format!("qml-rows-{}", lists.made()),
            url: url.to_owned(),
            recipe: OnceCell::new(),
            key_input: key_input.map(str::to_owned),
            inputs: inputs.iter().map(|(name, value)| ((*name).to_owned(), value.clone())).collect(),
            keys: RefCell::new(keys),
            made: RefCell::default(),
            broken: RefCell::default(),
            left_with: RefCell::default(),
            wanted: RefCell::default(),
        });
        lists.add(&held);
        held
    }

    /// Keeps the rows that are near the view. Rune still asks by the heights it had before the last ones were made.
    /// The others wait. Returns the height the rows have now.
    fn near_view(&self, list: &Held, wanted: &mut Vec<Rc<str>>) -> f64 {
        self.read(|rt| {
            let Some((at, path)) = rt
                .tree
                .iter_present_slot_nodes()
                .find_map(|(at, node)| node.path.ends_with(&list.name).then(|| (at, node.path.to_string())))
            else {
                return 0.;
            };
            let mut around = std::iter::successors(Some(at), |&i| rt.tree.node(i).parent());
            let view = around.find(|&i| rt.tree.node(i).scroll.is_some()).map(|i| rt.drawn_box(i));
            let [_, top, _, bottom] = view.unwrap_or([0., 0., 0., f32::INFINITY]);
            let margin = (bottom - top) * AHEAD.0;
            let mut room = 0.;
            wanted.retain(|key| {
                let Some(row) = rt.node_index(&format!("{path}/{key}")) else { return false };
                let [_, from, _, to] = rt.drawn_box(row);
                let is_near = to >= top - margin && from <= bottom + margin;
                if !is_near {
                    list.wanted.borrow_mut().push(key.clone());
                    return false;
                }
                room += f64::from(to - from);
                true
            });
            room
        })
    }

    /// Scrolls to a row and returns its instance, which is made for that if need be.
    pub fn reveal(o: &Obj, rows: &QmlRows, key: &str) -> Option<Obj> {
        let path = format!("{}/{key}", rows.0.name);
        for _ in 0..ROUNDS {
            let was_there = rows.object(key).is_some();
            if !Self::update(o, |_, tx| {
                tx.instant();
                tx.scroll_into_view(path.clone());
            }) {
                return None;
            }
            Self::of(o).advance(o);
            if was_there {
                break;
            }
        }
        rows.object(key)
    }

    /// The step with the rows made that it asked for.
    pub(super) fn step_with_rows(&self, o: &Obj, now: std::time::Instant, size: Size, scale: f64) -> Option<Size> {
        let mut implicit = self.with_tree(o, |tree| tree.step(now, size, scale))?;
        for _ in 0..ROUNDS {
            if !self.make_rows(o) {
                break;
            }
            implicit = self.with_tree(o, |tree| {
                tree.reserve_slots(self.parts.made());
                tree.update(|_, tx| tx.instant());
                tree.step(now, size, scale)
            })?;
        }
        Some(implicit)
    }

    fn make_rows(&self, o: &Obj) -> bool {
        let mut has_made = false;
        for list in self.parts.lists.all() {
            let mut wanted = list.wanted_now();
            if wanted.is_empty() {
                continue;
            }
            let mut room = f64::INFINITY;
            if list.key_input.is_some() {
                room = self.near_view(&list, &mut wanted);
            }
            if list.leads_to_made(&wanted) {
                wanted.reverse();
            }
            let width = self.tree.borrow().as_ref().and_then(|tree| tree.place_of(&list.name)).map(|at| at.w);
            for key in wanted {
                if room <= 0. {
                    list.wanted.borrow_mut().push(key);
                    continue;
                }
                has_made = true;
                let key_input = list.key_input.iter().map(|name| (name.as_str(), Value::str(key.as_ref())));
                let inputs = list.inputs.iter().map(|(name, value)| (name.as_str(), value.clone()));
                let inputs: Vec<_> = key_input.chain(inputs).collect();
                let made = list.recipe(o.engine()).and_then(|recipe| Self::make(o, &key, recipe, &inputs, width));
                match made {
                    Ok(row) => {
                        room -= row.implicit_height();
                        list.left_with.borrow_mut().remove(&key);
                        list.made.borrow_mut().insert(key, row);
                    }
                    Err(all) => {
                        all.iter().for_each(|e| o.engine().warn(e));
                        list.broken.borrow_mut().insert(key);
                    }
                }
            }
        }
        has_made
    }

    /// Before Tab goes on from a row that was scrolled away.
    pub(super) fn return_to_focus(&self, o: &Obj) {
        let Some(focus) = scene::of(o).and_then(|s| s.focus_item()) else { return };
        let Some((list, key)) = self.parts.lists.all().into_iter().find_map(|l| l.holds(&focus).map(|key| (l, key)))
        else {
            return;
        };
        let mark = list.made.borrow()[&key].mark();
        if !self.read(|rt| rt.tree.iter_present_nodes().any(|n| n.vis.mark == mark)) {
            Self::reveal(o, &QmlRows(list), &key);
        }
    }

    /// The tab order with a stop at either end of each list whose rows there aren't made.
    pub(super) fn with_unmade(&self, o: &Obj, order: Vec<(u32, TabEntry)>) -> Vec<TabEntry> {
        let (marks, mut order): (Vec<_>, Vec<_>) = order.into_iter().unzip();
        let focus = scene::of(o).and_then(|s| s.focus_item());
        let mut stops = Vec::new();
        for (index, list) in self.parts.lists.all().into_iter().enumerate() {
            let is_row = |mark: &u32| list.made.borrow().values().any(|row| row.mark() == *mark);
            let ends = [marks.iter().position(is_row), marks.iter().rposition(is_row).map(|at| at + 1)];
            for (end, at) in ends.into_iter().enumerate() {
                if let Some(at) = at.filter(|_| list.unmade(end, focus.as_ref()).is_some()) {
                    stops.push((at, UNMADE - (index * 2 + end)));
                }
            }
        }
        stops.sort_unstable();
        for (at, id) in stops.into_iter().rev() {
            order.insert(at, TabEntry::Unmade { id });
        }
        order
    }

    pub(super) fn make_unmade(&self, o: &Obj, id: usize) -> Option<Obj> {
        let from_last = UNMADE - id;
        let list = self.parts.lists.all().into_iter().nth(from_last / 2)?;
        let key = list.unmade(from_last % 2, scene::of(o)?.focus_item().as_ref())?;
        Self::reveal(o, &QmlRows(list), &key)
    }
}

#[derive(Default)]
pub(super) struct Lists {
    made: Cell<u32>,
    live: RefCell<Vec<std::rc::Weak<Held>>>,
}

impl Lists {
    fn made(&self) -> u32 {
        self.made.get()
    }

    fn add(&self, list: &Rc<Held>) {
        self.made.set(self.made.get() + 1);
        self.live.borrow_mut().push(Rc::downgrade(list));
    }

    pub(super) fn is_empty(&self) -> bool {
        self.live.borrow().is_empty()
    }

    /// Destroys the rows whose slot isn't to be kept.
    pub(super) fn drop_far(&self, is_kept: impl Fn(u32) -> bool) {
        for list in self.all().into_iter().filter(|list| list.key_input.is_some()) {
            let far: Vec<_> = list.made.borrow_mut().extract_if(|_, row| !is_kept(row.mark())).collect();
            list.left_with.borrow_mut().extend(far.iter().map(|(key, row)| (key.clone(), row.implicit_height())));
            drop(far);
        }
    }

    fn all(&self) -> Vec<Rc<Held>> {
        let mut live = self.live.borrow_mut();
        live.retain(|list| list.strong_count() > 0);
        live.iter().filter_map(std::rc::Weak::upgrade).collect()
    }
}
