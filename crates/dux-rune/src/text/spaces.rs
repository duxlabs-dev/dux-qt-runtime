//! Whether a font shapes the words of a text each for itself: no rule of it looks across a space, or only for a few
//! glyphs beside one. What can't be read counts as a rule that does.

use std::collections::HashSet;

use rune_font::audit::{
    ChainedSequenceContext, ClassDef, Coverage, FeatureList, FeatureVariations, Gdef, Gpos, Gsub, LookupFlag, PairPos,
    PositionSubtables, ScriptList, SequenceContext, SubstitutionSubtables, ValueFormat, ValueRecord,
};
use rune_font::{FontRef, GlyphId, Tag};
use rune_text::engine::Feature;

/// The features Rune turns on by itself for writing from left to right. Fractions only are for the fraction slash.
const ON: [&[u8; 4]; 17] = [
    b"abvm", b"blwm", b"calt", b"ccmp", b"clig", b"curs", b"dist", b"kern", b"liga", b"locl", b"ltra", b"ltrm",
    b"mark", b"mkmk", b"rclt", b"rlig", b"rvrn",
];

/// The glyphs that a space beside them may move, in order.
#[derive(Debug, Default)]
pub struct Edges {
    before: Vec<u16>,
    after: Vec<u16>,
}

impl Edges {
    /// A word that starts and ends with these glyphs.
    pub fn are_free(&self, first: u32, last: u32) -> bool {
        let has = |list: &[u16], g: u32| u16::try_from(g).map_or(true, |g| list.binary_search(&g).is_ok());
        !has(&self.after, first) && !has(&self.before, last)
    }
}

/// `None` when the words of a text in `script`, of characters of `chars`, have to be shaped together.
pub fn edges(
    font: &FontRef<'_>,
    script: [u8; 4],
    features: &[Feature],
    chars: impl Iterator<Item = char>,
) -> Option<Edges> {
    // Apple's tables are state machines.
    if [b"morx", b"mort", b"kerx", b"trak"].into_iter().any(|t| font.table_record(Tag::new(*t)).is_some()) {
        return None;
    }
    let cmap = font.cmap().ok()?;
    let space = cmap.map(' ').filter(|g| g.0 != 0)?;
    // Other fonts stand in for one without the script.
    let letter = match &script {
        b"grek" => 'α',
        b"cyrl" => 'а',
        _ => 'a',
    };
    cmap.map(letter).filter(|g| g.0 != 0)?;
    let is_on = |tag: Tag| match features.iter().rev().find(|f| Tag::new(f.tag) == tag) {
        Some(f) => f.value != 0,
        None => ON.iter().any(|t| Tag::new(**t) == tag),
    };
    let class = Gdef::from_font(font).ok()?.and_then(|g| g.glyph_class_def()).map_or(0, |c| c.get(space));
    // A lookup that skips spaces sees the words side by side.
    let skips = |f: LookupFlag| match class {
        1 => f.contains(LookupFlag::IGNORE_BASE_GLYPHS),
        2 => f.contains(LookupFlag::IGNORE_LIGATURES),
        3 => true,
        _ => false,
    };
    let mut out = Edges::default();
    if let Some(t) = Gsub::from_font(font).ok()? {
        let (all, features) = (t.lookup_list().ok()?, t.feature_list().ok()?);
        let mut found = Found::of(&t.script_list().ok()?, &features, t.feature_variations().ok()?, script, is_on)?;
        let mut wary = Vec::new();
        while let Some(i) = found.next() {
            let l = all.get(i.into()).ok()?;
            let mut more = More { lookups: &mut found.lookups, wary: &mut wary };
            if skips(l.lookup_flag()) || substitutes(l.subtables().ok()?, space, &mut more)? {
                return None;
            }
        }
        if !wary.is_empty() {
            // Often rules of another script.
            let mut met: HashSet<u16> = chars.filter_map(|c| Some(cmap.map(c)?.0)).collect();
            let mut known = 0;
            while known != met.len() {
                known = met.len();
                for &i in &found.lookups {
                    becomes(all.get(i.into()).ok()?.subtables().ok()?, &mut met)?;
                }
            }
            if wary.iter().any(|g| met.contains(g)) {
                return None;
            }
        }
    }
    let mut kerns = false;
    if let Some(t) = Gpos::from_font(font).ok()? {
        let (all, features) = (t.lookup_list().ok()?, t.feature_list().ok()?);
        let mut wary = Vec::new();
        kerns = features.iter().any(|f| f.tag == Tag::new(*b"kern"));
        let mut found = Found::of(&t.script_list().ok()?, &features, t.feature_variations().ok()?, script, is_on)?;
        while let Some(i) = found.next() {
            let l = all.get(i.into()).ok()?;
            let mut more = More { lookups: &mut found.lookups, wary: &mut wary };
            if skips(l.lookup_flag()) || positions(l.subtables().ok()?, space, &mut more, &mut out)? {
                return None;
            }
        }
        if !wary.is_empty() {
            return None;
        }
    }
    // Rune takes it where the other table has no kerning.
    if !kerns && font.table_record(Tag::new(*b"kern")).is_some() && is_on(Tag::new(*b"kern")) {
        return None;
    }
    for list in [&mut out.before, &mut out.after] {
        list.sort_unstable();
        list.dedup();
    }
    Some(out)
}

