//! Evaluate family substitutions in configuration order. The platform catalog still
//! supplies the files and faces. Keep parsing out of the per-glyph path.
mod files;
mod select;

use files::Config;
use roxmltree::Node;
use std::{env, sync::OnceLock};

const GENERICS: [&str; 4] = ["sans-serif", "monospace", "serif", "emoji"];
static CONFIG: OnceLock<Config> = OnceLock::new();
static LISTS: [OnceLock<Box<[String]>>; 4] = [const { OnceLock::new() }; 4];

fn config() -> &'static Config {
    CONFIG.get_or_init(Config::read)
}

/// Even the default font has a name to look up.
pub fn warm_up() {
    config();
}

pub fn cjk_language() -> bool {
    matches!(config().lang.split('-').next(), Some("ja" | "ko" | "zh"))
}

pub fn families(mono: bool) -> &'static [String] {
    list(usize::from(mono))
}
fn list(index: usize) -> &'static [String] {
    LISTS[index].get_or_init(|| config().resolve(GENERICS[index]).into_boxed_slice())
}

/// Explicit generic requests use the first available face. For a named family,
/// aliases are a fallback if the name itself is missing.
pub fn preferred(name: &str) -> Option<String> {
    use rune_text::fonts::system_fonts::fontconfig;
    let custom;
    let names = if let Some(i) = GENERICS.iter().position(|g| name.eq_ignore_ascii_case(g)) {
        list(i)
    } else {
        if !config().rules.iter().any(|r| r.tests.iter().any(|t| !t.lang && !t.compare.is_negated() && t.matches(name)))
        {
            return None;
        }
        custom = config().resolve(name);
        &custom
    };
    super::ffi::spare_the_current_config();
    names.iter().find(|n| fontconfig::family_files(&[n]).iter().any(|p| config().allows(p, n))).cloned()
}

fn language() -> String {
    let lang = ["FC_LANG", "LC_ALL", "LC_CTYPE", "LANG"]
        .into_iter()
        .filter_map(|k| env::var(k).ok())
        .find(|v| !v.is_empty())
        .unwrap_or_default();
    language_of(&lang)
}

fn language_of(locale: &str) -> String {
    let lang = locale.split(['.', '@', ':']).next().unwrap_or_default().replace('_', "-").to_ascii_lowercase();
    match lang.as_str() {
        "" | "c" | "posix" => "en".into(),
        _ => lang,
    }
}

#[derive(Clone, Copy)]
enum Mode {
    First,
    Prepend,
    Append,
    Last,
    Assign,
    Replace,
    Delete,
    Clear,
}
#[derive(Clone, Copy)]
enum Binding {
    Strong,
    Same,
    Weak,
}
#[derive(Clone, Copy)]
enum Compare {
    Eq,
    NotEq,
    Contains,
    NotContains,
}

impl Compare {
    fn is_negated(self) -> bool {
        matches!(self, Self::NotEq | Self::NotContains)
    }
}

struct Test {
    lang: bool,
    all: bool,
    compare: Compare,
    values: Vec<String>,
}
struct Edit {
    binding: Binding,
    mode: Mode,
    values: Vec<String>,
}
struct Rule {
    tests: Vec<Test>,
    edits: Vec<Edit>,
}
struct Name<'a> {
    text: &'a str,
    strong: bool,
}

fn values(n: Node, tag: &str) -> Option<Vec<String>> {
    n.children()
        .filter(Node::is_element)
        .map(|v| if v.has_tag_name(tag) { v.text().map(|s| s.trim().to_owned()) } else { None })
        .collect()
}
fn binding(n: Node) -> Binding {
    match n.attribute("binding") {
        Some("same") => Binding::Same,
        Some("strong") => Binding::Strong,
        _ => Binding::Weak,
    }
}

