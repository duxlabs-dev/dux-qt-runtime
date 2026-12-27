//! Random QML programs that are valid, end, and print all they do. A program follows from a list of numbers, each of
//! which picks one of the next alternatives and the first of them the simplest, so that a shorter or lower list is a
//! simpler program: see [`smaller`].

use std::fmt::Write;

/// The numbers a program is made from: given ones, then random ones or nothing but zeros.
pub struct Choices {
    given: Vec<u32>,
    random: Option<u64>,
    /// What was picked, without what no alternative was left for.
    pub taken: Vec<u32>,
}

impl Choices {
    pub fn random(seed: u64) -> Self {
        // Neighbours have nothing in common.
        let mut random = seed.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        random ^= random >> 31;
        Self { given: Vec::new(), random: Some(random), taken: Vec::new() }
    }

    pub fn given(given: Vec<u32>) -> Self {
        Self { given, random: None, taken: Vec::new() }
    }

    fn next(&mut self, n: usize) -> usize {
        let given = self.given.get(self.taken.len()).copied();
        let v = match (given, &mut self.random) {
            (Some(v), _) => v as usize % n,
            (None, Some(random)) => {
                *random = random.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (*random >> 33) as usize % n
            }
            (None, None) => 0,
        };
        self.taken.push(v as u32);
        v
    }

    fn chance(&mut self, one_in: usize) -> bool {
        self.next(one_in) == one_in - 1
    }

    fn pick<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.next(all.len())]
    }
}

/// Lists to try instead of one, the boldest first.
pub fn smaller(list: &[u32]) -> Vec<Vec<u32>> {
    let mut all = Vec::new();
    let mut size = list.len();
    while size > 0 {
        for start in (0..list.len()).step_by(size).rev() {
            let end = (start + size).min(list.len());
            let mut shorter = list.to_vec();
            shorter.drain(start..end);
            all.push(shorter);
            if list[start..end].iter().any(|v| *v != 0) {
                let mut zeros = list.to_vec();
                zeros[start..end].fill(0);
                all.push(zeros);
            }
        }
        size /= 2;
    }
    for (i, &v) in list.iter().enumerate() {
        for less in [v / 2, v.saturating_sub(1)] {
            if less != 0 && less < v {
                let mut lower = list.to_vec();
                lower[i] = less;
                all.push(lower);
            }
        }
    }
    all
}

/// Types by a letter, as in the templates below: `{i}` there is an expression of an int.
const TYPES: &[(char, &str)] = &[
    ('i', "int"),
    ('v', "var"),
    ('s', "string"),
    ('r', "real"),
    ('b', "bool"),
    ('c', "color"),
    ('p', "point"),
    ('q', "rect"),
    ('z', "size"),
    ('d', "date"),
    ('u', "url"),
    ('l', "list<int>"),
    ('S', "list<string>"),
    ('j', "QtObject"),
    ('t', "font"),
    ('w', "vector3d"),
];

/// Of values that no property has a type for: `a` an array, `o` an object, `f` a function, `x` a regular expression.
const VALUES: &[char] =
    &['i', 's', 'r', 'b', 'v', 'a', 'o', 'c', 'p', 'q', 'z', 'd', 'u', 'l', 'S', 'j', 'f', 't', 'w'];

fn leaves(ty: char) -> &'static [&'static str] {
    match ty {
        'i' => &["1", "0", "2", "3", "-1", "7", "10", "255", "65536", "2147483647", "-2147483648", "4294967296"],
        'r' => &["0.5", "1.5", "-2.25", "0", "100", "1e21", "1e-7", "-0", "NaN", "Infinity", "0.1", "1234567.891"],
        's' => &[
            "\"a\"",
            "\"\"",
            "\"abc\"",
            "\"12\"",
            "\" 7 \"",
            "\"3.5\"",
            "\"red\"",
            "\"#80102030\"",
            "\"h\\u00e9llo\"",
            "\"0x10\"",
            "\"true\"",
            "\"b,a,c\"",
            "\"\\ud83d\\ude00!\"",
            "\"1,2\"",
            "\"file:///x.png\"",
            "\"line\\nbreak\"",
        ],
        'b' => &["true", "false"],
        'v' => &["1", "null", "undefined", "\"a\"", "0.5", "false", "[]", "({})", "\"12\"", "[1, 2]", "root", "NaN"],
        'a' => &["[1, 2, 3]", "[]", "[\"b\", \"a\"]", "[null, undefined, 0]", "[[1], [2, [3]]]", "[3, 20, 100]"],
        'o' => &["({ n: 1 })", "({})", "({ n: \"x\", k: [1] })", "({ 2: 1, 1: 2, z: 0, y: 0 })"],
        'c' => &[
            "Qt.rgba(1, 0, 0, 1)",
            "Qt.rgba(0.2, 0.4, 0.6, 0.8)",
            "Qt.color(\"steelblue\")",
            "Qt.hsva(0.5, 1, 0.5, 1)",
        ],
        'p' => &["Qt.point(1, 2)", "Qt.point(0, 0)", "Qt.point(-1.5, 3)"],
        'z' => &["Qt.size(3, 4)", "Qt.size(0, 0)", "Qt.size(-1, 2.5)"],
        'q' => &["Qt.rect(1, 2, 30, 40)", "Qt.rect(0, 0, 0, 0)", "Qt.rect(-1, 0.5, 2, 2)"],
        'd' => &["new Date(86400000)", "new Date(0)", "new Date(2024, 1, 29, 12, 30)", "new Date(NaN)"],
        'u' => &["Qt.url(\"file:///a/b.png\")", "Qt.url(\"\")", "Qt.url(\"http://example.org/x?y=1#z\")"],
        'l' => &["ints", "other.ints"],
        'S' => &["names"],
        'j' => &["other", "root", "null"],
        'f' => &["x => x", "String", "Number", "Boolean", "root.pure", "other.go", "Math.abs", "isNaN"],
        't' => &["Qt.font({ family: \"Google Sans Flex\", pixelSize: 14 })", "Qt.font({ pointSize: 9, bold: true })"],
        'w' => &["Qt.vector3d(1, 2, 3)", "Qt.vector3d(0, 0, 0)"],
        _ => &["/b/", "/[a-c]+/g", "/(\\d)(\\w)?/", "/^A/i", "/,\\s*/g"],
    }
}

