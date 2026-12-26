//! Replays the scripts of tests/editing, which record.py there played to Qt, and compares every step.
//!
//! In a script, `~ state` after a step is what this runtime gives instead of Qt, with the reason in a comment.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use dux_engine::{Atom, Engine, Obj, Value};
use dux_quick::{focus, host::Host, item, scene::Scene};
use dux_scene::{Button, ClipboardKind, ImeEvent, InputEvent, KeyEvent, Modifiers, Platform, Point, Size, StyleHints};

use crate::access::Page;
use crate::desktop::Desktop;

const PROPERTIES: [&str; 9] = [
    "text",
    "cursorPosition",
    "selectedText",
    "selectionStart",
    "selectionEnd",
    "acceptableInput",
    "displayText",
    "canUndo",
    "canRedo",
];
const NOW: &str = r#"
    property var log: []
    function sent(s) { if (log.indexOf(s) < 0) log.push(s); }
    function shown() {
        if (t.textFormat !== 1) return JSON.stringify(t.text);
        const from = t.text.indexOf("<body"), zero = " margin-left:0px; margin-right:0px; -qt-block-indent:0; text-indent:0px;";
        return t.text.slice(t.text.indexOf("\n", from), t.text.indexOf("</body>")).replace(/\n/g, "")
            .split(zero).join("").split(" margin-top:0px; margin-bottom:0px;").join("~").replace(/margin-[a-z]+: 0px; /g, "");
    }
    function now() {
        const d = t.displayText !== undefined && t.displayText !== t.text ? " shows " + JSON.stringify(t.displayText) : "";
        const sel = t.selectionStart !== t.selectionEnd ? " [" + t.selectionStart + " " + t.selectionEnd + " " + JSON.stringify(t.selectedText) + "]" : "";
        const ok = t.acceptableInput === false ? " unacceptable" : "";
        const r = shown() + " " + t.cursorPosition + sel + d + ok + (t.canUndo ? " u" : "") + (t.canRedo ? " r" : "") + " | " + log.sort().join(" ");
        log = [];
        return r;
    }
"#;

fn page(kind: &str, props: &str, steps: &[&str]) -> String {
    let line = kind == "TextInput";
    let mut on = String::new();
    let mut hears = |handler: &str, name: &str| {
        let (first, rest) = handler.split_at(1);
        on += &format!("        on{}{rest}: root.sent(\"{name}\")\n", first.to_uppercase());
    };
    for p in PROPERTIES.iter().filter(|p| line || !matches!(**p, "acceptableInput" | "displayText")) {
        hears(&format!("{p}Changed"), p);
    }
    for s in DONE.iter().filter(|s| line || **s != "accepted") {
        hears(s, s);
    }
    let code: String = steps
        .iter()
        .enumerate()
        .filter_map(|(i, s)| Some((i, s.strip_prefix("e ")?)))
        .map(|(i, s)| {
            format!("    function s{i}() {{ const r = {s}; return r === undefined ? '' : JSON.stringify(r); }}\n")
        })
        .collect();
    format!(
        "import QtQuick\nFocusScope {{\n    id: root\n    width: 400; height: 300; focus: true\n{NOW}{code}    {kind} \
         {{\n        id: t\n        focus: true\n        font.family: \"Google Sans Flex\"; font.pixelSize: 13\n\
         {props}\n{on}    }}\n}}\n"
    )
}

struct Player {
    engine: Engine,
    scene: Scene,
    root: Obj,
    field: Obj,
    clock: u64,
    warnings: Rc<RefCell<String>>,
}

fn modifiers(words: &[&str]) -> Modifiers {
    words.iter().fold(Modifiers::NONE, |m, w| {
        m.with(match *w {
            "shift" => Modifiers::SHIFT,
            "ctrl" => Modifiers::CONTROL,
            "alt" => Modifiers::ALT,
            "meta" => Modifiers::META,
            w => panic!("no such modifier: {w}"),
        })
    })
}

