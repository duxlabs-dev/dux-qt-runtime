//! Filter rules in the format of `QT_LOGGING_RULES`.
//!
//! Ported from src/core/logging_qtprivate.cpp of dux-qt-runtime (LGPL-3.0-only).

use super::Level;

/// The levels a category shows. Fatal messages always show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CategoryFilter {
    pub debug: bool,
    pub info: bool,
    pub warning: bool,
    pub critical: bool,
}

impl Default for CategoryFilter {
    fn default() -> Self {
        Self { debug: true, info: true, warning: true, critical: true }
    }
}

impl CategoryFilter {
    pub fn shows(&self, level: Level) -> bool {
        match level {
            Level::Debug => self.debug,
            Level::Info => self.info,
            Level::Warning => self.warning,
            Level::Critical => self.critical,
            Level::Fatal => true,
        }
    }

    /// Everything at least as severe as a level.
    pub fn from_level(level: Level) -> Self {
        let debug = level == Level::Debug;
        let info = debug || level == Level::Info;
        let warning = info || level == Level::Warning;
        Self { debug, info, warning, critical: warning || level == Level::Critical }
    }

    pub fn union(self, other: Self) -> Self {
        Self {
            debug: self.debug || other.debug,
            info: self.info || other.info,
            warning: self.warning || other.warning,
            critical: self.critical || other.critical,
        }
    }

    pub fn apply(&mut self, category: &str, rules: &[Rule]) {
        for rule in rules.iter().filter(|r| r.matches(category)) {
            let slots = [
                (Level::Debug, &mut self.debug),
                (Level::Info, &mut self.info),
                (Level::Warning, &mut self.warning),
                (Level::Critical, &mut self.critical),
            ];
            for (level, slot) in slots {
                if rule.level.is_none_or(|l| l == level) {
                    *slot = rule.enabled;
                }
            }
        }
    }

    pub(super) fn bits(self) -> u8 {
        u8::from(self.debug) | u8::from(self.info) << 1 | u8::from(self.warning) << 2 | u8::from(self.critical) << 3
    }

    pub(super) fn from_bits(bits: u8) -> Self {
        Self { debug: bits & 1 != 0, info: bits & 2 != 0, warning: bits & 4 != 0, critical: bits & 8 != 0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pattern {
    Full,
    Prefix,
    Suffix,
    Within,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    category: String,
    pattern: Pattern,
    level: Option<Level>,
    enabled: bool,
}

impl Rule {
    /// `None` for a `*` anywhere but at the ends.
    fn parse(pattern: &str, enabled: bool) -> Option<Self> {
        let levels = [
            (".debug", Level::Debug),
            (".info", Level::Info),
            (".warning", Level::Warning),
            (".critical", Level::Critical),
        ];
        let (name, level) = levels
            .iter()
            .find_map(|(suffix, level)| Some((pattern.strip_suffix(suffix)?, Some(*level))))
            .unwrap_or((pattern, None));

        let (open_end, name) = name.strip_suffix('*').map_or((false, name), |n| (true, n));
        let (open_start, name) = name.strip_prefix('*').map_or((false, name), |n| (true, n));
        if name.contains('*') {
            return None;
        }
        let pattern = match (open_start, open_end) {
            (false, false) => Pattern::Full,
            (false, true) => Pattern::Prefix,
            (true, false) => Pattern::Suffix,
            (true, true) => Pattern::Within,
        };
        Some(Self { category: name.to_owned(), pattern, level, enabled })
    }

    fn matches(&self, category: &str) -> bool {
        match self.pattern {
            Pattern::Full => category == self.category,
            Pattern::Prefix => category.starts_with(&self.category),
            Pattern::Suffix => category.ends_with(&self.category),
            Pattern::Within => category.contains(&self.category),
        }
    }
}

/// The rules of a `;` separated list, and its malformed ones.
pub fn parse_rules(text: &str) -> (Vec<Rule>, Vec<String>) {
    let mut rules = Vec::new();
    let mut malformed = Vec::new();
    for line in text.split(';').map(str::trim) {
        let Some((pattern, value)) = line.split_once('=') else { continue };
        let enabled = match value.trim() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        };
        match enabled.and_then(|enabled| Rule::parse(pattern.trim(), enabled)) {
            Some(rule) => rules.push(rule),
            None => malformed.push(line.to_owned()),
        }
    }
    (rules, malformed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(rules: &str, category: &str) -> CategoryFilter {
        let mut filter = CategoryFilter::from_level(Level::Warning);
        filter.apply(category, &parse_rules(rules).0);
        filter
    }

    #[test]
    fn rules_apply_in_order() {
        let filter = filter("*.debug=true; quickshell.ipc = false;quickshell.*.critical=true", "quickshell.ipc");
        assert_eq!(filter, CategoryFilter { debug: false, info: false, warning: false, critical: true });
    }

    #[test]
    fn stars_match_at_the_ends() {
        assert!(filter("quickshell.*=true", "quickshell.ipc").debug);
        assert!(filter("*.ipc=true", "quickshell.ipc").debug);
        assert!(filter("*shell*=true", "quickshell.ipc").debug);
        assert!(!filter("quickshell=true", "quickshell.ipc").debug);
        assert!(filter("*=true", "x").debug);
    }

    #[test]
    fn malformed_rules_are_reported() {
        let (rules, malformed) = parse_rules("a=b;a*b=true;a=true=false;;just text;ok=true");
        assert_eq!(rules.len(), 1);
        assert_eq!(malformed, ["a=b", "a*b=true", "a=true=false"]);
    }
}
