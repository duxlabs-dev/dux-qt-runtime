#![cfg(feature = "compiler")]
use psychoscript::{Args, CallTarget, Fit, HostClass, HostCtx, Parent, ProgramOptions, PropKey, Runtime, Types, Val};
use std::{cell::{Cell, RefCell}, rc::Rc};

struct Item {
    width: PropKey,
    value: Cell<Option<f64>>,
    index: Cell<f64>,
    finalized: Rc<Cell<usize>>,
}
impl HostClass for Item {
    fn get<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        _: u64,
        key: PropKey,
    ) -> Result<Option<Val<'a>>, Val<'a>> {
        if key == self.width {
            return Ok(self.value.get().map(Val::num));
        }
        if ctx.prop_name(key).as_deref() == Some("fail") {
            return Err(ctx.error("read failed"));
        }
        Ok(None)
    }
    fn set<'a>(
        &self,
        _: &mut HostCtx<'a>,
        _: u64,
        key: PropKey,
        value: Val<'a>,
    ) -> Result<bool, Val<'a>> {
        if key != self.width {
            return Ok(false);
        }
        self.value.set(value.as_f64());
        Ok(true)
    }
    fn get_index<'a>(
        &self,
        _: &mut HostCtx<'a>,
        _: u64,
        i: u32,
    ) -> Result<Option<Val<'a>>, Val<'a>> {
        Ok((i == 2).then(|| Val::num(self.index.get())))
    }
    fn set_index<'a>(
        &self,
        _: &mut HostCtx<'a>,
        _: u64,
        i: u32,
        v: Val<'a>,
    ) -> Result<bool, Val<'a>> {
        assert_eq!(i, 2);
        self.index.set(v.as_f64().unwrap());
        Ok(true)
    }
    fn delete<'a>(&self, _: &mut HostCtx<'a>, _: u64, key: PropKey) -> Result<bool, Val<'a>> {
        if key == self.width {
            self.value.set(None)
        }
        Ok(true)
    }
    fn own_keys<'a>(&self, ctx: &mut HostCtx<'a>, _: u64) -> Result<Vec<PropKey>, Val<'a>> {
        let mut keys = vec![ctx.prop_key("2")];
        if self.value.get().is_some() {
            keys.insert(0, self.width)
        }
        Ok(keys)
    }
    fn methods(&self) -> &'static [&'static str] {
        &["add", "toString"]
    }
    fn call_method<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        handle: u64,
        key: PropKey,
        args: Args<'a>,
    ) -> Result<Val<'a>, Val<'a>> {
        assert_eq!(handle, u64::MAX);
        match ctx.prop_name(key).as_deref() {
            Some("toString") => Ok(ctx.string("item")),
            Some("add") => Ok(Val::num(
                args.get(0).as_f64().unwrap() + args.get(1).as_f64().unwrap(),
            )),
            _ => unreachable!(),
        }
    }
    fn finalize(&self, _: u64) {
        self.finalized.set(self.finalized.get() + 1)
    }
}

struct Callable(psychoscript::HostClassId);
impl HostClass for Callable {
    fn get<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        _: u64,
        key: PropKey,
    ) -> Result<Option<Val<'a>>, Val<'a>> {
        Ok(if ctx.prop_name(key).as_deref() == Some("prototype") {
            ctx.host_prototype(self.0)
        } else {
            None
        })
    }
    fn callable(&self) -> bool {
        true
    }
    fn call<'a>(
        &self,
        _: &mut HostCtx<'a>,
        handle: u64,
        args: Args<'a>,
    ) -> Result<Val<'a>, Val<'a>> {
        Ok(Val::num(handle as f64 + args.get(0).as_f64().unwrap()))
    }
}
fn item(ctx: &mut HostCtx<'_>, finalized: Rc<Cell<usize>>) -> Item {
    Item {
        width: ctx.prop_key("width"),
        value: Cell::new(Some(5.)),
        index: Cell::new(1.),
        finalized,
    }
}

