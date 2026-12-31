use super::*;
use dux_quick::{
    text_document::lines::{self, Run, Style},
    text_edit::text_edit,
};
use dux_scene::Color;
use std::{ptr, sync::LazyLock};
use syntect::{
    highlighting::{
        Color as Ink, FontStyle, HighlightState, Highlighter, RangedHighlightIterator, StyleModifier, Theme, ThemeItem,
    },
    parsing::{ParseState, ParsingError, ScopeStack, SyntaxReference, SyntaxSet},
};

pub fn register(e: &Engine) {
    e.register("org.kde.syntaxhighlighting", &[], &[("Repository", &REPOSITORY), ("SyntaxHighlighter", &HIGHLIGHTER)]);
}

class! {
    REPOSITORY "Repository", mod repository {
        kind: Kind::Singleton;
        methods {
            "definitionForName" => |o, a| {
                let name = definition(&arg(a, 0).text());
                Ok(o.engine().js().object(&[("name", Value::str(name))]))
            };
        }
    }
}

class! {
    HIGHLIGHTER "SyntaxHighlighter", mod highlight {
        state: |_| Rc::new(SyntaxHighlighter::default());
        props {
            EDIT "textEdit": Ty::Object("TextEdit");
            REPO "repository": Ty::Object("Repository");
            DEFINITION "definition": Ty::Var;
            THEME "theme": Ty::String;
        }
    }
}
use highlight::*;

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_nonewlines);

fn definition(token: &str) -> &'static str {
    match token.to_ascii_lowercase().as_str() {
        "sh" | "txt" | "plaintext" | "" => "None",
        "bash" => "Bash",
        "ts" | "typescript" => "TypeScript",
        "qml" => "QML",
        _ => SYNTAXES.find_syntax_by_token(token).map_or("None", |s| &s.name),
    }
}

fn palette(light: bool) -> Theme {
    let mut theme = Theme::default();
    let ink = |dark: u32, bright: u32| {
        let [_, r, g, b] = (if light { bright } else { dark }).to_be_bytes();
        Some(Ink { r, g, b, a: 255 })
    };
    theme.settings.foreground = ink(0xf8f8f2, 0x575f66);
    for (scope, foreground, bold) in [
        ("comment", ink(0x75715e, 0x607880), false),
        ("keyword, storage", ink(0xf92672, 0xfa8d3e), light),
        ("keyword.operator", ink(0xf8f8f2, 0xed9366), false),
        ("string", ink(0xe6db74, 0x86b300), false),
        ("constant", ink(0xae81ff, 0xff9940), false),
        ("entity.name.type, support.type, support.function", ink(0x66d9ef, 0x55b4d4), false),
    ] {
        theme.scopes.push(ThemeItem {
            scope: scope.parse().unwrap(),
            style: StyleModifier {
                foreground,
                font_style: Some(if bold { FontStyle::BOLD } else { FontStyle::empty() }),
                ..Default::default()
            },
        });
    }
    theme
}

fn detach(edit: Option<Obj>, o: &Obj) {
    forget(o);
    if let Some(d) = edit.and_then(|e| e.obj(text_edit::TEXT_DOCUMENT)) {
        lines::unobserve(&d, o);
        lines::clear(&d);
    }
}

/// What a line leaves to the next one: an open comment, say.
#[derive(Clone, PartialEq)]
struct State {
    parser: ParseState,
    colors: HighlightState,
}

/// The state each line begins in, which says how far an edit reaches. Most lines share it with one shortly before.
#[derive(Default)]
struct Known {
    /// The definition and theme they are for.
    of: Option<(*const SyntaxReference, *const Theme)>,
    begins: Vec<Rc<State>>,
}

#[derive(Default)]
struct SyntaxHighlighter(RefCell<Known>);

/// Without colors there is no use for what is known of the lines.
fn forget(o: &Obj) {
    o.state::<SyntaxHighlighter>().unwrap().0.take();
}

impl Native for SyntaxHighlighter {
    fn complete(&self, o: &Obj) {
        if let Some(d) = o.obj(EDIT).and_then(|e| e.obj(text_edit::TEXT_DOCUMENT)) {
            lines::observe(&d, o, |o, delta| {
                if delta.is_some() {
                    rehighlight(o)
                }
            });
            rehighlight(o);
        }
    }
    fn changed(&self, o: &Obj, slot: Slot, old: &Value) {
        if !o.is_complete() {
            return;
        }
        if slot == EDIT {
            detach(old.as_object(), o);
            self.complete(o);
        } else {
            rehighlight(o)
        }
    }
    fn leaving(&self, o: &Obj) {
        detach(o.obj(EDIT), o);
    }
}

