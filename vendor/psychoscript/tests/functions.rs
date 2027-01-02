#![cfg(feature = "compiler")]
use psychoscript::*;
use std::{cell::Cell, rc::Rc};
struct Scope(Rc<Cell<f64>>);
impl ScopeHost for Scope {
    fn scope_get<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        unit: u32,
        scope: u64,
        slot: u32,
        _: bool,
    ) -> Result<Val<'a>, Val<'a>> {
        match slot {
            0 => Ok(Val::num(self.0.get())),
            1 => Ok(Val::num(unit as f64)),
            2 => Ok(Val::bool(scope == u64::MAX)),
            3 => ctx.local_fn("foo", |_, args| Ok(Val::bool(args.this().is_undefined()))),
            _ => Err(ctx.error("missing")),
        }
    }
    fn scope_set<'a>(
        &self,
        _: &mut HostCtx<'a>,
        unit: u32,
        scope: u64,
        slot: u32,
        v: Val<'a>,
    ) -> Result<(), Val<'a>> {
        assert_eq!((unit, scope, slot), (11, u64::MAX, 0));
        self.0.set(v.as_f64().unwrap());
        Ok(())
    }
}
fn resolve(_: usize, n: &str) -> Resolution {
    match n {
        "width" => Resolution::HostSlot(0),
        "unit" => Resolution::HostSlot(1),
        "scope" => Resolution::HostSlot(2),
        "foo" => Resolution::HostSlot(3),
        "absent" => Resolution::HostSlot(u32::MAX),
        _ => Resolution::Global,
    }
}
fn live() -> LiveSession {
    Runtime::make()
        .live_session("undefined;", &ProgramOptions::new())
        .unwrap()
}
#[test]
fn bindings() {
    let src = "Item {\n  width + x\n  width += x; return () => scope && unit + width;\n  (width) => width + unit\n  typeof absent\n  foo(1)\n  nope + 1\n}";
    let specs: Vec<_> = src
        .lines()
        .skip(1)
        .take(6)
        .enumerate()
        .map(|(i, l)| {
            let start = src.find(l).unwrap();
            FunctionSpec {
                params: "x",
                body: match i {
                    1 => FunctionBody::Statements,
                    2 => FunctionBody::Function,
                    _ => FunctionBody::Expression,
                },
                ..FunctionSpec::expression("binding", start..start + l.len())
            }
        })
        .collect();
    let c = compile_functions("Main.qml", src, &specs, resolve).unwrap();
    let mut bytes = c.to_bytes();
    let c = CompiledFunctions::from_bytes(&bytes).unwrap();
    for i in 0..bytes.len() {
        bytes[i] ^= 1;
        assert!(CompiledFunctions::from_bytes(&bytes).is_err(), "{i}");
        bytes[i] ^= 1;
    }
    let mut session = live();
    let v = Rc::new(Cell::new(5.));
    let (root, b) = session
        .enter(|ctx| {
            ctx.set_scope_host(Scope(v.clone())).unwrap();
            let a = ctx.load_functions(&c, 11).unwrap();
            let b = ctx.load_functions(&c, 22).unwrap();
            let call = |ctx: &mut HostCtx<'_>, i| {
                ctx.call_function(&a, i, u64::MAX, Val::undefined(), &[Val::num(4.)])
                    .unwrap()
                    .as_f64()
                    .unwrap()
            };
            assert_eq!(call(ctx, 0), 9.);
            assert_eq!(call(ctx, 2), 15.);
            let f = ctx
                .call_function(&a, 1, u64::MAX, Val::undefined(), &[Val::num(3.)])
                .unwrap();
            assert_eq!(v.get(), 8.);
            let ty = ctx.call_function(&a, 3, 0, Val::undefined(), &[]).unwrap();
            assert_eq!(ctx.text(ty).unwrap(), "undefined");
            assert_eq!(
                ctx.call_function(&a, 4, 0, Val::undefined(), &[])
                    .unwrap()
                    .as_bool(),
                Some(true)
            );
            let err = ctx
                .call_function(&a, 5, 0, Val::undefined(), &[])
                .unwrap_err();
            let info = ctx.error_info(err);
            assert_eq!(
                (&*info.file, info.line, info.column),
                ("Main.qml", 7, 3),
                "{info:?}"
            );
            assert!(
                info.message.contains("nope") && info.stack.contains("Main.qml:7:3"),
                "{info:?}"
            );
            (ctx.root(f).unwrap(), b)
        })
        .unwrap();
    session.collect_garbage();
    session
        .enter(|ctx| {
            assert_eq!(
                ctx.call_function(&b, 2, 0, Val::undefined(), &[Val::num(1.)])
                    .unwrap()
                    .as_f64(),
                Some(23.)
            );
            let f = ctx.get_root(root).unwrap();
            assert_eq!(
                ctx.call(f, Val::undefined(), &[]).unwrap().as_f64(),
                Some(19.)
            );
        })
        .unwrap();
}
#[test]
fn script() {
    let c = compile_script(
        "Util.js",
        "var count = 1, v = 1; const fixed = 1; function inc(){return ++count + unit;}",
        &[],
        true,
        (&[], ""),
        resolve,
    )
    .unwrap();
    let c = CompiledFunctions::from_bytes(&c.to_bytes()).unwrap();
    let mut session = live();
    session
        .enter(|ctx| {
            ctx.set_scope_host(Scope(Rc::default())).unwrap();
            let a = ctx.load_functions(&c, 10).unwrap();
            let util = ctx
                .call_function(&a, 0, 999, Val::undefined(), &[])
                .unwrap();
            let f = ctx.get(util, "inc").unwrap();
            assert_eq!(ctx.call(f, util, &[]).unwrap().as_f64(), Some(12.));
            assert_eq!(ctx.get(util, "count").unwrap().as_f64(), Some(2.));
            ctx.set(util, "count", Val::num(7.)).unwrap();
            ctx.set(util, "v", Val::num(8.)).unwrap();
            assert_eq!(ctx.call(f, util, &[]).unwrap().as_f64(), Some(18.));
            assert_eq!(ctx.get(util, "v").unwrap().as_f64(), Some(8.));
            assert!(ctx.set(util, "fixed", Val::num(2.)).is_err());
        })
        .unwrap();
}
#[test]
fn reject() {
    let src = "Item {\n  🚀: unknown\n}";
    let i = src.find("unknown").unwrap();
    let e = compile_functions(
        "Bad.qml",
        src,
        &[FunctionSpec::expression("x", i..i + 7)],
        |_, _| Resolution::Reject,
    )
    .unwrap_err();
    assert_eq!(e[0].location, Some((2, 7)));
}

