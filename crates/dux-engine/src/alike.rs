//! What Qt takes for equal content of two JavaScript values, as when a view gets another array as its model.

use std::hash::{DefaultHasher, Hash, Hasher};

use psychoscript::{HostCtx, Val};

use crate::js::{Js, Shape};
use crate::value::{Value, number_to_string};
use crate::valuetype;

const DEEPEST: usize = 64;

/// Stands for no value that equals another, not even itself: a NaN, a function.
struct Unlike;

impl Js {
    /// The same for values with equal content, however they change later. None for one that equals no other.
    pub fn print(&self, v: &Value) -> Option<u64> {
        let mut h = DefaultHasher::new();
        self.with(|ctx| {
            let v = self.to_js(ctx, v);
            self.feed(ctx, v, &mut Vec::new(), &mut h)
        })
        .ok()?;
        Some(h.finish())
    }

    /// `within` are the objects around this one. One that has itself inside counts as empty there, as in Qt.
    fn feed<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        v: Val<'a>,
        within: &mut Vec<Val<'a>>,
        h: &mut DefaultHasher,
    ) -> Result<(), Unlike> {
        if !ctx.is_same_object(v, v) {
            return feed_native(&self.from_js(ctx, v), h);
        }
        if within.len() > DEEPEST {
            return Err(Unlike);
        }
        let again = within.iter().any(|w| ctx.is_same_object(*w, v));
        within.push(v);
        let done = self.feed_object(ctx, v, again, within, h);
        within.pop();
        done
    }

    fn feed_object<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        v: Val<'a>,
        again: bool,
        within: &mut Vec<Val<'a>>,
        h: &mut DefaultHasher,
    ) -> Result<(), Unlike> {
        if let Some(len) = ctx.array_len(v) {
            let len = if again { 0 } else { len };
            ("array", len).hash(h);
            for i in 0..len {
                let x = ctx.get_index(v, i as u32).unwrap_or_else(|_| Val::undefined());
                self.feed(ctx, x, within, h)?;
            }
            return Ok(());
        }
        let ordinary = ctx.is_ordinary(v);
        match if ordinary { Value::Undefined } else { self.from_js(ctx, v) } {
            Value::Js(_) | Value::Undefined => {
                match if ordinary { Shape::Object } else { self.shape_of(ctx, v) } {
                    Shape::Object => {}
                    Shape::Date => {
                        let date = ctx.date_ms(v).ok_or(Unlike)?;
                        return feed_native(&Value::Date(date), h);
                    }
                    _ => return Err(Unlike),
                }
                let mut fields = Vec::new();
                if !again {
                    let read = ctx.for_each_own(v, |name, value| {
                        fields.push((hash_of(name), value));
                        Ok(())
                    });
                    if read.is_err() {
                        fields.clear();
                        // A getter threw. This one goes on after it.
                        ctx.for_each_own_string(v, |name, value| {
                            fields.push((hash_of(name), value));
                            Ok(())
                        })
                        .map_err(|_| Unlike)?;
                    }
                }
                // In any order that doesn't depend on theirs.
                fields.sort_unstable_by_key(|(name, _)| *name);
                ("object", fields.len()).hash(h);
                for (name, x) in fields {
                    name.hash(h);
                    self.feed(ctx, x, within, h)?;
                }
                Ok(())
            }
            v => feed_native(&v, h),
        }
    }
}

fn hash_of(name: &str) -> u64 {
    let mut h = DefaultHasher::new();
    name.hash(&mut h);
    h.finish()
}

fn feed_native(v: &Value, h: &mut DefaultHasher) -> Result<(), Unlike> {
    match v {
        Value::Undefined | Value::Null => std::mem::discriminant(v).hash(h),
        // Qt compares a boolean with a number as one.
        Value::Bool(b) => feed_number(f64::from(u8::from(*b)), h)?,
        Value::Number(n) => feed_number(*n, h)?,
        Value::Date(ms) => {
            "date".hash(h);
            feed_number(*ms, h)?;
        }
        // And a number with a text as texts.
        Value::String(s) if let Some(n) = number_in(s) => feed_number(n, h)?,
        Value::String(s) | Value::Url(s) => (std::mem::discriminant(v), s).hash(h),
        Value::Object(o) => ("item", o.id()).hash(h),
        v => {
            let fields = valuetype::fields(v);
            if fields.is_empty() {
                return Err(Unlike);
            }
            std::mem::discriminant(v).hash(h);
            for f in fields {
                feed_native(&valuetype::get(v, *f).unwrap_or_default(), h)?;
            }
        }
    }
    Ok(())
}

/// The number a text is written as.
fn number_in(s: &str) -> Option<f64> {
    if !s.starts_with(|c: char| c.is_ascii_digit() || c == '-') {
        return None;
    }
    s.parse().ok().filter(|n| *number_to_string(*n) == *s)
}

fn feed_number(n: f64, h: &mut DefaultHasher) -> Result<(), Unlike> {
    if n.is_nan() {
        return Err(Unlike);
    }
    // Both zeros are one.
    (n + 0.0).to_bits().hash(h);
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::Engine;

    #[test]
    fn the_rest_counts_where_a_getter_throws() {
        let e = Engine::new(crate::engine::tests::Empty);
        let print = |b: u8| {
            let rows = e.js().with(|ctx| {
                let code = format!("return [{{ get a() {{ throw 1 }}, b: {b} }}]");
                let v = ctx.eval_module(&code, "rows.js").unwrap();
                e.js().from_js(ctx, v)
            });
            e.js().print(&rows)
        };
        assert_eq!(print(1), print(1));
        assert_ne!(print(1), print(2));
        e.shut_down();
    }
}
