#![cfg(feature = "compiler")]
use psychoscript::*;
struct List;
impl HostClass for List {
    fn parent(&self) -> Parent {
        Parent::Array
    }
    fn equals(&self, _: &mut HostCtx<'_>, a: u64, b: u64) -> bool {
        a % 10 == b % 10
    }
    fn to_primitive<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        _: u64,
        _: PrimitiveHint,
    ) -> Result<Option<Val<'a>>, Val<'a>> {
        Ok(Some(ctx.string("red")))
    }
    fn get<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        _: u64,
        k: PropKey,
    ) -> Result<Option<Val<'a>>, Val<'a>> {
        Ok((ctx.prop_name(k).as_deref() == Some("length")).then(|| Val::num(3.)))
    }
    fn get_index<'a>(
        &self,
        _: &mut HostCtx<'a>,
        _: u64,
        i: u32,
    ) -> Result<Option<Val<'a>>, Val<'a>> {
        Ok((i < 3).then(|| Val::num(i as f64 + 1.)))
    }
}
fn live() -> LiveSession {
    Runtime::make()
        .live_session("undefined;", &ProgramOptions::new())
        .unwrap()
}
#[test]
fn values_and_lists() {
    live().enter(|c|{
let id=c.register_host_class(List).unwrap();
let a=c.host_object(id,1).unwrap();
let b=c.host_object(id,11).unwrap();
let f=c.eval_module(r#"return function(a,b){
let xs=[],s=0,hit=false;
switch(a){case b:hit=true;}
a.forEach((x,i,o)=>xs.push(x+i+(o===a?0:5)));
for(let x of a)s+=x;
return [a===b,a==b,hit,[a].includes(b),[a].indexOf(b),[b].lastIndexOf(a),a=="red",""+a,xs.join(),s,a.map(x=>x*2).join(),a.filter(x=>x%2).join()].join('|');
}"#,"values.js").unwrap();
let r=c.call(f,Val::undefined(),&[a,b]).unwrap_or_else(|e|panic!("{}",c.format_val(e)));
assert_eq!(c.text(r).unwrap(),"true|true|true|true|0|0|true|red|1,3,5|6|2,4,6|1,3");
}).unwrap()
}
#[test]
fn nested() {
    let s = live().shared();
    let h = s.handle();
    let p = h.with(|c| c.pin(Val::num(9.)).unwrap()).unwrap();
    let root = p.root();
    let copy = p.clone();
    drop(p);
    s.with(|c|{
let host=c.local_fn("host",move |ctx,args|{
assert!(h.with(|_|()).is_err());
let n=ctx.with_reentry(||h.with(|c|c.get_root(root).unwrap().as_f64().unwrap()).unwrap());
assert_eq!(n,9.);
ctx.call(args.get(0),Val::undefined(),&[args.get(1)])
}).unwrap();
let f=c.eval_module("return function(host,n){function run(i){return i===0?42:host(run,i-1)}try{return run(n)}catch(e){return e.name}}","nested.js").unwrap();
for n in [200.,2000.]{
let r=c.call(f,Val::undefined(),&[host,Val::num(n)]).unwrap_or_else(|e|panic!("{}",c.format_val(e)));
if n==200.{assert_eq!(r.as_f64(),Some(42.),"{}",c.format_val(r))}else{assert_eq!(c.text(r).unwrap(),"RangeError")}
}
}).unwrap();
    drop(copy);
    s.with(|c| assert!(c.get_root(root).is_none())).unwrap()
}

thread_local!(static FINALIZED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });
struct Counted;
impl HostClass for Counted {
    fn finalize(&self, _: u64) {
        FINALIZED.set(FINALIZED.get() + 1)
    }
}

fn run_loop<'a>(c: &mut HostCtx<'a>, f: Val<'a>, make: Val<'a>, n: usize, collect: bool) {
    if collect {
        c.collect_in_next_call();
    }
    let r = c.call(f, Val::undefined(), &[make, Val::num(n as f64)]).unwrap_or_else(|_| panic!("threw"));
    assert_eq!(c.text(r).unwrap(), format!("{} kept, the text of {}", n / 500, n - 1));
    // Names a context remembered are looked up again.
    let o = c.eval_module("return { length: 7 }", "after.js").unwrap_or_else(|_| panic!("threw"));
    let length = c.get(o, "length").unwrap_or_else(|_| panic!("threw"));
    assert_eq!(length.as_f64(), Some(7.));
}