/// What gives a value of a type. The ones with `!` do something besides, which a binding must not.
fn forms(ty: char) -> &'static [&'static str] {
    match ty {
        'i' => &[
            "({i} + {i})",
            "({i} - {i})",
            "({i} * {i})",
            "({i} % {i})",
            "({i} | {i})",
            "({i} & {i})",
            "({i} ^ {i})",
            "({i} << {i})",
            "({i} >> {i})",
            "({i} >>> {i})",
            "(~{r})",
            "(-{i})",
            "(+{v})",
            "{.s}.length",
            "{a}.length",
            "{l}.length",
            "{s}.indexOf({s})",
            "{s}.lastIndexOf({s})",
            "{a}.indexOf({v})",
            "{a}.lastIndexOf({v})",
            "{s}.charCodeAt({i})",
            "{s}.codePointAt(0)",
            "Math.round({r})",
            "Math.floor({r})",
            "Math.ceil({r})",
            "Math.trunc({r})",
            "Math.sign({r})",
            "Math.abs({v})",
            "Math.max({i}, {v})",
            "Math.min({i}, {r}, {i})",
            "Math.imul({i}, {i})",
            "Math.clz32({i})",
            "parseInt({s})",
            "parseInt({s}, 16)",
            "({b} ? {i} : {i})",
            "{s}.search({x})",
            "{d}.getDate()",
            "{d}.getFullYear()",
            "{d}.getUTCHours()",
            "{d}.getDay()",
            "{a}.findIndex({f})",
            "{s}.localeCompare({s})",
            "{l}[{i} & 3]",
            "Local.Store.n",
            "Lib.offset",
            "Lib.plus({i})",
            "Root.Kind.Third",
            "Text.AlignRight",
            "Qt.LeftButton",
            "typedInt({v})",
            "root.typedInt({i})",
            "{j}.a",
            "!other.go({v})",
            "!eff({v})",
            "!{a}.push({v})",
            "!Array.from({a}).unshift({v}, {v})",
            "!Local.Store.bump({i})",
            "{t}.pixelSize",
            "({v} | 0)",
            "({i}, {i})",
            "{l}.indexOf({i})",
            "Object.keys({o}).length",
        ],
        'r' => &[
            "({r} / {r})",
            "({r} + {i})",
            "({r} * {r})",
            "({r} % {r})",
            "(-{r})",
            "({i} / 3)",
            "({i} ** 2)",
            "Math.sqrt({r})",
            "Math.pow({i}, 3)",
            "Math.max({r}, {r})",
            "Math.hypot(3, {i})",
            "Math.fround({r})",
            "parseFloat({s})",
            "Number({v})",
            "{p}.x",
            "{p}.y",
            "{z}.width",
            "{q}.width",
            "{q}.x",
            "{q}.bottom",
            "{c}.r",
            "{c}.a",
            "Math.max(0, {c}.hslHue)",
            "{c}.hsvSaturation",
            "{d}.getTime()",
            "{w}.x",
            "{w}.dotProduct({w})",
            "typedReal({v})",
            "{a}.reduce((m, n) => m + n, 0)",
            "({b} ? {r} : {i})",
            "Date.UTC(2020, {i} & 15, 1)",
            "Number({s})",
            "{r}",
            "{t}.pointSize",
        ],
        's' => &[
            "({s} + {v})",
            "({v} + {s})",
            "((x, y) => `${x}-${y}`)({v}, {v})",
            "String({v})",
            "(typeof {v})",
            "{s}.slice({i}, {i})",
            "{s}.substring({i}, {i})",
            "{s}.substr({i} & 15, 2)",
            "{s}.replace({x}, {s})",
            "{s}.replace({x}, (m, n) => `<${m}${n}>`)",
            "{s}.replace(\"a\", {s})",
            "{s}.toUpperCase()",
            "{s}.toLowerCase()",
            "{s}.trim()",
            "{s}.charAt({i})",
            "String({s}[{i} & 3])",
            "{s}.repeat({i} & 3)",
            "{s}.padStart({i} & 7, \"-\")",
            "{s}.padEnd({i} & 7)",
            "{r}.toFixed({i} & 7)",
            "({r}).toString()",
            "{=i}.toString(2)",
            "({r}).toPrecision(3)",
            "({r}).toExponential(2)",
            "json({v})",
            "JSON.stringify({ n: {=i}, s: {=s} }, null, 1)",
            "{a}.join({s})",
            "{a}.toString()",
            "{c}.toString()",
            "{u}.toString()",
            "\"%1 of %2\".arg({.i}).arg({=s})",
            "({s} + \"%1\").arg({.i})",
            "{d}.toISOString()",
            "Qt.formatDate({=d}, \"yyyy-MM-dd\")",
            "Qt.formatDateTime({=d}, \"d.M.yy hh:mm:ss\")",
            "Qt.formatTime({=d}, \"h:m ap\")",
            "typedString({v})",
            "encodeURIComponent({s})",
            "decodeURIComponent({s})",
            "Object.prototype.toString.call({v})",
            "({b} ? {s} : {v})",
            "{s}.concat({v}, {i})",
            "{s}.normalize()",
            "String.fromCharCode({i} & 63 | 64, 66)",
            "{q}.toString()",
            "{p}.toString()",
            "{d}.toString()",
            "{.s}.split(\"\").reverse().join(\"\")",
            "{t}.family",
            "{j}.b",
            "String.raw`a\\n${{i}}`",
            "Qt.md5({s})",
            "Qt.btoa({s})",
            "Number({r}).toLocaleString(Qt.locale(\"de_DE\"))",
            "{f}.name",
            "({s} && {s})",
        ],
        'b' => &[
            "({v} == {v})",
            "({v} === {v})",
            "({v} != {v})",
            "({v} !== {v})",
            "({v} < {v})",
            "({i} < {i})",
            "({r} >= {i})",
            "({s} < {s})",
            "({v} > {v})",
            "({v} <= {v})",
            "(!{v})",
            "(!!{v})",
            "({b} && {b})",
            "({b} || {b})",
            "({i} === {r})",
            "({c} == {c})",
            "({c} === {c})",
            "({p} == {p})",
            "({u} == {s})",
            "Qt.colorEqual({c}, {s})",
            "({s} in {o})",
            "({i} in {a})",
            "({v} instanceof Object)",
            "({a} instanceof Array)",
            "Array.isArray({v})",
            "Array.isArray({l})",
            "{s}.includes({s})",
            "{.s}.startsWith({s})",
            "(\"b\" + {.s}).endsWith({s})",
            "{x}.test({s})",
            "isNaN({v})",
            "isFinite({v})",
            "Number.isInteger({v})",
            "Number.isNaN({v})",
            "{a}.some({f})",
            "{a}.every({f})",
            "{a}.includes({v})",
            "Object.is({=r}, {=r})",
            "{o}.hasOwnProperty({s})",
            "typedBool({v})",
            "Boolean({v})",
            "({j} === {j})",
            "({b} ? {b} : {v})",
            "({d} < {d})",
            "{t}.bold",
            "(typeof {v} === \"object\")",
            "({l} == {l})",
        ],
        'v' => &[
            "{i}",
            "{s}",
            "{r}",
            "{b}",
            "{a}",
            "{o}",
            "{c}",
            "{p}",
            "{q}",
            "{z}",
            "{d}",
            "{u}",
            "{l}",
            "{S}",
            "{j}",
            "{t}",
            "{w}",
            "({v} ?? {v})",
            "({v} || {v})",
            "({v} && {v})",
            "{v}?.n",
            "{v}?.[{i}]",
            "{v}.n",
            "{v}[{s}]",
            "{o}.n",
            "{o}[{s}]",
            "{a}[{i} & 3]",
            "{a}.find({f})",
            "({b} ? {v} : {v})",
            "({=f})({v})",
            "pure({v})",
            "pure({v}, {i})",
            "{f}.call(root, {v})",
            "{f}.apply(null, {a})",
            "JSON.parse({s})",
            "JSON.parse(json({v}))",
            "void {v}",
            "({v}, {v})",
            "{o}?.k?.[0]",
            "new Map([[1, {v}]]).get({i})",
            "new Set({a}).size",
            "[...new Set({a})]",
            "root[{s}]",
            "root.missing",
            "{j}?.objectName",
            "Object.getOwnPropertyNames({ a: 1, b: {v} })",
            "{.s}.match({x})",
            "{x}.exec({.s})",
            "(({ n, k = {i} }) => [n, k])({o})",
            "(([m, ...n]) => n.concat(m))({a})",
            "typedColor({v})",
            "typedList({v})",
            "typedDate({v})",
            "typedObject({v})",
            "typedPoint({v})",
            "!{a}.pop()",
            "!{a}.shift()",
            "!eff({v})",
            "!other.go({v})",
            "!({o}).k = {v}",
            "(function () { return arguments.length ? arguments[0] : this === undefined })({v})",
            "(+{d} - {i})",
            "({d} + {i})",
            "{v}.toString()",
            "({=i}).valueOf()",
            "{=s}.valueOf()",
            "(Symbol.iterator in Object({v}))",
            "{c}.lighter(1.5)",
            "({v} as QtObject)",
            "({v} as Item)",
            "other.any",
            "any.n",
            "Object.freeze({o}).n",
        ],
        'a' => &[
            "[{v}, {v}]",
            "[{i}, {s}, {r}]",
            "[...{a}, {v}]",
            "{a}.map({f})",
            "{a}.map((x, i) => i)",
            "{a}.filter({f})",
            "{a}.concat({v})",
            "{a}.concat({a})",
            // Not from beyond the end, where Qt gives memory it never set.
            "{a}.slice(0, {i})",
            "{a}.slice(-1, {i})",
            "{s}.split({s})",
            "{s}.split({x})",
            "Object.keys({=o})",
            "Object.keys({=a})",
            "Object.values({=o})",
            "Object.entries({=o})",
            "Array.from({ length: {i} & 3 }, (x, i) => i * 2)",
            "{a}.slice().sort()",
            "{a}.slice().reverse()",
            "{a}.map(Number).filter(x => x === x).sort((m, n) => m - n)",
            "Array.of({v}, {v})",
            "new Array({i} & 3).fill({v})",
            "!{a}.splice({i}, 1)",
            "!{a}.splice({i}, {i}, {v})",
            "!{a}.reverse()",
            "{l}.map({f})",
            "{l}.slice(1)",
            "{l}.concat({a})",
            "Array.from({l})",
            "[...{l}]",
            "{S}.filter({f})",
            "({b} ? {a} : {l})",
            "{a}.copyWithin(0, 1)",
            "[...{a}.entries()]",
        ],
        'o' => &[
            "({ n: {v}, k: {v} })",
            "({ n: {o} })",
            "({ [{s}]: {v}, n: {i} })",
            "Object.assign({}, {o})",
            "Object.assign({ n: {v} }, {o}, null)",
            "JSON.parse(json({o}))",
            "Object.create({ n: {v} })",
            "({ get n() { return {v}; }, set n(x) { log(\"set\", x); } })",
            "({ valueOf() { return {i}; }, n: 2 })",
            "({ toString() { return {s}; }, k: {a} })",
            "({ n: {v}, n: {v} })",
            "new Error({s})",
            "new (class { constructor(x) { this.n = x; } })({v})",
            "Object.defineProperty({}, \"n\", { value: {v}, enumerable: {b} })",
            "({ f: {f}, n: 3 })",
        ],
        'c' => &[
            "Qt.darker({c}, 1.5)",
            "Qt.lighter({c})",
            "Qt.tint({c}, {c})",
            "Qt.alpha({c}, 0.5)",
            "Qt.rgba({r}, 0.5, {r}, 1)",
            "Qt.hsva(0.3, {r}, 1, 1)",
            "typedColor({s})",
            "({b} ? {c} : {c})",
            "Qt.color({s})",
        ],
        'p' => &["Qt.point({r}, {i})", "typedPoint({s})", "({b} ? {p} : {p})", "typedPoint({v})"],
        'z' => &["Qt.size({r}, {i})", "({b} ? {z} : {z})"],
        'q' => &["Qt.rect({r}, {i}, {i}, {r})", "({b} ? {q} : {q})"],
        'd' => &["new Date({i})", "new Date({d})", "new Date(2020, {i} & 15, {i})", "new Date({s})", "typedDate({v})"],
        'u' => &["Qt.url({s})", "Qt.resolvedUrl({s})"],
        'l' => &["typedList({v})", "typedList({a})", "other.ints"],
        'S' => &["names"],
        'j' => &["typedObject({v})", "({b} ? {j} : {j})", "{j}.parent"],
        'f' => &[
            "x => {v}",
            "(x, i) => {v}",
            "x => log(\"called\", x)",
            "function (x) { return {v}; }",
            "({ k: 1 }, x => ({ n: x }))",
        ],
        't' => &["Qt.font({ pixelSize: {i} & 31, italic: {b} })"],
        'w' => &["{w}.plus({w})", "{w}.times({.r})", "Qt.vector3d({r}, {i}, 0)"],
        _ => &["new RegExp(\"[\" + {i} + \"]\", \"g\")"],
    }
}