#[test]
fn edits() {
    let src = "a: b as T + (nope ?? (width as T)).x";
    let at = |t: &str| src.find(t).unwrap();
    let edits = [
        (at("b as")..at("b as"), "/* a longer text */ unit + ("),
        (at(" as T +")..at(" + ("), ")"),
        (at(" as T))")..at(")).x"), ""),
    ];
    let spec = FunctionSpec {
        edits: &edits,
        ..FunctionSpec::expression("a", 3..src.len())
    };
    let resolver = |_: usize, n: &str| match n {
        "b" => Resolution::HostSlot(0),
        n => resolve(0, n),
    };
    let c = compile_functions("Main.qml", src, &[spec.clone()], resolver).unwrap();
    let c = CompiledFunctions::from_bytes(&c.to_bytes()).unwrap();
    let mut session = live();
    session
        .enter(|ctx| {
            ctx.set_scope_host(Scope(Rc::default())).unwrap();
            let set = ctx.load_functions(&c, 1).unwrap();
            let err = ctx
                .call_function(&set, 0, 0, Val::undefined(), &[])
                .unwrap_err();
            let info = ctx.error_info(err);
            assert_eq!(
                (info.line, info.column),
                (1, 1 + at("nope") as u32),
                "{info:?}"
            );
        })
        .unwrap();
    for bad in [
        vec![(5..4, "")],
        vec![(4..99, "")],
        vec![(8..9, ""), (4..5, "")],
    ] {
        let spec = FunctionSpec {
            edits: &bad,
            ..spec.clone()
        };
        assert!(compile_functions("Main.qml", src, &[spec], resolver).is_err());
    }
}