/// How many of the host objects a long loop makes and drops are gone before it ends. The host pins each until the next.
fn gone_in_a_loop(n: usize, nested: bool, collect: bool) -> usize {
    let s = live().shared();
    let h = s.handle();
    s.with(|c| {
        let class = c.register_host_class(Counted).unwrap();
        let (made, last) = (std::cell::Cell::new(0), std::cell::RefCell::new(None));
        let make = c
            .local_fn("make", move |ctx, _| {
                made.set(made.get() + 1);
                let o = ctx.host_object(class, made.get())?;
                last.replace(ctx.pin(o));
                Ok(o)
            })
            .unwrap();
        let f = c
            .eval_module(
                "return function (make, n) {
                    let kept = [], names = {}, last;
                    for (let i = 0; i < n; i++) {
                        last = { of: make(), text: 'the text of ' + i };
                        if (i % 500 === 0) { kept.push(last); names['name ' + i] = [i]; }
                    }
                    for (const [i, k] of kept.entries())
                        if (k.text !== 'the text of ' + i * 500 || names['name ' + i * 500][0] !== i * 500)
                            return 'lost ' + i;
                    return kept.length + ' kept, ' + last.text;
                }",
                "loop.js",
            )
            .unwrap();
        FINALIZED.set(0);
        if nested {
            let (f, make) = (c.pin(f).unwrap(), c.pin(make).unwrap());
            c.with_reentry(|| {
                h.with(|c| {
                    let (f, make) = (c.get_root(f.root()).unwrap(), c.get_root(make.root()).unwrap());
                    run_loop(c, f, make, n, collect)
                })
                .unwrap()
            });
        } else {
            run_loop(c, f, make, n, collect);
        }
        FINALIZED.get()
    })
    .unwrap()
}

#[test]
fn a_long_call_collects_where_the_host_allows_it() {
    let n = if cfg!(miri) { 1000 } else { 100_000 };
    let gone = gone_in_a_loop(n, false, true);
    assert!(cfg!(miri) || gone > n / 3, "{gone} of {n}");
    assert_eq!(gone_in_a_loop(n, false, false), 0);
    // The entry around it may hold values nothing else does.
    assert_eq!(gone_in_a_loop(n, true, true), 0);
}

#[test]
fn a_host_function_does_not_pass_the_permission_on() {
    let s = live().shared();
    s.with(|c| {
        let class = c.register_host_class(Counted).unwrap();
        let n = if cfg!(miri) { 1000. } else { 100_000. };
        let f = c
            .eval_module("return n => { for (let i = 0; i < n; i++) ({ i, list: [i] }); return n }", "inner.js")
            .unwrap();
        let outer = c
            .local_fn("outer", move |ctx, args| {
                let held = ctx.host_object(class, 1)?;
                ctx.call(args.get(0), Val::undefined(), &[Val::num(n)])?;
                assert_eq!(FINALIZED.get(), 0);
                Ok(held)
            })
            .unwrap();
        FINALIZED.set(0);
        c.collect_in_next_call();
        let r = c.call(outer, Val::undefined(), &[f]).unwrap();
        assert_eq!(c.type_of(r), "object");
        let r = c.call(f, Val::undefined(), &[Val::num(n)]).unwrap();
        assert_eq!((r.as_f64(), FINALIZED.get()), (Some(n), 0));
    })
    .unwrap()
}

fn literal<'a>(c: &mut HostCtx<'a>, t: &LiteralTemplate, fields: &[Result<&str, f64>]) -> Option<Val<'a>> {
    c.instantiate_literal(t, fields, |_, f| match f {
        Ok(s) => LiteralField::Text(s),
        Err(n) => LiteralField::Value(Val::num(*n)),
    })
}

#[test]
fn a_literal_keeps_its_last_short_texts() {
    let mut s = live();
    let template = s.enter(|c| c.literal_template(&["name", "kind", "size"]).unwrap()).unwrap();
    let long = "long ".repeat(100);
    let names = ["App", "App", "Other", "", "\u{f700}mark", "App", long.as_str(), "ünï", "ünï"];
    let made: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let kept = s
                .enter(|c| {
                    let o = literal(c, &template, &[Ok(name), Ok("file"), Err(i as f64)]).unwrap();
                    c.pin(o).unwrap()
                })
                .unwrap();
            s.collect_garbage();
            kept
        })
        .collect();
    s.enter(|c| {
        for (i, (kept, name)) in made.iter().zip(names).enumerate() {
            let o = c.get_root(kept.root()).unwrap();
            let mut text = |k| {
                let v = c.get(o, k).unwrap();
                c.text(v).unwrap().to_string()
            };
            assert_eq!((text("name").as_str(), text("kind").as_str()), (name, "file"));
            assert_eq!(c.get(o, "size").unwrap().as_f64(), Some(i as f64));
        }
        // What a program does to one is not seen in the next.
        let o = c.get_root(made[0].root()).unwrap();
        let f = c.eval_module("return o => { o.name += '!'; o.more = 1; return o.name }", "change.js").unwrap();
        let r = c.call(f, Val::undefined(), &[o]).unwrap();
        assert_eq!(c.text(r).unwrap(), "App!");
        assert!(literal(c, &template, &[Ok("App")]).is_none());
        let next = literal(c, &template, &[Ok("App"), Err(1.), Err(2.)]).unwrap();
        let f = c.eval_module("return o => JSON.stringify(o)", "text.js").unwrap();
        let r = c.call(f, Val::undefined(), &[next]).unwrap();
        assert_eq!(c.text(r).unwrap(), r#"{"name":"App","kind":1,"size":2}"#);
    })
    .unwrap();
}

