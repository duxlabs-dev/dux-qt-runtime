//! RegExp, and the String methods that take a regular expression.
//!
//! Matching runs on `regress`, which implements ECMAScript regular expression semantics. ASCII text is matched as
//! UTF-8, where byte offsets are code-unit offsets; other text is matched as UTF-16, so offsets, `lastIndex` and
//! non-unicode patterns see code units exactly as JavaScript does.

use std::borrow::Borrow;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use regress::{Limit, Spent};
use rustc_hash::FxHashMap;

use super::arg;
use super::regexp_simple::Simple;
use super::regexp_syntax::{self, Mode};
use crate::object::*;
use crate::ops::MAX_STRING_LEN;
use crate::strings::StrId;
use crate::value::{Id, Slot, Value, to_integer};
use crate::vm::{Res, Vm};
use crate::wide::Units;

/// Maximum entries retained in a VM's compiled RegExp cache before clearing.
const REGEXP_CACHE_LIMIT: usize = 64;
/// Maximum pattern byte length cached in [`RegExpCache`]; larger dynamic patterns bypass the cache
/// so giant automatons are not pinned across incremental GC cycles.
const REGEXP_CACHE_MAX_PATTERN_BYTES: usize = 4096;

/// Immutable compiled regular expression shared across [`RegExpData`] instances and the VM cache.
pub struct CompiledRegExp {
    pub source: Box<str>,
    pub flags: Box<str>,
    pub regex: regress::Regex,
    /// The pattern matches just its own text.
    literal: bool,
    /// Finds the pattern in ASCII text.
    simple: Option<Simple>,
}

/// Whether nothing in `pattern` or `flags` means anything but the text itself.
fn is_literal(pattern: &str, flags: &str) -> bool {
    !pattern.is_empty() && !pattern.contains(is_syntax) && flags.chars().all(|f| f == 'g')
}

fn is_syntax(c: char) -> bool {
    !c.is_ascii() || "^$\\.*+?()[]{}|/\n\r".contains(c)
}

#[derive(Clone)]
pub struct RegExpData {
    pub compiled: Arc<CompiledRegExp>,
    pub last_index: f64,
}

impl RegExpData {
    #[inline]
    pub(crate) fn source(&self) -> &str {
        &self.compiled.source
    }
    #[inline]
    pub(crate) fn flags(&self) -> &str {
        &self.compiled.flags
    }
    #[inline]
    pub(crate) fn regex(&self) -> &regress::Regex {
        &self.compiled.regex
    }
    fn has(&self, flag: char) -> bool {
        self.compiled.flags.contains(flag)
    }
    pub(crate) fn global(&self) -> bool {
        self.has('g')
    }
    pub(crate) fn sticky(&self) -> bool {
        self.has('y')
    }
    fn full_unicode(&self) -> bool {
        self.has('u') || self.has('v')
    }
}

trait CacheKey {
    fn parts(&self) -> (&str, &str);
}

impl PartialEq for dyn CacheKey + '_ {
    fn eq(&self, other: &Self) -> bool {
        self.parts() == other.parts()
    }
}

impl Eq for dyn CacheKey + '_ {}

impl Hash for dyn CacheKey + '_ {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.parts().hash(state);
    }
}

struct OwnedRegExpKey(Box<str>, Box<str>);

impl CacheKey for OwnedRegExpKey {
    fn parts(&self) -> (&str, &str) {
        (&self.0, &self.1)
    }
}

impl PartialEq for OwnedRegExpKey {
    fn eq(&self, other: &Self) -> bool {
        self.parts() == other.parts()
    }
}

impl Eq for OwnedRegExpKey {}

impl Hash for OwnedRegExpKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.parts().hash(state);
    }
}

impl<'a> Borrow<dyn CacheKey + 'a> for OwnedRegExpKey {
    fn borrow(&self) -> &(dyn CacheKey + 'a) {
        self
    }
}

struct BorrowedRegExpKey<'a>(&'a str, &'a str);

impl CacheKey for BorrowedRegExpKey<'_> {
    fn parts(&self) -> (&str, &str) {
        (self.0, self.1)
    }
}

/// Bounded per-VM cache of compiled regular expressions, keyed by raw `(pattern, flags)` strings.
/// Cleared on full GC / `trim_idle()`.
#[derive(Default)]
pub(crate) struct RegExpCache {
    map: FxHashMap<OwnedRegExpKey, Arc<CompiledRegExp>>,
}

impl RegExpCache {
    pub(crate) fn get(&self, pattern: &str, flags: &str) -> Option<Arc<CompiledRegExp>> {
        let key = BorrowedRegExpKey(pattern, flags);
        self.map.get(&key as &dyn CacheKey).cloned()
    }

    pub(crate) fn insert(
        &mut self,
        pattern: Box<str>,
        flags: Box<str>,
        compiled: Arc<CompiledRegExp>,
    ) {
        if self.map.len() >= REGEXP_CACHE_LIMIT {
            self.map.clear();
        }
        self.map.insert(OwnedRegExpKey(pattern, flags), compiled);
    }

    pub(crate) fn heap_bytes(&self, seen_shared: &mut std::collections::HashSet<usize>) -> usize {
        let mut bytes = std::mem::size_of::<Self>().saturating_add(
            crate::mem_stats::hash_table_bytes::<(OwnedRegExpKey, Arc<CompiledRegExp>)>(
                self.map.capacity(),
            ),
        );
        for (k, v) in &self.map {
            bytes = bytes
                .saturating_add(k.0.len())
                .saturating_add(k.1.len())
                .saturating_add(crate::mem_stats::compiled_regexp_bytes(v, seen_shared));
        }
        bytes
    }

    #[cfg(all(test, feature = "compiler"))]
    pub(crate) fn len(&self) -> usize {
        self.map.len()
    }
}

const ESCAPE_HINT: &str = "To match special characters like ( ) [ ] { } + * ? . literally, escape them with a backslash (e.g. \"\\\\(\") or test for them with String.includes instead.";

pub enum CompileError {
    Flags,
    Pattern(String),
}

/// Validates and orders the flags, then compiles the pattern.
pub fn compile(pattern: &str, flags: &str) -> Result<(regress::Regex, String), CompileError> {
    const ORDER: &str = "dgimsuvy";
    let mut seen = [false; 8];
    for c in flags.chars() {
        let Some(i) = ORDER.find(c) else {
            return Err(CompileError::Flags);
        };
        if seen[i] {
            return Err(CompileError::Flags);
        }
        seen[i] = true;
    }
    if seen[5] && seen[6] {
        return Err(CompileError::Flags);
    }
    let ordered: String = ORDER
        .chars()
        .zip(seen)
        .filter(|(_, s)| *s)
        .map(|(c, _)| c)
        .collect();
    let rflags = regress::Flags {
        icase: seen[2],
        multiline: seen[3],
        dot_all: seen[4],
        unicode: seen[5],
        unicode_sets: seen[6],
        ..Default::default()
    };
    let mode = if rflags.unicode_sets {
        Mode::UnicodeSets
    } else if rflags.unicode {
        Mode::Unicode
    } else {
        Mode::Legacy
    };
    if let Some(code) =
        regexp_syntax::check(&crate::strings::units_of(pattern), mode, &EngineUnicode)
    {
        return Err(CompileError::Pattern(code.message().into()));
    }
    let expanded = rewrite_named_refs(pattern, rflags.unicode_sets);
    let pattern = expanded.as_deref().unwrap_or(pattern);
    // Without the unicode flags a pattern is code units, like the text it matches.
    // A carrier pattern holds lone surrogates, which only code points can pass on.
    let compiled = if (rflags.unicode || rflags.unicode_sets) && crate::strings::has_mark(pattern) {
        let points = char::decode_utf16(crate::strings::units_of(pattern)).map(|r| match r {
            Ok(c) => c as u32,
            Err(e) => e.unpaired_surrogate() as u32,
        });
        regress::Regex::from_unicode(points, rflags)
    } else if rflags.unicode || rflags.unicode_sets {
        regress::Regex::with_flags(pattern, rflags)
    } else {
        regress::Regex::from_unicode(
            crate::strings::units_of(pattern).into_iter().map(u32::from),
            rflags,
        )
        .or_else(|_| regress::Regex::with_flags(pattern, rflags))
    };
    match compiled {
        Ok(r) => Ok((r, ordered)),
        Err(e) => Err(CompileError::Pattern(e.to_string())),
    }
}