fn rehighlight(o: &Obj) {
    static MONOKAI: LazyLock<Theme> = LazyLock::new(|| palette(false));
    static AYU: LazyLock<Theme> = LazyLock::new(|| palette(true));
    let Some(edit) = o.obj(EDIT) else { return };
    let Some(doc) = edit.obj(text_edit::TEXT_DOCUMENT) else { return };
    let name = match o.get(DEFINITION) {
        Value::Js(r) => o.engine().js().get(&r, "name").text(),
        value => value.text(),
    };
    let token = match &*name {
        "Bash" => "sh",
        "TypeScript" | "QML" => "js",
        n => n,
    };
    let Some(syntax) = SYNTAXES.find_syntax_by_token(token).filter(|_| o.obj(REPO).is_some()) else {
        forget(o);
        return lines::clear(&doc);
    };
    let theme: &Theme = match &*o.string(THEME) {
        "ayu Light" => &AYU,
        "Monokai" | "" => &MONOKAI,
        other => {
            o.warn(&format!("Unknown highlighting theme {other:?}"));
            forget(o);
            return lines::clear(&doc);
        }
    };
    let highlighter = Highlighter::new(theme);
    let Some((mut stale, count)) = lines::take_stale(&doc, o) else { return };
    let native = o.state::<SyntaxHighlighter>().unwrap();
    // Empty until all went well.
    let Known { of, begins: mut old } = native.0.take();
    let new = Some((ptr::from_ref(syntax), ptr::from_ref(theme)));
    if of != new {
        stale = 0..count;
        let colors = HighlightState::new(&highlighter, ScopeStack::new());
        old = vec![Rc::new(State { parser: ParseState::new(syntax), colors })];
    }
    if !stale.is_empty() {
        // Those of the lines behind the edit, which hold if the first of them still begins as it did.
        let mut behind = old.split_off((old.len() + stale.end).saturating_sub(count).max(1));
        old.truncate(stale.start + 1);
        let first = old.len() - 1;
        let mut state = State::clone(&old[first]);
        for i in first..count {
            if let Err(e) = highlight(&doc, i, &mut state, &highlighter) {
                lines::clear(&doc);
                o.warn(&format!("Could not highlight line {}: {e}", i + 1));
                return;
            }
            let next = i + 1;
            if next == count {
                break;
            }
            if let Some(n) = next.checked_sub(stale.end)
                && *behind[n] == state
            {
                old.extend(behind.drain(n..));
                break;
            }
            let shared = old.iter().rev().take(8).find(|s| ***s == state).cloned();
            old.push(shared.unwrap_or_else(|| Rc::new(state.clone())));
        }
        // These runs are its own.
        lines::take_stale(&doc, o);
    }
    native.0.replace(Known { of: new, begins: old });
}

fn highlight(doc: &Obj, line: usize, state: &mut State, highlighter: &Highlighter) -> Result<(), ParsingError> {
    let mut result = Ok(());
    lines::set_line(doc, line, |text| {
        let ops = match state.parser.parse_line(text, &SYNTAXES) {
            Ok(ops) => ops,
            Err(e) => {
                result = Err(e);
                return vec![];
            }
        };
        RangedHighlightIterator::new(&mut state.colors, &ops, text, highlighter)
            .map(|(s, _, range)| {
                let c = s.foreground;
                let style = Style {
                    color: Some(Color::from_u8(c.r, c.g, c.b, c.a)),
                    bold: s.font_style.contains(FontStyle::BOLD),
                    ..Default::default()
                };
                Run { range, style }
            })
            .collect()
    });
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_changes_theme_and_language_without_changing_text() {
        let edit = crate::tests::qml(
            r#"import org.kde.syntaxhighlighting
TextEdit {
    id: editor
    text: "def greet():\n    return '☕'"
    property string lang: "py"
    property string scheme: "Monokai"
    SyntaxHighlighter {
        textEdit: editor
        repository: Repository
        definition: Repository.definitionForName(editor.lang)
        theme: editor.scheme
    }
}"#,
        );
        let doc = edit.obj(text_edit::TEXT_DOCUMENT).unwrap();
        let set = |name, value: &str| edit.set(edit.ty().slot(dux_engine::Atom::new(name)).unwrap(), value);
        let color = |line| lines::with_runs(&doc, |l| l.runs(line).first().and_then(|r| r.style.color)).flatten();
        assert_eq!(color(0), Some(Color::from_rgb(0xf92672)));
        set("scheme", "ayu Light");
        assert_eq!(color(0), Some(Color::from_rgb(0xfa8d3e)));
        set("text", "pass\n# ☕\nreturn 0");
        assert_eq!(color(2), Some(Color::from_rgb(0xfa8d3e)));
        set("lang", "plaintext");
        assert_eq!(color(2), None);
        assert_eq!(&*edit.get_named("text").unwrap().text(), "pass\n# ☕\nreturn 0");
    }
}