/// The lookups to go through, each once.
struct Found {
    lookups: Vec<u16>,
    at: usize,
}

impl Found {
    /// Those of the features that are on, in the language system that text without a language gets.
    fn of(
        scripts: &ScriptList<'_>,
        features: &FeatureList<'_>,
        variations: Option<FeatureVariations<'_>>,
        script: [u8; 4],
        is_on: impl Fn(Tag) -> bool,
    ) -> Option<Self> {
        let (mut on, mut lookups) = (Vec::new(), Vec::new());
        if let Some(at) = scripts.select(&[Tag::new(script)]) {
            let script = scripts.get(at.index.into())?.script().ok()?;
            let named = script.lang_sys_index_for_tag(Tag::new(*b"dflt"));
            let named = named.map(|i| script.lang_sys_record(i.into())?.lang_sys().ok());
            let named = if let Some(n) = named { Some(n?) } else { None };
            for l in named.into_iter().chain(script.default_lang_sys().ok()?) {
                if l.required_feature_index().is_some() {
                    // On whatever its name.
                    return None;
                }
                for i in l.feature_indices().iter() {
                    let f = features.get(i.into())?;
                    if is_on(f.tag) {
                        on.push(i);
                        lookups.extend(f.feature().ok()?.lookup_list_indices().iter());
                    }
                }
            }
        }
        // What a variable font has in place of a feature in some of its instances.
        for r in variations.iter().flat_map(|v| v.iter()) {
            for s in r.feature_table_substitution().ok()?.iter().flat_map(|s| s.iter()) {
                if on.contains(&s.feature_index()) {
                    lookups.extend(s.alternate_feature().ok()?.lookup_list_indices().iter());
                }
            }
        }
        Some(Self { lookups, at: 0 })
    }

    fn next(&mut self) -> Option<u16> {
        while let Some(&l) = self.lookups.get(self.at) {
            self.at += 1;
            if !self.lookups[..self.at - 1].contains(&l) {
                return Some(l);
            }
        }
        None
    }
}

/// What rules with a context lead to.
struct More<'a> {
    lookups: &'a mut Vec<u16>,
    /// The glyphs that a rule which goes by a space starts at.
    wary: &'a mut Vec<u16>,
}

/// Whether one of them changes a space or goes by one, whatever the glyph.
fn substitutes(s: SubstitutionSubtables<'_>, space: GlyphId, more: &mut More<'_>) -> Option<bool> {
    use SubstitutionSubtables as S;
    Some(match s {
        S::EmptyExtension => false,
        S::Single(all) => any(all.iter(), |s| Some(s.coverage().contains(space)))?,
        S::Multiple(all) => any(all.iter(), |s| Some(s.coverage().contains(space)))?,
        S::Alternate(all) => any(all.iter(), |s| Some(s.coverage().contains(space)))?,
        S::Ligature(all) => any(all.iter(), |s| {
            Some(
                s.coverage().contains(space)
                    || any(s.ligature_sets().iter(), |set| {
                        any(set.ligatures().iter(), |l| Some(l.component_glyph_ids().iter().any(|g| g == space)))
                    })?,
            )
        })?,
        S::Contextual(all) => any(all.iter(), |s| context(&s, space, more))?,
        S::ChainContextual(all) => any(all.iter(), |s| chain(&s, space, more))?,
        S::Reverse(all) => any(all.iter(), |s| {
            let around = s.backtrack_coverages().iter().chain(s.lookahead_coverages().iter());
            Some(s.coverage().contains(space) || any(around, |c| Some(c.contains(space)))?)
        })?,
    })
}