/// A pattern's named groups (name and capture index) and its `\\k<name>` references outside classes (span and
/// name).
struct NamedRefs {
    groups: Vec<(String, usize)>,
    refs: Vec<(usize, usize, String)>,
}

fn scan_named_refs(chars: &[char], nested_classes: bool) -> NamedRefs {
    let mut found = NamedRefs {
        groups: Vec::new(),
        refs: Vec::new(),
    };
    let (mut i, mut depth, mut count) = (0, 0usize, 0usize);
    let name_at = |from: usize| {
        let end = chars[from..]
            .iter()
            .position(|c| *c == '>')
            .map(|n| from + n)?;
        Some((end, chars[from..end].iter().collect::<String>()))
    };
    while i < chars.len() {
        match chars[i] {
            '\\' => {
                if chars.get(i + 1) == Some(&'k')
                    && depth == 0
                    && chars.get(i + 2) == Some(&'<')
                    && let Some((end, name)) = name_at(i + 3)
                {
                    found.refs.push((i, end + 1, name));
                }
                i += 2;
                continue;
            }
            '[' if depth == 0 || nested_classes => depth += 1,
            ']' if depth > 0 => depth -= 1,
            '(' if depth == 0 => {
                if chars.get(i + 1) != Some(&'?') {
                    count += 1;
                } else if chars.get(i + 2) == Some(&'<')
                    && !matches!(chars.get(i + 3), Some('=') | Some('!'))
                    && let Some((_, name)) = name_at(i + 3)
                {
                    count += 1;
                    found.groups.push((name, count));
                }
            }
            _ => {}
        }
        i += 1;
    }
    found
}

/// `regress` binds `\\k<name>` to the first group of that name only. When a name is duplicated at most one of its
/// groups participates, and a reference to a group that did not participate matches empty, so the reference
/// becomes the sequence of back-references to every group of that name, `(?:\\1\\2)`.
fn rewrite_named_refs(pattern: &str, nested_classes: bool) -> Option<String> {
    if !pattern.contains("\\k") {
        return None;
    }
    let chars: Vec<char> = pattern.chars().collect();
    let found = scan_named_refs(&chars, nested_classes);
    if found.groups.is_empty() {
        return None;
    }
    let indexes = |name: &str| -> Vec<usize> {
        found
            .groups
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, i)| *i)
            .collect()
    };
    let mut out = String::new();
    let mut last = 0;
    for (start, end, name) in &found.refs {
        let indexes = indexes(name);
        if indexes.len() < 2 {
            continue;
        }
        out.extend(&chars[last..*start]);
        out.push_str("(?:");
        for i in indexes {
            out.push_str(&format!("\\{i}"));
        }
        out.push(')');
        last = *end;
    }
    if last == 0 {
        return None;
    }
    out.extend(&chars[last..]);
    Some(out)
}

/// The Unicode facts the syntax check needs, from `regress`, which runs the pattern.
struct EngineUnicode;

impl regexp_syntax::Unicode for EngineUnicode {
    fn property(&self, expression: &str, mode: Mode) -> Option<bool> {
        const STRINGS: [&str; 7] = [
            "Basic_Emoji",
            "Emoji_Keycap_Sequence",
            "RGI_Emoji_Modifier_Sequence",
            "RGI_Emoji_Flag_Sequence",
            "RGI_Emoji_Tag_Sequence",
            "RGI_Emoji_ZWJ_Sequence",
            "RGI_Emoji",
        ];
        let flags = regress::Flags {
            unicode: mode == Mode::Unicode,
            unicode_sets: mode == Mode::UnicodeSets,
            ..Default::default()
        };
        regress::Regex::with_flags(&format!("\\p{{{expression}}}"), flags).ok()?;
        Some(mode == Mode::UnicodeSets && STRINGS.contains(&expression))
    }

    fn identifier(&self, ch: u32, start: bool) -> bool {
        static START: std::sync::LazyLock<Option<regress::Regex>> =
            std::sync::LazyLock::new(|| regress::Regex::with_flags("^\\p{L}$", "u").ok());
        static PART: std::sync::LazyLock<Option<regress::Regex>> = std::sync::LazyLock::new(|| {
            regress::Regex::with_flags("^[\\p{L}\\p{Mn}\\p{Mc}\\p{Nd}\\p{Pc}]$", "u").ok()
        });
        let Some(c) = char::from_u32(ch) else {
            return false;
        };
        let re = if start { &*START } else { &*PART };
        re.as_ref()
            .is_some_and(|r| r.find(c.encode_utf8(&mut [0; 4])).is_some())
    }
}