#[test]
fn javascript_operations() {
    const EXPECTED: &str = r#"object|function|50|true|true|3|4|true|true|true|7|7|8|true|true|true|true|true|2/width|2/width|{"2":8,"width":7}|item|item!|5|true|read failed|TypeError|true|false|true"#;
    const SOURCE: &str = r#"return function(o,same,other,f){
            let m=new Map(), w=new WeakMap();
            m.set(o,3); w.set(o,4);
            let a=[typeof o, typeof f, f(8),o===same,o!==other,m.get(same),w.get(same),o instanceof Object,o instanceof f,f instanceof Function];
            o.width+=2;
            o[2]=8;
            let keys=[];
            for(let k in o) keys.push(k);
            a.push(o.width,o["width"],o["2"],"width" in o,2 in o,"add" in o,
                Object.hasOwn(o,"width"),o.hasOwnProperty("width"),keys.join("/"),
                Object.keys(o).join("/"),JSON.stringify(o),String(o),o+"!",o.add(2,3),o.add===other.add);
            try {o.fail;} catch(e) {a.push(e.message);}
            try {o.bad=1;} catch(e) {a.push(e.name);}
            a.push(delete o.width, "width" in o, o.width===undefined);
            return a.join("|");
        };"#;
    let rt = Runtime::make();
    let mut session = rt
        .live_session("undefined;", &ProgramOptions::new())
        .unwrap();
    session
        .enter(|ctx| {
            let item = item(ctx, Rc::default());
            let id = ctx.register_host_class(item).unwrap();
            let o = ctx.host_object(id, u64::MAX).unwrap();
            let same = ctx.host_object(id, u64::MAX).unwrap();
            let other = ctx.host_object(id, 1).unwrap();
            assert_eq!(ctx.as_host_object(o), Some((id, u64::MAX)));
            let callable = ctx.register_host_class(Callable(id)).unwrap();
            let f = ctx.host_object(callable, 42).unwrap();
            assert_eq!(
                ctx.call(f, Val::undefined(), &[Val::num(1.)])
                    .unwrap()
                    .as_f64(),
                Some(43.)
            );
            let mut keys = Vec::new();
            ctx.for_each_own(o, |key, _| {
                keys.push(key.to_owned());
                Ok(())
            })
            .unwrap();
            assert_eq!(keys, ["2", "width"]);
            let run = ctx.eval_module(SOURCE, "host.js").unwrap();
            let result = ctx
                .call(run, Val::undefined(), &[o, same, other, f])
                .unwrap_or_else(|e| panic!("{}", ctx.format_val(e)));
            assert_eq!(ctx.text(result).unwrap(), EXPECTED);
        })
        .unwrap();
}

#[test]
fn weak_identity_and_stable_atoms() {
    let rt = Runtime::make();
    let mut session = rt
        .live_session("undefined;", &ProgramOptions::new())
        .unwrap();
    let count = Rc::new(Cell::new(0));
    let (class, root, key) = session
        .enter(|ctx| {
            let item = item(ctx, count.clone());
            let class = ctx.register_host_class(item).unwrap();
            let a = ctx.host_object(class, 1).unwrap();
            ctx.host_object(class, 2).unwrap();
            (class, ctx.root(a).unwrap(), ctx.prop_key("dynamic_λ_key"))
        })
        .unwrap();
    session.collect_garbage();
    assert_eq!(count.get(), 1);
    session
        .enter(|ctx| {
            assert_eq!(ctx.prop_name(key).unwrap(), "dynamic_λ_key");
            assert_eq!(ctx.prop_key("dynamic_λ_key"), key);
            let a = ctx.host_object(class, 1).unwrap();
            assert_eq!(ctx.object_id(a), ctx.object_id(ctx.get_root(root).unwrap()));
            assert_eq!(ctx.get(a, "width").unwrap().as_f64(), Some(5.));
            ctx.unroot(root);
        })
        .unwrap();
    session.collect_garbage();
    assert_eq!(count.get(), 2);

    // One that keeps the next, which keeps a third that leads back to the first.
    let (first, mut kept) = session
        .enter(|ctx| {
            let [a, b, c] = [1, 2, 3].map(|h| ctx.host_object(class, h).unwrap());
            let kept = [(b, c), (c, a), (a, b)].map(|(by, o)| ctx.keep_while(Some(by), o).unwrap());
            assert!(ctx.keep_while(Some(a), Val::num(1.)).is_none());
            (ctx.keep_while(None, a).unwrap(), Vec::from(kept))
        })
        .unwrap();
    session.collect_garbage();
    session.collect_garbage();
    assert_eq!(count.get(), 2);
    kept.remove(0);
    session.collect_garbage();
    assert_eq!(count.get(), 3);
    drop(first);
    session.collect_garbage();
    assert_eq!(count.get(), 5);
    // Those before it let go of nothing now: their places are taken.
    let (last, _new) = session
        .enter(|ctx| {
            let [a, b] = [1, 2].map(|h| ctx.host_object(class, h).unwrap());
            (ctx.root(a).unwrap(), ctx.keep_while(Some(a), b).unwrap())
        })
        .unwrap();
    drop(kept);
    session.collect_garbage();
    assert_eq!(count.get(), 5);
    session.enter(|ctx| ctx.unroot(last)).unwrap();
    session.collect_garbage();
    assert_eq!(count.get(), 7);

    session
        .enter(|ctx| {
            ctx.host_object(class, 1).unwrap();
        })
        .unwrap();
    drop(session);
    assert_eq!(count.get(), 8);
    let mut second = rt
        .live_session("undefined;", &ProgramOptions::new())
        .unwrap();
    second
        .enter(|ctx| assert!(ctx.host_object(class, 1).is_err()))
        .unwrap();
}