impl Player {
    fn new(kind: &str, props: &str, steps: &[&str]) -> Self {
        let engine = Engine::new(Page(page(kind, props, steps)));
        let desktop = Desktop::new(&crate::root().join("fonts"));
        desktop.clipboard(ClipboardKind::Clipboard).set_text("");
        engine.provide(Rc::new(Host::new(desktop)));
        dux_quick::register(&engine);
        let warnings = Rc::new(RefCell::new(String::new()));
        let all = warnings.clone();
        engine.on_warning(move |w| *all.borrow_mut() += &format!(" W {w}"));
        let root = engine.create("file:///case.qml").unwrap();
        let scene = Scene::new(&engine);
        scene.set_size(Size::new(400.0, 300.0));
        item::set_parent_item(&root, Some(scene.content()));
        scene.set_active(true);
        let field = item::children(&root).remove(0);
        let me = Self { engine, scene, root, field, clock: 1000, warnings };
        me.call("now");
        me
    }

    fn call(&self, name: &str) -> String {
        let r = self.engine.invoke(&self.root, name, &[]).expect("the page has it").unwrap();
        r.text().to_string()
    }

    fn key(&self, key: u32, modifiers: Modifiers, text: &str) -> bool {
        let event = |pressed| {
            let (text, time_ms) = (text.to_owned(), self.clock);
            InputEvent::Key(KeyEvent { pressed, key, text, modifiers, repeat: false, scan_code: 0, plain: 0, time_ms })
        };
        let used = self.scene.input(&event(true));
        self.scene.input(&event(false));
        used
    }

    fn named(&self, name: &str) -> u32 {
        let qt = self.engine.native_type(&dux_engine::builtin::QT);
        *qt.enum_values.get(&Atom::new(&format!("Key_{name}"))).expect("a key of Qt") as u32
    }

    fn values(&self) -> Vec<Value> {
        PROPERTIES.iter().map(|p| self.field.get_named(p).unwrap_or(Value::Undefined)).collect()
    }

    fn cursor(&self) -> String {
        self.field.get_named("cursorPosition").unwrap_or(Value::Undefined).to_string()
    }

    fn mouse(&mut self, what: &str, words: &[&str]) {
        let shift = words.last() == Some(&"shift");
        let modifiers = if shift { Modifiers::SHIFT } else { Modifiers::NONE };
        let n: Vec<f64> = words.iter().filter_map(|w| w.parse().ok()).collect();
        let (from, to, rest) = match (what, &*n) {
            ("drag", [x, y, a, b, rest @ ..]) => (Point::new(*x, *y), Some(Point::new(*a, *b)), rest),
            (_, [x, y, rest @ ..]) => (Point::new(*x, *y), None, rest),
            _ => panic!("no place in {words:?}"),
        };
        let count = rest.first().map_or(1, |n| *n as u32);
        self.clock += 2000;
        let button = Button::LEFT;
        for i in 0..count {
            self.clock += 10;
            self.scene.input(&InputEvent::PointerPress { pos: from, button, modifiers, time_ms: self.clock });
            if i + 1 < count || to.is_none() {
                self.clock += 10;
                self.scene.input(&InputEvent::PointerRelease { pos: from, button, modifiers, time_ms: self.clock });
            }
        }
        if let Some(to) = to {
            for i in 1..=4 {
                let part = f64::from(i) / 4.0;
                let pos = Point::new(from.x + (to.x - from.x) * part, from.y + (to.y - from.y) * part);
                self.clock += 10;
                self.scene.input(&InputEvent::PointerMove { pos, modifiers, time_ms: self.clock });
            }
            self.scene.input(&InputEvent::PointerRelease { pos: to, button, modifiers, time_ms: self.clock });
        }
    }

