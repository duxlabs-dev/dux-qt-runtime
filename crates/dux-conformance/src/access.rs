//! Compares the accessibility trees of the windows in tests/access, and what actions do to them, with what record.py
//! there got from Qt.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dux_engine::{Engine, Error, Obj, Source};
use dux_quick::{attached::ACCESSIBLE, host::Host, window};
use dux_scene::{AccessAction, AccessNode, AccessTree, FontSpec, WindowEvent};

use crate::desktop::{Desktop, Headless};

pub(crate) struct Page(pub(crate) String);

impl Source for Page {
    fn unit(&self, url: &str) -> Result<Arc<dux_qml::unit::Unit>, Vec<Error>> {
        dux_qml::compile(url, &self.0).map(Arc::new).map_err(|e| e.into_iter().map(Error::from).collect())
    }
}

struct Player {
    engine: Engine,
    desktop: Rc<Desktop>,
    root: Obj,
    window: Rc<Headless>,
    tree: Rc<AccessTree>,
    said: Rc<RefCell<Vec<String>>>,
}

fn role(n: &AccessNode) -> String {
    let all = ACCESSIBLE.enums.iter().find(|e| e.name == "Role").unwrap().values;
    all.iter().find(|(_, v)| *v as u32 == n.role).map_or_else(|| n.role.to_string(), |(name, _)| (*name).into())
}

/// As `%g`.
fn number(v: Option<f64>) -> String {
    let Some(v) = v else { return "-".into() };
    let digits = if v == 0.0 { 5 } else { (5 - v.abs().log10().floor() as i32).max(0) as usize };
    format!("{v:.digits$}").parse::<f64>().unwrap().to_string()
}

fn line(n: &AccessNode, tree: &AccessTree) -> String {
    let above = std::iter::successors(Some(n), |n| tree.nodes.iter().find(|p| Some(p.id) == n.parent));
    let mut out = "  ".repeat(above.count() - 1) + &role(n);
    // Qt has none for a password, which leaves the field without a label. Ours stays.
    let name = if n.password { "" } else { &n.name };
    for (what, text) in
        [("Name", name), ("Description", &n.description), ("Value", &n.value), ("Identifier", &n.identifier)]
    {
        if !text.is_empty() {
            out += &format!(" {what}='{}'", text.replace('\n', "\\n"));
        }
    }
    out += &format!(" [{} {} {} {}]", n.rect.x, n.rect.y, n.rect.w, n.rect.h);
    for (on, state) in [
        // Of the window, which has it as another property here.
        (n.parent.is_none(), "active"),
        (n.mixed, "checkStateMixed"),
        (n.checkable, "checkable"),
        (n.checked, "checked"),
        (n.default_button, "defaultButton"),
        (!n.enabled, "disabled"),
        (n.editable, "editable"),
        (n.expanded.is_some(), "expandable"),
        (n.expanded == Some(true), "expanded"),
        (n.focusable, "focusable"),
        (n.focused && n.parent.is_some(), "focused"),
        (n.modal, "modal"),
        // Every `TextEdit` says so on macOS.
        (n.multi_line && !(cfg!(target_os = "macos") && n.role == 0x2a), "multiLine"),
        (n.offscreen, "offscreen"),
        (n.password, "passwordEdit"),
        (n.pressed, "pressed"),
        (n.read_only, "readOnly"),
        (n.search, "searchEdit"),
        (n.selectable, "selectable"),
        (n.selectable_text, "selectableText"),
        (n.selected, "selected"),
    ] {
        if on {
            out += &format!(" {state}");
        }
    }
    if let Some(r) = n.range {
        out += &format!(" range {}", [r.value, r.min, r.max, r.step].map(number).join(" "));
    }
    let does: Vec<_> = n.actions.iter().filter_map(|a| NAMES.iter().find(|(_, b, _)| a == b)).map(|a| a.2).collect();
    if !does.is_empty() {
        out += &format!(" does {}", does.join(", "));
    }
    out
}