#[test]
fn reentrant_getter_and_inherited_keys() {
    struct Nested {
        callback: psychoscript::Root,
    }
    impl HostClass for Nested {
        fn get<'a>(
            &self,
            ctx: &mut HostCtx<'a>,
            handle: u64,
            key: PropKey,
        ) -> Result<Option<Val<'a>>, Val<'a>> {
            match ctx.prop_name(key).as_deref() {
                Some("width") => Ok(Some(Val::num(handle as f64))),
                Some("nested") => {
                    let cb = ctx.get_root(self.callback).unwrap();
                    ctx.call(cb, Val::undefined(), &[]).map(Some)
                }
                _ => Ok(None),
            }
        }
        fn own_keys<'a>(&self, ctx: &mut HostCtx<'a>, _: u64) -> Result<Vec<PropKey>, Val<'a>> {
            Ok(vec![ctx.prop_key("width")])
        }
    }
    let rt = Runtime::make();
    let mut session = rt
        .live_session("undefined;", &ProgramOptions::new())
        .unwrap();
    session.enter(|ctx|{
        let f=ctx.eval_module("return () => other.width + 1;","read.js").unwrap();
        let callback=ctx.root(f).unwrap();
        let class=ctx.register_host_class(Nested{callback}).unwrap();
        let proto=ctx.host_prototype(class).unwrap();
        ctx.set(proto,"width",Val::num(0.)).unwrap();
        ctx.set(proto,"extra",Val::num(1.)).unwrap();
        let other=ctx.host_object(class,8).unwrap();
        ctx.set_global("other",other).unwrap();
        let obj=ctx.host_object(class,2).unwrap();
        let run=ctx.eval_module("return o=>{let keys=[]; for(let k in o) keys.push(k); return keys.join(',')+o.nested;};","keys.js").unwrap();
        let answer=ctx.call(run,Val::undefined(),&[obj]).unwrap();
        assert_eq!(ctx.text(answer).unwrap(),"width,extra9");
    }).unwrap();
}

#[test]
fn call_targets_follow_the_receiver_and_expire_on_host_access() {
    struct Method {
        lookups: Rc<Cell<u32>>,
        code: [psychoscript::Root; 2],
        changed: Cell<bool>,
    }

    impl HostClass for Method {
        fn callable(&self) -> bool {
            true
        }

        fn get<'a>(
            &self,
            _: &mut HostCtx<'a>,
            _: u64,
            _: PropKey,
        ) -> Result<Option<Val<'a>>, Val<'a>> {
            self.changed.set(true);
            Ok(Some(Val::undefined()))
        }

        fn call_target<'a>(
            &self,
            ctx: &mut HostCtx<'a>,
            handle: u64,
            this: Val<'a>,
        ) -> Result<Option<CallTarget<'a>>, Val<'a>> {
            self.lookups.set(self.lookups.get() + 1);
            if handle == 1 {
                ctx.keep_call_target();
            }
            let code = self.code[usize::from(self.changed.get())];
            Ok(Some(CallTarget { function: ctx.get_root(code).unwrap(), this, types: Types::default() }))
        }
    }

    let mut session = Runtime::make()
        .live_session("undefined;", &ProgramOptions::new())
        .unwrap();
    session
        .enter(|ctx| {
            let code = ["return function(){return this.x}", "return function(){return -this.x}"]
                .map(|s| {
                    let f = ctx.eval_module(s, "method.js").unwrap();
                    ctx.root(f).unwrap()
                });
            let lookups = Rc::new(Cell::new(0));
            let class = ctx.register_host_class(Method {
                lookups: lookups.clone(),
                code,
                changed: Cell::new(false),
            }).unwrap();
            let f = ctx.host_object(class, 1).unwrap();
            let g = ctx.host_object(class, 2).unwrap();
            let run = ctx.eval_module(
                "return function(f,g) {
                    const a = {x:1,f,g}, b = {x:2,f};
                    const first = [a.f(), a.f(), b.f(), b.f()];
                    f.change;
                    return first.concat(b.f(), b.f(), a.g(), a.g()).join();
                }",
                "calls.js",
            ).unwrap();
            let out = ctx.call(run, Val::undefined(), &[f, g]).unwrap();
            assert_eq!(ctx.text(out).unwrap(), "1,1,2,2,-2,-2,-1,-1");
            assert_eq!(lookups.get(), 5);
            for root in code {
                ctx.unroot(root);
            }
        })
        .unwrap();
}

