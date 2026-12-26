//! The text of one desktop entry.
//!
//! Ported from src/core/desktopentry.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::collections::{BTreeMap, HashMap};

use super::DESKTOP_ENTRY;
use crate::env::Env;
use crate::log;
use crate::log::Logger;
use crate::qt::text::quote;

/// A desktop entry of type Application.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopEntry {
    pub id: String,
    pub name: String,
    pub generic_name: String,
    /// The window class the application says it will use.
    pub startup_class: String,
    /// Not meant for menus and launchers.
    pub no_display: bool,
    /// Masks the entries of the same id in less important directories.
    pub hidden: bool,
    pub comment: String,
    pub icon: String,
    /// `Exec` as written.
    pub exec_string: String,
    /// `Exec` as arguments, without field codes.
    pub command: Vec<String>,
    pub working_directory: String,
    pub run_in_terminal: bool,
    pub categories: Vec<String>,
    pub keywords: Vec<String>,
    pub actions: Vec<DesktopAction>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopAction {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub exec_string: String,
    pub command: Vec<String>,
}

/// A locale as `lang_TERRITORY.CODESET@modifier`, without the codeset.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Locale {
    pub language: String,
    pub territory: String,
    pub modifier: String,
}

impl Locale {
    pub fn parse(text: &str) -> Self {
        let (rest, modifier) = text.split_once('@').unwrap_or((text, ""));
        let rest = rest.split_once('.').map_or(rest, |(name, _)| name);
        let (language, territory) = rest.split_once('_').unwrap_or((rest, ""));
        Self { language: language.into(), territory: territory.into(), modifier: modifier.into() }
    }

    /// The language that messages are shown in.
    pub fn system(env: &Env) -> Self {
        Self::parse(env.non_empty("LC_MESSAGES").or_else(|| env.get("LANG")).unwrap_or(""))
    }

    /// How well a key in the `other` locale suits this one. Zero is not at all.
    fn match_score(&self, other: &Self) -> u32 {
        let differs = |ours: &str, theirs: &str| !theirs.is_empty() && ours != theirs;
        if self.language != other.language
            || differs(&self.modifier, &other.modifier)
            || differs(&self.territory, &other.territory)
        {
            return 0;
        }
        1 + 2 * u32::from(!other.territory.is_empty()) + u32::from(!other.modifier.is_empty())
    }
}

type Group = BTreeMap<String, (Locale, String)>;

fn list(value: &str) -> Vec<String> {
    value.split(';').filter(|v| !v.is_empty()).map(str::to_owned).collect()
}