/// In steps, here, and in Qt.
const NAMES: [(&str, AccessAction, &str); 12] = [
    ("press", AccessAction::Press, "Press"),
    ("toggle", AccessAction::Toggle, "Toggle"),
    ("increase", AccessAction::Increase, "Increase"),
    ("decrease", AccessAction::Decrease, "Decrease"),
    ("focus", AccessAction::Focus, "Set Focus"),
    ("up", AccessAction::ScrollUp, "Scroll Up"),
    ("down", AccessAction::ScrollDown, "Scroll Down"),
    ("left", AccessAction::ScrollLeft, "Scroll Left"),
    ("right", AccessAction::ScrollRight, "Scroll Right"),
    ("next", AccessAction::NextPage, "Next Page"),
    ("previous", AccessAction::PreviousPage, "Previous Page"),
    ("show", AccessAction::Show, "Show on Screen"),
];

fn lines(tree: &AccessTree) -> Vec<String> {
    let mut all: Vec<_> = tree.nodes.iter().map(|n| line(n, tree)).collect();
    let focus = tree.nodes.iter().find(|n| Some(n.id) == tree.focus);
    let name = |n: &AccessNode| if n.name.is_empty() { role(n) } else { n.name.clone() };
    all.push(format!("focus {}", focus.map_or_else(|| "-".into(), name)));
    all
}

/// The lines of `a` that aren't in `b`. Alike ones count as often as they are there.
fn without(a: &[String], b: &[String]) -> Vec<String> {
    let mut rest = b.to_vec();
    let is_new = |l: &&String| rest.iter().position(|r| r == *l).map(|i| rest.swap_remove(i)).is_none();
    // Which of the alike ones is left makes no difference: the first here, as record.py has it.
    a.iter().filter(is_new).cloned().collect()
}

impl Player {
    fn new(source: &str, steps: &[&str]) -> Self {
        let code: String = steps
            .iter()
            .enumerate()
            .filter_map(|(i, s)| Some(format!("    function s{i}() {{ {} }}\n", s.strip_prefix("e ")?)))
            .collect();
        let (body, _) = source.trim_end().rsplit_once('}').unwrap();
        let engine = Engine::new(Page(format!("{body}{code}}}\n")));
        let desktop = Desktop::new(&crate::root().join("fonts"));
        let mut host = Host::new(desktop.clone());
        host.application.font = FontSpec {
            families: vec!["Google Sans Flex".into()],
            pixel_size: 10.0 * 96.0 / 72.0,
            ..host.application.font
        };
        engine.provide(Rc::new(host));
        dux_quick::register(&engine);
        dux_controls::register(&engine);
        let said = Rc::new(RefCell::new(Vec::new()));
        let place = |s: &str| -> Vec<String> {
            format!("  > {}", s.replace("file:///case.qml", "")).lines().map(String::from).collect()
        };
        let (warned, logged) = (said.clone(), said.clone());
        engine.on_warning(move |w| warned.borrow_mut().extend(place(&w.to_string())));
        engine.on_log(move |_, text| logged.borrow_mut().extend(place(text)));
        let root = engine.create("file:///case.qml").unwrap();
        let id = window::scene_of(&root).unwrap().client().window().unwrap().id();
        let window = desktop.window(id).unwrap();
        let me = Self { engine, desktop, root, window, tree: Rc::default(), said };
        me.settle();
        me
    }

    /// Until nothing is due any more, or something moves on and on. Only the waits count, not what a busy machine adds.
    fn settle(&self) {
        let mut left = Duration::from_millis(100);
        loop {
            self.engine.poll();
            self.desktop.turn();
            let due = [self.engine.next_due(), self.desktop.next_due()];
            let Some(next) = due.into_iter().flatten().min() else { break };
            let wait = next.saturating_duration_since(Instant::now()).max(Duration::from_millis(1));
            if wait >= left {
                break;
            }
            std::thread::sleep(wait);
            left -= wait;
        }
    }

    fn find(&self, name: &str) -> u64 {
        let is = |n: &&AccessNode| n.name == name || n.identifier == name || role(n) == name;
        self.tree.nodes.iter().find(is).unwrap_or_else(|| panic!("no {name}")).id
    }

