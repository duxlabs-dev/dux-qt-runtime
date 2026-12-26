//! Reads the arguments into the options they name.
//!
//! What follows after a subcommand belongs to it for as long as it takes it, and then to the command it is part of.

use super::app::{AppId, Cli, Failure, Kind, OptionId, ROOT, Result, code, error};
use crate::env::Env;

#[derive(Clone, Copy, PartialEq)]
enum Class {
    /// `--`
    Mark,
    Subcommand,
    /// `++`, which ends a subcommand.
    End,
    Long,
    Short,
    None,
}

fn starts_option(rest: &str) -> bool {
    rest.bytes().next().is_some_and(|b| b != b'-' && b > b'!')
}

/// Splits `--name=value`.
fn split_long(argument: &str) -> Option<(&str, &str)> {
    let rest = argument.strip_prefix("--").filter(|r| starts_option(r))?;
    Some(rest.split_once('=').unwrap_or((rest, "")))
}

/// Splits `-nrest`.
fn split_short(argument: &str) -> Option<(&str, &str)> {
    let rest = argument.strip_prefix('-').filter(|r| starts_option(r))?;
    Some(rest.split_at(rest.chars().next()?.len_utf8()))
}

/// Joins as CLI11 does, where an empty part still leaves its comma.
fn join(parts: impl Iterator<Item = String>) -> String {
    let mut out = String::new();
    let mut joined = 0;
    for part in parts {
        if out.len() > joined {
            joined = out.len();
            out.push(',');
        }
        out += &part;
    }
    out
}

impl Cli {
    /// Reads all arguments, without the program itself.
    pub fn parse(&mut self, arguments: &[String], env: &Env) -> Result<()> {
        // The next argument is the last.
        let mut arguments = arguments.iter().rev().cloned().collect();
        self.parse_app(ROOT, &mut arguments)?;

        if self.wants_help(ROOT, false) {
            return Err(Failure::Help);
        }
        self.read_env(ROOT, env);
        self.check_requirements(ROOT)?;
        for option in self.in_order(ROOT) {
            self.options[option].value()?;
        }
        self.check_extras(ROOT)
    }

    /// The options of a command and all below it, each after those it wins over.
    pub fn in_order(&self, app: AppId) -> Vec<OptionId> {
        let mut options = self.apps[app].options.clone();
        for child in &self.apps[app].children {
            options.extend(self.in_order(*child));
        }
        options
    }

    fn find_subcommand(&self, app: AppId, name: &str, ignore_used: bool) -> Option<AppId> {
        self.apps[app].children.iter().copied().find(|child| {
            // An empty argument matches the first option group, and so is dropped.
            let child = &self.apps[*child];
            child.name == name && !(ignore_used && child.parsed > 0)
        })
    }

    fn can_start_subcommand(&self, app: AppId) -> bool {
        let app = &self.apps[app];
        app.max_subcommands == 0 || app.parsed_subcommands.len() < app.max_subcommands
    }

    fn is_subcommand(&self, app: AppId, name: &str, ignore_used: bool) -> bool {
        self.can_start_subcommand(app) && self.find_subcommand(app, name, ignore_used).is_some()
            || self.apps[app].parent.is_some_and(|parent| self.is_subcommand(parent, name, ignore_used))
    }

    fn find_short(&self, app: AppId, name: &str) -> Option<OptionId> {
        let mut chars = name.chars();
        let (Some(short), None) = (chars.next(), chars.next()) else { return None };
        self.apps[app].options.iter().copied().find(|o| self.options[*o].short == Some(short))
    }

    fn find_option(&self, app: AppId, class: Class, name: &str) -> Option<OptionId> {
        match class {
            Class::Short => self.find_short(app, name),
            _ => self.apps[app].options.iter().copied().find(|o| self.options[*o].long == Some(name)),
        }
    }

    fn classify(&self, app: AppId, argument: &str, ignore_used: bool) -> Class {
        if argument == "--" {
            return Class::Mark;
        }
        if self.is_subcommand(app, argument, ignore_used) {
            return Class::Subcommand;
        }
        if split_long(argument).is_some() {
            return Class::Long;
        }
        if let Some((name, rest)) = split_short(argument) {
            let digit = |text: &str| text.starts_with(|c: char| c.is_ascii_digit());
            // A negative number, as no option is named by a digit.
            let is_number = digit(name) || name == "." && digit(rest);
            return if is_number { Class::None } else { Class::Short };
        }
        if argument == "++" && !self.apps[app].is_group() && self.apps[app].parent.is_some() {
            return Class::End;
        }
        if let Some((parent, name)) = argument.split_once('.')
            && let Some(parent) = self.find_subcommand(app, parent, ignore_used)
            && self.classify(parent, name, ignore_used) == Class::Subcommand
        {
            return Class::Subcommand;
        }
        Class::None
    }

