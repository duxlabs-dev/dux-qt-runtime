use super::files::Config;
use std::path::Path;

pub(super) struct Selector {
    accept: bool,
    pattern: Pattern,
}
enum Pattern {
    Glob(String),
    Fields(Vec<(String, String)>),
}

impl Selector {
    pub(super) fn parse(n: roxmltree::Node) -> Vec<Self> {
        let mut out = vec![];
        for group in n.children() {
            let accept = match group.tag_name().name() {
                "acceptfont" => true,
                "rejectfont" => false,
                _ => continue,
            };
            for p in group.children() {
                if p.has_tag_name("glob")
                    && let Some(g) = p.text()
                {
                    out.push(Self { accept, pattern: Pattern::Glob(g.trim().to_string()) });
                } else if p.has_tag_name("pattern") {
                    let fields: Option<Vec<_>> = p
                        .children()
                        .filter(|v| v.has_tag_name("patelt"))
                        .map(|v| {
                            let key = v.attribute("name")?;
                            if !matches!(key, "family" | "file" | "style") {
                                return None;
                            }
                            Some((key.to_string(), v.first_element_child()?.text()?.trim().to_string()))
                        })
                        .collect();
                    if let Some(fields) = fields.filter(|f| !f.is_empty()) {
                        out.push(Self { accept, pattern: Pattern::Fields(fields) })
                    }
                }
            }
        }
        out
    }
}

fn glob(pattern: &str, value: &str) -> bool {
    let (mut p, mut v) = (pattern.as_bytes(), value.as_bytes());
    let mut star = None;
    while let Some((&ch, rest)) = v.split_first() {
        match p.split_first() {
            Some((b'*', tail)) => {
                star = Some((tail, v));
                p = tail;
            }
            Some((&c, tail)) if c == ch || c == b'?' => {
                p = tail;
                v = rest;
            }
            _ => {
                if let Some((tail, old)) = star
                    && let Some((_, next)) = old.split_first()
                {
                    star = Some((tail, next));
                    p = tail;
                    v = next
                } else {
                    return false;
                }
            }
        }
    }
    p.iter().all(|c| *c == b'*')
}

impl Config {
    pub(super) fn allows(&self, file: &Path, family: &str) -> bool {
        if !self.dirs.is_empty() && !self.dirs.iter().any(|dir| file.starts_with(dir)) {
            return false;
        }
        let mut rejected = false;
        for selector in &self.selectors {
            let hit = match &selector.pattern {
                Pattern::Glob(g) => glob(g, &file.to_string_lossy()),
                Pattern::Fields(fields) => fields.iter().all(|(k, v)| match k.as_str() {
                    "family" => family.eq_ignore_ascii_case(v),
                    "file" => file.to_string_lossy() == *v,
                    "style" => file
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .and_then(|s| s.rsplit_once('-'))
                        .is_some_and(|(_, style)| style.eq_ignore_ascii_case(v)),
                    _ => false,
                }),
            };
            if hit {
                if selector.accept {
                    return true;
                }
                rejected = true
            }
        }
        !rejected
    }
}

#[test]
fn accept_beats_reject_and_globs_cover_the_whole_path() {
    // As fc-list of fontconfig 2.18.4.
    assert!(glob("*/abc", "/etc/abc"));
    assert!(glob("*abc", "/etc/abc"));
    assert!(!glob("etc/abc", "/etc/abc"));
    assert!(glob("/etc/*/a?c", "/etc/one/two/abc"));
    assert!(!glob("/etc/*/a?c", "/etc/one/two/abcc"));
    let xml = r#"<selectfont><rejectfont><glob>/etc/*</glob></rejectfont>
       <acceptfont><glob>/etc/abc</glob></acceptfont></selectfont>"#;
    let doc = roxmltree::Document::parse(xml).unwrap();
    let c = Config { selectors: Selector::parse(doc.root_element()), ..Config::default() };
    assert!(c.allows(Path::new("/etc/abc"), "a"));
    assert!(!c.allows(Path::new("/etc/xyz"), "a"));
}