#[derive(Clone)]
struct Var {
    name: String,
    ty: char,
    /// The place among the root's properties: bindings read earlier ones, and handlers write later ones, so that
    /// nothing goes in circles.
    place: Option<usize>,
    fixed: bool,
}

/// Where a piece of code is.
#[derive(Clone, Copy, Default)]
struct Place {
    /// Reads properties before this one only.
    below: Option<usize>,
    /// Writes properties after this one only.
    above: Option<usize>,
    /// Does nothing besides giving its value.
    pure: bool,
    /// May call the functions that do something, and emit signals.
    calls: bool,
    loops: usize,
    function: bool,
}

struct Writer<'a> {
    c: &'a mut Choices,
    vars: Vec<Var>,
    at: Place,
    names: usize,
    models: bool,
}

fn indent(text: &str, by: usize) -> String {
    let pad = " ".repeat(by);
    text.lines().map(|l| if l.is_empty() { "\n".into() } else { format!("{pad}{l}\n") }).collect()
}

impl Writer<'_> {
    fn name(&mut self, start: &str) -> String {
        self.names += 1;
        format!("{start}{}", self.names)
    }

    fn seen(&self, v: &Var) -> bool {
        match (v.place, self.at.below) {
            (Some(p), Some(b)) => p < b,
            _ => true,
        }
    }

    fn leaf(&mut self, ty: char) -> String {
        let fixed: Vec<_> = leaves(ty)
            .iter()
            .filter(|l| self.at.below.is_none() || !matches!(**l, "ints" | "names" | "root" | "other.go"))
            .collect();
        let vars: Vec<_> = self.vars.iter().filter(|v| v.ty == ty && self.seen(v)).map(|v| v.name.clone()).collect();
        if fixed.is_empty() && vars.is_empty() {
            return if ty == 'j' { "null" } else { "[]" }.into();
        }
        let i = self.c.next(fixed.len() + vars.len() * 3);
        match i.checked_sub(fixed.len()) {
            None => (*fixed[i]).into(),
            Some(i) => vars[i / 3].clone(),
        }
    }

    fn expression(&mut self, ty: char, depth: usize) -> String {
        if depth == 0 {
            return self.leaf(ty);
        }
        // Now and then one of another type, for what is made of it.
        let ty = if self.c.chance(14) { self.c.pick(VALUES) } else { ty };
        self.exact(ty, depth)
    }

    fn exact(&mut self, ty: char, depth: usize) -> String {
        if depth == 0 {
            return self.leaf(ty);
        }
        let forms: Vec<_> = forms(ty)
            .iter()
            .filter(|f| {
                let whole = self.at.below.is_some();
                !(self.at.pure && f.starts_with('!')
                    || !self.at.calls && (f.contains("eff(") || f.contains(".go("))
                    || whole && ["root", "any", "names", "{l}", "{S}", "{j}", "Store"].iter().any(|w| f.contains(w)))
            })
            .collect();
        let i = self.c.next(forms.len() + forms.len() / 2 + 1);
        match i.checked_sub(forms.len() / 2 + 1) {
            None => self.leaf(ty),
            Some(i) => self.fill(forms[i].trim_start_matches('!'), depth - 1),
        }
    }

    /// Puts expressions where a template has a letter in braces.
    fn fill(&mut self, template: &str, depth: usize) -> String {
        let mut out = String::new();
        let mut rest = template;
        let of_function = ["x => {v}", "(x, i) => {v}", "function (x)"].iter().any(|f| template.starts_with(f));
        let vars = self.vars.len();
        if of_function {
            self.vars.push(Var { name: "x".into(), ty: 'v', place: None, fixed: false });
        }
        while let Some(at) = rest.find('{') {
            let end = rest[at..].find('}').map_or(rest.len(), |e| at + e);
            let inner = &rest[at + 1..end];
            // `{=i}` has just that type, and `{.i}` is no more than a value of it.
            let mark = inner.chars().next().filter(|c| matches!(c, '=' | '.'));
            let inner = inner.trim_start_matches(['=', '.']);
            // `{r}` before a method needs its parentheses, `${` has one of its own.
            if inner.len() == 1 && inner.chars().all(|c| VALUES.contains(&c) || c == 'x') {
                out.push_str(&rest[..at]);
                let ty = inner.chars().next().unwrap_or('v');
                let mut value = match mark {
                    Some('.') => self.leaf(ty),
                    Some(_) => self.exact(ty, depth),
                    None => self.expression(ty, depth),
                };
                rest = &rest[end + 1..];
                let used = rest.starts_with(['.', '[', '?', '(']);
                let plain = value.starts_with(|c: char| {
                    c.is_ascii_alphabetic() || c == '_' || c == '(' || c == '[' || c == '"' || c == '`'
                }) && !value.contains(" => ")
                    && !["function", "void ", "typeof ", "new "].iter().any(|w| value.starts_with(w));
                if used && !plain
                    || !used
                        && value.contains(" => ")
                        && !["(", ", ", "=> ", "return ", "? ", ": "].iter().any(|w| out.ends_with(w))
                    || value.contains(" = ")
                    // `--1` and `-1 ** 2` are something else.
                    || value.starts_with('-') && (out.ends_with(['-', '+']) || rest.starts_with(" **"))
                {
                    value = format!("({value})");
                }
                out.push_str(&value);
            } else {
                out.push_str(&rest[..=at]);
                rest = &rest[at + 1..];
            }
        }
        self.vars.truncate(vars);
        out + rest
    }

    fn any(&mut self, depth: usize) -> String {
        self.expression('v', depth)
    }

    /// Something that can be written to, and its type.
    fn target(&mut self) -> (String, char) {
        let above = self.at.above;
        let vars: Vec<_> = self
            .vars
            .iter()
            .filter(|v| !v.fixed && v.name != "x" && (v.place.is_none() || above.is_none_or(|a| v.place > Some(a))))
            .map(|v| (v.name.clone(), v.ty, v.place.is_some()))
            .collect();
        if vars.is_empty() {
            return ("scratch".into(), 'v');
        }
        let (name, ty, whole) = vars[self.c.next(vars.len())].clone();
        let name = if whole && self.c.chance(4) { format!("root.{name}") } else { name };
        let parts: &[(&str, char)] = match ty {
            'p' => &[("x", 'r'), ("y", 'r')],
            'z' => &[("width", 'r')],
            'q' => &[("width", 'r'), ("y", 'r')],
            // Not `r`: Qt keeps one above 1, which is cut off here.
            // Nor `hslLightness`: Qt goes on from such a colour with other rounding.
            'c' => &[("a", 'r')],
            't' => &[("pixelSize", 'P'), ("bold", 'b'), ("family", 'F')],
            'w' => &[("y", 'r')],
            'o' | 'v' => &[("n", 'v'), ("k", 'v')],
            _ => &[],
        };
        let at = self.c.next(parts.len() * 2 + 1);
        match at.checked_sub(parts.len() + 1) {
            Some(i) => (format!("{name}.{}", parts[i].0), parts[i].1),
            None if matches!(ty, 'a' | 'l' | 'S') && self.c.chance(2) => {
                let i = self.expression('i', 1);
                (format!("{name}[{i} & 3]"), if ty == 'l' { 'i' } else { 'v' })
            }
            None => (name, ty),
        }
    }

    fn block(&mut self, depth: usize) -> String {
        let vars = self.vars.len();
        let mut out = String::new();
        // One at least, each followed by the question whether there is another.
        for _ in 0..4 {
            out += &self.statement(depth);
            if self.c.next(3) == 0 {
                break;
            }
        }
        self.vars.truncate(vars);
        indent(&out, 4)
    }

    fn inside<T>(&mut self, change: impl FnOnce(&mut Place), f: impl FnOnce(&mut Self) -> T) -> T {
        let at = self.at;
        change(&mut self.at);
        let v = f(self);
        self.at = at;
        v
    }

    fn assignment(&mut self, name: &str, ty: char) -> String {
        let value = match ty {
            // Sizes that a font may have, and a name that is one: what Qt keeps of others is its own.
            'P' => format!("({}) & 31", self.exact('i', 1)),
            'F' => format!("\"{}\"", self.c.pick(&["", "Some Family", "Other"])),
            'v' => format!("kept({})", self.expression(ty, 2)),
            _ => self.expression(ty, 2),
        };
        format!("{name} = {value};\n")
    }

    fn statement(&mut self, depth: usize) -> String {
        const SIMPLE: usize = 16;
        const NESTED: usize = 14;
        match self.c.next(if depth == 0 { SIMPLE } else { SIMPLE + NESTED }) {
            0 | 1 => format!("log({});\n", self.any(3)),
            2 | 3 => {
                let ty = self.c.pick(VALUES);
                let value = self.expression(ty, 2);
                let fixed = self.c.chance(3);
                let name = self.name("m");
                self.vars.push(Var { name: name.clone(), ty, place: None, fixed });
                format!("{} {name} = {value};\n", if fixed { "const" } else { "let" })
            }
            4..=6 => {
                let (name, ty) = self.target();
                self.assignment(&name, ty)
            }
            7 => {
                let (name, ty) = self.target();
                if matches!(ty, 'P' | 'F') {
                    return self.assignment(&name, ty);
                }
                let op = self.c.pick(&["+=", "-=", "*=", "/=", "%=", "|=", "&=", "^=", "<<=", ">>=", ">>>=", "**="]);
                let value = self.any(1);
                format!("{name} {op} {value};\n")
            }
            8 => {
                let (name, ty) = self.target();
                if matches!(ty, 'P' | 'F') {
                    return self.assignment(&name, ty);
                }
                let form = self.c.pick(&["{}++;\n", "++{};\n", "log({}++);\n", "log(--{});\n", "{}--;\n"]);
                form.replace("{}", &name)
            }
            9 => {
                let form = self.c.pick(&[
                    "ints.push({v});\n",
                    "ints[{i} & 3] = {v};\n",
                    "ints.length = {i} & 3;\n",
                    "ints.splice({i} & 3, 1, {v});\n",
                    "ints.sort();\n",
                    "ints.reverse();\n",
                    "names.push({v});\n",
                    "names[0] = {v};\n",
                    "ints = {a};\n",
                    "names = {a};\n",
                    "log(ints.shift());\n",
                ]);
                if self.at.above.is_some() { "log(ints);\n".into() } else { self.fill(form, 1) }
            }
            10 if self.at.calls => {
                let form = self.c.pick(&[
                    "poked({i}, {v});\n",
                    "root.poked({v}, {v});\n",
                    "other.told({v});\n",
                    "poked({i});\n",
                ]);
                self.fill(form, 2)
            }
            11 if self.at.calls => {
                let form = self.c.pick(&[
                    "eff({v});\n",
                    "log(eff({v}));\n",
                    "log(other.go({v}));\n",
                    "other.a = {v};\n",
                    "other.any = kept({v});\n",
                ]);
                self.fill(form, 2)
            }
            12 if self.at.calls && !self.at.function => {
                let props: Vec<_> = self
                    .vars
                    .iter()
                    .filter(|v| !v.fixed)
                    .filter_map(|v| Some((v.name.clone(), v.ty, v.place?)))
                    .collect();
                if props.is_empty() {
                    return "log();\n".into();
                }
                let (name, ty, place) = props[self.c.next(props.len())].clone();
                // It outlives the variables around it, which are not a property's to read.
                let vars = std::mem::take(&mut self.vars);
                self.vars = vars.iter().filter(|v| v.place.is_some()).cloned().collect();
                let value = self.inside(
                    |at| *at = Place { below: Some(place), pure: true, ..Place::default() },
                    |w| w.expression(ty, 2),
                );
                self.vars = vars;
                let value = if ty == 'v' { format!("kept({value})") } else { value };
                format!("{name} = Qt.binding(() => {value});\n")
            }
            13 if self.at.calls && !self.at.function => {
                // Not a list, which Qt hands over as it is by then.
                let ty = self.c.pick(&['i', 's', 'r', 'o']);
                let value = self.exact(ty, 1);
                self.c
                    .pick(&[
                        "Qt.callLater(() => log(\"later\", {}));\n",
                        "Qt.callLater(log, {});\n",
                        "Qt.callLater(eff, {});\n",
                    ])
                    .replace("{}", &value)
            }
            14 if self.at.calls && self.models => self.model_change(),
            15 if self.at.function => format!("return {};\n", self.any(2)),
            16 | 17 => {
                let test = self.any(2);
                let yes = self.block(depth - 1);
                if self.c.chance(2) {
                    let no = self.block(depth - 1);
                    format!("if ({test}) {{\n{yes}}} else {{\n{no}}}\n")
                } else {
                    format!("if ({test}) {{\n{yes}}}\n")
                }
            }
            18 | 19 => {
                let i = self.name("i");
                let (from, to) = (self.c.next(3), self.c.next(4));
                self.vars.push(Var { name: i.clone(), ty: 'i', place: None, fixed: true });
                let body = self.inside(|at| at.loops += 1, |w| w.block(depth - 1));
                self.vars.pop();
                format!("for (let {i} = {from}; {i} < {to}; {i}++) {{\n{body}}}\n")
            }
            20 => {
                let i = self.name("e");
                let how = self.c.pick(&["of", "in"]);
                let ty = self.c.pick(&['a', 'l', 's', 'S', 'o']);
                let over = if how == "of" && ty == 'o' { "[]".into() } else { self.exact(ty, 1) };
                // No object's text, whose address isn't as long everywhere.
                let over =
                    if ty == 's' { self.c.pick(&["\"abc\"", "\"\\ud83d\\ude00!\"", "\"\""]).into() } else { over };
                // A copy: what a loop sees of a list that changes is Qt's own.
                let over = if matches!(ty, 'l' | 'S') { format!("Array.from({over})") } else { over };
                self.vars.push(Var { name: i.clone(), ty: 'v', place: None, fixed: true });
                let body = self.inside(|at| at.loops += 1, |w| w.block(depth - 1));
                self.vars.pop();
                let word = self.c.pick(&["const", "let", "var"]);
                format!("for ({word} {i} {how} {over}) {{\n{body}}}\n")
            }
            21 => {
                let (n, times) = (self.name("n"), self.c.next(3) + 1);
                let body = self.inside(|at| at.loops += 1, |w| w.block(depth - 1));
                if self.c.chance(2) {
                    format!("let {n} = {times};\ndo {{\n{body}}} while (--{n} > 0);\n")
                } else {
                    format!("let {n} = {times};\nwhile ({n}-- > 0) {{\n{body}}}\n")
                }
            }
            22 | 23 => {
                let body = self.block(depth - 1);
                let how = self.c.next(3);
                let e = self.name("e");
                let mut out = format!("try {{\n{body}}}");
                if how != 1 {
                    let body = self.block(depth - 1);
                    _ = write!(out, " catch ({e}) {{\n    log(\"caught\", {e});\n{body}}}");
                }
                if how != 0 {
                    // Nothing that fails or leaves: Qt forgets what was on its way there.
                    let value = self.leaf('v');
                    _ = write!(out, " finally {{\n    log({value});\n}}");
                }
                out + "\n"
            }
            24 => {
                let on = self.any(1);
                let mut out = format!("switch ({on}) {{\n");
                for _ in 0..3 {
                    let case = self.any(1);
                    let body = self.block(depth - 1);
                    let end = if self.c.chance(2) { "    break;\n" } else { "" };
                    _ = write!(out, "case {case}: {{\n{body}{}}}\n", end);
                    if self.c.next(3) == 0 {
                        break;
                    }
                }
                let last = self.block(depth - 1);
                format!("{out}default: {{\n{last}}}\n}}\n")
            }
            25 => format!("throw {};\n", self.any(1)),
            26 if self.at.loops > 0 => {
                let test = self.expression('b', 1);
                let word = self.c.pick(&["break", "continue"]);
                format!("if ({test})\n    {word};\n")
            }
            27 => {
                let f = self.name("g");
                self.vars.push(Var { name: "x".into(), ty: 'v', place: None, fixed: false });
                let body = self.inside(|at| (at.function, at.loops) = (true, 0), |w| w.block(depth - 1));
                self.vars.pop();
                let how = self.c.pick(&[
                    "function {f}(x) {{b}}",
                    "const {f} = x => {{b}};",
                    "const {f} = function (x = 5) {{b}};",
                ]);
                let how = how.replace("{f}", &f).replace("{{b}}", &format!("{{\n{body}}}"));
                self.vars.push(Var { name: f.clone(), ty: 'f', place: None, fixed: true });
                let value = self.any(1);
                format!("{how}\nlog({f}({value}));\n")
            }
            28 => {
                let (all, i) = (self.name("all"), self.name("i"));
                let word = self.c.pick(&["let", "var"]);
                let value = self.any(1);
                format!(
                    "const {all} = [];\nfor ({word} {i} = 0; {i} < 3; {i}++)\n    {all}.push(() => [{i}, {value}]);\nlog({all}.map(f => f()));\n"
                )
            }
            29 => {
                let (m, n) = (self.name("m"), self.name("m"));
                let form = self.c.pick(&[
                    "const [{m}, {n} = {v}] = [{v}];\n",
                    "const { n: {m}, k: {n} = {v} } = {o};\n",
                    "let [{m}, ...{n}] = {=a};\n",
                    "let {m} = {v}, {n} = {v};\n[{m}, {n}] = [{n}, {m}];\n",
                    "const { length: {m} } = {=s}, {n} = {m};\n",
                ]);
                let form = form.replace("{m}", &m).replace("{n}", &n);
                let out = self.fill(&form, 1);
                for name in [m, n] {
                    self.vars.push(Var { name, ty: 'v', place: None, fixed: true });
                }
                out
            }
            _ => format!("log({});\n", self.any(2)),
        }
    }

    fn row(&mut self) -> String {
        self.fill("{ n: Number({=i}), s: String({=s}), r: Number({=r}) }", 1)
    }

    fn model_change(&mut self) -> String {
        let form = self.c.pick(&[
            "rows.append(ROW);\n",
            "rows.insert(Math.min(rows.count, {i} & 3), ROW);\n",
            "if (rows.count)\n    rows.remove(({i} & 7) % rows.count);\n",
            "if (rows.count)\n    rows.setProperty(({i} & 7) % rows.count, \"n\", Number({=i}));\n",
            "if (rows.count)\n    rows.set(({i} & 7) % rows.count, { s: String({=s}) });\n",
            "if (rows.count > 1)\n    rows.move(0, rows.count - 1, 1);\n",
            "rows.append([ROW, ROW]);\n",
            "rows.clear();\n",
            "if (rows.count)\n    rows.get(0).s = String({=s});\n",
            "log(rows.count, rows.get(0)?.n);\n",
            "list = {a};\n",
            "if (rows.count > 2)\n    rows.move(1, 0, 2);\n",
            "if (rows.count > 1)\n    rows.remove(0, 2);\n",
        ]);
        let mut form = form.to_owned();
        while form.contains("ROW") {
            let row = self.row();
            form = form.replacen("ROW", &row, 1);
        }
        if form.contains("{ n: ") { form } else { self.fill(&form, 1) }
    }

    /// Properties of the root, each bound to a value made of earlier ones.
    fn properties(&mut self) -> String {
        let mut out = String::new();
        for place in 0..9 {
            let (ty, spelled) = self.c.pick(TYPES);
            let name = format!("p{place}");
            let how = self.c.next(8);
            let value = self.inside(
                |at| *at = Place { below: Some(place), pure: true, ..Place::default() },
                |w| {
                    if how == 7 {
                        // A block of statements that gives it.
                        w.at.function = true;
                        let body = w.block(1);
                        let last = w.expression(ty, 1);
                        let last = if ty == 'v' { format!("kept({last})") } else { last };
                        format!("{{\n{body}    return {last};\n}}")
                    } else {
                        w.expression(ty, 3)
                    }
                },
            );
            // A literal has to fit the property, and what is made of one that doesn't is only seen in an expression.
            let number = value.trim_start_matches('-').starts_with(|c: char| c.is_ascii_digit());
            let fits = match ty {
                'i' => number && value.parse::<i32>().is_ok(),
                'r' => number,
                's' => value.starts_with('"'),
                'b' => matches!(&*value, "true" | "false"),
                'v' => true,
                _ => false,
            };
            let literal =
                number || value.starts_with('"') || matches!(&*value, "true" | "false" | "null" | "undefined");
            let value = if how != 7 && literal && !fits { format!("[{value}][0]") } else { value };
            let value = if how != 7 && ty == 'v' && !literal { format!("kept({value})") } else { value };
            let fixed = how == 6;
            let word = if fixed { "readonly " } else { "" };
            if how == 5 {
                _ = writeln!(out, "property {spelled} {name}");
            } else {
                _ = writeln!(out, "{word}property {spelled} {name}: {value}");
            }
            self.vars.push(Var { name: name.clone(), ty, place: Some(place), fixed });
            if !fixed {
                let more = if self.c.chance(5) {
                    self.inside(|at| *at = Place { above: Some(place), ..Place::default() }, |w| w.block(1))
                } else {
                    String::new()
                };
                let handler = name.replacen('p', "onP", 1);
                // Qt also tells of a value that is the same but was told differently, as a colour by its hue.
                _ = writeln!(
                    out,
                    "{handler}Changed: {{\n    if (!news(\"{name}\", {name}))\n        return;\n    log(\"{name}\", {name});\n{more}}}"
                );
            }
            if self.c.next(6) == 0 {
                break;
            }
        }
        out
    }

    /// What `log` can show of an object, for steps to come.
    fn state(&self) -> String {
        let all: Vec<_> =
            self.vars.iter().filter(|v| v.place.is_some()).map(|v| format!("\"{0}\", {0}", v.name)).collect();
        all.join(", ")
    }
}

