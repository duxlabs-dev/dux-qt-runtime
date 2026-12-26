//! Commands, options and the values given for them.
//!
//! The C++ program reads its command line with CLI11 (BSD-3-Clause, University of Cincinnati). This does what CLI11
//! 2.7 does for the features `qs` uses, including the wording of its errors, as scripts and people know both.

use super::number::{flag_is_on, is_space, sum, to_integer};

/// Exit codes of CLI11.
pub mod code {
    pub const CONVERSION: i32 = 104;
    pub const VALIDATION: i32 = 105;
    pub const REQUIRED: i32 = 106;
    pub const REQUIRES: i32 = 107;
    pub const EXCLUDES: i32 = 108;
    pub const EXTRAS: i32 = 109;
    pub const ARGUMENT_MISMATCH: i32 = 114;
}

pub enum Failure {
    Help,
    Error(i32, String),
}

pub type Result<T> = std::result::Result<T, Failure>;

pub fn error<T>(code: i32, message: String) -> Result<T> {
    Err(Failure::Error(code, message))
}

/// The value of an option, once all of the command line was read.
#[derive(Debug, PartialEq)]
pub enum Value {
    Flag(bool),
    Count(i64),
    Text(String),
    Int(i64),
    List(Vec<String>),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Flag,
    /// A flag that counts how often it is given.
    Count,
    Text,
    /// A number of this many bits.
    Int(u32),
    List,
}

/// The values a number may have, and how help calls them.
pub struct Range {
    pub min: i64,
    pub max: i64,
    pub description: &'static str,
}

pub type OptionId = usize;
pub type AppId = usize;

pub struct Opt {
    pub short: Option<char>,
    pub long: Option<&'static str>,
    pub positional: Option<&'static str>,
    pub kind: Kind,
    pub description: &'static str,
    pub env: Option<&'static str>,
    pub range: Option<Range>,
    pub needs: Vec<OptionId>,
    pub excludes: Vec<OptionId>,
    pub results: Vec<String>,
}

impl Opt {
    /// Names as `-s,--long`, or `name` for one given by its position.
    pub fn new(names: &'static str, kind: Kind) -> Self {
        let mut option = Self {
            short: None,
            long: None,
            positional: None,
            kind,
            description: "",
            env: None,
            range: None,
            needs: Vec::new(),
            excludes: Vec::new(),
            results: Vec::new(),
        };
        for name in names.split(',') {
            if let Some(long) = name.strip_prefix("--") {
                option.long = Some(long);
            } else if let Some(short) = name.strip_prefix('-') {
                option.short = short.chars().next();
            } else {
                option.positional = Some(name);
            }
        }
        option
    }

    pub fn takes_value(&self) -> bool {
        !matches!(self.kind, Kind::Flag | Kind::Count)
    }

    /// The name errors use.
    pub fn name(&self) -> String {
        match (self.long, self.short) {
            (Some(long), _) => format!("--{long}"),
            (None, Some(short)) => format!("-{short}"),
            (None, None) => self.positional.unwrap_or_default().to_owned(),
        }
    }

    /// All names except the positional one, if there are others.
    pub fn all_names(&self) -> String {
        match (self.short, self.long) {
            (Some(short), Some(long)) => format!("-{short},--{long}"),
            _ => self.name(),
        }
    }

    pub fn type_name(&self) -> String {
        let name = match self.kind {
            Kind::Int(_) => "INT",
            _ => "TEXT",
        };
        match &self.range {
            Some(range) => format!("{name}:{}", range.description),
            None => name.to_owned(),
        }
    }

