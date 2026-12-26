//! Console state belongs to one JS runtime. The log sink receives the message without a category prefix.
use crate::{
    Engine, Value,
    builtin::{Level, QT_OBJECT},
};
use psychoscript::Val;
use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Instant};

crate::class! {
    pub CATEGORY "LoggingCategory": QT_OBJECT, mod category {
        props {
            NAME "name": Ty::String;
            LEVEL "defaultLogLevel": Ty::Int;
        }
        enums { "LoggingCategoryType" {Debug=0,Warning=1,Critical=2,Fatal=3,Info=4} }
    }
}

type Sink = dyn Fn(&str, Level, &str);
/// Installs a category-aware sink. Without one the ordinary engine log handles all categories.
pub struct Logger(pub Box<Sink>);
#[derive(Default)]
struct State {
    timers: RefCell<HashMap<String, Instant>>,
    counts: RefCell<HashMap<(String, String), u64>>,
}
pub(crate) fn frames(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines().filter_map(|line| line.split_once('@'))
}

fn stack(text: &str) -> String {
    frames(text).map(|(name, loc)| format!("{name} ({loc})")).collect::<Vec<_>>().join("\n")
}
pub fn register(e: &Engine) {
    let state = Rc::new(State::default());
    e.js().with(|ctx| {
        let c = ctx.object();
        for name in [
            "log",
            "debug",
            "info",
            "warn",
            "error",
            "count",
            "time",
            "timeEnd",
            "trace",
            "exception",
            "assert",
            "table",
        ] {
            let weak = e.downgrade();
            let state = state.clone();
            let f = ctx
                .local_fn(name, move |ctx, args| {
                    let Some(e) = weak.upgrade() else { return Ok(Val::undefined()) };
                    let js = e.js();
                    let level = match name {
                        "info" => Level::Info,
                        "warn" => Level::Warning,
                        "error" | "exception" | "assert" => Level::Error,
                        _ => Level::Debug,
                    };
                    let mut start = 0;
                    let mut category = "qml".to_string();
                    if let Value::Object(o) = js.from_js(ctx, args.get(0))
                        && o.is_class(&CATEGORY)
                    {
                        let threshold = match o.get(category::LEVEL).number() as i32 {
                            4 => 1,
                            1 => 2,
                            2 => 3,
                            3 => 4,
                            _ => 0,
                        };
                        if (level as i32) < threshold {
                            return Ok(Val::undefined());
                        }
                        start = 1;
                        category = o.get(category::NAME).to_string();
                    }
                    if name == "assert" {
                        if js.from_js(ctx, args.get(start)).truthy() {
                            return Ok(Val::undefined());
                        }
                        start += 1;
                    }
                    let mut text = (start..args.len()).map(|i| js.show(ctx, args.get(i))).collect::<Vec<_>>().join(" ");
                    match name {
                        "time" => {
                            state.timers.borrow_mut().insert(text, Instant::now());
                            return Ok(Val::undefined());
                        }
                        "timeEnd" => {
                            let Some(t) = state.timers.borrow_mut().remove(&text) else { return Ok(Val::undefined()) };
                            text = format!("{text}: {}ms", t.elapsed().as_millis());
                        }
                        "count" | "trace" | "assert" | "exception" => {
                            let raw = js.stack(ctx);
                            let trace = stack(&raw);
                            if name == "count" {
                                let mut counts = state.counts.borrow_mut();
                                let n = counts
                                    .entry((trace.lines().next().unwrap_or("").into(), text.clone()))
                                    .or_default();
                                *n += 1;
                                text = format!("{text}: {n}");
                            } else {
                                if !text.is_empty() {
                                    text.push('\n')
                                }
                                text.push_str(&trace);
                            }
                        }
                        "table" => {
                            if let Value::Js(r) = js.from_js(ctx, args.get(start)) {
                                text = ctx.with_reentry(|| table(&e, &r));
                            }
                        }
                        _ => {}
                    }
                    ctx.with_reentry(|| e.console_log(&category, level, &text));
                    Ok(Val::undefined())
                })
                .expect("console function");
            ctx.set(c, name, f).expect("console property");
            if name == "log" {
                ctx.set_global("print", f).expect("global print");
            }
        }
        ctx.set_global("console", c).expect("global console");
    })
}

fn table(e: &Engine, data: &crate::js::JsRef) -> String {
    let js = e.js();
    let mut columns = Vec::new();
    let mut rows = Vec::new();
    for (index, value) in js.entries(data) {
        let fields = match value {
            Value::Js(r) => js.entries(&r),
            other => vec![(Rc::from("Values"), other)],
        };
        for (k, _) in &fields {
            if !columns.contains(k) {
                columns.push(k.clone());
            }
        }
        rows.push((index, fields));
    }
    let mut out = String::from("(index)");
    for key in &columns {
        out.push('\t');
        out.push_str(key);
    }
    for (index, fields) in rows {
        out.push('\n');
        out.push_str(&index);
        for key in &columns {
            out.push('\t');
            if let Some((_, value)) = fields.iter().find(|(k, _)| k == key) {
                out.push_str(&js.with(|ctx| {
                    let v = js.to_js(ctx, value);
                    js.show(ctx, v)
                }));
            }
        }
    }
    out
}