    fn play(&mut self, index: usize, step: &str) -> String {
        let (what, rest) = step.split_once(' ').unwrap_or((step, ""));
        let words: Vec<&str> = rest.split_whitespace().collect();
        let mut more = String::new();
        match what {
            "t" => {
                for c in rest.chars() {
                    let key = if c.is_ascii() { u32::from(c.to_ascii_uppercase()) } else { 0 };
                    let held = if c.is_uppercase() { Modifiers::SHIFT } else { Modifiers::NONE };
                    self.key(key, held, &c.to_string());
                }
            }
            "k" => {
                let held = modifiers(&words[1..]);
                let letter = words[0].chars().next().filter(|_| words[0].len() == 1);
                let text = match (words[0], letter) {
                    ("Return" | "Enter", _) => "\r".into(),
                    ("Backspace", _) => "\u{8}".into(),
                    ("Delete", _) => "\u{7f}".into(),
                    ("Escape", _) => "\u{1b}".into(),
                    ("Tab", _) => "\t".into(),
                    (_, Some(c)) if held.0 & (Modifiers::CONTROL.0 | Modifiers::META.0) != 0 => {
                        char::from(c as u8 & 31).to_string()
                    }
                    (_, Some(c)) if !held.contains(Modifiers::SHIFT) => c.to_lowercase().to_string(),
                    (_, c) => c.map(String::from).unwrap_or_default(),
                };
                if !self.key(self.named(words[0]), held, &text) {
                    more = " ignored".into();
                }
            }
            "w" => {
                let mut at = Vec::new();
                loop {
                    let before = self.cursor();
                    self.key(self.named(rest), Modifiers::CONTROL, "");
                    if self.cursor() == before {
                        break;
                    }
                    at.push(self.cursor());
                }
                more = format!(" by {}", at.join(" "));
            }
            "e" => {
                let r = self.call(&format!("s{index}"));
                if !rest.contains('=') && !r.is_empty() {
                    more = format!(" -> {r}");
                }
            }
            "click" | "drag" => self.mouse(what, &words),
            "focus" => focus::set(&self.field, rest == "1", focus::OTHER),
            "ime" => {
                let (text, caret) = rest.split_once('|').unwrap_or((rest, ""));
                let caret = caret.parse().ok().or(Some(text.len()));
                self.scene.input(&InputEvent::Ime(ImeEvent::Preedit { text: text.into(), caret }));
            }
            "over" => {
                // The platform has it from the last frame.
                self.scene.update_ime();
                let state = self.scene.ime().expect("a field with the focus");
                let from = state.cursor.checked_add_signed(words[0].parse().unwrap()).unwrap();
                let (range, text) = (from..from + words[1].parse::<usize>().unwrap(), words[2].into());
                self.scene.input(&InputEvent::Ime(ImeEvent::Replace { range, text }));
            }
            "commit" => {
                self.scene.input(&InputEvent::Ime(ImeEvent::Commit(rest.into())));
            }
            _ => panic!("what is {step}"),
        }
        self.engine.poll();
        self.call("now") + &more + &self.warnings.take()
    }
}

const DONE: [&str; 3] = ["textEdited", "accepted", "editingFinished"];

/// A step's result without the signals, and these.
fn parts(line: &str) -> (String, Vec<&str>) {
    let (state, rest) = line.split_once(" | ").unwrap_or((line, ""));
    let is_signal = |w: &&str| PROPERTIES.contains(w) || DONE.contains(w);
    let signals: Vec<&str> = rest.split(' ').take_while(is_signal).collect();
    let more = rest[signals.iter().map(|s| s.len() + 1).sum::<usize>().min(rest.len())..].trim();
    (format!("{state} | {more}"), signals)
}

/// Every property that changed is told of. Another only when Qt tells of it too: it changed on the way. The rest as Qt
/// does.
fn agrees(want: &str, got: &str, changed: &[&str]) -> bool {
    let ((want, asked), (got, sent)) = (parts(want), parts(got));
    let told: Vec<&str> = sent.iter().filter(|s| PROPERTIES.contains(s)).copied().collect();
    let done = |all: &[&str]| -> Vec<bool> {
        let fits = |s: &&str| all.contains(s) && (*s != "textEdited" || changed.contains(&"text"));
        DONE.iter().map(fits).collect()
    };
    let known =
        changed.iter().all(|p| told.contains(p)) && told.iter().all(|p| changed.contains(p) || asked.contains(p));
    want == got && known && done(&asked) == done(&sent)
}