/// The source as `RegExp.prototype.source` spells it: `/` and line terminators escaped outside classes.
fn escape_source(pattern: &str) -> String {
    if pattern.is_empty() {
        return "(?:)".into();
    }
    let mut out = String::with_capacity(pattern.len());
    let mut in_class = false;
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                out.push('\\');
                if let Some(n) = chars.next() {
                    match n {
                        '\n' => out.push('n'),
                        '\r' => out.push('r'),
                        '\u{2028}' => out.push_str("u2028"),
                        '\u{2029}' => out.push_str("u2029"),
                        _ => out.push(n),
                    }
                }
            }
            '/' if !in_class => out.push_str("\\/"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            '[' => {
                in_class = true;
                out.push(c);
            }
            ']' => {
                in_class = false;
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

fn quote_json(s: &str) -> String {
    let mut out = String::new();
    crate::convert::quote(&mut out, s);
    out
}

pub fn setup(vm: &mut Vm) {
    let op = vm.realm.object_proto;
    let proto = vm.plain(op);
    vm.realm.std.regexp = proto;
    let ctor = vm.ctor("RegExp", 2, regexp_ctor, proto, Value::Undef);
    vm.method(ctor, "escape", 1, regexp_escape);
    // The accessors live on the prototype, as in JS; instances answer them through `get_prop`.
    super::accessors(
        vm,
        proto,
        &[
            "source",
            "flags",
            "lastIndex",
            "hasIndices",
            "global",
            "ignoreCase",
            "multiline",
            "sticky",
            "unicode",
            "unicodeSets",
            "dotAll",
        ],
    );
    vm.methods(
        proto,
        &[
            ("exec", 1, re_exec),
            ("test", 1, re_test),
            ("toString", 0, re_to_string),
        ],
    );
}

fn regexp_syntax_error(vm: &mut Vm, err: CompileError, pattern: &str, flags: &str) -> Value {
    match err {
        CompileError::Flags => vm.syntax_error(&format!(
            "new RegExp(...) received invalid flags {} (Invalid flags supplied to RegExp constructor.). Valid flags are d, g, i, m, s, u, v, and y.",
            quote_json(flags)
        )),
        CompileError::Pattern(reason) => vm.syntax_error(&format!(
            "new RegExp(...) received {}, which is not a valid regular expression pattern ({reason}). {ESCAPE_HINT}",
            quote_json(pattern)
        )),
    }
}

fn compile_and_cache(
    cache: &mut Option<Box<RegExpCache>>,
    pattern: &str,
    flags: &str,
    preserve_source: bool,
) -> Result<Arc<CompiledRegExp>, CompileError> {
    if pattern.len() <= REGEXP_CACHE_MAX_PATTERN_BYTES
        && let Some(hit) = cache.as_deref().and_then(|c| c.get(pattern, flags))
        && (!preserve_source || hit.source.as_ref() == pattern)
    {
        return Ok(hit);
    }
    let (regex, ordered_flags) = compile(pattern, flags)?;
    let source = if preserve_source {
        pattern.into()
    } else {
        escape_source(pattern).into_boxed_str()
    };
    let compiled = Arc::new(CompiledRegExp {
        literal: is_literal(pattern, flags),
        simple: Simple::new(pattern, flags),
        source,
        flags: ordered_flags.into_boxed_str(),
        regex,
    });
    if pattern.len() <= REGEXP_CACHE_MAX_PATTERN_BYTES {
        let cache = cache.get_or_insert_default();
        cache.insert(pattern.into(), flags.into(), Arc::clone(&compiled));
    }
    Ok(compiled)
}

fn compile_cached(
    vm: &mut Vm,
    pattern: &str,
    flags: &str,
) -> Result<Arc<CompiledRegExp>, CompileError> {
    compile_and_cache(&mut vm.regexp_cache, pattern, flags, false)
}

/// Compiles or reuses a cached [`CompiledRegExp`] during snapshot restore, preserving `source`
/// verbatim while sharing automatons across restored instances.
pub(crate) fn compile_cached_restored(
    vm: &mut Vm,
    source: &str,
    flags: &str,
) -> Result<Arc<CompiledRegExp>, CompileError> {
    compile_and_cache(&mut vm.regexp_cache, source, flags, true)
}

fn alloc_regexp(vm: &mut Vm, compiled: Arc<CompiledRegExp>) -> Id {
    let proto = vm.realm.std.regexp;
    let data = RegExpData {
        compiled,
        last_index: 0.0,
    };
    vm.alloc(Obj::new(Some(proto), Kind::RegExp(Box::new(data))))
}

/// A new RegExp object, or the program's `SyntaxError` when the pattern or flags are invalid.
pub fn new_regexp(vm: &mut Vm, pattern: &str, flags: &str) -> Res {
    super::ensure(vm, super::LAZY_REGEXP);
    let compiled = compile_cached(vm, pattern, flags)
        .map_err(|err| regexp_syntax_error(vm, err, pattern, flags))?;
    Ok(Value::Obj(alloc_regexp(vm, compiled)))
}

/// Evaluates a RegExp literal from interned string ids without cloning `pattern` or `flags` on a
/// cache hit.
pub fn new_regexp_ids(vm: &mut Vm, pattern: StrId, flags: StrId) -> Res {
    if vm.realm.std.loaded & super::LAZY_REGEXP == 0 {
        let (p, f) = (
            vm.atoms.get(pattern).to_owned(),
            vm.atoms.get(flags).to_owned(),
        );
        return new_regexp(vm, &p, &f);
    }
    let p_str = vm.atoms.get(pattern);
    let f_str = vm.atoms.get(flags);
    let compiled = match compile_and_cache(&mut vm.regexp_cache, p_str, f_str, false) {
        Ok(compiled) => compiled,
        Err(err) => {
            let (p, f) = (p_str.to_owned(), f_str.to_owned());
            return Err(regexp_syntax_error(vm, err, &p, &f));
        }
    };
    Ok(Value::Obj(alloc_regexp(vm, compiled)))
}

/// Checks a regular expression literal at compile time: its flags and its syntax, which take time by its length.
/// It is not compiled: that takes time by what a pattern holds (0.7 s for 240 KB of `[\S\W]` under `iv`), and a
/// program compiles outside any run, with no limit to end it. The program compiles it where it evaluates it.
#[cfg(feature = "compiler")]
pub fn validate_literal(pattern: &str, flags: &str) -> Result<(), String> {
    match literal_syntax(pattern, flags) {
        Ok(_) => Ok(()),
        Err(CompileError::Flags) => Err(format!("Invalid regular expression flags '{flags}'")),
        Err(CompileError::Pattern(reason)) => Err(format!(
            "Invalid regular expression: /{pattern}/{flags}: {reason}"
        )),
    }
}

/// The first error in a literal's flags or in its syntax.
#[cfg(feature = "compiler")]
fn literal_syntax(pattern: &str, flags: &str) -> Result<(), CompileError> {
    // The flags are checked by a compile of nothing.
    compile("", flags)?;
    let mode = if flags.contains('v') {
        Mode::UnicodeSets
    } else if flags.contains('u') {
        Mode::Unicode
    } else {
        Mode::Legacy
    };
    match regexp_syntax::check(&crate::strings::units_of(pattern), mode, &EngineUnicode) {
        Some(code) => Err(CompileError::Pattern(code.message().into())),
        None => Ok(()),
    }
}

pub fn as_regexp(vm: &Vm, v: &Value) -> Option<Id> {
    match v {
        Value::Obj(id) if matches!(vm.heap[*id as usize].kind, Kind::RegExp(_)) => Some(*id),
        _ => None,
    }
}

fn data(vm: &Vm, id: Id) -> &RegExpData {
    match &vm.heap[id as usize].kind {
        Kind::RegExp(r) => r,
        _ => unreachable!("checked by as_regexp"),
    }
}

fn data_mut(vm: &mut Vm, id: Id) -> &mut RegExpData {
    match &mut vm.heap[id as usize].kind {
        Kind::RegExp(r) => r,
        _ => unreachable!("checked by as_regexp"),
    }
}

fn this_regexp(vm: &mut Vm, this: &Value, name: &str) -> Result<Id, Value> {
    match as_regexp(vm, this) {
        Some(id) => Ok(id),
        None => Err(super::incompatible(
            vm,
            &format!("RegExp.prototype.{name}"),
            this,
        )),
    }
}

/// The accessor properties of a RegExp: `lastIndex`, `source`, `flags` and the flag booleans.
pub fn get_prop(vm: &mut Vm, id: Id, key: Atom) -> Option<Value> {
    let name = vm.atoms.text(key);
    let r = data(vm, id);
    let flag = match name {
        "lastIndex" => return Some(Value::Num(r.last_index)),
        "source" => {
            let s = r.source().to_owned();
            return Some(vm.string_val(s));
        }
        "flags" => {
            let s = r.flags().to_owned();
            return Some(vm.string_val(s));
        }
        "hasIndices" => 'd',
        "global" => 'g',
        "ignoreCase" => 'i',
        "multiline" => 'm',
        "dotAll" => 's',
        "unicode" => 'u',
        "unicodeSets" => 'v',
        "sticky" => 'y',
        _ => return None,
    };
    Some(Value::Bool(r.has(flag)))
}

/// An accessor read from `RegExp.prototype` itself, which JS reads as the empty pattern with no flags set.
pub fn prototype_prop(vm: &mut Vm, key: Atom) -> Option<Value> {
    Some(match vm.atoms.text(key) {
        "source" => vm.static_str("(?:)"),
        "flags" => vm.static_str(""),
        "hasIndices" | "global" | "ignoreCase" | "multiline" | "dotAll" | "unicode"
        | "unicodeSets" | "sticky" => Value::Undef,
        _ => return None,
    })
}

pub fn set_prop(vm: &mut Vm, id: Id, key: Atom, val: Value) -> Option<Result<(), Value>> {
    match vm.atoms.text(key) {
        "lastIndex" => {
            Some(super::builtin_number(vm, &val).map(|n| data_mut(vm, id).last_index = n))
        }
        "source" | "flags" | "hasIndices" | "global" | "ignoreCase" | "multiline" | "dotAll"
        | "unicode" | "unicodeSets" | "sticky" => Some(Err(vm.only_getter(&Value::Obj(id), key))),
        _ => None,
    }
}

pub fn inspect(vm: &Vm, id: Id) -> String {
    let r = data(vm, id);
    format!("/{}/{}", r.source(), r.flags())
}

pub fn clone_regexp(vm: &mut Vm, id: Id) -> Value {
    let compiled = Arc::clone(&data(vm, id).compiled);
    let copy = RegExpData {
        compiled,
        last_index: 0.0,
    };
    let proto = vm.realm.std.regexp;
    Value::Obj(vm.alloc(Obj::new(Some(proto), Kind::RegExp(Box::new(copy)))))
}

// ---------- matching ----------

/// A string that is matched while the VM does other things too. It has to live for as long.
struct Held {
    s: StrId,
    ascii: bool,
    /// Of a text beyond ASCII that has none of its own.
    units: Option<Units<'static>>,
}

impl Held {
    fn new(vm: &Vm, s: StrId) -> Self {
        let ascii = vm.atoms.is_ascii(s);
        let units = match (!ascii).then(|| vm.atoms.units16(s)) {
            None | Some(Units::Lent(_)) => None,
            Some(Units::Made(u)) => Some(Units::Made(u)),
            Some(Units::Kept(u)) => Some(Units::Kept(u)),
        };
        Held { s, ascii, units }
    }

    /// The same for as long as nothing else needs the VM.
    fn on<'a>(&'a self, vm: &'a Vm) -> Subject<'a> {
        let text = vm.atoms.sref(self.s);
        Subject {
            text: text.s,
            units: self.units.as_deref().or(text.units),
        }
    }
}

/// A string prepared for matching: ASCII text as is, anything else as UTF-16 code units.
struct Subject<'a> {
    text: &'a str,
    units: Option<&'a [u16]>,
}

impl Subject<'_> {
    pub fn len(&self) -> usize {
        match &self.units {
            Some(u) => u.len(),
            None => self.text.len(),
        }
    }

    pub fn slice(&self, a: usize, b: usize) -> String {
        let (a, b) = (a.min(self.len()), b.min(self.len()));
        if a >= b {
            return String::new();
        }
        match &self.units {
            Some(u) => crate::strings::from_units(&u[a..b]),
            None => self.text[a..b].to_owned(),
        }
    }

    /// AdvanceStringIndex: one code unit, or one code point under the unicode flags.
    fn advance(&self, i: usize, unicode: bool) -> usize {
        if unicode
            && let Some(u) = &self.units
            && (0xd800..0xdc00).contains(&u.get(i).copied().unwrap_or(0))
            && (0xdc00..0xe000).contains(&u.get(i + 1).copied().unwrap_or(0))
        {
            return i + 2;
        }
        i + 1
    }
}