    fn play(&self, index: usize, step: &str) {
        let (what, rest) = step.split_once(' ').unwrap();
        let (name, action) = match what {
            "e" => {
                if let Some(Err(e)) = self.engine.invoke(&self.root, &format!("s{index}"), &[]) {
                    self.engine.warn(&e);
                }
                return;
            }
            "value" => rest.rsplit_once(' ').map(|(n, v)| (n, AccessAction::SetValue(v.into()))).unwrap(),
            "text" => rest.split_once(' ').map(|(n, v)| (n, AccessAction::SetValue(v.into()))).unwrap(),
            _ => (rest, NAMES.iter().find(|n| n.0 == what).unwrap_or_else(|| panic!("what is {what}")).1.clone()),
        };
        self.window.handler.event(WindowEvent::AccessAction { node: self.find(name), action });
    }
}

/// Ours always tells that rows, tabs and the menus of a bar can be pressed. Qt only does for those with a handler.
fn without_quiet_press(line: &mut String) {
    let role = line.trim_start_matches(['-', '+', ' ']).split(' ').next();
    if matches!(role, Some("MenuBar" | "ListItem" | "PageTab")) {
        *line = line.replace(", Press", "").replace(" does Press", "");
    }
}

/// Without what the controls still have otherwise than Qt: where their parts are, the editor in a `SpinBox`,
/// `ComboBox` and `SearchField`, and the scroll indicator of a `Menu`.
fn of_controls(all: &mut Vec<String>, places: bool) {
    let is_missing = |l: &str| l.starts_with("    EditableText") || l.starts_with("    Indicator");
    all.retain(|l| !is_missing(l.strip_prefix("- ").or(l.strip_prefix("+ ")).unwrap_or(l)));
    if !places {
        for l in all {
            if let (Some(a), Some(b)) = (l.find(" ["), l.find(']')) {
                l.replace_range(a..=b, "");
            }
            *l = l.replace(" offscreen", "");
        }
    }
}

fn replay(name: &str) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/access");
    let read = |end: &str| std::fs::read_to_string(folder.join(format!("{name}.{end}"))).unwrap();
    let (source, want) = (read("qml"), read("out"));
    let steps: Vec<&str> = source.lines().filter_map(|l| l.strip_prefix("//! ")).collect();
    let mut p = Player::new(&source, &steps);
    assert!(p.window.access.borrow().is_none(), "nobody asked yet");
    p.tree = p.window.handler.accessibility().unwrap();
    let mut last = lines(&p.tree);
    let mut parts = vec![[p.said.take(), last.clone()].concat()];
    for (i, step) in steps.iter().enumerate() {
        p.play(i, step);
        p.settle();
        // Only what is sent counts.
        if let Some(t) = p.window.access.take() {
            assert!(*t != *p.tree, "{step}: sent without a change");
            p.tree = t;
        }
        let now = lines(&p.tree);
        let mut part = vec![format!("! {step}")];
        part.extend(p.said.take());
        part.extend(without(&last, &now).iter().map(|l| format!("- {l}")));
        part.extend(without(&now, &last).iter().map(|l| format!("+ {l}")));
        parts.push(part);
        last = now;
    }
    p.root.destroy();
    p.engine.shut_down();
    let mut wanted: Vec<Vec<String>> =
        want.trim_end().split("\n\n").map(|p| p.lines().map(String::from).collect()).collect();
    if ["controls", "more", "panes", "popups"].contains(&name) {
        let places = ["controls", "more"].contains(&name);
        wanted.iter_mut().chain(&mut parts).for_each(|p| of_controls(p, places));
    }
    wanted.iter_mut().chain(&mut parts).flatten().for_each(without_quiet_press);
    let mut wrong = String::new();
    for (want, got) in wanted.iter().zip(&parts).filter(|(a, b)| a != b) {
        wrong += &format!("{}\n", want[0]);
        without(want, got).iter().for_each(|l| wrong += &format!("    Qt    {l}\n"));
        without(got, want).iter().for_each(|l| wrong += &format!("    here  {l}\n"));
        if without(want, got).is_empty() && without(got, want).is_empty() {
            wrong += &format!("    in another order:\n    {}\n", got.join("\n    "));
        }
    }
    assert!(wrong.is_empty() && wanted.len() == parts.len(), "{name} differs:\n{wrong}");
}