#[test]
fn scope_tracking_follows_the_executed_path_even_on_throw() {
    let src = "if (x === 1) return () => scope; if (x === 2) throw () => scope; return scope";
    let spec = FunctionSpec {
        params: "x",
        body: FunctionBody::Statements,
        ..FunctionSpec::expression("handler", 0..src.len())
    };
    let set = compile_functions("Handler.qml", src, &[spec], resolve).unwrap();
    let mut session = live();
    session
        .enter(|ctx| {
            ctx.set_scope_host(Scope(Rc::default())).unwrap();
            let set = ctx.load_functions(&set, 7).unwrap();
            for x in [0, 1, 0, 2, 0] {
                let (result, escaped) = ctx.call_function_tracked(
                    &set,
                    0,
                    u64::MAX,
                    Val::undefined(),
                    &[Val::num(x as f64)],
                );
                assert_eq!(escaped, x != 0);
                if x == 0 {
                    assert_eq!(result.unwrap().as_bool(), Some(true));
                } else {
                    let f = if x == 1 {
                        result.unwrap()
                    } else {
                        result.unwrap_err()
                    };
                    assert_eq!(
                        ctx.call(f, Val::undefined(), &[]).unwrap().as_bool(),
                        Some(true)
                    );
                }
            }
        })
        .unwrap();
}

#[test]
fn strict_and_sloppy_entries_can_share_a_unit() {
    let src = "function(x){arguments[0]=2;return [x,this===undefined].join()}";
    let set = compile_functions(
        "Modes.qml",
        src,
        &[true, false].map(|sloppy| FunctionSpec {
            body: FunctionBody::Function,
            sloppy,
            ..FunctionSpec::expression("entry", 0..src.len())
        }),
        resolve,
    )
    .unwrap();
    let set = CompiledFunctions::from_bytes(&set.to_bytes()).unwrap();
    let mut session = live();
    session
        .enter(|ctx| {
            let set = ctx.load_functions(&set, 1).unwrap();
            for (index, expected) in ["2,false", "1,true"].into_iter().enumerate() {
                let v = ctx
                    .call_function(&set, index, 0, Val::undefined(), &[Val::num(1.)])
                    .unwrap();
                assert_eq!(ctx.text(v).unwrap(), expected);
            }
        })
        .unwrap();
}

#[test]
fn retained_arguments_and_symbol_keys_survive_collection() {
    let src = "let key=Symbol('x');let o={[key]:arguments};return ()=>o[key][0].toUpperCase()";
    let spec = FunctionSpec {
        params: "x",
        body: FunctionBody::Statements,
        ..FunctionSpec::expression("handler", 0..src.len())
    };
    let set = compile_functions("Handler.qml", src, &[spec], resolve).unwrap();
    let mut session = live();
    let root = session
        .enter(|ctx| {
            let set = ctx.load_functions(&set, 7).unwrap();
            let arg = ctx.string("hello");
            let (result, escaped) =
                ctx.call_function_tracked(&set, 0, 42, Val::undefined(), &[arg]);
            assert!(escaped);
            ctx.pin(result.unwrap()).unwrap()
        })
        .unwrap();
    for _ in 0..3 {
        session.collect_garbage();
    }
    session
        .enter(|ctx| {
            let f = ctx.get_root(root.root()).unwrap();
            let v = ctx.call(f, Val::undefined(), &[]).unwrap();
            assert_eq!(ctx.text(v).unwrap(), "HELLO");
        })
        .unwrap();
}