#[test]
fn typed_call_targets_convert_what_does_not_fit() {
    struct Typed {
        asked: Rc<Cell<u32>>,
        code: psychoscript::Root,
    }

    impl HostClass for Typed {
        fn callable(&self) -> bool {
            true
        }

        fn call_target<'a>(
            &self,
            ctx: &mut HostCtx<'a>,
            _: u64,
            this: Val<'a>,
        ) -> Result<Option<CallTarget<'a>>, Val<'a>> {
            ctx.keep_call_target();
            let types = Types::new(Fit::String, [Fit::Int, Fit::Any]).unwrap();
            Ok(Some(CallTarget { function: ctx.get_root(self.code).unwrap(), this, types }))
        }

        fn convert<'a>(
            &self,
            ctx: &mut HostCtx<'a>,
            _: u64,
            param: Option<usize>,
            v: Val<'a>,
        ) -> Result<Val<'a>, Val<'a>> {
            self.asked.set(self.asked.get() + 1);
            match param {
                Some(_) => Ok(Val::num(v.as_f64().unwrap_or(0.).trunc())),
                None if v.is_null() => Err(ctx.type_error("no text")),
                None => Ok(ctx.string("given")),
            }
        }

        fn call<'a>(&self, ctx: &mut HostCtx<'a>, _: u64, args: Args<'a>) -> Result<Val<'a>, Val<'a>> {
            Ok(ctx.string(&format!("{} arguments", args.len())))
        }
    }

    let mut session = Runtime::make().live_session("undefined;", &ProgramOptions::new()).unwrap();
    session
        .enter(|ctx| {
            let f = ctx.eval_module("return (n, v) => v === undefined ? n + 'x' : v", "typed.js").unwrap();
            let asked = Rc::new(Cell::new(0));
            let code = ctx.root(f).unwrap();
            let class = ctx.register_host_class(Typed { asked: asked.clone(), code }).unwrap();
            let f = ctx.host_object(class, 1).unwrap();
            let run = ctx.eval_module(
                "return f => {
                    const all = [f(1, undefined), f(2.5, undefined), f(1, 'text'), f(1, 7), f(1), f(1, 2, 3)];
                    for (let i = 0; i < 100000; i++) if (f(i, 'a') !== 'a') throw i;
                    try {
                        f(1, null)
                    } catch (e) {
                        all.push(e.message, e.stack.includes('typed.js'), e.stack.includes('calls.js:5'))
                    }
                    return all.join();
                }",
                "calls.js",
            );
            let out = ctx.call(run.unwrap(), Val::undefined(), &[f]).unwrap();
            assert_eq!(
                ctx.text(out).unwrap(),
                "1x,2x,text,given,1 arguments,3 arguments,no text,false,true"
            );
            assert_eq!(asked.get(), 3);
            ctx.unroot(code);
        })
        .unwrap();
}