    fn parse_app(&mut self, app: AppId, arguments: &mut Vec<String>) -> Result<()> {
        self.count_parsed(app);
        let mut only_positionals = false;
        while let Some(argument) = arguments.last() {
            let class = if only_positionals { Class::None } else { self.classify(app, argument, true) };
            let goes_on = match class {
                Class::Mark => {
                    arguments.pop();
                    only_positionals = true;
                    let waits = self.apps[app].options.iter().any(|o| {
                        let option = &self.options[*o];
                        option.positional.is_some() && option.results.is_empty()
                    });
                    if waits || app == ROOT {
                        self.apps[app].missing.push("--".to_owned());
                    }
                    waits || app == ROOT
                }
                Class::End => {
                    arguments.pop();
                    false
                }
                Class::Subcommand => self.parse_subcommand(app, arguments)?,
                Class::Long | Class::Short => self.parse_option(app, arguments, class, false)?,
                Class::None => self.parse_positional(app, arguments)?,
            };
            if !goes_on {
                break;
            }
        }
        Ok(())
    }

    fn count_parsed(&mut self, app: AppId) {
        self.apps[app].parsed += 1;
        for child in self.apps[app].children.clone() {
            if self.apps[child].is_group() {
                self.count_parsed(child);
            }
        }
    }

    fn parse_subcommand(&mut self, app: AppId, arguments: &mut Vec<String>) -> Result<bool> {
        let Some(name) = arguments.pop() else { return Ok(false) };
        let mut found = self.find_subcommand(app, &name, true);
        if found.is_none()
            && let Some((parent, rest)) = name.split_once('.')
        {
            found = self.find_subcommand(app, parent, true);
            if found.is_some() {
                arguments.push(rest.to_owned());
            }
        }
        match found {
            Some(subcommand) => {
                self.apps[app].parsed_subcommands.push(subcommand);
                self.parse_app(subcommand, arguments)?;
                Ok(true)
            }
            // It is one of a command further up.
            None => {
                arguments.push(name);
                Ok(false)
            }
        }
    }

    fn parse_positional(&mut self, app: AppId, arguments: &mut Vec<String>) -> Result<bool> {
        let Some(argument) = arguments.pop() else { return Ok(false) };
        let takes = self.apps[app].options.iter().copied().find(|o| {
            let option = &self.options[*o];
            option.positional.is_some() && (option.results.is_empty() || option.kind == Kind::List)
        });
        if let Some(option) = takes {
            self.options[option].add(&argument);
            return Ok(true);
        }
        // A subcommand that was used before is not recognized as one, but may be repeated.
        if self.can_start_subcommand(app)
            && let Some(subcommand) = self.find_subcommand(app, &argument, false)
        {
            self.parse_app(subcommand, arguments)?;
            return Ok(true);
        }
        let parent = self.apps[app].parent.unwrap_or(app);
        if self.apps[app].is_group() && app != ROOT
            || self.can_start_subcommand(parent) && self.find_subcommand(parent, &argument, false).is_some()
        {
            arguments.push(argument);
            return Ok(false);
        }
        self.apps[app].push_extra(argument);
        Ok(true)
    }

    /// Reads an option and its value. False if the command doesn't know it and leaves it to others.
    fn parse_option(&mut self, app: AppId, arguments: &mut Vec<String>, class: Class, local: bool) -> Result<bool> {
        let Some(argument) = arguments.last().cloned() else { return Ok(false) };
        let split = if class == Class::Long { split_long(&argument) } else { split_short(&argument) };
        let Some((name, value)) = split else { return Ok(false) };

        let Some(option) = self.find_option(app, class, name) else {
            for child in self.apps[app].children.clone() {
                if self.apps[child].is_group() && self.parse_option(child, arguments, class, local)? {
                    return Ok(true);
                }
            }
            if self.apps[app].is_group() && self.apps[app].parent.is_some() {
                return Ok(false);
            }
            if class == Class::Long && self.parse_dotted(app, arguments, name, value)? {
                return Ok(true);
            }
            if local {
                return Ok(false);
            }
            arguments.pop();
            self.apps[app].push_extra(argument);
            return Ok(true);
        };

        arguments.pop();
        let option = &mut self.options[option];
        if !option.takes_value() {
            let given = if class == Class::Long && !matches!(value, "" | "{}") { value } else { "true" };
            option.add(given);
            if class == Class::Short && !value.is_empty() {
                arguments.push(format!("-{value}"));
            }
        } else if !value.is_empty() {
            option.add(value);
        } else if let Some(next) = arguments.pop() {
            option.add(&next);
        } else {
            let message = format!("{}: 1 required {} missing", option.name(), option.type_name());
            return error(code::ARGUMENT_MISMATCH, message);
        }
        Ok(true)
    }