/// Every program starts with these.
pub const HELPERS: &str = r##"
enum Kind { First, Second = 5, Third }
component Thing: QtObject {
    id: thing
    property int a: 2
    property string b: "b" + a
    property var any: null
    property list<int> ints: [a, 8]
    signal told(var what)
    onAChanged: root.log("a of", objectName, a)
    onBChanged: root.log("b of", objectName, b)
    onTold: what => root.log("told", objectName, what)
    function go(x) { a += 1; return x }
    Component.onDestruction: root.log("gone", objectName)
}
property var any: ({ n: 1, k: [1, 2] })
property var list: [1, "two"]
property list<int> ints: [3, 1, 2]
property list<string> names: ["x", "y"]
property QtObject other: Thing { objectName: "other" }
property var scratch
signal poked(int x, var y)
onPoked: (x, y) => log("poked", x, y)
onIntsChanged: log("ints", ints)
onAnyChanged: log("any", any)
function typedInt(x: int): int { return x }
function typedReal(x: real): real { return x }
function typedString(x: string): string { return x }
function typedBool(x: bool): bool { return x }
function typedColor(x: color): color { return x }
function typedPoint(x: point): point { return x }
function typedDate(x: date): date { return x }
function typedObject(x: QtObject): QtObject { return x }
function typedList(x: list<int>): list<int> { return x.length ? x : ints }
property var lastTold: ({})
function news(name, x) {
    const text = String(x);
    const same = Object.prototype.toString.call(x) === "[object QMLValueTypeWrapper]" && (lastTold[name] ?? "#000000") === text;
    lastTold[name] = text;
    return !same;
}
function json(v) {
    // Not what an object of QML has, nor all the fields of a value.
    const text = x => Object.prototype.toString.call(x) === "[object QMLValueTypeWrapper]" || x?.objectNameChanged ? String(x).split("(")[0] : x;
    return JSON.stringify(v, (k, x) => text(x))
}
// What a var makes of a list of a type isn't the same.
function kept(x) { return x instanceof Array && !Array.isArray(x) ? Array.from(x) : x }
function pure(x, y) { return y === undefined ? x : [x, y] }
function show(v, deep) {
    if (v === null || typeof v !== "object")
        return typeof v === "string" ? JSON.stringify(v) : typeof v === "function" ? "function" : String(v)
    if (deep > 3)
        return "..."
    if (v instanceof Array)
        return "[" + Array.from(v, x => show(x, deep + 1)).join(", ") + "]"
    if (v === root)
        return "root"
    if (v instanceof Error)
        return v.name + ": " + v.message
    if (v instanceof Date)
        return "date " + v.getTime()
    if (v.objectName !== undefined && v.objectNameChanged)
        return "#" + v.objectName
    // The other is an object in a list model.
    const plain = x => x === "[object V4ReferenceObject]" ? "[object Object]" : x
    const text = plain(Object.prototype.toString.call(v))
    if (text === "[object Object]" && plain(String(v)) === text)
        return "{" + Object.getOwnPropertyNames(v).map(k => k + ": " + show(v[k], deep + 1)).join(", ") + "}"
    return text + String(v)
}
function log(...all) { console.log(all.map(x => show(x, 0)).join(" ")) }
"##;

