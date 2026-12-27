use super::{Rule, language, select::Selector};
use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(super) struct Config {
    pub(super) lang: String,
    pub(super) rules: Vec<Rule>,
    pub(super) dirs: Vec<PathBuf>,
    pub(super) selectors: Vec<Selector>,
}

fn home() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from)
}

fn path(n: roxmltree::Node, parent: &Path) -> Option<PathBuf> {
    let text = n.text()?.trim();
    if let Some(rest) = text.strip_prefix("~/") {
        return Some(home()?.join(rest));
    }
    let data = n.has_tag_name("dir");
    let base = match n.attribute("prefix") {
        Some("xdg") => {
            let (key, default) = if data { ("XDG_DATA_HOME", ".local/share") } else { ("XDG_CONFIG_HOME", ".config") };
            env::var_os(key).filter(|v| !v.is_empty()).map(PathBuf::from).or_else(|| Some(home()?.join(default)))?
        }
        Some("cwd") => env::current_dir().ok()?,
        Some("relative") | None | Some("default") => parent.to_owned(),
        _ => return None,
    };
    Some(base.join(text))
}

/// fontconfig's own 48-guessfamily.conf uses this prefix without declaring it, and fontconfig lets it pass.
fn declared(xml: String) -> String {
    if !xml.contains("xsi:") || xml.contains("xmlns:xsi") {
        return xml;
    }
    xml.replacen("<fontconfig", "<fontconfig xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"", 1)
}

impl Config {
    pub(super) fn read() -> Self {
        let root = env::var_os("FONTCONFIG_PATH")
            .and_then(|s| env::split_paths(&s).next())
            .unwrap_or_else(|| "/etc/fonts".into());
        let file = env::var_os("FONTCONFIG_FILE").unwrap_or_else(|| "fonts.conf".into());
        let mut config = Config { lang: language(), ..Self::default() };
        config.include(&root.join(file), false, &mut HashSet::new(), 0);
        config
    }

    fn include(&mut self, file: &Path, optional: bool, seen: &mut HashSet<PathBuf>, depth: usize) {
        if depth > 48 || seen.len() > 4096 || !seen.insert(file.canonicalize().unwrap_or_else(|_| file.to_owned())) {
            return;
        }
        if file.is_dir() {
            let mut paths = fs::read_dir(file)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension().is_some_and(|x| x == "conf")
                        && p.file_name().is_some_and(|n| n.as_encoded_bytes().first().is_some_and(u8::is_ascii_digit))
                })
                .collect::<Vec<_>>();
            paths.sort();
            for path in paths {
                self.include(&path, false, seen, depth + 1)
            }
            return;
        }
        let xml = match fs::read_to_string(file) {
            Ok(xml) => declared(xml),
            Err(e) => {
                if !optional || e.kind() != std::io::ErrorKind::NotFound {
                    eprintln!("Fontconfig warning: {}: {e}", file.display())
                }
                return;
            }
        };
        let options = roxmltree::ParsingOptions { allow_dtd: true, nodes_limit: 100_000, ..Default::default() };
        let doc = match roxmltree::Document::parse_with_options(&xml, options) {
            Ok(doc) => doc,
            Err(e) => {
                eprintln!("Fontconfig warning: {}: {e}", file.display());
                return;
            }
        };
        let parent = file.parent().unwrap_or(Path::new("."));
        for n in doc.root_element().children().filter(roxmltree::Node::is_element) {
            match n.tag_name().name() {
                "dir" => {
                    if let Some(dir) = path(n, parent) {
                        self.dirs.push(dir)
                    }
                }
                "reset-dirs" => self.dirs.clear(),
                "include" => {
                    if let Some(p) = path(n, parent) {
                        self.include(
                            &p,
                            matches!(n.attribute("ignore_missing"), Some("yes" | "true" | "1")),
                            seen,
                            depth + 1,
                        )
                    }
                }
                "selectfont" => self.selectors.extend(Selector::parse(n)),
                _ => self.rules.extend(Rule::parse(n)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_with_an_undeclared_prefix_counts() {
        let xml = r#"<?xml version="1.0"?>
            <!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
            <fontconfig>
            <match><test name="family" compare="contains"><string>mono</string></test>
            <edit name="family" mode="append_last"><string>monospace</string></edit></match>
            <match><test name="genericfamily" qual="all"><const xsi:nil="true"/></test>
            <edit name="genericfamily" mode="append"><const>monospace</const></edit></match>
            </fontconfig>"#;
        let file = env::temp_dir().join(format!("dux-fonts-{}.conf", std::process::id()));
        fs::write(&file, xml).unwrap();
        let mut config = Config::default();
        config.include(&file, false, &mut HashSet::new(), 0);
        fs::remove_file(&file).unwrap();
        assert_eq!(config.rules.len(), 1);
    }
}
