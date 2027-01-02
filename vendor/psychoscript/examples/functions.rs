//! cargo run --release --no-default-features --features compiler --example functions
#[cfg(feature = "compiler")]
fn main() {
    use psychoscript::*;
    use std::{hint::black_box, time::Instant};
    struct Scope;
    impl ScopeHost for Scope {
        fn scope_get<'a>(
            &self,
            _: &mut HostCtx<'a>,
            _: u32,
            scope: u64,
            _: u32,
            _: bool,
        ) -> Result<Val<'a>, Val<'a>> {
            Ok(Val::num(black_box(scope) as f64))
        }
        fn scope_set<'a>(
            &self,
            _: &mut HostCtx<'a>,
            _: u32,
            _: u64,
            _: u32,
            _: Val<'a>,
        ) -> Result<(), Val<'a>> {
            Ok(())
        }
    }
    struct Item(PropKey);
    impl HostClass for Item {
        fn get<'a>(
            &self,
            _: &mut HostCtx<'a>,
            _: u64,
            key: PropKey,
        ) -> Result<Option<Val<'a>>, Val<'a>> {
            Ok((key == self.0).then(|| Val::num(1.)))
        }
    }
    fn measure(label: &str, n: usize, mut f: impl FnMut()) {
        let mut samples = [0.; 9];
        for sample in &mut samples {
            let t = Instant::now();
            f();
            *sample = t.elapsed().as_nanos() as f64 / n as f64;
        }
        samples.sort_by(f64::total_cmp);
        println!("{label}: {:.2} ns/op", samples[4])
    }
    let src = "o.width + 1\nlet s=0;for(let i=0;i<100000;i++){s+=width;}return s;\nlet s=0;for(let i=0;i<100000;i++){s+=o;}return s;";
    let specs: Vec<_> = src
        .lines()
        .enumerate()
        .map(|(i, l)| {
            let j = src.find(l).unwrap();
            FunctionSpec {
                params: "o",
                body: if i == 0 {
                    FunctionBody::Expression
                } else {
                    FunctionBody::Statements
                },
                ..FunctionSpec::expression("test", j..j + l.len())
            }
        })
        .collect();
    let set = compile_functions("Bench.qml", src, &specs, |_, _| Resolution::HostSlot(0)).unwrap();
    let mut session = Runtime::make()
        .live_session("undefined;", &ProgramOptions::new())
        .unwrap();
    let (loaded, root) = session
        .enter(|ctx| {
            ctx.set_scope_host(Scope).unwrap();
            let width = ctx.prop_key("width");
            let c = ctx.register_host_class(Item(width)).unwrap();
            let obj = ctx.host_object(c, 1).unwrap();
            let loaded = ctx.load_functions(&set, 0).unwrap();
            for (i, name) in [(1, "scope"), (2, "local")] {
                measure(name, 100000, || {
                    assert_eq!(
                        ctx.call_function(&loaded, i, 1, Val::undefined(), &[Val::num(1.)])
                            .unwrap()
                            .as_f64(),
                        Some(100000.)
                    )
                });
            }
            let f = ctx.function_value(&loaded, 0, 1).unwrap();
            measure("call", 10000, || {
                for _ in 0..10000 {
                    black_box(ctx.call(f, Val::undefined(), &[obj]).unwrap());
                }
            });
            measure("call_function", 10000, || {
                for _ in 0..10000 {
                    black_box(
                        ctx.call_function(&loaded, 0, 1, Val::undefined(), &[obj])
                            .unwrap(),
                    );
                }
            });
            measure("call_function_tracked", 10000, || {
                for _ in 0..10000 {
                    let (value, retained) =
                        ctx.call_function_tracked(&loaded, 0, 1, Val::undefined(), &[obj]);
                    black_box((value.unwrap(), retained));
                }
            });
            (loaded, ctx.root(obj).unwrap())
        })
        .unwrap();
    measure("enter + call_function", 10000, || {
        for _ in 0..10000 {
            session
                .enter(|ctx| {
                    let obj = ctx.get_root(root).unwrap();
                    black_box(
                        ctx.call_function(&loaded, 0, 1, Val::undefined(), &[obj])
                            .unwrap(),
                    );
                })
                .unwrap();
        }
    });
}
#[cfg(not(feature = "compiler"))]
fn main() {}