#[test]
fn what_the_host_says_lasts_is_asked_for_once_until_it_ends() {
    struct Kept(Rc<Cell<u32>>);

    impl HostClass for Kept {
        fn get<'a>(&self, ctx: &mut HostCtx<'a>, _: u64, key: PropKey) -> Result<Option<Val<'a>>, Val<'a>> {
            let name = ctx.prop_name(key);
            if name.as_deref() == Some("fails") {
                return Err(ctx.type_error("no read"));
            }
            self.0.set(self.0.get() + 1);
            if name.as_deref() == Some("always") {
                ctx.keep_always();
            } else {
                ctx.keep_scope_values(true);
            }
            Ok(Some(Val::num(f64::from(self.0.get()))))
        }

        fn set<'a>(&self, ctx: &mut HostCtx<'a>, _: u64, key: PropKey, v: Val<'a>) -> Result<bool, Val<'a>> {
            match ctx.prop_name(key).as_deref() {
                Some("fails") => Err(ctx.type_error("no write")),
                Some("fixed") => Ok(false),
                _ => {
                    // The names stay, what was read of objects doesn't.
                    ctx.keep_names();
                    self.0.set(v.as_f64().unwrap() as u32);
                    Ok(true)
                }
            }
        }
    }

    let mut session = Runtime::make().live_session("undefined;", &ProgramOptions::new()).unwrap();
    session
        .enter(|ctx| {
            let count = Rc::new(Cell::new(0));
            let class = ctx.register_host_class(Kept(count.clone())).unwrap();
            let o = ctx.host_object(class, 1).unwrap();
            let run = ctx
                .eval_module(
                    "return function(o) {
                        const r = [];
                        for (let i = 0; i < 2; i++) {
                            r.push(o.always, o.n, o.n, o.always);
                            o.n = 10 * (i + 1);
                            r.push(o.always, o.n);
                            for (const f of [() => o.fails, () => { o.fails = 1 }, () => { o.fixed = 1 }])
                                r.push(1 + (() => { try { return f() } catch (e) { return e.message } })());
                        }
                        return r.join();
                    }",
                    "kept.js",
                )
                .unwrap();
            let mut results = Vec::new();
            for end in [false, false, true] {
                if end {
                    ctx.lasting().end();
                }
                count.set(0);
                let out = ctx.call(run, Val::undefined(), &[o]).unwrap();
                results.push(ctx.text(out).unwrap().to_string());
            }
            let errors = "1no read,1no write,1Host property is not writable";
            let once = |always: u32, first: u32| {
                format!("{always},{first},{first},{always},{always},11,{errors},{always},12,12,{always},{always},21,{errors}")
            };
            assert_eq!(results, [once(1, 2), once(1, 1), once(1, 2)]);
        })
        .unwrap();
}