    /// Adds a value, or several given as `[a,b]` to an option that takes them. `[[` and `]]` around a value in which
    /// each character is doubled keep it as it is.
    pub fn add(&mut self, value: &str) {
        if let Some(value) = unescape(value) {
            self.results.push(value);
        } else if let Some(list) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']'))
            && self.kind == Kind::List
        {
            split_list(list).iter().filter(|v| !v.is_empty()).for_each(|v| self.add(v));
        } else {
            self.results.push(value.to_owned());
        }
    }

    pub fn validate(&self, value: &str) -> std::result::Result<(), String> {
        let (Some(Range { min, max, .. }), Kind::Int(bits)) = (&self.range, self.kind) else { return Ok(()) };
        match to_integer(value, bits) {
            Ok(number) if (*min..=*max).contains(&number) => Ok(()),
            _ => Err(format!("Value {value} not in range [{min} - {max}]")),
        }
    }

    /// The value, if one was given.
    pub fn value(&self) -> Result<Option<Value>> {
        let Some(last) = self.results.last() else { return Ok(None) };
        for result in &self.results {
            if let Err(message) = self.validate(result) {
                return error(code::VALIDATION, format!("{}: {message}", self.name()));
            }
        }
        if matches!(self.kind, Kind::Text | Kind::Int(_)) && self.results.len() > 1 {
            let count = self.results.len();
            let message = format!("{}: At most 1 required but received {count}", self.name());
            return error(code::ARGUMENT_MISMATCH, message);
        }
        let failed = || {
            let given = self.results.join(",");
            let given = given.strip_suffix(',').unwrap_or(&given);
            let message = format!("Could not convert: {} = {given}", self.name());
            Failure::Error(code::CONVERSION, message)
        };
        Ok(Some(match self.kind {
            Kind::Flag => Value::Flag(flag_is_on(last).ok_or_else(failed)?),
            Kind::Count => Value::Count(sum(&self.results)),
            Kind::Text => Value::Text(last.clone()),
            Kind::Int(bits) => Value::Int(to_integer(last, bits).map_err(|_| failed())?),
            Kind::List => Value::List(self.results.clone()),
        }))
    }
}

/// Reads `[[aabb]]` as `[ab]`.
fn unescape(value: &str) -> Option<String> {
    if value.len() < 4 {
        return None;
    }
    let inner: Vec<char> = value.strip_prefix("[[")?.strip_suffix("]]")?.chars().collect();
    let (pairs, rest) = inner.as_chunks::<2>();
    if !rest.is_empty() || pairs.iter().any(|[a, b]| a != b) {
        return None;
    }
    Some(format!("[{}]", pairs.iter().map(|[c, _]| *c).collect::<String>()))
}

const BRACKETS: [(char, char); 7] =
    [('"', '"'), ('\'', '\''), ('`', '`'), ('[', ']'), ('(', ')'), ('<', '>'), ('{', '}')];

fn closing(open: char) -> Option<char> {
    BRACKETS.iter().find(|(o, _)| *o == open).map(|(_, close)| *close)
}

/// The end of a quoted part that starts before `start`, or of the text if it does not end.
fn close_quote(text: &[char], start: usize, quote: char) -> usize {
    let mut i = start;
    while i < text.len() && text[i] != quote {
        // Only double quotes know escapes.
        i += if quote == '"' && text[i] == '\\' { 2 } else { 1 };
    }
    i
}

/// The index of what closes the quote or bracket at the start.
fn close_sequence(text: &[char], close: char) -> usize {
    if matches!(close, '"' | '\'' | '`') {
        return close_quote(text, 1, close);
    }
    let mut closers = vec![close];
    let mut i = 1;
    while i < text.len() {
        if closers.last() == Some(&text[i]) {
            closers.pop();
            if closers.is_empty() {
                return i;
            }
        }
        match closing(text[i]) {
            Some(quote @ ('"' | '\'' | '`')) => i = close_quote(text, i + 1, quote),
            Some(close) => closers.push(close),
            None => {}
        }
        i += 1;
    }
    text.len()
}

fn trim(text: &[char]) -> &[char] {
    let start = text.iter().position(|c| !is_space(*c)).unwrap_or(text.len());
    let end = text.iter().rposition(|c| !is_space(*c)).map_or(start, |i| i + 1);
    &text[start..end]
}

/// Splits at commas outside of quotes and brackets.
fn split_list(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut rest = trim(&chars);
    let mut parts = Vec::new();
    while let Some(first) = rest.first() {
        let (part, next) = match closing(*first) {
            Some(close) => {
                let end = close_sequence(rest, close);
                if end >= rest.len() {
                    (rest, rest.len())
                } else {
                    let skip = rest.get(end + 1).is_none_or(|c| *c == ',' || closing(*c).is_some());
                    (&rest[..=end], end + if skip { 2 } else { 1 })
                }
            }
            None => {
                let end = rest.iter().position(|c| *c == ',').unwrap_or(rest.len());
                (&rest[..end], end + 1)
            }
        };
        parts.push(part.iter().collect());
        rest = trim(rest.get(next..).unwrap_or_default());
    }
    parts
}