impl Rule {
    fn parse(n: Node) -> Option<Self> {
        let mut tests = vec![];
        let mut edits = vec![];
        if n.has_tag_name("alias") {
            let families = n.children().filter(|v| v.has_tag_name("family")).filter_map(|v| v.text());
            let families = families.map(|s| s.trim_matches(' ').to_owned()).collect();
            tests.push(Test { lang: false, all: false, compare: Compare::Eq, values: families });
            for v in n.children().filter(Node::is_element) {
                let mode = match v.tag_name().name() {
                    "prefer" => Mode::Prepend,
                    "accept" => Mode::Append,
                    "default" => Mode::Last,
                    _ => continue,
                };
                edits.push(Edit { binding: binding(n), mode, values: values(v, "family")? });
            }
        } else if n.has_tag_name("match") && n.attribute("target").unwrap_or("pattern") == "pattern" {
            for v in n.children().filter(Node::is_element) {
                if v.has_tag_name("test") {
                    let lang = match v.attribute("name")? {
                        "lang" => true,
                        "family" => false,
                        _ => return None,
                    };
                    let all = match v.attribute("qual").unwrap_or("any") {
                        "any" => false,
                        "all" => true,
                        _ => return None,
                    };
                    let compare = match v.attribute("compare").unwrap_or("eq") {
                        "eq" => Compare::Eq,
                        "not_eq" => Compare::NotEq,
                        "contains" => Compare::Contains,
                        "not_contains" => Compare::NotContains,
                        _ => return None,
                    };
                    tests.push(Test { lang, all, compare, values: values(v, "string")? });
                } else if v.has_tag_name("edit") && v.attribute("name") == Some("family") {
                    let mode = match v.attribute("mode").unwrap_or("assign") {
                        "prepend" => Mode::Prepend,
                        "prepend_first" => Mode::First,
                        "append" => Mode::Append,
                        "append_last" => Mode::Last,
                        "assign" => Mode::Assign,
                        "assign_replace" => Mode::Replace,
                        "delete" => Mode::Delete,
                        "delete_all" => Mode::Clear,
                        _ => continue,
                    };
                    edits.push(Edit { mode, binding: binding(v), values: values(v, "string")? });
                }
            }
        }
        (!edits.is_empty()).then_some(Self { tests, edits })
    }

    fn apply<'a>(&'a self, lang: &str, names: &mut Vec<Name<'a>>) {
        let mut anchor = None;
        for t in &self.tests {
            if t.lang {
                if !t.matches(lang) {
                    return;
                }
            } else {
                let Some(i) = names.iter().position(|n| t.matches(n.text)) else { return };
                if t.all && !names.iter().all(|n| t.matches(n.text)) {
                    return;
                }
                anchor = Some(i);
            }
        }
        for e in &self.edits {
            let strong = match e.binding {
                Binding::Strong => true,
                Binding::Weak => false,
                // These don't look at the name that matched, as in fontconfig.
                Binding::Same if matches!(e.mode, Mode::First | Mode::Replace) => false,
                Binding::Same => anchor.is_some_and(|i| names[i].strong),
            };
            let insert = e.values.iter().map(|text| Name { text, strong });
            let len = names.len();
            let range = match e.mode {
                Mode::First => {
                    anchor = anchor.map(|i| i + e.values.len());
                    0..0
                }
                Mode::Prepend => {
                    let a = anchor.unwrap_or(0);
                    anchor = anchor.map(|i| i + e.values.len());
                    a..a
                }
                Mode::Append => {
                    let a = anchor.map_or(len, |i| i + 1);
                    a..a
                }
                Mode::Last => len..len,
                Mode::Replace => {
                    anchor = None;
                    0..len
                }
                Mode::Clear => {
                    names.clear();
                    anchor = None;
                    continue;
                }
                Mode::Assign | Mode::Delete => {
                    let range = anchor.map_or(0..len, |i| i..i + 1);
                    if matches!(e.mode, Mode::Delete) {
                        names.drain(range);
                        anchor = None;
                        continue;
                    }
                    anchor = (!e.values.is_empty()).then_some(range.start);
                    range
                }
            };
            if len.saturating_add(e.values.len()) > 4096 {
                return;
            }
            names.splice(range, insert);
        }
    }
}

impl Test {
    fn matches(&self, text: &str) -> bool {
        let eq = self.values.iter().any(|v| match self.compare {
            Compare::Contains | Compare::NotContains => text.to_lowercase().contains(&v.to_lowercase()),
            _ => {
                text.eq_ignore_ascii_case(v)
                    || (self.lang && text.split('-').next().is_some_and(|p| p.eq_ignore_ascii_case(v)))
            }
        });
        eq != self.compare.is_negated()
    }
}