/// The leftmost match starting at or after `start`, unless `limit` ends the search.
fn find(
    re: &regress::Regex,
    unicode: bool,
    subject: &Subject,
    start: usize,
    limit: Limit,
) -> Result<Option<regress::Match>, Spent> {
    if start > subject.len() {
        return Ok(None);
    }
    match &subject.units {
        None => re.find_from(subject.text, start).next_within(limit),
        Some(units) if unicode => re.find_from_utf16(units, start).next_within(limit),
        Some(units) => re.find_from_ucs2(units, start).next_within(limit),
    }
}

/// What nearly every search does with.
const FIRST_STEPS: u32 = 1 << 16;
const LOOK_EVERY: u32 = 1 << 12;

/// Runs `search`, and once more with an eye on the clock if it doesn't end soon.
fn in_time<T>(
    vm: &mut Vm,
    search: impl Fn(&Vm, Limit) -> Result<T, Spent>,
) -> Result<T, Value> {
    if !vm.is_timed() {
        return search(vm, Limit::default()).map_err(|_| Value::Undef);
    }
    if let Ok(found) = search(vm, Limit::steps(FIRST_STEPS)) {
        return Ok(found);
    }
    loop {
        vm.check_time()?;
        let over = vm.alarm();
        if let Ok(found) = search(vm, Limit::asking(LOOK_EVERY, over)) {
            return Ok(found);
        }
    }
}

/// A match: where it and its captures are.
struct Found {
    start: usize,
    end: usize,
    captures: Vec<Option<Range<usize>>>,
    /// The named captures, for a pattern that has any.
    groups: Option<Vec<(String, Option<Range<usize>>)>>,
}

impl From<Range<usize>> for Found {
    fn from(at: Range<usize>) -> Self {
        Found {
            start: at.start,
            end: at.end,
            captures: Vec::new(),
            groups: None,
        }
    }
}

impl From<regress::Match> for Found {
    fn from(m: regress::Match) -> Self {
        let mut named = m.named_groups().peekable();
        let groups = named
            .peek()
            .is_some()
            .then(|| named.map(|(n, r)| (n.to_owned(), r)).collect());
        Found {
            start: m.start(),
            end: m.end(),
            captures: m.captures,
            groups,
        }
    }
}

impl CompiledRegExp {
    /// The leftmost match starting at or after `start`, unless `limit` ends the search.
    fn find(
        &self,
        unicode: bool,
        subject: &Subject,
        start: usize,
        limit: Limit,
    ) -> Result<Option<Found>, Spent> {
        if let Some(simple) = &self.simple
            && subject.units.is_none()
            && let Ok(found) = simple.find(subject.text.as_bytes(), start)
        {
            return Ok(found.map(Found::from));
        }
        Ok(find(&self.regex, unicode, subject, start, limit)?.map(Found::from))
    }
}

/// RegExpBuiltinExec: one match honoring and updating `lastIndex`.
fn exec_raw(vm: &mut Vm, id: Id, subject: &Held) -> Result<Option<Found>, Value> {
    let (m, keeps_index) = in_time(vm, |vm, limit| data(vm, id).exec(&subject.on(vm), limit))?;
    if keeps_index {
        data_mut(vm, id).last_index = m.as_ref().map_or(0.0, |m| m.end as f64);
    }
    Ok(m)
}