#[test]
fn direct_eval_uses_lexicals_and_serialized_scope_slots() {
    let src = "let n=2; let g=eval('width=n+unit; ()=>++n+width'); return [width,g(),n,unit,scope].join()";
    let c = compile_functions(
        "Main.qml",
        src,
        &[FunctionSpec {
            body: FunctionBody::Statements,
            ..FunctionSpec::expression("handler", 0..src.len())
        }],
        resolve,
    )
    .unwrap();
    let c = CompiledFunctions::from_bytes(&c.to_bytes()).unwrap();
    live()
        .enter(|ctx| {
            ctx.set_scope_host(Scope(Rc::new(Cell::new(0.)))).unwrap();
            let a = ctx.load_functions(&c, 11).unwrap();
            let v = ctx
                .call_function(&a, 0, u64::MAX, Val::undefined(), &[])
                .unwrap_or_else(|e| panic!("{:?}", ctx.error_info(e)));
            assert_eq!(ctx.text(v).unwrap(), "13,16,3,11,true");
        })
        .unwrap();
}

#[test]
fn each_function_stands_alone() {
    // Each shares names, constants and closures' places with the others, and is called without them.
    let bodies = [
        "return ['a', 1.5, 10n, tag`x${1}\\q`].map(v => typeof v + (() => v)()).join()",
        "return ['b', 1.5, 10n].map(function named(v) { return named.name + (() => v)() }).join()",
        "class A { #p = 1.5; get p() { return this.#p } } return `${new A().p + 'a'.length}`",
    ];
    let src = bodies.join("\n");
    let mut at = 0;
    let specs: Vec<_> = bodies
        .iter()
        .map(|b| {
            let span = at..at + b.len();
            at = span.end + 1;
            FunctionSpec {
                params: "tag = (s, v) => s.raw[1] + v",
                body: FunctionBody::Statements,
                ..FunctionSpec::expression("f", span)
            }
        })
        .collect();
    let set = compile_functions("Alone.qml", &src, &specs, resolve).unwrap();
    let expected = [
        "stringa,number1.5,bigint10,string\\q1",
        "namedb,named1.5,named10",
        "2.5",
    ];
    for (i, expected) in expected.into_iter().enumerate().rev() {
        let mut session = live();
        session
            .enter(|ctx| {
                let set = ctx.load_functions(&set, 1).unwrap();
                let v = ctx.call_function(&set, i, 0, Val::undefined(), &[]);
                let v = v.unwrap_or_else(|e| panic!("{:?}", ctx.error_info(e)));
                assert_eq!(ctx.text(v).unwrap(), expected);
            })
            .unwrap();
    }
}

#[test]
fn rebasing_a_function_does_not_change_the_next_load_of_its_bytes() {
    let source = r#"(() => { const row = { labelText: 'name', slotNumber: unit }; return row.labelText + row.slotNumber })()"#;
    let spec = FunctionSpec::expression("test", 0..source.len());
    let encoded = compile_functions("Record.qml", source, &[spec], resolve).unwrap().to_bytes();
    let functions = CompiledFunctions::from_shared_bytes(&encoded.clone().into()).unwrap();
    let mut session = live();
    session.enter(|ctx| {
        ctx.set_scope_host(Scope(Rc::new(Cell::new(0.0)))).unwrap();
        let first = ctx.load_functions(&functions, 11).unwrap();
        let second = ctx.load_functions(&functions, 27).unwrap();
        for (set, expected) in [(&second, "name27"), (&first, "name11"), (&second, "name27")] {
            let answer = ctx.call_function(set, 0, 1, Val::undefined(), &[]).unwrap();
            assert_eq!(ctx.text(answer).unwrap(), expected);
        }
    }).unwrap();
    assert_eq!(functions.to_bytes(), encoded);
}