/// Reads an entry. One that isn't an application has no name.
pub fn parse_entry(id: &str, text: &str, locale: &Locale, logger: &Logger) -> DesktopEntry {
    let mut entry = DesktopEntry { id: id.to_owned(), ..Default::default() };
    let mut actions = HashMap::new();
    let mut order = Vec::new();

    let mut finish = |name: &str, mut group: Group| {
        if name == "Desktop Entry" {
            if group.get("Type").is_none_or(|(_, value)| value != "Application") {
                return;
            }
            for (key, (_, text)) in group {
                match key.as_str() {
                    "Name" => entry.name = text,
                    "GenericName" => entry.generic_name = text,
                    "StartupWMClass" => entry.startup_class = text,
                    "NoDisplay" => entry.no_display = text == "true",
                    "Hidden" => entry.hidden = text == "true",
                    "Comment" => entry.comment = text,
                    "Icon" => entry.icon = text,
                    "Exec" => {
                        entry.command = parse_exec(&text, logger);
                        entry.exec_string = text;
                    }
                    "Path" => entry.working_directory = text,
                    "Terminal" => entry.run_in_terminal = text == "true",
                    "Categories" => entry.categories = list(&text),
                    "Keywords" => entry.keywords = list(&text),
                    "Actions" => order = list(&text),
                    _ => {}
                }
            }
        } else if let Some(id) = name.strip_prefix("Desktop Action ") {
            let mut get = |key: &str| group.remove(key).map(|(_, value)| value).unwrap_or_default();
            let exec_string = get("Exec");
            let action = DesktopAction {
                id: id.to_owned(),
                name: get("Name"),
                icon: get("Icon"),
                command: parse_exec(&exec_string, logger),
                exec_string,
            };
            actions.insert(action.id.clone(), action);
        }
    };

    let mut group_name = "";
    let mut group = Group::new();
    for line in text.strip_prefix('\u{feff}').unwrap_or(text).split('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(name) = trimmed.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
            finish(group_name, std::mem::take(&mut group));
            group_name = name;
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=') else {
            let line = quote(line);
            log!(logger, DESKTOP_ENTRY, Warning, "Encountered invalid line in desktop entry (no =) {line}");
            continue;
        };

        let (key, key_locale) = match key.split_once('[') {
            Some((name, rest)) if !rest.is_empty() => {
                let mut inner = rest.chars();
                inner.next_back();
                (name, Locale::parse(inner.as_str()))
            }
            _ => (key, Locale::default()),
        };
        if let Some((old, _)) = group.get(key) {
            let old_score = locale.match_score(old);
            let better = locale.match_score(&key_locale) > old_score;
            if !better && (old_score != 0 || !key_locale.language.is_empty()) {
                continue;
            }
        }
        group.insert(key.to_owned(), (key_locale, value.to_owned()));
    }
    finish(group_name, group);

    entry.actions = order.iter().filter_map(|id| actions.get(id).cloned()).collect();
    entry
}

