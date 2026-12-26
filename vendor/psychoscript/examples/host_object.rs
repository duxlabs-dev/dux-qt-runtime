//! cargo run --release -p psychoscript --no-default-features --features compiler --example host_object
#[cfg(feature = "compiler")]
fn main() {
    use psychoscript::{Args, HostClass, HostCtx, ProgramOptions, PropKey, Runtime, Val};
    use std::{cell::Cell, time::Instant};
    struct Item {
        width: PropKey,
        value: Cell<f64>,
    }
    impl HostClass for Item {
        fn get<'a>(
            &self,
            _: &mut HostCtx<'a>,
            _: u64,
            key: PropKey,
        ) -> Result<Option<Val<'a>>, Val<'a>> {
            Ok((key == self.width).then(|| Val::num(self.value.get())))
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
            self.value.set(value.as_f64().unwrap());
            Ok(true)
        }
        fn methods(&self) -> &'static [&'static str] {
            &["add"]
        }
        fn call_method<'a>(
            &self,
            _: &mut HostCtx<'a>,
            _: u64,
            _: PropKey,
            args: Args<'a>,
        ) -> Result<Val<'a>, Val<'a>> {
            Ok(Val::num(
                args.get(0).as_f64().unwrap() + args.get(1).as_f64().unwrap(),
            ))
        }
    }
    let rt = Runtime::make();
    let mut session = rt
        .live_session("undefined;", &ProgramOptions::new())
        .unwrap();
    session
        .enter(|ctx| {
            let width = ctx.prop_key("width");
            let class = ctx
                .register_host_class(Item {
                    width,
                    value: Cell::new(1.),
                })
                .unwrap();
            let item = ctx.host_object(class, 1).unwrap();
            const N: usize = 300_000;
            for unroll in [1, 8] {
                ctx.set(item, "width", Val::num(1.)).unwrap();
                for (label, body, expected) in [
                    ("host read", "s+=o.width;", N as f64),
                    ("host write", "o.width=i;", 0.),
                    ("host method", "s+=o.add(1,2);", 3. * N as f64),
                ] {
                    let code = format!(
                        "return function(o,n){{let s=0;for(let i=0;i<n;i++){{{}}}return s;}};",
                        body.repeat(unroll)
                    );
                    let f = ctx.eval_module(&code, "host-bench.js").unwrap();
                    let mut samples = Vec::new();
                    for _ in 0..9 {
                        let start = Instant::now();
                        let out = ctx
                            .call(f, Val::undefined(), &[item, Val::num((N / unroll) as f64)])
                            .unwrap();
                        samples.push(start.elapsed().as_nanos() as f64 / N as f64);
                        assert_eq!(out.as_f64(), Some(expected));
                    }
                    samples.sort_by(f64::total_cmp);
                    println!(
                        "{label} ({unroll} per iteration): {:.2} ns/op (9 × {N}, median)",
                        samples[4]
                    );
                }
                assert_eq!(
                    ctx.get(item, "width").unwrap().as_f64(),
                    Some((N / unroll - 1) as f64)
                );
            }
        })
        .unwrap();
}
#[cfg(not(feature = "compiler"))]
fn main() {
    eprintln!("Enable the compiler feature to run this benchmark.")
}