#[test]
fn a_host_is_asked_again_only_where_its_answer_can_have_changed() {
    /// A number that is rounded, two items, a method, and nothing else. It counts how often it is asked for what.
    struct Row {
        n: Cell<f64>,
        asked: Rc<RefCell<String>>,
    }

    impl HostClass for Row {
        fn parent(&self) -> Parent {
            Parent::Array
        }

        fn methods(&self) -> &'static [&'static str] {
            &["twice", "sum"]
        }

        /// The sum is of what the arguments give, which are functions.
        fn call_method<'a>(&self, ctx: &mut HostCtx<'a>, _: u64, key: PropKey, a: Args<'a>) -> Result<Val<'a>, Val<'a>> {
            if ctx.prop_name(key).unwrap() == "twice" {
                return Ok(Val::num(2. * self.n.get()));
            }
            let mut sum = 0.;
            for i in 0..a.len() {
                sum += ctx.call(a.get(i), a.this(), &[])?.as_f64().unwrap();
            }
            Ok(Val::num(sum))
        }

        fn get<'a>(&self, ctx: &mut HostCtx<'a>, _: u64, key: PropKey) -> Result<Option<Val<'a>>, Val<'a>> {
            let name = ctx.prop_name(key).unwrap();
            self.asked.borrow_mut().push_str(&format!("{name} "));
            let v = match &*name {
                "n" => Some(self.n.get()),
                "length" => Some(2.),
                _ => None,
            };
            if v.is_some() { ctx.keep_scope_values(true) } else { ctx.keep_always() }
            Ok(v.map(Val::num))
        }

        fn set<'a>(&self, ctx: &mut HostCtx<'a>, _: u64, _: PropKey, v: Val<'a>) -> Result<bool, Val<'a>> {
            let v = v.as_f64().unwrap();
            self.n.set(v.round());
            if v.round() == v { ctx.keep_written() } else { ctx.keep_scope_objects() }
            Ok(true)
        }

        fn get_index<'a>(&self, ctx: &mut HostCtx<'a>, _: u64, i: u32) -> Result<Option<Val<'a>>, Val<'a>> {
            self.asked.borrow_mut().push_str(&format!("{i} "));
            ctx.keep_scope_values(false);
            Ok((i < 2).then(|| Val::num(f64::from(i) + 1.)))
        }
    }

    let mut session = Runtime::make().live_session("undefined;", &ProgramOptions::new()).unwrap();
    session
        .enter(|ctx| {
            let asked = Rc::new(RefCell::default());
            let class = ctx.register_host_class(Row { n: Cell::new(1.), asked: asked.clone() }).unwrap();
            let o = ctx.host_object(class, 1).unwrap();
            let mut check = |code: &str, gives: &str, asks: &str| {
                let run = ctx.eval_module(&format!("return o => {{ const r = []; {code}; return r.join() }}"), "row.js");
                let out = ctx.call(run.unwrap(), Val::undefined(), &[o]).unwrap();
                assert_eq!((&*ctx.text(out).unwrap(), &**asked.borrow()), (gives, asks), "{code}");
                asked.borrow_mut().clear();
            };
            check("for (let i = 0; i < 3; i++) r.push(o.twice())", "2,2,2", "twice ");
            check("for (let i = 0; i < 3; i++) { o.n++; r.push(o.n) }", "2,3,4", "n ");
            check("for (let i = 0; i < 2; i++) { o.n += 0.5; r.push(o.n) }", "5,6", "n n n ");
            check("for (let i = 0; i < o.length; i++) r.push(o[i])", "1,2", "length 0 1 ");
            check("for (const v of o) r.push(v)", "1,2", "length 0 1 ");
            check("let i = 3; r.push(o[i], o[3], o[i - 1])", ",,", "3 3 2 ");
            check(
                "const p = Object.getPrototypeOf([][Symbol.iterator]()), { next } = p, g = function* () { yield* o }();
                r.push(g.next().value); p.next = () => ({ value: 99 });
                try { r.push(g.next().value) } finally { p.next = next }",
                "1,2",
                "length 0 1 ",
            );
            check("o.twice = 1; r.push(o.n)", "1", "n ");
            check(
                "const sum = (...all) => o.sum(...all.map(n => () => n)), f = n => () => n;
                r.push(o.sum(), o.sum(f(1)), o.sum(f(1), f(2)), o.sum(f(1), f(2), f(3)), o.sum(f(1), f(2), f(3), f(4)), sum(5, 6));
                r.push(o.sum(() => o.sum(f(1), () => o.sum(f(2), f(3)))), o.sum(f(7), () => o.twice()));
                try { o.sum(f(1), () => { throw 8 }) } catch (e) { r.push(e, o.sum(f(9))) }
                const deep = () => o.sum(deep);
                try { deep() } catch (e) { r.push(e.name, o.sum(f(10))) }
                try { o.sum.call({}) } catch (e) { r.push(e.name) }
                let left = 900;
                const down = () => left-- ? o.sum(down) : 1;
                r.push(down());",
                "0,1,3,6,10,11,6,9,8,9,RangeError,10,TypeError,1",
                "sum ",
            );
            // What the prototype has is the program's to change.
            check(
                "const p = Object.getPrototypeOf(o), { twice } = p;
                for (const f of [() => 7, twice]) { p.twice = f; r.push(o.twice()) }",
                "7,2",
                "",
            );
        })
        .unwrap();
}