/// A document. It imports `local` with a singleton Store and `shared.js`.
pub fn program(c: &mut Choices) -> String {
    let kind = c.next(3);
    let mut w = Writer { c, vars: Vec::new(), at: Place::default(), names: 0, models: kind == 1 };
    let mut body = String::from(HELPERS);
    body += &w.properties();
    let root = w.vars.clone();

    // What the steps call. It calls nothing itself.
    w.vars.push(Var { name: "x".into(), ty: 'v', place: None, fixed: false });
    let effect = w.inside(|at| at.function = true, |w| w.block(2));
    w.vars.clone_from(&root);
    _ = write!(body, "function eff(x) {{\n{effect}    return x;\n}}\n");

    if w.c.chance(3) {
        let what = w.block(1);
        _ = write!(
            body,
            "Connections {{\n    target: other\n    function onTold(x) {{\n        log(\"heard\", x);\n{}    }}\n}}\n",
            indent(&what, 4)
        );
    }
    if kind == 1 {
        body += &models(&mut w);
    }
    if kind == 2 {
        body += &layout(&mut w);
    }

    // Each step on a turn of its own, and what it throws doesn't keep the next from running.
    let mut steps = String::new();
    for i in 0..6 {
        w.vars.clone_from(&root);
        let text = match kind {
            2 if w.c.chance(2) => layout_change(&mut w),
            1 if w.c.chance(2) => w.model_change(),
            _ => w.inside(|at| at.calls = true, |w| w.block(3)),
        };
        // One that is not caught is told with its place.
        let text = if w.c.chance(4) {
            text
        } else {
            format!("try {{\n{}}} catch (e) {{\n    log(\"step\", e);\n}}\n", indent(&text, 4))
        };
        _ = write!(steps, "() => {{\n{}}},\n", indent(&text, 4));
        if i > 0 && w.c.next(4) == 0 {
            break;
        }
    }
    w.vars = root;
    let state = w.state();
    let after = match kind {
        1 => format!("log({state});\n        dump();"),
        2 => format!("log({state});\n    dump(tree, \"\");"),
        _ => format!("log({state});"),
    };
    // Layouts are done with a frame, and what they change with the next. So such a program goes on when whole frames
    // are out, however long they take. Without any it never ends, and the test says so. (Qt's software
    // renderer swaps for `update`, not for `requestUpdate`, and a program that ends within the frame crashes it.)
    let ticks = match kind {
        2 => {
            "property int frames
onFrameSwapped: {
    if (++frames < 3)
        root.update();
    else
        stepper.start();
}
Timer {
    id: stepper
    interval: 1
    onTriggered: {
        frames = 0;
        // First, as a step may throw.
        if (step + 1 < steps.length)
            root.update();
        next();
    }
}
"
        }
        _ => {
            "Timer {
    interval: 1
    repeat: true
    running: true
    onTriggered: next()
}
"
        }
    };
    _ = write!(
        body,
        "property var steps: [\n{}]
property int step: -1
function next() {{
    // Counted first, as what is logged may throw.
    step += 1;
    if (step > 0)
        log(\"after\", step - 1);
    if (step > steps.length)
        return Qt.quit();
    {after}
    if (step === steps.length)
        return Qt.quit();
    steps[step]();
}}
{ticks}Component.onCompleted: log(\"complete\")
",
        indent(&steps, 4)
    );
    let (root, more) = match kind {
        2 => ("Window", "    width: 300\n    height: 200\n    visible: true\n"),
        _ => ("Item", ""),
    };
    let body = indent(body.trim_start(), 4);
    format!(
        "import QtQuick\nimport QtQuick.Layouts\nimport \"local\" as Local\nimport \"shared.js\" as Lib\n\n{root} {{\n    id: root\n\n{more}{body}}}\n"
    )
    .replace("Root.Kind", "root.Kind")
}

fn models(w: &mut Writer<'_>) -> String {
    let mut out = String::from("ListModel {\n    id: rows\n");
    while w.c.next(3) != 0 {
        let [n, s, r] = [('i', 7), ('s', 5), ('r', 5)].map(|(ty, some)| leaves(ty)[w.c.next(some)]);
        _ = writeln!(out, "    ListElement {{ n: {n}; s: {s}; r: {r} }}");
    }
    let model = w.c.pick(&["rows", "3", "list", "[\"a\", { n: 5 }]", "ints", "names"]);
    let of_rows = model == "rows";
    let kind = w.c.next(3);
    let data = if of_rows {
        w.c.pick(&[
            "n + \" \" + s",
            "model.n * 2",
            "model.s + index",
            "n > 2 ? s : r",
            "index",
            "JSON.stringify(model.n)",
        ])
    } else {
        w.c.pick(&["index", "modelData", "typeof modelData", "JSON.stringify(modelData)", "model.index"])
    };
    let required = w.c.chance(2);
    let declared = match (required, of_rows) {
        (false, _) => "",
        (true, true) => {
            "        required property int n\n        required property string s\n        required property real r\n        required property int index\n        required property var model\n"
        }
        (true, false) => {
            "        required property var modelData\n        required property int index\n        required property var model\n"
        }
    };
    _ = write!(
        out,
        "}}\n{} {{
    id: view
    model: {model}
    delegate: {} {{
        id: row
{declared}        property var shown: {data}
        property int at: index
        objectName: \"row\"
        onShownChanged: root.log(\"shown\", index, shown)
        onAtChanged: root.log(\"at\", at)
        Component.onCompleted: root.log(\"made\", index, shown)
        Component.onDestruction: root.log(\"unmade\", at)
    }}
",
        ["Repeater", "Instantiator", "ListView"][kind],
        if kind == 1 { "QtObject" } else { "Item" },
    );
    if kind == 2 {
        out = out.replace(
            "        objectName: \"row\"",
            "        objectName: \"row\"\n        width: 20\n        height: 30",
        );
        out += "    width: 50\n    height: 100\n    cacheBuffer: 0\n";
    }
    if kind == 1 {
        out = out.replace("id: view\n", "id: view\n    onObjectAdded: (i, o) => root.log(\"added\", i, o.shown)\n    onObjectRemoved: (i, o) => root.log(\"removed\", i)\n");
    }
    let at = ["itemAt", "objectAt", "itemAtIndex"][kind];
    let settle = if kind == 2 { "    view.forceLayout();\n" } else { "" };
    out + &format!(
        "}}\nfunction dump() {{\n{settle}    const all = [];\n    for (let i = 0; i < view.count; i++) {{\n        const o = view.{at}(i);\n        all.push(o ? o.index + \"=\" + show(o.shown, 0) : \"-\");\n    }}\n    log(\"rows\", rows.count, view.count, all);\n}}\n"
    )
}

/// Items in positioners and layouts, one in the other.
fn layout(w: &mut Writer<'_>) -> String {
    let tree = boxes(w, 2, "Item", false);
    let tree = tree.replacen("{\n", "{\n    id: tree\n    objectName: \"tree\"\n", 1);
    format!(
        "component Box: Rectangle {{\n    implicitWidth: 20\n    implicitHeight: 10\n}}\n{tree}function dump(o, pad) {{
    // A step may have destroyed it.
    if (!o)
        return log(pad, \"none\");
    // Nor does a hidden layout keep its items in place.
    if (!o.visible)
        return log(pad, o.objectName || \"box\", \"hidden\");
    log(pad, o.objectName || \"box\", ...[o.x, o.y, o.width, o.height].map(n => Math.round(n * 100) / 100 + 0), o.visible);
    for (const c of o.children) {{
        if (!(c instanceof Repeater))
            dump(c, pad + \" \");
    }}
}}
function pick(o, n) {{
    const all = [];
    const walk = o => {{ for (const c of o.children) {{ if (!(c instanceof Repeater)) {{ all.push(c); walk(c); }} }} }};
    walk(o);
    return all[n % all.length] ?? tree;
}}
function arranges(o) {{
    return [RowLayout, ColumnLayout, GridLayout, StackLayout].some(type => o instanceof type);
}}
function managed(o) {{ return arranges(o.parent); }}
"
    )
}

/// Below a `stacked` one no item has a width of its own alone: Qt forgets those of a page it hasn't shown yet.
fn boxes(w: &mut Writer<'_>, depth: usize, parent: &str, stacked: bool) -> String {
    let kinds = ["Row", "Column", "RowLayout", "ColumnLayout", "GridLayout", "Grid", "Flow", "Item", "StackLayout"];
    let kind = if depth == 0 || depth < 2 && w.c.chance(2) { "Box" } else { w.c.pick(&kinds) };
    let kind = if stacked && kind == "Item" { "Row" } else { kind };
    let mut out = format!("{kind} {{\n");
    let number = |w: &mut Writer<'_>| w.c.pick(&["10", "0", "25", "40.5", "7", "100"]);
    if kind != "Box" {
        for (name, one_in) in [("width", 2), ("height", 3)] {
            if !stacked && w.c.chance(one_in) {
                let size = w.c.pick(&["120", "60", "200", "parent.width / 2", "33.5"]);
                // What an item in a layout does with a binding of its own to its size isn't defined.
                // One that is as wide as its children grows with them for ever.
                let size = if parent != "Item" && size.starts_with("parent") { "150" } else { size };
                _ = writeln!(out, "    {name}: {size}");
            }
        }
        match kind {
            "Row" | "Column" | "Grid" | "Flow" => {
                for (name, values) in [
                    ("spacing", &["0", "5", "2.5", "-4"][..]),
                    ("padding", &["0", "4"]),
                    ("leftPadding", &["0", "9"]),
                    ("layoutDirection", &["Qt.LeftToRight", "Qt.RightToLeft"]),
                    ("columns", &["2", "3"]),
                    (
                        "flow",
                        if kind == "Grid" {
                            &["Grid.LeftToRight", "Grid.TopToBottom"]
                        } else {
                            &["Flow.LeftToRight", "Flow.TopToBottom"]
                        },
                    ),
                ] {
                    let fits = match name {
                        "columns" => kind == "Grid",
                        "flow" => matches!(kind, "Grid" | "Flow"),
                        "layoutDirection" => kind != "Column",
                        _ => true,
                    };
                    if fits && w.c.chance(3) {
                        _ = writeln!(out, "    {name}: {}", w.c.pick(values));
                    }
                }
            }
            "RowLayout" | "ColumnLayout" | "GridLayout" => {
                let grid = kind == "GridLayout";
                for (name, values, fits) in [
                    ("spacing", &["0", "5", "12"][..], !grid),
                    ("columns", &["2", "3"], grid),
                    ("rowSpacing", &["0", "3"], grid),
                    ("columnSpacing", &["0", "8"], grid),
                    ("uniformCellWidths", &["true"], grid),
                    ("layoutDirection", &["Qt.RightToLeft"], true),
                ] {
                    if fits && w.c.chance(4) {
                        _ = writeln!(out, "    {name}: {}", w.c.pick(values));
                    }
                }
            }
            "StackLayout" => _ = writeln!(out, "    currentIndex: {}", w.c.pick(&["0", "1", "-1"])),
            _ => {}
        }
    } else {
        for name in ["implicitWidth", "implicitHeight", "width", "height"] {
            if w.c.chance(3) {
                let n = number(w);
                let n = if stacked && n == "0" { "30" } else { n };
                _ = writeln!(out, "    {name}: {n}");
            }
        }
    }
    if parent.ends_with("Layout") {
        for (name, values) in [
            ("fillWidth", &["true", "false"][..]),
            ("fillHeight", &["true", "false"]),
            ("preferredWidth", &["50", "0", "12.5", "-1"]),
            ("minimumWidth", &["30", "5"]),
            ("maximumWidth", &["40", "80"]),
            ("preferredHeight", &["50", "15"]),
            ("maximumHeight", &["20", "60"]),
            ("alignment", &["Qt.AlignRight", "Qt.AlignCenter", "Qt.AlignBottom | Qt.AlignLeft"]),
            ("margins", &["4", "1.5"]),
            ("leftMargin", &["6"]),
            ("columnSpan", &["2"]),
            ("rowSpan", &["2"]),
            ("horizontalStretchFactor", &["2", "0"]),
        ] {
            if (parent == "GridLayout" || !name.ends_with("Span")) && w.c.chance(5) {
                _ = writeln!(out, "    Layout.{name}: {}", w.c.pick(values));
            }
        }
    } else if matches!(parent, "Item") && depth < 2 {
        for (name, values) in [
            ("left", &["parent.left", "parent.horizontalCenter"][..]),
            ("right", &["parent.right"]),
            ("top", &["parent.top", "parent.verticalCenter"]),
            ("bottom", &["parent.bottom"]),
            ("margins", &["3", "10"]),
            ("leftMargin", &["5"]),
        ] {
            if w.c.chance(4) {
                _ = writeln!(out, "    anchors.{name}: {}", w.c.pick(values));
            }
        }
    }
    if w.c.chance(12) {
        out += "    visible: false\n";
    }
    if depth > 0 && kind != "Box" {
        for _ in 0..4 {
            if w.c.next(5) == 0 {
                break;
            }
            // An item of a repeater asks for `parent` once more when that is gone. And in a grid of uniform cells Qt has
            // a place of its own for what goes over several.
            let repeated = w.c.chance(6);
            let within = match kind {
                "Item" if repeated => "",
                "GridLayout" if out.contains("uniformCellWidths") => "uniform GridLayout",
                _ => kind,
            };
            let child = boxes(w, depth - 1, within, stacked || kind == "StackLayout");
            if repeated {
                _ = write!(out, "    Repeater {{\n        model: {}\n{}    }}\n", w.c.next(3) + 1, indent(&child, 8));
            } else {
                out += &indent(&child, 4);
            }
        }
    }
    out + "}\n"
}

fn layout_change(w: &mut Writer<'_>) -> String {
    let n = w.c.next(9);
    let what = w.c.pick(&[
        "width = 30",
        "height = 25",
        "visible = false",
        "visible = true",
        "implicitWidth = 44",
        "implicitHeight = 3",
        "width = undefined",
        "Layout.fillWidth = true",
        "Layout.preferredWidth = 21",
        "Layout.minimumWidth = 60",
        "destroy()",
        "parent = tree",
        "z = 1",
        "x = 5",
    ]);
    if w.c.chance(5) {
        let what = w.c.pick(&[
            "width = 90",
            "height = 70",
            "spacing = 6",
            "layoutDirection = Qt.RightToLeft",
            "columns = 1",
            "padding = 5",
        ]);
        return format!("if (\"{}\" in tree)\n    tree.{what};\n", what.split(' ').next().unwrap_or_default());
    }
    // A layout's own say about the sizes of its items: a program that writes over them gets this or that.
    if matches!(what, "width = 30" | "height = 25") {
        return format!("if (!managed(pick(tree, {n})))\n    pick(tree, {n}).{what};\n");
    }
    // It counts its own anew, sooner or later.
    if what.starts_with("implicit") {
        return format!("if (!arranges(pick(tree, {n})))\n    pick(tree, {n}).{what};\n");
    }
    format!("pick(tree, {n}).{what};\n")
}

/// A view of rows that come and go, with handlers that change the model and the view while they do.
pub fn rows(c: &mut Choices) -> String {
    rows_of(c, true)
}

/// The same with handlers that only tell of it. What becomes of a view that is changed while it makes or drops a row
/// lies in how Qt goes about it.
pub fn quiet_rows(c: &mut Choices) -> String {
    rows_of(c, false)
}

fn rows_of(c: &mut Choices, can_act: bool) -> String {
    let view = ["ListView", "GridView", "Repeater", "Instantiator"][c.next(4)];
    let moves = view.ends_with("View");
    let mut out = String::from("import QtQuick\nimport QtQml\nimport QtQml.Models\n\nWindow {\n    id: root\n\n");
    out += "    width: 200\n    height: 200\n    visible: true\n";
    let mut body = String::from(
        "function log(...all) { console.log(all.map(x => typeof x === \"string\" ? x : JSON.stringify(x)).join(\" \")) }\n",
    );
    if moves && !can_act {
        body += "property var heard: []\nfunction hear(...all) { heard.push(all.join(\" \")) }\n";
        body += "function within(y) { return Math.max(view.originY, Math.min(y, view.originY + view.contentHeight - view.height)) }\n";
    }
    let count = c.pick(&[4, 0, 1, 2, 7, 12, 30]);
    let later = c.chance(3);
    let sizes = c.pick(&["20", "20 + n % 3 * 5", "n % 4 ? 20 : 0", if can_act { "12.5" } else { "15" }]);
    let sizes = if view == "ListView" { sizes } else { "20" };
    let is_even = !sizes.contains('n');
    body += "// Handlers change this much and no more.\nproperty int left: 12\n";
    body += "function row(n) { return { n: n, s: \"r\" + n } }\n";
    body += "function change(what) {\n    if (left-- > 0)\n        what();\n}\n";
    body += "ListModel {\n    id: rows\n}\n";
    if later {
        body += "ListModel {\n    id: others\n    ListElement { n: 50; s: \"o\" }\n    ListElement { n: 51; s: \"p\" }\n}\n";
    }

    // The delegate.
    let mut delegate = String::from(
        "id: it\nrequired property int index\nrequired property int n\nrequired property string s\nproperty int at: index\n",
    );
    if view != "Instantiator" {
        _ = write!(delegate, "width: 40\nheight: {sizes}\n");
    }
    // Most programs only tell what happens.
    let acts = can_act && c.chance(2);
    let act = |c: &mut Choices| {
        let what = if acts && c.chance(4) { change(c, view, later, true) } else { String::new() };
        if what.is_empty() {
            what
        } else {
            format!("; root.change(() => {{ {} }})", what.trim_end().replace('\n', " "))
        }
    };
    // When rows are made, and in which order they hear of something, is not what an app goes by.
    let log = if can_act { "log" } else { "hear" };
    for (signal, tells) in [
        ("Component.onCompleted", "\"made\", index, n"),
        ("Component.onDestruction", "\"unmade\", index, n"),
        ("onAtChanged", "\"at\", at, n"),
        ("onNChanged", "\"n\", index, n"),
    ] {
        if moves && !can_act {
            continue;
        }
        let does = act(c);
        _ = writeln!(delegate, "{signal}: {{ root.log({tells}){does} }}");
    }
    if moves {
        for (signal, tells) in [
            ("onAdd", "\"add\", index"),
            ("onRemove", "\"remove\", n"),
            ("onIsCurrentItemChanged", "\"current\", index, VIEW.isCurrentItem"),
            ("onPooled", "\"pooled\", n"),
            ("onReused", "\"reused\", index, n"),
        ] {
            if !can_act && matches!(signal, "onPooled" | "onReused") {
                continue;
            }
            let does = act(c);
            _ = writeln!(delegate, "{view}.{signal}: {{ root.{log}({}){does} }}", tells.replace("VIEW", view));
        }
    }
    let base = if view == "Instantiator" { "QtObject" } else { "Item" };

    // The view.
    let mut of_view = String::from("id: view\n");
    if moves {
        // Without a height rows are placed by guesses of their size.
        let height = c.pick(&[60, if can_act { 0 } else { 30 }, 45, 100]);
        _ = write!(of_view, "width: 100\nheight: {height}\ncacheBuffer: 0\nhighlightMoveDuration: 0\n");
        of_view += if view == "ListView" { "highlightResizeDuration: 0\n" } else { "cellWidth: 40\ncellHeight: 20\n" };
        for (property, values) in [
            ("currentIndex", &["", "2", "-1", "9"][..]),
            ("reuseItems", &["", "true"]),
            ("header", &["", "Item { width: 10; height: 15 }"]),
            ("footer", &["", "Item { width: 10; height: 15 }"]),
            ("topMargin", &["", "", "5"]),
            ("spacing", &["", "3"]),
            ("snapMode", &["", "", "VIEW.SnapToItem"]),
            ("highlightRangeMode", &["", "", "VIEW.ApplyRange", "VIEW.StrictlyEnforceRange"]),
            ("highlightFollowsCurrentItem", &["", "", "false"]),
            ("verticalLayoutDirection", &["", "", "VIEW.BottomToTop"]),
        ] {
            let value = if c.chance(3) { c.pick(values) } else { "" };
            let isnt_for_grids = matches!(property, "spacing" | "snapMode");
            // These have places of their own while rows come and go, see the notes.
            let is_noted = matches!(property, "highlightRangeMode" | "verticalLayoutDirection");
            if value.is_empty() || view == "GridView" && isnt_for_grids || !can_act && is_noted {
                continue;
            }
            _ = writeln!(of_view, "{property}: {}", value.replace("VIEW", view));
            if property == "highlightRangeMode" {
                of_view += "preferredHighlightBegin: 10\npreferredHighlightEnd: 30\n";
            }
        }
        for (signal, tells) in [
            ("onCountChanged", "\"count\", count"),
            ("onContentYChanged", "\"y\", contentY"),
            ("onCurrentIndexChanged", "\"index\", currentIndex"),
            ("onCurrentItemChanged", "\"item\", currentItem?.n"),
        ] {
            // Qt goes to other places on the way, and has others for a view without rows.
            let is_offset = signal == "onContentYChanged";
            if is_offset && !can_act {
                continue;
            }
            let does = act(c);
            let when = if is_offset { "if (count) " } else { "" };
            _ = writeln!(of_view, "{signal}: {{ {when}root.log({tells}){does} }}");
        }
    } else {
        let (added, removed) =
            if view == "Repeater" { ("onItemAdded", "onItemRemoved") } else { ("onObjectAdded", "onObjectRemoved") };
        let (a, b, d) = (act(c), act(c), act(c));
        _ = write!(
            of_view,
            "onCountChanged: {{ root.log(\"count\", count){a} }}\n{added}: (i, o) => {{ root.log(\"added\", i, o.n){b} }}\n{removed}: (i, o) => {{ root.log(\"removed\", i, o?.n){d} }}\n"
        );
    }
    _ = write!(of_view, "model: rows\ndelegate: {base} {{\n{}}}\n", indent(&delegate, 4));
    _ = write!(body, "{} {{\n{}}}\n", view, indent(&of_view, 4));

    // What there is after a step.
    body += &match view {
        "Repeater" | "Instantiator" => {
            let at = if view == "Repeater" { "itemAt" } else { "objectAt" };
            format!(
                "function dump() {{\n    const all = [];\n    for (let i = 0; i < view.count; i++)\n        all.push(view.{at}(i)?.index + \":\" + view.{at}(i)?.n);\n    log(\"rows\", rows.count, view.count, all.join(\" \"));\n}}\n"
            )
        }
        // Rows made for later or right at the edge, and where the view counts from, nobody sees. Where rows have several
        // sizes, the content's height is a guess, and the highlight comes a frame later.
        _ if !can_act => {
            let guess = if is_even { "view.contentHeight, o ? view.highlightItem?.y - o.y : \"away\"" } else { "\"\"" };
            [
                "function inSight(o) { return o && o.y < view.contentY + view.height && o.y + o.height > view.contentY }\n",
                "function dump() {\n    settle();\n    const all = [];\n    for (let i = 0; i < view.count; i++) {\n        const o = view.itemAtIndex(i);\n        if (inSight(o))\n            all.push(o.index + \":\" + o.n + \"@\" + (o.y - view.contentY));\n    }\n    log(\"rows\", rows.count, view.count, all.join(\" \"));\n",
                "    log(\"heard\", heard.sort().join(\", \"));\n    heard = [];\n    if (!view.count)\n        return;\n    const o = view.itemAtIndex(view.currentIndex);\n",
                &format!("    log(\"view\", view.atYBeginning, view.atYEnd, view.currentIndex, view.currentItem?.n, {guess});\n}}\n"),
            ]
            .concat()
        }
        _ => "function dump() {\n    settle();\n    const all = [];\n    for (let i = 0; i < view.count; i++) {\n        const o = view.itemAtIndex(i);\n        if (o)\n            all.push(o.index + \":\" + o.n + \"@\" + o.y);\n    }\n    log(\"rows\", rows.count, view.count, all.join(\" \"));\n    if (view.count)\n        log(\"view\", view.contentY, view.contentHeight, view.originY, view.currentIndex, view.currentItem?.n, view.itemAtIndex(view.currentIndex) ? view.highlightItem?.y : \"away\");\n}\n".into(),
    };

    body += "// Handlers of one layout can ask for the next. Otherwise it depends on the frames when that happens.\n";
    body += "function settle() {\n    for (let i = 0; i < 15; i++)\n        view.forceLayout?.();\n}\n";

    let mut steps = String::new();
    for i in 0..8 {
        let mut text = String::new();
        for _ in 0..=c.next(3) {
            let one = change(c, view, later, false);
            text += &if can_act { one } else { usual(one, view, of_view.contains("reuseItems"), is_even) };
        }
        _ = write!(steps, "() => {{\n{}}},\n", indent(&text, 4));
        if i > 0 && c.next(6) == 0 {
            break;
        }
    }
    let fill = if c.chance(2) { "rows.append(row(i))" } else { "all.push(row(i))" };
    let after = if fill.starts_with("all") { "\n    if (all.length)\n        rows.append(all);" } else { "" };
    let start = if c.chance(3) { "" } else { "fill();\n    " };
    let steps = if start.is_empty() { format!("() => fill(),\n{steps}") } else { steps };
    _ = write!(
        body,
        "function fill() {{
    const all = [];
    for (let i = 0; i < {count}; i++)
        {fill};{after}
}}
property var steps: [
{}]
property int step: -1
function next() {{
    if (step >= 0)
        log(\"after\", step);
    step += 1;
    dump();
    if (step === steps.length)
        return Qt.quit();
    try {{
        steps[step]();
    }} catch (e) {{
        log(\"step\", e);
    }}
    settle();
}}
Timer {{
    interval: 1
    repeat: true
    running: true
    onTriggered: next()
}}
Component.onCompleted: {{
    {start}log(\"complete\");
}}
",
        indent(&steps, 4)
    );
    out + &indent(body.trim_start(), 4) + "}\n"
}

/// A change without what no app does: tests/conformance/NOTES.md tells where Qt differs then.
fn usual(change: String, view: &str, reuses: bool, is_even: bool) -> String {
    if change.starts_with("view.model") {
        // Qt shows rows it reuses for another model with what they had before.
        return if reuses { "view.forceLayout();\n".into() } else { format!("view.forceLayout();\n{change}") };
    }
    let mut change = change
        .replace("view.returnToBounds(); ", "")
        .replace("view.returnToBounds();", "view.forceLayout();")
        .replace("view.contentY += 15;", "view.contentY = (view.contentY - view.originY + 15);")
        .replace("view.contentY = (", "view.forceLayout();\nview.contentY = within(view.originY + ");
    if !is_even && change.contains("urrentIndex") {
        // It goes there by a guess first, and is right with the next frame.
        _ = writeln!(change, "view.positionViewAtIndex(Math.max(0, view.currentIndex), {view}.Contain);");
    }
    change
}

/// Something done to the model or the view, in lines of their own.
fn change(c: &mut Choices, view: &str, later: bool, in_handler: bool) -> String {
    let n = c.pick(&[0, 1, 2, 3, 5, 9]);
    let k = c.pick(&[1, 2, 3, 6]);
    let new = 60 + c.next(9);
    let of_view = view.ends_with("View") && c.chance(2);
    let text = if of_view {
        c.pick(&[
            "view.contentY = (N * 20); view.forceLayout();",
            // Beyond its bounds a view would go back there with the frames.
            "view.returnToBounds(); view.currentIndex = N;",
            "view.positionViewAtIndex(N, VIEW.Beginning); view.forceLayout();",
            "view.forceLayout();",
            "view.contentY += 15;",
            "view.height = 30 + N * 10;",
            "view.returnToBounds(); view.incrementCurrentIndex();",
            "view.positionViewAtIndex(N, VIEW.Contain);",
            "view.positionViewAtEnd();",
            "view.returnToBounds();",
            "view.returnToBounds(); view.currentIndex = -1;",
        ])
    } else {
        c.pick(&[
            "rows.append(row(NEW));",
            "if (rows.count > N)\n    rows.remove(N);",
            "rows.insert(Math.min(N, rows.count), row(NEW));",
            "if (rows.count > N)\n    rows.setProperty(N, \"n\", NEW);",
            "if (rows.count > N)\n    rows.remove(N, Math.min(K, rows.count - N));",
            "if (rows.count > N + K)\n    rows.move(N, 0, K);",
            "if (rows.count > N + 1)\n    rows.move(0, N, 1);",
            "rows.append([row(NEW), row(NEW + 1), row(NEW + 2)]);",
            "rows.clear();",
            "view.model = null;",
            "view.model = rows;",
            "view.model = OTHER;",
        ])
    };
    // Qt lays out for these at once, which it can't while it does so already.
    let text = if in_handler && (text.contains("forceLayout") || text.contains("positionView")) {
        "view.contentY += 15;"
    } else {
        text
    };
    let other = if later { "others" } else { "rows" };
    let mut text = text.replace("NEW", &new.to_string()).replace("VIEW", view).replace("OTHER", other);
    text = text.replace('N', &n.to_string()).replace('K', &k.to_string());
    if view == "GridView" {
        text = text.replace("incrementCurrentIndex", "moveCurrentIndexRight");
    }
    text + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_follows_from_its_choices() {
        for seed in 0..200 {
            let mut c = Choices::random(seed);
            let text = program(&mut c);
            assert_eq!(text, program(&mut Choices::given(c.taken.clone())), "seed {seed}");
            for less in smaller(&c.taken).into_iter().step_by(97) {
                program(&mut Choices::given(less));
            }
        }
        let simplest = program(&mut Choices::given(Vec::new()));
        assert!(simplest.lines().count() < 130, "{simplest}");
    }
}