macro_rules! cases {
    ($($(#[$on:meta])? $name:ident)*) => {
        $(#[test]
        $(#[$on])?
        fn $name() {
            replay(stringify!($name));
        })*
    };
}

cases!(
    actions focusing items more popups roles states texts views
    #[cfg_attr(target_os = "macos", ignore = "recorded on Linux, where a press gives a button the focus")] apps
    #[cfg_attr(target_os = "macos", ignore = "recorded on Linux, where a press gives a button the focus")] controls
    #[cfg_attr(target_os = "macos", ignore = "recorded on Linux, where a press gives a button the focus")] limits
    #[cfg_attr(target_os = "macos", ignore = "recorded on Linux, where a press gives a button the focus")] panes
);

#[test]
#[ignore = "waits for dux-controls: standard buttons and titles of dialogs, submenus, scroll indicators, editors"]
fn unfinished() {
    replay("unfinished");
}

#[test]
fn rich_text_is_told_without_its_html() {
    let p = Player::new(
        r#"import QtQuick
        Window { visible: true; TextEdit { textFormat: TextEdit.RichText; text: "<b>Bold</b> and<p>more"; width: 90 } }"#,
        &[],
    );
    let tree = p.window.handler.accessibility().unwrap();
    assert_eq!(tree.nodes[1].value, "Bold and\nmore");
}

#[cfg(target_os = "macos")]
#[test]
fn a_field_tells_the_lines_that_can_be_seen() {
    let page = r#"import QtQuick
        Window {
            visible: true; width: 200; height: 200
            property alias list: list
            Flickable {
                id: list; x: 10; y: 5; width: 60; height: 60; clip: CLIP; contentY: AT; contentHeight: 400
                TextEdit { width: 60; height: 400; wrapMode: TextEdit.Wrap; text: "aa bb cc dd ee ff gg hh ii\n\n\u00e4b" }
            }
            TextInput { y: 80; width: 50; text: "line" }
            TextInput { y: 120; width: 50; echoMode: TextInput.Password; text: "secret" }
        }"#;
    let fields = |clip: &str, at: &str| {
        let p = Player::new(&page.replace("CLIP", clip).replace("AT", at), &[]);
        let tree = p.window.handler.accessibility().unwrap();
        tree.nodes.iter().filter(|n| n.editable).cloned().collect::<Vec<_>>()
    };
    let all = fields("false", "0");
    let (text, whole) = (&all[0].value, &all[0].lines);
    assert!(all[0].multi_line && whole.len() > 3);
    // Without a gap, line breaks included.
    assert_eq!((whole[0].range.start, whole.last().unwrap().range.end), (0, text.len()));
    assert!(whole.windows(2).all(|l| l[0].range.end == l[1].range.start && l[0].rect.y < l[1].rect.y));
    for l in whole {
        assert_eq!(l.letters.iter().map(|l| usize::from(l.0)).sum::<usize>(), l.range.len());
        assert!(l.letters.windows(2).all(|l| (l[0].1 + l[0].2 - l[1].1).abs() < 0.01), "{l:?}");
    }
    let empty = &whole[whole.len() - 2];
    assert_eq!((&text[empty.range.clone()], empty.rect.w), ("\n", 0.0));
    assert_eq!((whole.last().unwrap().letters[0].0, whole[0].rect.x), (2, 10.0));
    assert_eq!((all[1].lines.len(), all[1].lines[0].range.clone(), all[1].multi_line), (1, 0..4, false));
    assert!(all[2].lines.is_empty(), "a password's letters are nobody's to know");
    let seen = &fields("true", "0")[0].lines;
    assert!(seen.len() < whole.len() && seen[..] == whole[..seen.len()], "{seen:?}");
    assert!(fields("true", "40")[0].lines[0].range.start > 0);
}