/// Adds what the glyphs may turn into.
fn becomes(s: SubstitutionSubtables<'_>, met: &mut HashSet<u16>) -> Option<()> {
    use SubstitutionSubtables as S;
    let from = |c: Coverage<'_>, met: &HashSet<u16>| -> Vec<(usize, u16)> {
        glyphs(c).enumerate().filter(|(_, g)| met.contains(g)).collect()
    };
    match s {
        S::EmptyExtension | S::Contextual(_) | S::ChainContextual(_) => {}
        S::Single(all) => {
            for s in all.iter() {
                let s = s.ok()?;
                for (_, g) in from(s.coverage(), met) {
                    met.extend(s.apply(GlyphId(g)).ok()?.map(|g| g.0));
                }
            }
        }
        S::Multiple(all) => {
            for s in all.iter() {
                let s = s.ok()?;
                for (i, _) in from(s.coverage(), met) {
                    met.extend(s.sequence(i).ok()?.iter().map(|g| g.0));
                }
            }
        }
        S::Alternate(all) => {
            for s in all.iter() {
                let s = s.ok()?;
                for (i, _) in from(s.coverage(), met) {
                    met.extend(s.alternate_set(i).ok()?.iter().map(|g| g.0));
                }
            }
        }
        S::Ligature(all) => {
            for s in all.iter() {
                let s = s.ok()?;
                for (i, _) in from(s.coverage(), met) {
                    for l in s.ligature_sets().get(i).ok()?.ligatures().iter() {
                        met.insert(l.ok()?.ligature_glyph().0);
                    }
                }
            }
        }
        S::Reverse(all) => {
            for s in all.iter() {
                let s = s.ok()?;
                for (i, _) in from(s.coverage(), met) {
                    met.insert(s.substitute_glyph_ids().get(i)?.0);
                }
            }
        }
    }
    Some(())
}

/// Like [`substitutes`]. What only moves some glyphs beside a space goes to `out`.
fn positions(s: PositionSubtables<'_>, space: GlyphId, more: &mut More<'_>, out: &mut Edges) -> Option<bool> {
    use PositionSubtables as P;
    Some(match s {
        // Marks are never the first of a word that is asked about.
        P::EmptyExtension | P::Single(_) | P::MarkToBase(_) | P::MarkToLig(_) | P::MarkToMark(_) => false,
        P::Pair(all) => any(all.iter(), |p| pairs(&p, space, out))?,
        P::Cursive(all) => any(all.iter(), |s| Some(s.coverage().contains(space)))?,
        P::Contextual(all) => any(all.iter(), |s| context(&s, space, more))?,
        P::ChainContextual(all) => any(all.iter(), |s| chain(&s, space, more))?,
    })
}

fn pairs(p: &PairPos<'_>, space: GlyphId, out: &mut Edges) -> Option<bool> {
    let moves = |v: [ValueRecord; 2]| v.iter().any(|v| !v.is_zero_static() || v.has_device_tables());
    let of_space = p.coverage().get(space);
    match p {
        PairPos::Format1(p) => {
            // With a value for the second glyph, that one is no pair's first any more.
            let takes = p.value_format2() != ValueFormat(0);
            for (i, first) in glyphs(p.coverage()).enumerate() {
                let set = p.pair_set(i).ok()?;
                let (mut from, mut to) = (0, set.len());
                while from < to {
                    let mid = from.midpoint(to);
                    let r = set.get(mid)?;
                    match r.second_glyph.0.cmp(&space.0) {
                        std::cmp::Ordering::Less => from = mid + 1,
                        std::cmp::Ordering::Greater => to = mid,
                        std::cmp::Ordering::Equal => {
                            if moves([r.value1, r.value2]) {
                                out.before.push(first);
                            }
                            break;
                        }
                    }
                }
            }
            if let Some(i) = of_space {
                let set = p.pair_set(i.into()).ok()?;
                out.after.extend(set.iter().filter(|r| takes || moves([r.value1, r.value2])).map(|r| r.second_glyph.0));
            }
        }
        PairPos::Format2(p) => {
            if of_space.is_some() {
                let class = p.class_def1().get(space);
                for second in 0..p.class2_count() {
                    if p.value_format2() != ValueFormat(0) || moves(p.values(class, second).ok()?) {
                        if second == 0 {
                            // All that aren't named.
                            return Some(true);
                        }
                        out.after.extend(members(&p.class_def2(), second));
                    }
                }
            }
            let class = p.class_def2().get(space);
            let mut moving = Vec::with_capacity(p.class1_count().into());
            for first in 0..p.class1_count() {
                moving.push(moves(p.values(first, class).ok()?));
            }
            if moving.contains(&true) {
                let of = p.class_def1();
                out.before.extend(
                    glyphs(p.coverage()).filter(|&g| moving.get(usize::from(of.get(GlyphId(g)))) == Some(&true)),
                );
            }
        }
    }
    Some(false)
}