#[test]
fn a_host_hears_of_what_a_program_puts_on_its_objects() {
    #[derive(Default)]
    struct Told(Rc<Cell<u32>>, bool);

    impl HostClass for Told {
        fn get<'a>(&self, ctx: &mut HostCtx<'a>, _: u64, key: PropKey) -> Result<Option<Val<'a>>, Val<'a>> {
            Ok((ctx.prop_name(key).as_deref() == Some("name")).then(|| Val::num(1.)))
        }

        fn has_own(&self, _: &mut HostCtx<'_>, _: u64) {
            self.0.set(self.0.get() + 1);
        }

        fn callable(&self) -> bool {
            self.1
        }
    }

    let told = Rc::new(Cell::new(0));
    let mut session = Runtime::make().live_session("undefined;", &ProgramOptions::new()).unwrap();
    session
        .enter(|ctx| {
            let class = ctx.register_host_class(Told(told.clone(), false)).unwrap();
            let function = ctx.register_host_class(Told(told.clone(), true)).unwrap();
            let args = [ctx.host_object(class, 1).unwrap(), ctx.host_object(function, 1).unwrap()];
            let mut check = |code: &str, times: u32, expected: &str| {
                let module = format!("const m = new WeakMap(), run = (o, f) => {{ {code} }}; return (o, f) => String(run(o, f))");
                let run = ctx.eval_module(&module, "own.js").unwrap();
                told.set(0);
                let out = ctx.call(run, Val::undefined(), &args).unwrap_or_else(|e| e);
                assert_eq!((&*ctx.text(out).unwrap(), told.get()), (expected, times), "{code}");
            };
            check("Object.defineProperty(o, 'a', { value: 1, writable: true }); return o.a", 1, "1");
            check("for (let i = 0; i < 3; i++) o.a = i; return o.a", 3, "2");
            check("o[Symbol.iterator] = 1; Object.setPrototypeOf(o, { b: 2 }); return o.b", 2, "2");
            check("for (let i = 0; i < 9; i++) m.set(o, i); new WeakSet([o]); new WeakMap([[o, 1]]); return m.get(o)", 3, "8");
            check("for (let i = 0; i < 3; i++) f.n = (f.n || 0) + 1; return [f.n, Object.keys(f), delete f.n, f.n].join()", 3, "3,n,true,");
            check("Object.defineProperty(f, 's', { set(v) { this.t = v } }); f.s = 4; return f.t", 3, "4");
            check("Object.freeze(f); let r; try { f.n = 1 } catch (e) { r = e.name } return [r, f.n, Object.isFrozen(f)].join()", 1, "TypeError,,true");
        })
        .unwrap();
}

#[test]
fn a_write_can_make_what_was_not_there() {
    struct Late(Cell<Option<f64>>);

    impl HostClass for Late {
        fn get<'a>(&self, ctx: &mut HostCtx<'a>, _: u64, _: PropKey) -> Result<Option<Val<'a>>, Val<'a>> {
            ctx.keep_scope_values(true);
            Ok(self.0.get().map(Val::num))
        }

        fn set<'a>(&self, ctx: &mut HostCtx<'a>, _: u64, _: PropKey, v: Val<'a>) -> Result<bool, Val<'a>> {
            self.0.set(v.as_f64());
            ctx.keep_scope_objects();
            Ok(true)
        }
    }

    let mut session = Runtime::make().live_session("undefined;", &ProgramOptions::new()).unwrap();
    session
        .enter(|ctx| {
            let class = ctx.register_host_class(Late(Cell::new(None))).unwrap();
            let o = ctx.host_object(class, 1).unwrap();
            let run = ctx.eval_module("return o => { const r = [o.x, o.x]; o.x = 7; return [...r, o.x].join() }", "late.js");
            let out = ctx.call(run.unwrap(), Val::undefined(), &[o]).unwrap();
            assert_eq!(&*ctx.text(out).unwrap(), ",,7");
        })
        .unwrap();
}

#[test]
fn closing_an_inner_session_finalizes_its_own_class() {
    let rt = Runtime::make();
    let session = || psychoscript::LiveSession::start_boot_only(&rt, &ProgramOptions::new()).unwrap();
    let mut outer = session();
    let first = Rc::new(Cell::new(0));
    let second = Rc::new(Cell::new(0));
    outer.enter(|ctx| {
        let class = item(ctx, first.clone());
        let id = ctx.register_host_class(class).unwrap();
        let obj = ctx.host_object(id, 1).unwrap();
        let mut inner = session();
        inner.enter(|ctx| {
            let class = item(ctx, second.clone());
            let id = ctx.register_host_class(class).unwrap();
            let obj = ctx.host_object(id, 1).unwrap();
            ctx.set(obj, "width", Val::num(12.)).unwrap();
            assert_eq!(ctx.get(obj, "width").unwrap().as_f64(), Some(12.));
        }).unwrap();
        drop(inner);
        assert_eq!((first.get(), second.get()), (0, 1));
        assert_eq!(ctx.get(obj, "width").unwrap().as_f64(), Some(5.));
    }).unwrap();
    drop(outer);
    assert_eq!((first.get(), second.get()), (1, 1));
}
