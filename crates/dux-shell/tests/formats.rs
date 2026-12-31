//! The formats of a `TextEdit`'s lines, in the rows that are laid out and not only as they are known.
mod fake;
use dux_engine::{Obj, Value};
use dux_quick::{field, text_document::lines, text_edit::text_edit};
use dux_scene::*;
use fake::{Fake, shell};
use std::{any::Any, ops::Range, rc::Rc};

const LETTER: u32 = 88;
const BACKSPACE: u32 = 0x0100_0003;

/// Lays nothing out and keeps what it was asked for.
struct Noting;
#[derive(Debug)]
struct Asked(TextRequest, [TextLine; 1]);

impl TextLayout for Asked {
    fn size(&self) -> Size {
        Size::new(self.0.text.len() as f64, 1.)
    }
    fn natural_width(&self) -> f64 {
        self.size().w
    }
    fn lines(&self) -> &[TextLine] {
        &self.1
    }
    fn truncated(&self) -> bool {
        false
    }
    fn caret(&self, _: usize, _: Affinity) -> Rect {
        Rect::default()
    }
    fn hit(&self, _: Point) -> (usize, Affinity) {
        (0, Affinity::After)
    }
    fn range_rects(&self, _: Range<usize>) -> Vec<Rect> {
        Vec::new()
    }
    fn link_at(&self, _: Point) -> Option<Rc<str>> {
        None
    }
    fn objects(&self) -> Vec<(usize, Rect)> {
        Vec::new()
    }
    fn ink(&self) -> Rect {
        Rect::default()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl TextEngine for Noting {
    fn layout(&self, r: &TextRequest) -> Rc<dyn TextLayout> {
        let (range, rect) = (0..r.text.len(), Rect::default());
        Rc::new(Asked(r.clone(), [TextLine { range, rect, baseline: 0., height: 0., right_to_left: false }]))
    }
    fn metrics(&self, _: &FontSpec) -> FontMetrics {
        FontMetrics::default()
    }
    fn advance(&self, _: &str, _: &FontSpec) -> f64 {
        0.
    }
    fn tight_bounds(&self, _: &str, _: &FontSpec) -> Rect {
        Rect::default()
    }
    fn outline(&self, _: &str, _: &FontSpec) -> Path {
        Path::default()
    }
    fn add_font_file(&self, _: &std::path::Path) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
    fn families(&self) -> Vec<String> {
        Vec::new()
    }
    fn resolve_family(&self, _: &FontSpec) -> String {
        String::new()
    }
    fn epoch(&self) -> u64 {
        0
    }
}

struct Rig {
    platform: Rc<Fake>,
    root: Obj,
}
impl Rig {
    /// Two editors with colors of their own, of which the second is for new texts, and one that is told its formats.
    fn new() -> Self {
        let platform = Fake::new(None, None);
        platform.text.replace(Rc::new(Noting));
        let root = shell(
            &platform,
            Default::default(),
            r#"import org.kde.syntaxhighlighting
import Quickshell.Widgets
FloatingWindow {
    id: win
    property string lang
    property string scheme
    component Code: TextEdit {
        id: t
        property int cut: 0
        width: 300; height: 300
        textFormat: TextEdit.PlainText
        // Hears of an edit before the highlighter does, and can make another.
        TextDecorations {
            document: t.textDocument
            onContentsChanged: { const n = t.cut; t.cut = 0; if (n) t.remove(Math.max(0, t.length - n), t.length) }
        }
        SyntaxHighlighter {
            textEdit: t
            repository: Repository
            definition: Repository.definitionForName(win.lang)
            theme: win.scheme
        }
    }
    property alias old: old
    property alias fresh: fresh
    property alias told: told
    Code { id: old }
    Code { id: fresh }
    TextEdit { id: told; width: 300; height: 300; textFormat: TextEdit.PlainText }
    TextDecorations { document: told.textDocument }
}"#,
        );
        let rig = Self { platform, root };
        rig.turn();
        rig.platform.open_windows()[0].tell(WindowEvent::ActiveChanged(true));
        rig
    }
    /// Presses a key a few times with the caret somewhere, each stroke for itself, and undoes them at once.
    fn type_and_undo(&self, o: &Obj, at: usize, key: u32, times: usize) {
        call(o, "forceActiveFocus", &[]);
        put(o, "cursorPosition", at);
        let text = if key == BACKSPACE { "\u{8}" } else { "x" };
        for _ in 0..times {
            self.platform.open_windows()[0].handler.input(InputEvent::Key(KeyEvent {
                pressed: true,
                key,
                text: text.into(),
                modifiers: Modifiers::NONE,
                repeat: false,
                scan_code: 0,
                plain: 0,
                time_ms: 0,
            }));
        }
        call(o, "undo", &[]);
    }
    fn turn(&self) {
        self.platform.turn();
        self.root.engine().poll();
    }
    fn get(&self, name: &str) -> Obj {
        self.root.get_named(name).unwrap().as_object().unwrap()
    }
    /// What the text looks like in an editor that never had another one.
    fn anew(&self, text: &str) -> Vec<Shown> {
        let fresh = self.get("fresh");
        set(&fresh, "");
        self.turn();
        set(&fresh, text);
        self.turn();
        shown(&fresh)
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        self.root.destroy();
        self.root.engine().shut_down();
    }
}

/// Where a row starts, its text and the colors and weights in it.
type Shown = (usize, String, Vec<(Range<usize>, Option<Color>, bool)>);

fn shown(edit: &Obj) -> Vec<Shown> {
    let page = field::page(edit).unwrap();
    let rows = page.rows.iter().map(|r| {
        let asked = &r.layout.as_any().downcast_ref::<Asked>().unwrap().0;
        let spans = asked.spans.iter().map(|s| (s.range.clone(), s.color, s.font.weight == 700)).collect();
        (r.start, asked.text.to_string(), spans)
    });
    rows.collect()
}

/// The same by what is known of its lines.
fn known(edit: &Obj) -> Vec<Shown> {
    let doc = edit.obj(text_edit::TEXT_DOCUMENT).unwrap();
    let text = text(edit);
    let mut start = 0;
    let line = |(i, line): (usize, &str)| {
        let spans =
            |l: &lines::Lines| l.runs(i).iter().map(|r| (r.range.clone(), r.style.color, r.style.bold)).collect();
        let at = start;
        start += line.len() + 1;
        (at, line.to_string(), lines::with_runs(&doc, spans).unwrap())
    };
    text.split('\n').enumerate().map(line).collect()
}

fn text(o: &Obj) -> Rc<str> {
    o.get_named("text").unwrap().text()
}
fn put(o: &Obj, name: &str, value: impl Into<Value>) {
    o.set(o.ty().slot(dux_engine::Atom::new(name)).unwrap(), value.into());
}
fn set(o: &Obj, text: &str) {
    put(o, "text", text);
}
fn call(o: &Obj, name: &str, args: &[Value]) {
    o.engine().invoke(o, name, args).unwrap().unwrap();
}
fn insert(o: &Obj, at: usize, text: &str) {
    call(o, "insert", &[at.into(), text.into()]);
}
/// As `TextDecorations.setLine` does.
fn mark(o: &Obj, line: usize) {
    let style = lines::Style { bold: true, ..Default::default() };
    let doc = o.obj(text_edit::TEXT_DOCUMENT).unwrap();
    lines::set_line(&doc, line, |t| if t.is_empty() { vec![] } else { vec![lines::Run { range: 0..1, style }] });
}

#[test]
fn rows_look_as_in_a_new_editor() {
    const PARTS: &[&str] = &[
        "\n",
        "\n",
        "x",
        " ",
        "'",
        "\"",
        "`",
        "\"\"\"",
        "/*",
        "*/",
        "// ",
        "# é\n",
        "☕",
        "pass\n",
        "return 1\n",
        "def f(a):\n",
        "let s = r#\"",
        "\"#;\n",
        "<script>\n",
        "</script>\n",
        "<!--",
        "-->",
        "cat <<EOF\n",
        "EOF\n",
        "var a = 1; /* b\n c */\n",
    ];
    // Of one of them again and again the start and the end of two texts can have more in common than there is.
    const REPEATED: &[&str] = &["pass\n", "a\n\"\"\"\n", "\n", "/*\n*/\n"];
    const LANGS: &[&str] = &["py", "rs", "js", "html", "cpp", "rb", "bash", "txt"];
    let mut seed = 7u32;
    let mut random = |n: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) as usize % n
    };
    let rig = Rig::new();
    let [old, told] = ["old", "told"].map(|n| rig.get(n));
    for round in 0..2000 {
        if random(20) == 0 {
            put(&rig.root, "lang", LANGS[random(LANGS.len())]);
            put(&rig.root, "scheme", ["Monokai", "ayu Light"][random(2)]);
        }
        let line = REPEATED[random(REPEATED.len())];
        if random(3) == 0 {
            let start = line.repeat(2 + random(4));
            let is_other = *text(&told) != *start;
            set(&old, &start);
            set(&told, &start);
            rig.turn();
            // As in Qt, where a text set anew has no formats.
            assert!(!is_other || shown(&told).iter().all(|row| row.2.is_empty()), "round {round}: {:?}", shown(&told));
        }
        for o in [&old, &told] {
            let mut did = Vec::new();
            for _ in 0..=random(3) {
                let now = text(o);
                let mut place = || {
                    let mut at = now.floor_char_boundary(random(now.len() + 1));
                    if random(2) == 0 {
                        at = now[..at].rfind('\n').map_or(0, |i| i + 1);
                    }
                    (at, now[..at].encode_utf16().count())
                };
                let ((at, from), (_, to)) = (place(), place());
                let new = match random(2) {
                    0 => line.repeat(1 + random(2)),
                    _ => (0..=random(3)).map(|_| PARTS[random(PARTS.len())]).collect(),
                };
                let what = random(12);
                match what {
                    0..3 => insert(o, from, &new),
                    3 => call(o, "remove", &[from.min(to).into(), from.max(to).into()]),
                    4 => call(o, "undo", &[]),
                    5 => call(o, "redo", &[]),
                    6..8 => set(o, &format!("{now}{new}")),
                    8 => set(o, &format!("{}{new}{}", &now[..at], &now[at..])),
                    9 => set(o, &now[at..]),
                    10 => rig.type_and_undo(o, from, [LETTER, BACKSPACE][random(2)], 1 + random(9)),
                    _ => {
                        let count = now.split('\n').count();
                        mark(o, random(count));
                        mark(o, random(count));
                        if *o == old {
                            put(o, "cut", random(20));
                        }
                        // Code gets its own colors again at the next edit.
                        call(o, "remove", &[from.min(to).into(), from.max(to).into()]);
                        insert(o, 0, "a");
                    }
                }
                did.push((what, at, new));
            }
            rig.turn();
            assert_eq!(shown(o), known(o), "round {round}: {did:?}");
        }
        assert_eq!(shown(&old), rig.anew(&text(&old)), "round {round}");
    }
}

#[test]
fn an_edit_of_long_code_is_not_colored_from_the_start() {
    let rig = Rig::new();
    let old = rig.get("old");
    put(&rig.root, "lang", "py");
    let time = |f: &dyn Fn()| {
        let start = std::time::Instant::now();
        f();
        rig.turn();
        start.elapsed()
    };
    let whole = time(&|| set(&old, &"def f(x):\n    # a comment\n    return 'text'\n".repeat(700)));
    let keys = (0..9).map(|i| time(&|| insert(&old, i, "x"))).min().unwrap();
    // As a chat does with each word it gets.
    let words = (0..9).map(|_| time(&|| set(&old, &format!("{} word", text(&old))))).min().unwrap();
    assert!(keys * 10 < whole && words * 10 < whole, "{keys:?} a key and {words:?} a word, {whole:?} at first");
}