fn replay(name: &str, kind: &str) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/editing");
    let read = |end: &str| std::fs::read_to_string(folder.join(format!("{name}.{end}"))).unwrap();
    let (script, recorded) = (read("txt"), read("out"));
    let mut recorded = recorded.lines().filter_map(|l| l.strip_prefix("    "));
    let (mut wrong, mut steps_played) = (String::new(), 0);
    for case in script.split("\n= ").skip(1) {
        let (head, steps) = case.split_once("\n\n").unwrap();
        let (title, props) = head.split_once('\n').unwrap_or((head, ""));
        let mut steps_here: Vec<(&str, String)> = Vec::new();
        for s in steps.lines().filter(|s| !s.is_empty() && !s.starts_with('#')) {
            match s.strip_prefix("~ ") {
                Some(ours) => steps_here.last_mut().unwrap().1 = ours.into(),
                None => steps_here.push((s, recorded.next().expect("a recording for each step").into())),
            }
        }
        let all: Vec<&str> = steps_here.iter().map(|s| s.0).collect();
        let mut player = Player::new(kind, props, &all);
        wrong += &format!("= {title}\n");
        let before = wrong.len();
        for (i, (step, want)) in steps_here.iter().enumerate() {
            let before = player.values();
            let got = player.play(i, step);
            let after = player.values();
            let differs = |i: &usize| before[*i].to_string() != after[*i].to_string();
            let changed: Vec<&str> = (0..PROPERTIES.len()).filter(differs).map(|i| PROPERTIES[i]).collect();
            steps_played += 1;
            // Undo can silently restore selectedText in TextInput. Require the exact
            // Qt recording, including the absence of a selection notification.
            let silent = kind == "TextInput"
                && *step == "k Z ctrl"
                && changed.contains(&"selectedText")
                && !parts(want).1.contains(&"selectedText");
            let matches = if silent { &got == want } else { agrees(want, &got, &changed) };
            if !matches {
                wrong += &format!("{step}\n  - {want}\n  + {got}\n");
            }
        }
        if wrong.len() == before {
            wrong.truncate(before - title.len() - 3);
        }
        player.root.destroy();
        player.engine.shut_down();
    }
    assert!(wrong.is_empty(), "of {steps_played} steps, these differ:\n{wrong}");
    assert!(recorded.next().is_none(), "{name}.out has more steps than the script");
}

#[test]
#[cfg_attr(target_os = "macos", ignore = "recorded on Linux, whose keys differ")]
fn text_input() {
    replay("input", "TextInput");
}

#[test]
#[cfg_attr(target_os = "macos", ignore = "recorded on Linux, whose keys differ")]
fn text_edit() {
    replay("edit", "TextEdit");
}

#[test]
#[cfg_attr(target_os = "macos", ignore = "recorded on Linux, whose keys differ")]
fn formatted_text_edit() {
    replay("edit_rich", "TextEdit");
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "recorded on macOS, whose keys differ")]
fn text_input_on_a_mac() {
    replay("input_mac", "TextInput");
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "recorded on macOS, whose keys differ")]
fn text_edit_on_a_mac() {
    replay("edit_mac", "TextEdit");
}