fn context(s: &SequenceContext<'_>, space: GlyphId, more: &mut More<'_>) -> Option<bool> {
    use SequenceContext as C;
    let (coverage, mut goes_by) = (
        match s {
            C::Format1(s) => s.coverage(),
            C::Format2(s) => s.coverage(),
            C::Format3(s) => s.coverages().get(0).ok()?,
        },
        false,
    );
    match s {
        C::Format1(s) => {
            for set in s.seq_rule_sets().iter().filter_map(Result::transpose) {
                for r in set.ok()?.seq_rules().iter() {
                    let r = r.ok()?;
                    more.lookups.extend(r.seq_lookup_records().iter().map(|l| l.lookup_list_index()));
                    goes_by |= r.input_sequence().iter().any(|g| g == space);
                }
            }
        }
        C::Format2(s) => {
            let class = s.class_def().get(space);
            for set in s.class_seq_rule_sets().iter().filter_map(Result::transpose) {
                for r in set.ok()?.class_seq_rules().iter() {
                    let r = r.ok()?;
                    more.lookups.extend(r.seq_lookup_records().iter().map(|l| l.lookup_list_index()));
                    goes_by |= r.input_sequence().iter().any(|c| c == class);
                }
            }
        }
        C::Format3(s) => {
            more.lookups.extend(s.seq_lookup_records().iter().map(|l| l.lookup_list_index()));
            goes_by = any(s.coverages().iter(), |c| Some(c.contains(space)))?;
        }
    }
    if goes_by {
        more.wary.extend(glyphs(coverage));
    }
    Some(coverage.contains(space))
}

fn chain(s: &ChainedSequenceContext<'_>, space: GlyphId, more: &mut More<'_>) -> Option<bool> {
    use ChainedSequenceContext as C;
    let (coverage, mut goes_by) = (
        match s {
            C::Format1(s) => s.coverage(),
            C::Format2(s) => s.coverage(),
            C::Format3(s) => s.input_coverages().get(0).ok()?,
        },
        false,
    );
    match s {
        C::Format1(s) => {
            for set in s.chained_seq_rule_sets().iter().filter_map(Result::transpose) {
                for r in set.ok()?.chained_seq_rules().iter() {
                    let r = r.ok()?;
                    more.lookups.extend(r.seq_lookup_records().iter().map(|l| l.lookup_list_index()));
                    let all = [r.backtrack_sequence(), r.input_sequence(), r.lookahead_sequence()];
                    goes_by |= all.iter().any(|s| s.iter().any(|g| g == space));
                }
            }
        }
        C::Format2(s) => {
            let classes = [s.backtrack_class_def(), s.input_class_def(), s.lookahead_class_def()].map(|c| c.get(space));
            for set in s.chained_class_seq_rule_sets().iter().filter_map(Result::transpose) {
                for r in set.ok()?.chained_class_seq_rules().iter() {
                    let r = r.ok()?;
                    more.lookups.extend(r.seq_lookup_records().iter().map(|l| l.lookup_list_index()));
                    let all = [r.backtrack_sequence(), r.input_sequence(), r.lookahead_sequence()];
                    goes_by |= all.iter().zip(classes).any(|(s, class)| s.iter().any(|c| c == class));
                }
            }
        }
        C::Format3(s) => {
            more.lookups.extend(s.seq_lookup_records().iter().map(|l| l.lookup_list_index()));
            let all = s.backtrack_coverages().iter().chain(s.input_coverages().iter());
            goes_by = any(all.chain(s.lookahead_coverages().iter()), |c| Some(c.contains(space)))?;
        }
    }
    if goes_by {
        more.wary.extend(glyphs(coverage));
    }
    Some(coverage.contains(space))
}

/// `None` as soon as something can't be read.
fn any<T, E>(all: impl Iterator<Item = Result<T, E>>, mut is: impl FnMut(T) -> Option<bool>) -> Option<bool> {
    for t in all {
        if is(t.ok()?)? {
            return Some(true);
        }
    }
    Some(false)
}

/// In the order of their index.
fn glyphs(c: Coverage<'_>) -> impl Iterator<Item = u16> {
    let listed = (0..).map_while(move |i| c.format1_glyph(i));
    listed.chain((0..).map_while(move |i| c.format2_range(i)).flat_map(|(from, to)| from..=to))
}

fn members(c: &ClassDef<'_>, class: u16) -> Vec<u16> {
    let mut out = Vec::new();
    if let Some((from, to)) = c.format1_bounds() {
        out.extend((from..=to).filter(|&g| c.get(GlyphId(g)) == class));
    }
    let ranges = (0..c.format2_count().unwrap_or(0)).filter_map(|i| c.format2_range(i));
    out.extend(ranges.filter(|r| r.2 == class).flat_map(|r| r.0..=r.1));
    out
}