/// A command, or a group of options of one, which has no name.
pub struct App {
    pub name: String,
    pub description: &'static str,
    /// The heading of an option group. A group without one is hidden.
    pub group: &'static str,
    pub parent: Option<AppId>,
    pub options: Vec<OptionId>,
    pub children: Vec<AppId>,
    pub min_subcommands: usize,
    /// No limit at 0.
    pub max_subcommands: usize,
    /// Whether at least one option must be given.
    pub requires_option: bool,
    pub excluded_options: Vec<OptionId>,
    pub excluded_apps: Vec<AppId>,
    /// How often it was called.
    pub parsed: usize,
    pub parsed_subcommands: Vec<AppId>,
    /// What nothing took.
    pub missing: Vec<String>,
    /// Whether that is more than a `--`.
    pub has_extras: bool,
}

impl App {
    pub fn push_extra(&mut self, argument: String) {
        self.missing.push(argument);
        self.has_extras = true;
    }

    pub fn is_group(&self) -> bool {
        self.name.is_empty()
    }

    pub fn display_name(&self) -> String {
        if self.is_group() { format!("[Option Group: {}]", self.group) } else { self.name.clone() }
    }
}

/// All commands and options. The first command is the program itself, and the first option of a command its `--help`.
pub struct Cli {
    pub apps: Vec<App>,
    pub options: Vec<Opt>,
}

pub const ROOT: AppId = 0;

impl Cli {
    pub fn new(program: &str) -> Self {
        let mut cli = Self { apps: Vec::new(), options: Vec::new() };
        cli.push_app(None, program, "", "");
        cli
    }

    fn push_app(&mut self, parent: Option<AppId>, name: &str, group: &'static str, description: &'static str) -> AppId {
        let id = self.apps.len();
        self.apps.push(App {
            name: name.to_owned(),
            description,
            group,
            parent,
            options: Vec::new(),
            children: Vec::new(),
            min_subcommands: 0,
            max_subcommands: parent.map_or(0, |p| self.apps[p].max_subcommands),
            requires_option: false,
            excluded_options: Vec::new(),
            excluded_apps: Vec::new(),
            parsed: 0,
            parsed_subcommands: Vec::new(),
            missing: Vec::new(),
            has_extras: false,
        });
        if let Some(parent) = parent {
            self.apps[parent].children.push(id);
        }
        if !name.is_empty() {
            self.option(id, "-h,--help", Kind::Flag, "Print this help message and exit");
        }
        id
    }

    pub fn subcommand(&mut self, parent: AppId, name: &'static str, description: &'static str) -> AppId {
        self.push_app(Some(parent), name, "", description)
    }

    pub fn group(&mut self, parent: AppId, name: &'static str, description: &'static str) -> AppId {
        self.push_app(Some(parent), "", name, description)
    }

    pub fn option(&mut self, app: AppId, names: &'static str, kind: Kind, description: &'static str) -> OptionId {
        self.options.push(Opt { description, ..Opt::new(names, kind) });
        let id = self.options.len() - 1;
        self.apps[app].options.push(id);
        id
    }

    pub fn exclude(&mut self, a: OptionId, b: OptionId) {
        self.options[a].excludes.push(b);
        self.options[b].excludes.push(a);
    }

    pub fn exclude_apps(&mut self, a: AppId, b: AppId) {
        self.apps[a].excluded_apps.push(b);
        self.apps[b].excluded_apps.push(a);
    }

    pub fn count(&self, option: OptionId) -> usize {
        self.options[option].results.len()
    }

    /// How much was given to a command: options, subcommands and the command itself.
    pub fn count_all(&self, app: AppId) -> usize {
        let app = &self.apps[app];
        app.options.iter().map(|o| self.count(*o)).sum::<usize>()
            + app.children.iter().map(|c| self.count_all(*c)).sum::<usize>()
            + if app.is_group() { 0 } else { app.parsed }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_split_outside_of_brackets() {
        assert_eq!(split_list("a, b,[c,d],'e,f'"), ["a", "b", "[c,d]", "'e,f'"]);
        assert_eq!(split_list("\"a\\\"b\",c"), ["\"a\\\"b\"", "c"]);
        assert_eq!(split_list("(unclosed, x"), ["(unclosed, x"]);
        assert_eq!(split_list(" ,,x"), ["", "", "x"]);
    }

    #[test]
    fn doubled_characters_escape_a_list() {
        assert_eq!(unescape("[[aa,,bb]]").as_deref(), Some("[a,b]"));
        assert_eq!(unescape("[[]]").as_deref(), Some("[]"));
        assert_eq!(unescape("[[ab]]"), None);
        assert_eq!(unescape("[[]"), None);
    }
}