#[test]
fn a_damaged_function_throws_when_it_is_used() {
    let src = "'one' 'two' null.x";
    let specs = [0..5, 6..11, 12..18].map(|span| FunctionSpec::expression("f", span));
    let set = compile_functions("Damaged.qml", src, &specs, resolve).unwrap();
    let mut bytes = set.to_bytes();
    let two = bytes.windows(3).rposition(|w| w == b"two").unwrap();
    bytes[two] = 0xff;
    // Of the last function this is about the places of errors.
    *bytes.last_mut().unwrap() = 0xff;
    assert!(CompiledFunctions::from_bytes(&bytes).is_err());
    let set = CompiledFunctions::from_shared_bytes(&bytes.into()).unwrap();
    let mut session = live();
    session
        .enter(|ctx| {
            let set = ctx.load_functions(&set, 1).unwrap();
            let v = ctx
                .call_function(&set, 0, 0, Val::undefined(), &[])
                .unwrap();
            assert_eq!(ctx.text(v).unwrap(), "one");
            for _ in 0..2 {
                assert!(
                    ctx.call_function(&set, 1, 0, Val::undefined(), &[])
                        .is_err()
                );
            }
            let e = ctx.call_function(&set, 2, 0, Val::undefined(), &[]);
            let e = e.unwrap_err();
            let info = ctx.error_info(e);
            assert!(info.message.contains("null"), "{info:?}");
        })
        .unwrap();
}

#[test]
#[ignore = "timing the compiler in release builds"]
fn compile_delegate_bindings() {
    use std::{hint::black_box, time::Instant};
    let expressions = [
        "Style.spacingM * 2",
        "parent.width - x",
        "row.entry?.modified ?? 0",
        "columns.map(column => column.value(row.entry))",
        "events.filter(e => e.start < end && e.end > start).length",
    ];
    let mut source = String::new();
    let mut specs = Vec::new();
    for text in expressions.into_iter().cycle().take(1000) {
        let start = source.len();
        source.push_str(text);
        specs.push(FunctionSpec::expression("", start..source.len()));
        source.push('\n');
    }
    let mut times = [std::time::Duration::ZERO; 11];
    for time in &mut times {
        let start = Instant::now();
        let set = compile_functions("Delegate.qml", &source, &specs, resolve).unwrap();
        *time = start.elapsed();
        assert_eq!(black_box(set).len(), specs.len());
    }
    times.sort_unstable();
    eprintln!("1,000 delegate bindings in {:?}", times[times.len() / 2]);
}