impl Config {
    fn resolve(&self, generic: &str) -> Vec<String> {
        let mut names = vec![Name { text: generic, strong: true }];
        for rule in &self.rules {
            rule.apply(&self.lang, &mut names)
        }
        names.sort_by_key(|n| !n.strong);
        let mut seen = std::collections::HashSet::new();
        names
            .into_iter()
            .filter(|n| !GENERICS.contains(&n.text) && seen.insert(n.text))
            .map(|n| n.text.to_owned())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn resolve(xml: &str, lang: &str) -> Vec<String> {
        let doc = roxmltree::Document::parse(xml).unwrap();
        let c = Config {
            lang: lang.to_string(),
            rules: doc.root_element().children().filter_map(Rule::parse).collect(),
            ..Config::default()
        };
        c.resolve("sans-serif")
    }
    #[test]
    fn project_language_and_family_before_matching() {
        let xml = r#"<fontconfig>
            <alias><family>sans-serif</family><prefer><family>A</family><family>B</family></prefer></alias>
            <match target="pattern"><test name="lang"><string>ko</string></test><test name="family"><string>sans-serif</string></test>
            <edit name="family" mode="prepend"><string>B</string></edit></match>
            <match target="pattern"><test name="family"><string>sans-serif</string></test><test name="lang"><string>zh-cn</string></test>
            <edit name="family" mode="prepend" binding="strong"><string>C</string></edit></match>
        </fontconfig>"#;
        for (lang, expected) in [("zh-cn", "CAB"), ("ko-kr", "AB"), ("zh-tw", "AB")] {
            assert_eq!(resolve(xml, lang).concat(), expected);
        }
    }

    #[test]
    fn editing_lists_respects_strength_and_unsupported_conditions() {
        let xml = r#"<fontconfig>
        <alias><family>sans-serif</family><prefer><family>old</family></prefer>
        <accept><family>b</family></accept><default><family>c</family></default></alias>
        <match><test name="family" compare="contains"><string>ol</string></test>
          <edit name="family" mode="assign" binding="same"><string>a</string></edit></match>
        <match><test name="family" qual="all" compare="not_eq"><string>c</string></test>
          <edit name="family" mode="delete"/></match>
        <match><test name="family"><string>b</string></test><edit name="family" mode="delete"/></match>
        <match><test name="pixelsize"><double>18</double></test><edit name="family" mode="delete"/></match>
        <match><edit name="family" mode="prepend" binding="strong"><string>z</string></edit></match>
        </fontconfig>"#;
        assert_eq!(resolve(xml, "en-us"), ["z", "a", "c"]);
    }

    /// As fc-pattern of fontconfig 2.18.4 says.
    #[test]
    fn no_locale_is_english() {
        let locales = ["", "C", "C.UTF-8", "c.utf8", "POSIX", "C@x", "C:de", "en_US.UTF-8", "ja_JP.UTF-8"];
        let expected = ["en", "en", "en", "en", "en", "en", "en", "en-us", "ja-jp"];
        assert_eq!(locales.map(language_of), expected);
    }

    /// As fc-pattern of fontconfig 2.18.4 does, which takes no other white space for a blank.
    #[test]
    fn blanks_around_the_name_of_an_alias() {
        let alias = |family: &str| {
            let to = "<prefer><family>x</family></prefer>";
            resolve(&format!("<fontconfig><alias><family>{family}</family>{to}</alias></fontconfig>"), "en")
        };
        assert_eq!(alias(" sans-serif "), ["x"]);
        assert!(alias("\nsans-serif\n").is_empty());
    }

    /// As fc-pattern of fontconfig 2.18.4 orders them, the strong ones ahead.
    #[test]
    fn edits_of_the_whole_list() {
        let edited = |rule: &str| {
            let xml = format!(
                r#"<fontconfig><alias><family>sans-serif</family>
                <prefer><family>old</family></prefer><accept><family>b</family></accept></alias>
                <match>{rule}</match></fontconfig>"#
            );
            resolve(&xml, "en-us").join(" ")
        };
        let edit = |mode: &str, binding: &str, name: &str| {
            format!(r#"<edit name="family" mode="{mode}" binding="{binding}"><string>{name}</string></edit>"#)
        };
        let sans = r#"<test name="family"><string>sans-serif</string></test>"#;
        for (edits, expected) in [
            ([edit("prepend_first", "weak", "x"), String::new()], "x old b"),
            ([edit("prepend_first", "same", "x"), edit("prepend", "strong", "z")], "z x old b"),
            ([edit("prepend_first", "weak", "x"), edit("append", "same", "z")], "z x old b"),
            ([edit("assign_replace", "weak", "x"), String::new()], "x"),
            ([edit("assign_replace", "same", "x"), edit("append", "strong", "z")], "z x"),
            ([edit("assign_replace", "strong", "x"), edit("prepend", "same", "z")], "x z"),
            ([r#"<edit name="family" mode="delete_all"/>"#.into(), String::new()], ""),
        ] {
            assert_eq!(edited(&format!("{sans}{}", edits.concat())), expected, "{edits:?}");
        }
        let lacks = |qual: &str, part: &str| {
            format!(r#"<test name="family" qual="{qual}" compare="not_contains"><string>{part}</string></test>"#)
        };
        let last = edit("append_last", "weak", "x");
        assert_eq!(edited(&(lacks("any", "mono") + &last)), "old b x");
        assert_eq!(edited(&(lacks("all", "SER") + &last)), "old b");
        let is_sans = r#"<test name="family" compare="contains"><string>sans</string></test>"#;
        assert_eq!(edited(&(is_sans.to_owned() + &lacks("all", "mono") + &last)), "old b x");
    }
}
