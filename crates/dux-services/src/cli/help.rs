//! The help text, laid out as CLI11 does it.

use std::fmt::Write;

use super::app::{App, AppId, Cli, Kind, Opt, ROOT};

const COLUMN: usize = 30;
const SHORT_COLUMN: usize = 10;
const RIGHT_COLUMN: usize = 65;
const PARAGRAPH: usize = 80;

/// Writes words into lines of at most `width`, keeping the lines of the text apart.
fn paragraph(out: &mut String, text: &str, width: usize, prefix: &str, mut skip_prefix: bool) {
    for line in text.split_inclusive('\n') {
        if !std::mem::take(&mut skip_prefix) {
            out.push_str(prefix);
        }
        let mut written = 0;
        for word in line.split_ascii_whitespace() {
            if written > 0 && word.len() + 1 + written > width {
                _ = write!(out, "\n{prefix}");
                written = 0;
            }
            if written > 0 {
                out.push(' ');
                written += 1;
            }
            out.push_str(word);
            written += word.len();
        }
        if line.ends_with('\n') {
            out.push('\n');
        }
    }
}

/// Writes a description next to what it describes, or below if that is too long.
fn describe(out: &mut String, left_is_long: bool, description: &str) {
    if !description.is_empty() {
        if left_is_long {
            out.push('\n');
        }
        paragraph(out, description, RIGHT_COLUMN, &" ".repeat(COLUMN), !left_is_long);
    }
    out.push('\n');
}

fn indent(text: &str, prefix: &str) -> String {
    text.split_inclusive('\n')
        .map(|line| if line == "\n" { line.to_owned() } else { format!("{prefix}{line}") })
        .collect()
}

fn description(app: &App) -> String {
    let required = " \n[At least 1 of the following options are required]";
    match app.description.to_owned() + if app.requires_option { required } else { "" } {
        text if text.is_empty() => text,
        text => text + "\n\n",
    }
}

impl Cli {
    /// The help of the last subcommand that was called.
    pub fn help(&self) -> String {
        let mut id = ROOT;
        let mut name = self.apps[ROOT].name.clone();
        while let Some(last) = self.apps[id].parsed_subcommands.last() {
            id = *last;
            _ = write!(name, " {}", self.apps[id].name);
        }

        let app = &self.apps[id];
        let mut out = String::new();
        paragraph(&mut out, &description(app), PARAGRAPH, "", false);
        out += &self.usage(id, &name);
        out += &self.positionals(id);
        out += &self.options_help(id);
        out += &self.subcommands(id);
        out
    }

    fn options_of(&self, app: AppId) -> impl Iterator<Item = &Opt> {
        self.apps[app].options.iter().map(|o| &self.options[*o])
    }

    fn usage(&self, id: AppId, name: &str) -> String {
        let app = &self.apps[id];
        let mut out = format!("\n{name} [OPTIONS]");
        for option in self.options_of(id) {
            if let Some(name) = option.positional {
                let more = if option.kind == Kind::List { "..." } else { "" };
                _ = write!(out, " [{name}{more}]");
            }
        }
        if app.children.iter().any(|c| !self.apps[*c].is_group()) {
            let name = if app.max_subcommands == 1 { "SUBCOMMAND" } else { "SUBCOMMANDS" };
            _ = if app.min_subcommands == 0 { write!(out, " [{name}]") } else { write!(out, " {name}") };
        }
        out + "\n\n"
    }

    fn positionals(&self, app: AppId) -> String {
        let mut out = String::new();
        for option in self.options_of(app) {
            if let Some(name) = option.positional {
                if out.is_empty() {
                    out += "\nPOSITIONALS:\n";
                }
                let left = format!("  {name}{}", self.details(option));
                _ = write!(out, "{left:<COLUMN$}");
                describe(&mut out, left.len() >= COLUMN, option.description);
            }
        }
        out
    }

    fn options_help(&self, app: AppId) -> String {
        let mut out = String::new();
        for option in self.options_of(app).filter(|o| o.positional.is_none()) {
            if out.is_empty() {
                out += "\nOPTIONS:\n";
            }
            out += &self.option_help(option);
        }
        out
    }

    fn option_help(&self, option: &Opt) -> String {
        let details = self.details(option);
        let mut left = String::new();
        if let Some(short) = option.short {
            _ = write!(left, "  -{short}");
            left += if option.long.is_some() { "," } else { &details };
            if left.len() >= SHORT_COLUMN {
                left.push(' ');
            }
        }
        left = format!("{left:<SHORT_COLUMN$}");
        if let Some(long) = option.long {
            _ = write!(left, "--{long}{details}");
            if left.len() >= COLUMN {
                left.push(' ');
            }
        }
        left = format!("{left:<COLUMN$}");
        let is_long = left.len() > COLUMN;
        describe(&mut left, is_long, option.description);
        left
    }

    /// What follows the name of an option: its type, variable and relations to others.
    fn details(&self, option: &Opt) -> String {
        let mut out = String::new();
        if option.takes_value() {
            _ = write!(out, " {}", option.type_name());
            if option.kind == Kind::List {
                out += " ...";
            }
        }
        if let Some(name) = option.env {
            _ = write!(out, " (Env:{name})");
        }
        for (label, others) in [("Needs", &option.needs), ("Excludes", &option.excludes)] {
            if !others.is_empty() {
                let mut names: Vec<String> = others.iter().map(|o| self.options[*o].name()).collect();
                names.sort();
                _ = write!(out, " {label}: {}", names.join(" "));
            }
        }
        out
    }

    fn subcommands(&self, app: AppId) -> String {
        let (groups, commands): (Vec<AppId>, Vec<AppId>) =
            self.apps[app].children.iter().partition(|c| self.apps[**c].is_group());
        let mut out = String::new();
        for group in groups.into_iter().filter(|g| !self.apps[*g].group.is_empty()) {
            _ = writeln!(out, "{}", self.apps[group].display_name());
            paragraph(&mut out, &description(&self.apps[group]), PARAGRAPH, "  ", false);
            out += &indent(&self.options_help(group), "  ");
        }
        if !commands.is_empty() {
            out += "\nSUBCOMMANDS:\n";
        }
        for command in commands {
            let left = format!("  {}", self.apps[command].name);
            _ = write!(out, "{left:<COLUMN$}");
            describe(&mut out, left.len() >= COLUMN, self.apps[command].description);
        }
        out
    }
}