/// The code of a function goes when it isn't called and nothing holds it, and comes back for the next call.
#[test]
fn code_that_is_not_called_is_let_go_of_and_decoded_again() {
    let src = "const f = y => y.length + x; return f(`a${x}b`) + tag`p${x}q`;\nreturn () => [1].map(y => 'kept' + x + y)[0];\nx * 2 + 'zz'.length";
    let mut from = 0;
    let specs: Vec<_> = src
        .lines()
        .enumerate()
        .map(|(i, l)| {
            let range = from..from + l.len();
            from += l.len() + 1;
            FunctionSpec {
                params: "x, tag",
                body: if i < 2 { FunctionBody::Statements } else { FunctionBody::Expression },
                ..FunctionSpec::expression("binding", range)
            }
        })
        .collect();
    let code = compile_functions("f.qml", src, &specs, |_, _| Resolution::Global).unwrap();
    let mut s = live();
    let set = s.enter(|ctx| ctx.load_functions(&code, 1).unwrap()).unwrap();
    let run = |s: &mut LiveSession, i: usize, x: f64| {
        s.enter(|ctx| {
            let tag = ctx.local_fn("tag", |ctx, args| {
                let raw = ctx.get(args.get(0), "raw")?;
                ctx.get(raw, "length")
            });
            let args = [Val::num(x), tag.unwrap()];
            ctx.call_function(&set, i, 0, Val::undefined(), &args).unwrap().as_f64()
        })
        .unwrap()
    };
    let rest = |s: &mut LiveSession, all: bool| {
        s.enter(|ctx| ctx.forget_calls(&set, all)).unwrap();
        s.collect_garbage();
        s.enter(|ctx| ctx.release_functions(&set)).unwrap();
        s.tighten();
        set.decoded()
    };
    assert_eq!(set.decoded(), 0);
    assert_eq!((run(&mut s, 0, 7.0), run(&mut s, 2, 4.0)), (Some(12.0), Some(10.0)));
    // Both were called since the last time.
    assert_eq!(rest(&mut s, false), 2);
    assert_eq!(run(&mut s, 2, 5.0), Some(12.0));
    assert_eq!(rest(&mut s, false), 1);
    assert_eq!(rest(&mut s, true), 0);
    for x in [1.0, 2.0] {
        assert_eq!((run(&mut s, 0, x), run(&mut s, 2, x)), (Some(5.0 + x), Some(x * 2.0 + 2.0)));
        // The names in code that came back are the collector's to keep again.
        s.collect_garbage();
    }
    assert_eq!(set.decoded(), 2);

    // A closure keeps its code and that of those it makes, but not that of the function around it.
    let keep = |s: &mut LiveSession, x: f64| {
        let kept = s.enter(|ctx| {
            let f = ctx.call_function(&set, 1, 0, Val::undefined(), &[Val::num(x)]).unwrap();
            ctx.pin(f).unwrap()
        });
        kept.unwrap()
    };
    let text = |s: &mut LiveSession, f: &Pinned| {
        s.enter(|ctx| {
            let f = ctx.get_root(f.root()).unwrap();
            let v = ctx.call(f, Val::undefined(), &[]).unwrap();
            ctx.text(v).unwrap().to_string()
        })
        .unwrap()
    };
    let kept = keep(&mut s, 3.0);
    assert_eq!(rest(&mut s, true), 0);
    assert_eq!(text(&mut s, &kept), "kept31");
    let other = keep(&mut s, 4.0);
    assert_eq!((text(&mut s, &other), text(&mut s, &kept)), ("kept41".into(), "kept31".into()));
    assert_eq!(rest(&mut s, true), 0);
    assert_eq!((text(&mut s, &other), text(&mut s, &kept)), ("kept41".into(), "kept31".into()));
    drop(other);
    drop(kept);
    assert_eq!(rest(&mut s, true), 0);
}

#[test]
fn nested_entries_reach_their_own_scope_even_when_reentering_the_outer_one() {
    fn width(ctx: &mut HostCtx<'_>, set: &LoadedSet) -> f64 {
        ctx.call_function(set, 0, 0, Val::undefined(), &[])
            .unwrap()
            .as_f64()
            .unwrap()
    }
    let code = compile_functions(
        "scope.js",
        "width",
        &[FunctionSpec::expression("read", 0..5)],
        resolve,
    )
    .unwrap();
    let rt = Runtime::make();
    let session = || LiveSession::start_boot_only(&rt, &ProgramOptions::new()).unwrap();
    let outer = session().shared();
    let handle = outer.handle();
    let old = Rc::new(Cell::new(1.));
    let new = Rc::new(Cell::new(2.));
    outer.with(|ctx| {
        let set = ctx.load_functions(&code, 1).unwrap();
        ctx.set_scope_host(Scope(old.clone())).unwrap();
        assert_eq!(width(ctx, &set), 1.);
        let mut inner = session();
        ctx.with_reentry(|| {
            inner.enter_with(&Limits::default(), |ctx| {
                let other = ctx.load_functions(&code, 1).unwrap();
                ctx.set_scope_host(Scope(Rc::new(Cell::new(3.)))).unwrap();
                assert_eq!(width(ctx, &other), 3.);
                handle.with(|ctx| {
                    assert_eq!(width(ctx, &set), 1.);
                    ctx.set_scope_host(Scope(new.clone())).unwrap();
                    assert_eq!(width(ctx, &set), 2.);
                }).unwrap();
                assert_eq!(width(ctx, &other), 3.);
            }).unwrap();
        });
        drop(inner);
        assert_eq!(Rc::strong_count(&old), 1);
        assert_eq!(width(ctx, &set), 2.);
    }).unwrap();
    drop(outer);
    assert_eq!(Rc::strong_count(&new), 1);
    assert!(handle.with(|_| ()).is_err());
}