    /// Reads `--command.option`.
    fn parse_dotted(&mut self, app: AppId, arguments: &mut Vec<String>, name: &str, value: &str) -> Result<bool> {
        let Some(dot) = name.bytes().skip(1).position(|b| b == b'.').map(|i| i + 1) else { return Ok(false) };
        let (command, option) = (&name[..dot], &name[dot + 1..]);
        if option.is_empty() {
            return Ok(false);
        }
        let Some(command) = self.find_subcommand(app, command, false) else { return Ok(false) };
        if !self.can_start_subcommand(app) && !self.apps[app].parsed_subcommands.contains(&command) {
            return Ok(false);
        }

        let before = arguments.clone();
        arguments.pop();
        let class = if option.len() > 1 {
            let value = if value.is_empty() { String::new() } else { format!("={value}") };
            arguments.push(format!("--{option}{value}"));
            Class::Long
        } else {
            arguments.extend((!value.is_empty()).then(|| value.to_owned()));
            arguments.push(format!("-{option}"));
            Class::Short
        };
        if starts_option(option) && self.parse_option(command, arguments, class, true)? {
            self.apps[app].parsed_subcommands.push(command);
            self.count_parsed(app);
            return Ok(true);
        }
        *arguments = before;
        Ok(false)
    }

    /// Whether the last subcommand called was asked for help, or one it is part of.
    fn wants_help(&self, app: AppId, asked: bool) -> bool {
        let app = &self.apps[app];
        let asked = asked || app.options.first().is_some_and(|help| !app.is_group() && self.count(*help) > 0);
        match app.parsed_subcommands.as_slice() {
            [] => asked,
            subcommands => subcommands.iter().any(|s| self.wants_help(*s, asked)),
        }
    }

    fn read_env(&mut self, app: AppId, env: &Env) {
        for option in self.apps[app].options.clone() {
            let option = &mut self.options[option];
            if option.results.is_empty()
                && let Some(value) = option.env.and_then(|name| env.non_empty(name))
                && option.validate(value).is_ok()
            {
                option.add(value);
            }
        }
        for child in self.apps[app].children.clone() {
            if self.apps[child].is_group() || self.count_all(child) > 0 {
                self.read_env(child, env);
            }
        }
    }

    fn check_requirements(&self, id: AppId) -> Result<()> {
        let app = &self.apps[id];
        let options = app.excluded_options.iter().filter(|o| self.count(**o) > 0).map(|o| self.options[*o].name());
        let apps = app.excluded_apps.iter().filter(|a| self.count_all(**a) > 0).map(|a| self.apps[*a].display_name());
        if let Some(excluder) = options.chain(apps).last() {
            if self.count_all(id) > 0 {
                return error(code::EXCLUDES, format!("{} excludes {excluder}", app.display_name()));
            }
            return Ok(());
        }

        for option in app.options.iter().map(|o| &self.options[*o]).filter(|o| !o.results.is_empty()) {
            if let Some(missing) = option.needs.iter().find(|o| self.count(**o) == 0) {
                let message = format!("{} requires {}", option.name(), self.options[*missing].name());
                return error(code::REQUIRES, message);
            }
            if let Some(other) = option.excludes.iter().find(|o| self.count(**o) > 0) {
                let message = format!("{} excludes {}", option.name(), self.options[*other].name());
                return error(code::EXCLUDES, message);
            }
        }
        if app.parsed_subcommands.len() < app.min_subcommands {
            return error(code::REQUIRED, "A subcommand is required".to_owned());
        }

        let groups = || app.children.iter().copied().filter(|c| self.apps[*c].is_group());
        let given = app.options.iter().any(|o| self.count(*o) > 0) || groups().any(|g| self.count_all(g) > 0);
        if app.requires_option && !given {
            // The first option is --help, which does not count but still takes its place.
            let options = join(app.options.iter().enumerate().map(|(i, o)| match i {
                0 => String::new(),
                _ => self.options[*o].all_names(),
            }));
            let groups = join(groups().map(|g| self.apps[g].display_name()));
            return error(code::REQUIRED, format!("At least 1 option from [{options},{groups}] is required"));
        }

        for child in &app.children {
            let is_group = self.apps[*child].is_group();
            if is_group && app.requires_option && self.count_all(*child) == 0 {
                continue;
            }
            if is_group || self.apps[*child].parsed > 0 {
                self.check_requirements(*child)?;
            }
        }
        Ok(())
    }

    fn check_extras(&self, id: AppId) -> Result<()> {
        let app = &self.apps[id];
        if app.has_extras {
            let prefix = if app.is_group() { String::new() } else { format!("{}: ", app.name) };
            let what = if app.missing.len() > 1 { "arguments were" } else { "argument was" };
            let missing = app.missing.join(" ");
            // CLI11 takes a separator off the end, whether or not it is one.
            let missing = missing.strip_suffix(' ').unwrap_or(&missing);
            let message = format!("{prefix}The following {what} not expected: {missing}");
            return error(code::EXTRAS, message);
        }
        app.children.iter().filter(|c| self.apps[**c].parsed > 0).try_for_each(|c| self.check_extras(*c))
    }
}