#[test]
fn pins_know_their_object() {
    let (mut s, mut other) = (live(), live());
    let foreign = other.enter(|c| { let o = c.object(); c.pin(o).unwrap() }).unwrap();
    s.enter(|c| {
        let class = c.register_host_class(List).unwrap();
        let (a, b, h) = (c.object(), c.object(), c.host_object(class, 1).unwrap());
        let text = c.string("text");
        let pins = [a, a, b, h, h, text, text, Val::num(1.)].map(|v| c.pin(v).unwrap());
        let same = |i: usize, j: usize| pins[i].same_object(&pins[j]);
        assert!(same(0, 1) && same(3, 4) && same(0, 0));
        assert!(!same(0, 2) && !same(0, 3) && !same(5, 6) && !same(7, 7) && !pins[0].same_object(&foreign));
        assert_eq!(pins.each_ref().map(|p| p.is_host_object()), [false, false, false, true, true, false, false, false]);
        // Slots of what was let go serve again within one entry, and what is still held stays.
        for i in 0..if cfg!(miri) { 100 } else { 1000 } {
            let o = c.object();
            let p = c.pin(o).unwrap();
            assert!(!p.same_object(&pins[0]) && c.get_root(p.root()).is_some(), "{i}");
        }
        assert!(pins.iter().all(|p| c.get_root(p.root()).is_some()));
    })
    .unwrap();
    // One may go after its session.
    drop((s, other));
    drop(foreign);
}

#[test]
fn a_record_keeps_its_fixed_prefix_private_and_its_values_separate() {
    let mut s = live();
    let template = s.enter(|c| {
        assert!(c.record_template(&["tag", "name"], 3).is_none());
        c.record_template(&["tag", "name"], 1).unwrap()
    }).unwrap();
    s.collect_garbage();
    s.enter(|c| {
        let a = literal(c, &template, &[Err(1.), Ok("one")]).unwrap();
        let b = literal(c, &template, &[Err(2.), Ok("two")]).unwrap();
        let inspect = c.eval_module(r#"return (a,b) => {
            const d = Object.getOwnPropertyDescriptor(a, "tag")
            a.name = "new"
            return [d.value, d.enumerable, d.writable, d.configurable,
                    Object.keys(a), a.name, b.tag, b.name].join("/")
        }"#, "record.js").unwrap();
        let value = c.call(inspect, Val::undefined(), &[a,b]).unwrap();
        assert_eq!(c.text(value).unwrap(), "1/false/false/false/name/new/2/two");
    }).unwrap();
}

#[test]
fn literal_indices_match_ordinary_key_reads_after_loading() {
    let rt = Runtime::make();
    let module = rt.compile_module(r#"
        function indices(x) { return [x[0], x[1], x[7], x[4294967295]] }
        function ordinary(x) { return [x["0"], x["1"], x["7"], x["4294967295"]] }
        function check(x) {
            const a = indices(x), b = ordinary(x)
            for (let i = 0; i < a.length; ++i)
                if (!Object.is(a[i], b[i])) throw new Error("wrong element")
        }
        return function(rounds) {
            let state = 21
            for (let n = 0; n < rounds; ++n) {
                const a = []
                for (let i = 0; i < 9; ++i) {
                    state = (state * 1664525 + 1013904223) >>> 0
                    if (state & 1024) a[i] = state / 1024
                }
                check(a)
                check(new Float32Array(a))
            }
            check("01234567")
            check({0: -0, 1: NaN, 4294967295: 77})
            let calls = 0
            const a = Object.create({ get 1() { ++calls; return this.n } })
            a.n = 42
            check(a)
            if (calls !== 2) return false
            try { indices(null); return false } catch (e) { return e instanceof TypeError }
        }
    "#, "indices.js").unwrap();
    let reloaded = CompiledModule::from_bytes(&module.to_bytes()).unwrap();
    live().enter(|c| {
        let f = c.eval_compiled(&reloaded).unwrap();
        let n = if cfg!(miri) { 2. } else { 256. };
        let r = c.call(f, Val::undefined(), &[Val::num(n)]).unwrap();
        assert_eq!(r.as_bool(), Some(true));
    }).unwrap();
}