impl RegExpData {
    /// The next match, and whether `lastIndex` follows it.
    fn exec(&self, subject: &Subject, limit: Limit) -> Result<(Option<Found>, bool), Spent> {
        let (sticky, unicode) = (self.sticky(), self.full_unicode());
        let keeps_index = self.global() || sticky;
        let start = match keeps_index {
            true => to_integer(self.last_index).max(0.0),
            false => 0.0,
        };
        if start > subject.len() as f64 {
            return Ok((None, keeps_index));
        }
        let start = start as usize;
        let m = self.compiled.find(unicode, subject, start, limit)?;
        Ok((m.filter(|m| !sticky || m.start == start), keeps_index))
    }
}

/// The text of `s` at `at`, which `subject` was made of.
fn piece(vm: &mut Vm, s: StrId, subject: &Held, at: Range<usize>) -> Result<Value, Value> {
    if subject.ascii {
        return super::string::subslice_str(vm, s, at.start, at.end, true);
    }
    let text = subject.on(vm).slice(at.start, at.end);
    Ok(Value::Str(vm.string_id_checked(text)?))
}

fn opt_piece(
    vm: &mut Vm,
    s: StrId,
    subject: &Held,
    at: &Option<Range<usize>>,
) -> Result<Value, Value> {
    match at {
        Some(r) => piece(vm, s, subject, r.clone()),
        None => Ok(Value::Undef),
    }
}

/// A match's `groups`: a null-prototype object, as in JS.
fn groups_object(
    vm: &mut Vm,
    s: StrId,
    subject: &Held,
    named: &[(String, Option<Range<usize>>)],
) -> Result<Value, Value> {
    let id = vm.alloc(Obj::new(None, Kind::Ordinary));
    for (name, range) in named {
        let k = vm.intern_key(name)?;
        let v = opt_piece(vm, s, subject, range)?;
        vm.define(id, k, v);
    }
    Ok(Value::Obj(id))
}

/// The array `exec` returns: the match and captures, with `index`, `input`, `groups` and, under `d`, `indices`.
fn match_array(
    vm: &mut Vm,
    subject: &Held,
    input: StrId,
    m: &Found,
    indices: bool,
) -> Result<Value, Value> {
    let mut items = Vec::with_capacity(m.captures.len() + 1);
    items.push(piece(vm, input, subject, m.start..m.end)?);
    for c in &m.captures {
        items.push(opt_piece(vm, input, subject, c)?);
    }
    let arr = vm.new_array(items);
    let Value::Obj(aid) = arr else {
        return Ok(arr);
    };
    let ik = vm.atoms.intern_static("index");
    vm.define(aid, ik, Value::Num(m.start as f64));
    let ink = vm.atoms.intern_static("input");
    vm.define(aid, ink, Value::Str(input));
    // Like JS, `groups` is always present: undefined without named groups.
    let g = match &m.groups {
        Some(named) => groups_object(vm, input, subject, named)?,
        None => Value::Undef,
    };
    let gk = vm.atoms.intern_static("groups");
    vm.define(aid, gk, g);
    if indices {
        let pair = |vm: &mut Vm, r: &Option<Range<usize>>| match r {
            Some(r) => vm.new_array(vec![Value::Num(r.start as f64), Value::Num(r.end as f64)]),
            None => Value::Undef,
        };
        let mut items = vec![pair(vm, &Some(m.start..m.end))];
        items.extend(m.captures.iter().map(|r| pair(vm, r)));
        let ind = vm.new_array(items);
        let groups = if let Some(named) = &m.groups {
            let gid = vm.alloc(Obj::new(None, Kind::Ordinary));
            for (name, r) in named {
                let k = vm.intern_key(name)?;
                let v = pair(vm, r);
                vm.define(gid, k, v);
            }
            Value::Obj(gid)
        } else {
            Value::Undef
        };
        if let Value::Obj(iid) = ind {
            let gk = vm.atoms.intern_static("groups");
            vm.define(iid, gk, groups);
        }
        let k = vm.atoms.intern_static("indices");
        vm.define(aid, k, ind);
    }
    Ok(arr)
}

fn exec_value(vm: &mut Vm, id: Id, s: StrId) -> Res {
    let subject = Held::new(vm, s);
    let indices = data(vm, id).has('d');
    match exec_raw(vm, id, &subject)? {
        Some(m) => match_array(vm, &subject, s, &m, indices),
        None => Ok(Value::Null),
    }
}

// ---------- RegExp ----------

fn regexp_ctor(vm: &mut Vm, this: Value, args: &[Value], callee: Id) -> Res {
    let first = arg(args, 0);
    // RegExp(r) without new returns r itself when no flags are given and its constructor is RegExp.
    if !matches!(this, Value::Uninit)
        && let Value::Obj(r) = first
        && matches!(vm.heap[r as usize].kind, Kind::RegExp(_))
        && matches!(arg(args, 1), Value::Undef)
    {
        let ck = vm.names.constructor;
        let ctor = vm.reading(|vm| vm.get(&first, ck))?;
        if vm.reads_pending() {
            return Ok(Value::Undef);
        }
        if matches!(ctor, Value::Obj(c) if c == callee) {
            return Ok(first);
        }
    }
    let pattern = match as_regexp(vm, &first) {
        Some(id) => {
            let src = data(vm, id).source();
            if src == "(?:)" {
                String::new()
            } else {
                src.to_owned()
            }
        }
        None => match first {
            Value::Undef => String::new(),
            v => {
                let s = super::input_string(vm, v)?;
                vm.text(s).to_owned()
            }
        },
    };
    let flags = match arg(args, 1) {
        Value::Undef => match as_regexp(vm, &first) {
            Some(id) => data(vm, id).flags().to_owned(),
            None => String::new(),
        },
        Value::Str(s) => vm.text(s).to_owned(),
        other => {
            let t = if let Value::Null = other {
                "null"
            } else {
                vm.type_of(&other)
            };
            return Err(vm.syntax_error(&format!(
                "RegExp flags must be a string of flag characters (e.g. \"g\", \"gi\"), not {t}."
            )));
        }
    };
    new_regexp(vm, &pattern, &flags)
}

fn regexp_escape(vm: &mut Vm, _this: Value, args: &[Value], _: Id) -> Res {
    let Value::Str(s) = arg(args, 0) else {
        return Err(vm.type_error("RegExp.escape expects a string."));
    };
    let units = vm.atoms.sref(s).utf16();
    let mut out = String::new();
    for (i, c) in char::decode_utf16(units).enumerate() {
        let c = match c {
            Ok(c) => c,
            Err(e) => {
                out.push_str(&format!("\\u{:04x}", e.unpaired_surrogate()));
                continue;
            }
        };
        if i == 0 && c.is_ascii_alphanumeric() {
            out.push_str(&format!("\\x{:x}", c as u32));
            continue;
        }
        match c {
            '^' | '$' | '\\' | '.' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|'
            | '/' => {
                out.push('\\');
                out.push(c);
            }
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{b}' => out.push_str("\\v"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            ',' | '-' | '=' | '<' | '>' | '#' | '&' | '!' | '%' | ':' | ';' | '@' | '~' | '\''
            | '`' | '"' => out.push_str(&format!("\\x{:x}", c as u32)),
            c if crate::value::is_js_whitespace(c) => {
                if (c as u32) <= 0xff {
                    out.push_str(&format!("\\x{:x}", c as u32));
                } else {
                    let mut buf = [0u16; 2];
                    for u in c.encode_utf16(&mut buf) {
                        out.push_str(&format!("\\u{:04x}", u));
                    }
                }
            }
            c => crate::strings::push_char(&mut out, c),
        }
    }
    Ok(vm.string_val(out))
}