/// Splits an `Exec` value into arguments, dropping its field codes.
pub fn parse_exec(exec: &str, logger: &Logger) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut in_string = false;
    // Backslashes are escaped once as a string value and once more inside quotes.
    let mut escape = 0;
    let mut percent = false;

    for c in exec.chars() {
        if escape == 0 && c == '\\' {
            escape = 1;
        } else if in_string {
            match (escape, c) {
                (_, '\\') => {
                    escape += 1;
                    if escape == 4 {
                        current.push('\\');
                        escape = 0;
                    }
                }
                (0, '"' | '\'') => in_string = false,
                (0, _) => current.push(c),
                (1 | 3, _) => {
                    current.push(match c {
                        's' => ' ',
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        _ => {
                            log!(
                                logger,
                                DESKTOP_ENTRY,
                                Warning,
                                "Illegal escape sequence in desktop entry exec string: {exec}"
                            );
                            c
                        }
                    });
                    escape = 0;
                }
                _ => {
                    current.push(c);
                    escape = 0;
                }
            }
        } else if escape != 0 {
            current.push(c);
            escape = 0;
        } else if percent {
            if c == '%' {
                current.push('%');
            }
            percent = false;
        } else {
            match c {
                '%' => percent = true,
                '"' | '\'' => in_string = true,
                ' ' if current.is_empty() => {}
                ' ' => arguments.push(std::mem::take(&mut current)),
                _ => current.push(c),
            }
        }
    }
    if !current.is_empty() {
        arguments.push(current);
    }
    arguments
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(locale: &str, text: &str) -> DesktopEntry {
        parse_entry("id", text, &Locale::parse(locale), &Logger::default())
    }

    #[test]
    fn exec_arguments() {
        let cases: [(&str, &[&str]); 12] = [
            ("firefox %u", &["firefox"]),
            ("env A=b  app --x=%f %%", &["env", "A=b", "app", "--x=", "%"]),
            (r#"sh -c "echo 'a b'""#, &["sh", "-c", "echo a", "b"]),
            (r#"app "two words" 'single one'"#, &["app", "two words", "single one"]),
            (r#"app "" end"#, &["app", "end"]),
            (r"app a\ b", &["app", "a b"]),
            (r#"app "a\sb\nc""#, &["app", "a b\nc"]),
            (r#"app "a\\\\b""#, &["app", r"a\b"]),
            (r#"app "a\\"b""#, &["app", "a\"b"]),
            (r#"app "a\\$b""#, &["app", "a$b"]),
            (r#"app "a\qb""#, &["app", "aqb"]),
            (r#"app "%u""#, &["app", "%u"]),
        ];
        for (exec, expected) in cases {
            assert_eq!(parse_exec(exec, &Logger::default()), expected, "{exec}");
        }
    }

    #[test]
    fn picks_the_closest_locale() {
        let text = "[Desktop Entry]\nType=Application\nName=Default\nName[de]=Deutsch\nName[de_AT]=Wien\n\
                    Name[sr@latin]=Latinica\nName[sr]=Cirilica\nName[fr_CA]=Quebec\n";
        let cases = [
            ("", "Default"),
            ("C.UTF-8", "Default"),
            ("de_DE.UTF-8", "Deutsch"),
            ("de_AT.UTF-8", "Wien"),
            ("sr_RS.UTF-8@latin", "Latinica"),
            ("sr_RS", "Cirilica"),
            ("fr_FR", "Default"),
            ("fr_CA", "Quebec"),
        ];
        for (locale, expected) in cases {
            assert_eq!(parse(locale, text).name, expected, "{locale}");
        }
        // The unlocalised key wins over a foreign one before it.
        assert_eq!(parse("en_US", "[Desktop Entry]\nType=Application\nName[de]=D\nName=N").name, "N");
    }

    #[test]
    fn system_locale_prefers_messages() {
        let env = Env::from_iter([("LANG", "de_DE.UTF-8"), ("LC_MESSAGES", "")]);
        assert_eq!(Locale::system(&env).language, "de");
        assert_eq!(Locale::system(&env.with("LC_MESSAGES", "fr_FR")).language, "fr");
    }

    #[test]
    fn reads_every_field() {
        let entry = parse(
            "",
            "\u{feff}# comment\n[Desktop Entry]\r\nType=Application\r\nName=App\nGenericName=Tool\nComment=Does = things\n\
             StartupWMClass=app-class\nNoDisplay=true\nIcon=app\nExec=app %U\nPath=/opt\nTerminal=true\n\
             Categories=A;B;;\nKeywords=x;y\nActions=new;missing;old;\nX-Own=1\n\
             [Desktop Action old]\nName=Old\nExec=app --old\n[Desktop Action new]\nName=New\nIcon=add\nExec=app --new\n\
             [Desktop Action unlisted]\nName=No\n",
        );
        assert_eq!((entry.name.as_str(), entry.generic_name.as_str()), ("App", "Tool"));
        assert_eq!(entry.comment, "Does = things");
        assert_eq!(entry.startup_class, "app-class");
        assert!(entry.no_display && entry.run_in_terminal && !entry.hidden);
        assert_eq!(entry.exec_string, "app %U");
        assert_eq!(entry.command, ["app"]);
        assert_eq!(entry.working_directory, "/opt");
        assert_eq!(entry.categories, ["A", "B"]);
        assert_eq!(entry.keywords, ["x", "y"]);
        let actions: Vec<_> = entry.actions.iter().map(|a| (a.id.as_str(), a.name.as_str())).collect();
        assert_eq!(actions, [("new", "New"), ("old", "Old")]);
        assert_eq!(entry.actions[0].command, ["app", "--new"]);
        assert_eq!(entry.actions[0].icon, "add");
    }

    #[test]
    fn ignores_other_types() {
        assert_eq!(parse("", "[Desktop Entry]\nType=Link\nName=x\n").name, "");
        assert_eq!(parse("", "[Desktop Entry]\nName=x\n").name, "");
        assert_eq!(parse("", "no equals\n[Desktop Entry]\n[]\n[\n=\n").name, "");
    }
}