/// Where macOS lets Tab stop unless its user asks for all controls, as recorded from Qt's windows there.
#[test]
fn tab_stops_at_text_and_lists() {
    const PAGE: &str = "import QtQuick
import QtQuick.Controls
Item {
    Item { objectName: \"item\"; activeFocusOnTab: true }
    Item { objectName: \"itemButton\"; activeFocusOnTab: true; Accessible.role: Accessible.Button }
    Item { objectName: \"itemEdit\"; activeFocusOnTab: true; Accessible.role: Accessible.EditableText }
    Item { objectName: \"itemList\"; activeFocusOnTab: true; Accessible.role: Accessible.List }
    Button { objectName: \"button\" }
    TextInput { objectName: \"input\"; activeFocusOnTab: true }
    TextInput { objectName: \"inputReadOnly\"; activeFocusOnTab: true; readOnly: true }
    ComboBox { objectName: \"combo\" }
    ComboBox { objectName: \"comboEditable\"; editable: true }
}";
    let desktop = Desktop::new(&crate::root().join("fonts"));
    let engine = Engine::new(Page(PAGE.into()));
    engine.provide(Rc::new(Host::new(desktop.clone())));
    dux_quick::register(&engine);
    dux_controls::register(&engine);
    let root = engine.create("file:///case.qml").unwrap();
    let scene = Scene::new(&engine);
    item::set_parent_item(&root, Some(scene.content()));
    let stops = || {
        let mut names = Vec::<String>::new();
        let mut at = root.clone();
        loop {
            at = focus::next_in_chain(&at, true);
            let name = at.get_named("objectName").unwrap().text().to_string();
            if name.is_empty() || names.contains(&name) {
                return names.join(" ");
            }
            names.push(name);
        }
    };
    let all = "item itemButton itemEdit itemList button input inputReadOnly combo comboEditable";
    assert_eq!(stops(), all);
    desktop.hints.set(StyleHints { tab_to_all: Some(false), ..Default::default() });
    assert_eq!(stops(), "itemEdit itemList input comboEditable");
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "has no primary selection")]
fn the_primary_selection() {
    let press = |player: &Player, pressed| {
        let (pos, button, modifiers, time_ms) = (Point::new(1.0, 8.0), Button::MIDDLE, Modifiers::NONE, player.clock);
        player.scene.input(&match pressed {
            true => InputEvent::PointerPress { pos, button, modifiers, time_ms },
            false => InputEvent::PointerRelease { pos, button, modifiers, time_ms },
        });
    };
    // In a line only the pointer selects for it.
    for (kind, whole, right) in [("TextEdit", "abc", "a"), ("TextInput", "", "")] {
        let player = Player::new(kind, "text: \"abc\"", &[]);
        let selection = dux_quick::host::platform(&player.engine).unwrap().clipboard(ClipboardKind::Selection);
        player.key(player.named("A"), Modifiers::CONTROL, "");
        assert_eq!(selection.text(), whole, "{kind}");
        selection.set_text("");
        player.key(player.named("Home"), Modifiers::NONE, "");
        player.key(player.named("Right"), Modifiers::SHIFT, "");
        assert_eq!(selection.text(), right, "{kind}");

        let text = || player.field.get_named("text").unwrap().to_string();
        press(&player, true);
        selection.set_text("new ");
        assert_eq!(text(), "abc");
        press(&player, false);
        assert_eq!(text(), "new abc");
        player.root.destroy();
        player.engine.shut_down();
    }
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "has no primary selection")]
fn middle_paste_at_the_caret_continues_typing() {
    let mut player = Player::new("TextInput", "width: 240", &[]);
    let selection = dux_quick::host::platform(&player.engine).unwrap().clipboard(ClipboardKind::Selection);
    player.play(0, "t word");
    selection.set_text("source");
    let (pos, button, modifiers) = (Point::new(120., 8.), Button::MIDDLE, Modifiers::NONE);
    player.scene.input(&InputEvent::PointerPress { pos, button, modifiers, time_ms: 1100 });
    player.scene.input(&InputEvent::PointerRelease { pos, button, modifiers, time_ms: 1150 });
    player.play(1, "t xx");
    assert_eq!(player.field.get_named("text").unwrap().to_string(), "wordsourcexx");
    player.play(2, "k Z ctrl");
    assert_eq!(player.field.get_named("text").unwrap().to_string(), "");
    player.root.destroy();
    player.engine.shut_down();
}