/// A RegExp method's subject string: an existing string or a primitive static string needs no new allocation;
/// anything else converts as `builtin_string` does and is checked against the string and heap limits.
fn subject_str(vm: &mut Vm, v: Value) -> Result<StrId, Value> {
    match v {
        Value::Str(s) => {
            vm.atoms.clear_builder(s);
            Ok(s)
        }
        Value::Undef | Value::Uninit => Ok(vm.static_id("undefined")),
        Value::Null => Ok(vm.static_id("null")),
        Value::Bool(b) => Ok(vm.static_id(if b { "true" } else { "false" })),
        _ => super::input_string(vm, v),
    }
}

fn re_exec(vm: &mut Vm, this: Value, args: &[Value], _: Id) -> Res {
    let id = this_regexp(vm, &this, "exec")?;
    let s = subject_str(vm, arg(args, 0))?;
    exec_value(vm, id, s)
}

fn re_test(vm: &mut Vm, this: Value, args: &[Value], _: Id) -> Res {
    let id = this_regexp(vm, &this, "test")?;
    let s = subject_str(vm, arg(args, 0))?;
    let (m, keeps_index) = in_time(vm, |vm, limit| {
        let text = vm.atoms.sref(s);
        let units = (!text.ascii).then(|| vm.atoms.units16(s));
        let subject = Subject {
            text: text.s,
            units: units.as_deref(),
        };
        data(vm, id).exec(&subject, limit)
    })?;
    if keeps_index {
        data_mut(vm, id).last_index = m.as_ref().map_or(0.0, |m| m.end as f64);
    }
    Ok(Value::Bool(m.is_some()))
}

fn re_to_string(vm: &mut Vm, this: Value, _args: &[Value], _: Id) -> Res {
    if matches!(this, Value::Obj(id) if id == vm.realm.std.regexp) {
        return Ok(vm.static_str("/(?:)/"));
    }
    let id = this_regexp(vm, &this, "toString")?;
    let s = inspect(vm, id);
    Ok(vm.string_val(s))
}

// ---------- String methods ----------

/// A RegExp argument as is, or anything else compiled as a pattern string with `flags`.
fn pattern_arg(vm: &mut Vm, v: &Value, method: &str, flags: &str) -> Result<Id, Value> {
    super::ensure(vm, super::LAZY_REGEXP);
    if let Some(id) = as_regexp(vm, v) {
        return Ok(id);
    }
    let source = match v {
        Value::Undef => String::new(),
        v => {
            let s = vm.string_of(v)?;
            vm.text(s).to_owned()
        }
    };
    match compile_cached(vm, &source, flags) {
        Ok(compiled) => {
            let proto = vm.realm.std.regexp;
            let data = RegExpData {
                compiled,
                last_index: 0.0,
            };
            Ok(vm.alloc(Obj::new(Some(proto), Kind::RegExp(Box::new(data)))))
        }
        Err(e) => {
            let reason = match e {
                CompileError::Flags => "Invalid flags".to_owned(),
                CompileError::Pattern(r) => r,
            };
            Err(vm.syntax_error(&format!(
                "String.{method} received the string {}, which is not a valid regular expression pattern ({reason}). {ESCAPE_HINT}",
                quote_json(&source)
            )))
        }
    }
}

pub fn string_match(vm: &mut Vm, s: StrId, pat: &Value) -> Res {
    let id = pattern_arg(vm, pat, "match", "")?;
    if !data(vm, id).global() {
        return exec_value(vm, id, s);
    }
    let subject = Held::new(vm, s);
    let unicode = data(vm, id).full_unicode();
    data_mut(vm, id).last_index = 0.0;
    let mut out = Vec::new();
    let mut iter = 0usize;
    while let Some(m) = exec_raw(vm, id, &subject)? {
        super::budget_point_rooted(vm, iter, 255, |vm| {
            vm.stack.push(Slot::pack(Value::Str(s)));
            for &v in &out {
                vm.stack.push(Slot::pack(v));
            }
        })?;
        iter += 1;
        if out.len() >= vm.gc.max_array_len as usize {
            return Err(vm.range_error("Invalid array length"));
        }
        out.push(piece(vm, s, &subject, m.start..m.end)?);
        if m.start == m.end {
            let next = subject.on(vm).advance(m.end, unicode);
            data_mut(vm, id).last_index = next as f64;
        }
    }
    if out.is_empty() {
        return Ok(Value::Null);
    }
    let arr = vm.new_array(out);
    if vm.heap_meter.is_some() && vm.replay_meter.is_none() {
        vm.heap_point_rooted(|vm| vm.stack.push(Slot::pack(arr)));
        if vm.fatal.is_some() {
            return Err(Value::Undef);
        }
    }
    Ok(arr)
}

pub fn string_match_all(vm: &mut Vm, s: StrId, pat: &Value) -> Res {
    let id = pattern_arg(vm, pat, "matchAll", "g")?;
    let r = data(vm, id);
    if !r.global() {
        let msg = format!(
            "String.matchAll requires a regular expression with the global (g) flag: write /{}/{}g, or use String.match for a single match.",
            r.source(),
            r.flags()
        );
        return Err(vm.type_error(&msg));
    }
    let last = r.last_index;
    let copy = clone_regexp(vm, id);
    let cid = copy.as_obj().unwrap_or(id);
    data_mut(vm, cid).last_index = last;
    let subject = Held::new(vm, s);
    let unicode = data(vm, cid).full_unicode();
    let indices = data(vm, cid).has('d');
    let mut out = Vec::new();
    let mut iter = 0usize;
    while let Some(m) = exec_raw(vm, cid, &subject)? {
        super::budget_point_rooted(vm, iter, 255, |vm| {
            vm.stack.push(Slot::pack(Value::Str(s)));
            for &v in &out {
                vm.stack.push(Slot::pack(v));
            }
        })?;
        iter += 1;
        if out.len() >= vm.gc.max_array_len as usize {
            return Err(vm.range_error("Invalid array length"));
        }
        out.push(match_array(vm, &subject, s, &m, indices)?);
        if let Some(meter) = vm.heap_meter.as_deref_mut() {
            meter.debt += 3 * crate::heap::PROPERTY_BYTES;
        }
        if m.start == m.end {
            let next = subject.on(vm).advance(m.end, unicode);
            data_mut(vm, cid).last_index = next as f64;
        }
    }
    // An iterator over the matches, as an array's `values()` iterates them.
    let target = vm.new_array(out).as_obj().unwrap_or(id);
    let proto = vm.realm.iter_proto;
    let iter_obj = Value::Obj(vm.alloc(Obj::new(
        Some(proto),
        Kind::ArrayIter {
            target,
            pos: 0,
            kind: IterKind::Values,
        },
    )));
    if vm.heap_meter.is_some() && vm.replay_meter.is_none() {
        vm.heap_point_rooted(|vm| vm.stack.push(Slot::pack(iter_obj)));
        if vm.fatal.is_some() {
            return Err(Value::Undef);
        }
    }
    Ok(iter_obj)
}

pub fn string_search(vm: &mut Vm, s: StrId, pat: &Value) -> Res {
    let id = pattern_arg(vm, pat, "search", "")?;
    let subject = Held::new(vm, s);
    let r = data(vm, id);
    let (sticky, unicode) = (r.sticky(), r.full_unicode());
    let m = in_time(vm, |vm, limit| data(vm, id).compiled.find(unicode, &subject.on(vm), 0, limit))?;
    Ok(Value::Num(match m {
        Some(m) if !sticky || m.start == 0 => m.start as f64,
        _ => -1.0,
    }))
}

/// GetSubstitution: expands `$$`, `$&`, `` $` ``, `$'`, `$n`, `$nn` and `$<name>` in a replacement template.
fn substitute(
    template: &str,
    subject: &Subject,
    start: usize,
    end: usize,
    captures: &[Option<String>],
    groups: Option<&[(String, Option<String>)]>,
) -> String {
    let mut out = String::new();
    let t: Vec<char> = template.chars().collect();
    let m = captures.len();
    let mut i = 0;
    while i < t.len() {
        let c = t[i];
        if c != '$' || i + 1 >= t.len() {
            out.push(c);
            i += 1;
            continue;
        }
        let n = t[i + 1];
        match n {
            '$' => {
                out.push('$');
                i += 2;
            }
            '&' => {
                out.push_str(&subject.slice(start, end));
                i += 2;
            }
            '`' => {
                out.push_str(&subject.slice(0, start));
                i += 2;
            }
            '\'' => {
                out.push_str(&subject.slice(end, subject.len()));
                i += 2;
            }
            '0'..='9' => {
                let d1 = n as usize - '0' as usize;
                let two = t
                    .get(i + 2)
                    .filter(|c| c.is_ascii_digit())
                    .map(|c| d1 * 10 + (*c as usize - '0' as usize));
                if let Some(nn) = two
                    && nn >= 1
                    && nn <= m
                {
                    if let Some(s) = &captures[nn - 1] {
                        out.push_str(s);
                    }
                    i += 3;
                } else if d1 >= 1 && d1 <= m {
                    if let Some(s) = &captures[d1 - 1] {
                        out.push_str(s);
                    }
                    i += 2;
                } else {
                    out.push('$');
                    i += 1;
                }
            }
            '<' => match groups {
                None => {
                    out.push('$');
                    i += 1;
                }
                Some(groups) => {
                    let rest: String = t[i + 2..].iter().collect();
                    match rest.find('>') {
                        None => {
                            out.push('$');
                            i += 1;
                        }
                        Some(close) => {
                            let name = &rest[..close];
                            if let Some((_, Some(v))) = groups.iter().find(|(n, _)| n == name) {
                                out.push_str(v);
                            }
                            i += 2 + name.chars().count() + 1;
                        }
                    }
                }
            },
            _ => {
                out.push('$');
                i += 1;
            }
        }
    }
    out
}

fn collect_matches(vm: &mut Vm, id: Id, subject: &Held, all: bool) -> Result<Vec<Found>, Value> {
    let unicode = data(vm, id).full_unicode();
    let global = data(vm, id).global();
    if global {
        data_mut(vm, id).last_index = 0.0;
    }
    let mut found = Vec::new();
    let mut iter = 0usize;
    while let Some(m) = exec_raw(vm, id, subject)? {
        super::budget_point(vm, iter, 255)?;
        iter += 1;
        let (start, end) = (m.start, m.end);
        found.push(m);
        if !global || !all {
            break;
        }
        if start == end {
            let next = subject.on(vm).advance(end, unicode);
            data_mut(vm, id).last_index = next as f64;
        }
    }
    Ok(found)
}

/// The text of `s` with what `re` matches replaced by `template`, or none if nothing does: for an ASCII text short
/// enough to go through without a look at the time, in place. `None` for what takes more than that.
fn replace_short(vm: &Vm, s: StrId, re: Id, template: StrId) -> Option<Option<String>> {
    let subject = vm.atoms.sref(s);
    if !subject.ascii {
        return None;
    }
    replace_ascii(data(vm, re), subject.s, vm.text(template))
}

/// What `text.replace(new RegExp(pattern, flags), template)` gives, as [`replace_short`] does.
pub(crate) fn replace_text(
    vm: &mut Vm,
    text: &str,
    pattern: &str,
    flags: &str,
    template: &str,
) -> Option<Option<String>> {
    if !text.is_ascii() {
        return None;
    }
    let compiled = compile_cached(vm, pattern, flags).ok()?;
    let data = RegExpData {
        compiled,
        last_index: 0.0,
    };
    replace_ascii(&data, text, template)
}

/// The same with an expression the cache has, reading only.
pub(crate) fn replace_text_again(
    vm: &Vm,
    text: &str,
    pattern: &str,
    flags: &str,
    template: &str,
) -> Option<Option<String>> {
    if !text.is_ascii() {
        return None;
    }
    let compiled = vm.regexp_cache.as_deref()?.get(pattern, flags)?;
    replace_ascii(&RegExpData { compiled, last_index: 0.0 }, text, template)
}

fn replace_ascii(r: &RegExpData, text: &str, template: &str) -> Option<Option<String>> {
    const SHORT: usize = 4096;
    if text.len() > SHORT || template.len() > SHORT || r.sticky() {
        return None;
    }
    let most = if r.global() { usize::MAX } else { 1 };
    let plain = !template.contains('$');
    let mut out = String::with_capacity(text.len() + template.len());
    let mut last = 0;
    let mut any = false;
    if let Some(simple) = &r.compiled.simple
        && !(r.compiled.literal && text.len() > 64)
    {
        let mut from = 0;
        for _ in 0..most {
            let Some(at) = simple.find(text.as_bytes(), from).ok()? else {
                break;
            };
            out.push_str(&text[last..at.start]);
            if plain {
                out.push_str(template);
            } else if !push_groups(&mut out, template, text, &at, &[]) {
                return None;
            }
            (from, last, any) = (at.end, at.end, true);
        }
    } else if r.compiled.literal && plain {
        for (at, found) in text.match_indices(r.source()).take(most) {
            out.push_str(&text[last..at]);
            out.push_str(template);
            (last, any) = (at + found.len(), true);
        }
    } else {
        let mut matches = r.regex().find_from(text, 0);
        for _ in 0..most {
            // The slower way looks at the time.
            let Some(m) = matches.next_within(Limit::steps(FIRST_STEPS)).ok()? else {
                break;
            };
            out.push_str(&text[last..m.start()]);
            if plain {
                out.push_str(template);
            } else if !push_groups(&mut out, template, text, &m.range, &m.captures) {
                return None;
            }
            (last, any) = (m.end(), true);
        }
    }
    if !any {
        return Some(None);
    }
    out.push_str(&text[last..]);
    (out.len() <= MAX_STRING_LEN).then_some(Some(out))
}

/// `substitute` for a template with nothing but `$$`, `$&` and numbered groups; false for any other.
fn push_groups(
    out: &mut String,
    template: &str,
    text: &str,
    whole: &Range<usize>,
    captures: &[Option<Range<usize>>],
) -> bool {
    let mut rest = template;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let digit = |i: usize| {
            let c = rest.as_bytes().get(i)?;
            c.is_ascii_digit().then(|| usize::from(c - b'0'))
        };
        let group = match (digit(0), digit(1)) {
            (Some(a), Some(b)) if (1..=captures.len()).contains(&(a * 10 + b)) => {
                Some((a * 10 + b, 2))
            }
            (Some(a), _) if (1..=captures.len()).contains(&a) => Some((a, 1)),
            _ => None,
        };
        if let Some((n, digits)) = group {
            if let Some(r) = &captures[n - 1] {
                out.push_str(&text[r.clone()]);
            }
            rest = &rest[digits..];
            continue;
        }
        match rest.as_bytes().first() {
            Some(b'$') => out.push('$'),
            Some(b'&') => out.push_str(&text[whole.clone()]),
            Some(b'`' | b'\'' | b'<') => return false,
            // Only a `$`.
            _ => {
                out.push('$');
                continue;
            }
        }
        rest = &rest[1..];
    }
    out.push_str(rest);
    true
}

/// `replace`/`replaceAll` with a RegExp pattern, after the conversions `c` of the call.
pub fn string_replace(
    vm: &mut Vm,
    c: &super::fuel::Conversions,
    s: StrId,
    re: Id,
    rep: &Value,
    all: bool,
) -> Res {
    let r = data(vm, re);
    if all && !r.global() {
        let msg = format!(
            "String.replaceAll requires a regular expression with the global (g) flag: write /{}/{}g, or use String.replace to replace only the first match.",
            r.source(),
            r.flags()
        );
        return Err(vm.type_error(&msg));
    }
    let callable = vm.is_callable(rep);
    let template = if callable {
        None
    } else {
        let t = vm.string_of(rep)?;
        if let Some(out) = replace_short(vm, s, re, t) {
            if data(vm, re).global() {
                data_mut(vm, re).last_index = 0.0;
            }
            return Ok(Value::Str(match out {
                // A short one goes with the other short strings.
                Some(out) => vm.string_of_str_checked(&out)?,
                None => s,
            }));
        }
        Some(vm.text(t).to_owned())
    };
    let subject = Held::new(vm, s);
    let found = collect_matches(vm, re, &subject, true)?;
    // With a callback, the reference finds the matches, then hands them to its prelude's `replaceWith`.
    if callable {
        c.handoff(vm);
    }
    if found.is_empty() {
        if callable {
            vm.bytecode_builtin();
        }
        return Ok(Value::Str(s));
    }
    if template.is_none() {
        // The match, its captures, where it is, the text, and the named groups if there are any.
        let argc = found[0].captures.len() + 3 + usize::from(found[0].groups.is_some());
        let mut calls = Vec::with_capacity(found.len() * (argc + 1));
        let mut last = 0;
        for (iter, f) in found.iter().enumerate() {
            super::budget_point_rooted(vm, iter, 255, |vm| {
                vm.stack.push(Slot::pack(Value::Str(s)));
                for &v in &calls {
                    vm.stack.push(Slot::pack(v));
                }
            })?;
            calls.push(piece(vm, s, &subject, last..f.start)?);
            calls.push(piece(vm, s, &subject, f.start..f.end)?);
            for c in &f.captures {
                calls.push(opt_piece(vm, s, &subject, c)?);
            }
            calls.extend([Value::Num(f.start as f64), Value::Str(s)]);
            if let Some(named) = &f.groups {
                calls.push(groups_object(vm, s, &subject, named)?);
            }
            last = f.end;
        }
        let end = subject.on(vm).len();
        calls.push(piece(vm, s, &subject, last..end)?);
        return super::string::enter_replace_with(vm, *rep, argc, &calls, true);
    }
    let mut out = String::new();
    let mut last = 0;
    for f in &found {
        let subject = subject.on(vm);
        out.push_str(&subject.slice(last, f.start));
        if let Some(t) = &template {
            let text = |r: &Option<Range<usize>>| {
                r.as_ref().map(|r| subject.slice(r.start, r.end))
            };
            let captures: Vec<_> = f.captures.iter().map(text).collect();
            let groups: Option<Vec<_>> = f
                .groups
                .as_ref()
                .map(|g| g.iter().map(|(n, r)| (n.clone(), text(r))).collect());
            out.push_str(&substitute(
                t,
                &subject,
                f.start,
                f.end,
                &captures,
                groups.as_deref(),
            ));
        }
        if out.len() > MAX_STRING_LEN {
            return Err(vm.range_error("Invalid string length"));
        }
        last = f.end;
    }
    let rest = subject.on(vm);
    out.push_str(&rest.slice(last, rest.len()));
    if callable {
        vm.bytecode_builtin();
    }
    Ok(Value::Str(vm.string_id_checked(out)?))
}

/// `split` with a RegExp separator, following the spec's sticky matching at each position.
pub fn string_split(vm: &mut Vm, s: StrId, re: Id, limit: Value) -> Res {
    let lim = match limit {
        Value::Undef => u32::MAX,
        v => crate::value::to_uint32(vm.number_of(&v)?),
    } as usize;
    let subject = Held::new(vm, s);
    let r = data(vm, re);
    let unicode = r.full_unicode();
    let compiled = Arc::clone(&r.compiled);
    let mut out: Vec<Value> = Vec::new();
    if lim == 0 {
        return Ok(vm.new_array(out));
    }
    let size = subject.on(vm).len();
    if size == 0 {
        let m = in_time(vm, |vm, limit| compiled.find(unicode, &subject.on(vm), 0, limit))?;
        if m.is_some_and(|m| m.start == 0) {
            return Ok(vm.new_array(out));
        }
        return Ok(vm.new_array(vec![Value::Str(s)]));
    }
    let mut p = 0;
    let mut q = 0;
    let mut iter = 0usize;
    while q < size {
        super::budget_point_rooted(vm, iter, 255, |vm| {
            vm.stack.push(Slot::pack(Value::Str(s)));
            for &v in &out {
                vm.stack.push(Slot::pack(v));
            }
        })?;
        iter += 1;
        let found = in_time(vm, |vm, limit| compiled.find(unicode, &subject.on(vm), q, limit))?;
        let Some(m) = found else {
            break;
        };
        if m.start >= size {
            break;
        }
        q = m.start;
        let e = m.end.min(size);
        if e == p {
            q = subject.on(vm).advance(q, unicode);
            continue;
        }
        out.push(piece(vm, s, &subject, p..q)?);
        if out.len() >= lim {
            return finish_split_array(vm, out);
        }
        for c in &m.captures {
            let v = opt_piece(vm, s, &subject, c)?;
            // Qt has an empty text for a group that took no part.
            let nothing = matches!(v, Value::Undef) && vm.live.is_some();
            out.push(if nothing { Value::Str(vm.static_id("")) } else { v });
            if out.len() >= lim {
                return finish_split_array(vm, out);
            }
        }
        if out.len() >= vm.gc.max_array_len as usize {
            return Err(vm.range_error("Invalid array length"));
        }
        p = e;
        q = p;
    }
    out.push(piece(vm, s, &subject, p..size)?);
    finish_split_array(vm, out)
}

fn finish_split_array(vm: &mut Vm, out: Vec<Value>) -> Res {
    let arr = vm.new_array(out);
    if vm.heap_meter.is_some() && vm.replay_meter.is_none() {
        vm.heap_point_rooted(|vm| vm.stack.push(Slot::pack(arr)));
        if vm.fatal.is_some() {
            return Err(Value::Undef);
        }
    }
    Ok(arr)
}
