#![cfg(feature = "compiler")]
use psychoscript::*;
use std::cell::RefCell;

struct Sequence(RefCell<Vec<f64>>);
impl HostClass for Sequence {
    fn parent(&self) -> Parent {
        Parent::Array
    }
    fn get<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        _: u64,
        k: PropKey,
    ) -> Result<Option<Val<'a>>, Val<'a>> {
        Ok((ctx.prop_name(k).as_deref() == Some("length"))
            .then(|| Val::num(self.0.borrow().len() as f64)))
    }
    fn set<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        _: u64,
        k: PropKey,
        v: Val<'a>,
    ) -> Result<bool, Val<'a>> {
        if ctx.prop_name(k).as_deref() != Some("length") {
            return Ok(false);
        }
        self.0.borrow_mut().resize(v.as_f64().unwrap() as usize, 0.);
        Ok(true)
    }
    fn get_index<'a>(
        &self,
        _: &mut HostCtx<'a>,
        _: u64,
        i: u32,
    ) -> Result<Option<Val<'a>>, Val<'a>> {
        Ok(self.0.borrow().get(i as usize).copied().map(Val::num))
    }
    fn set_index<'a>(
        &self,
        _: &mut HostCtx<'a>,
        _: u64,
        i: u32,
        v: Val<'a>,
    ) -> Result<bool, Val<'a>> {
        let mut a = self.0.borrow_mut();
        let i = i as usize;
        if i >= a.len() {
            a.resize(i + 1, 0.);
        }
        a[i] = v.as_f64().unwrap();
        Ok(true)
    }
}

fn check(source: &str, expected: &str) {
    let f = compile_functions(
        "Test.qml",
        source,
        &[FunctionSpec {
            params: "a",
            body: FunctionBody::Statements,
            ..FunctionSpec::expression("handler", 0..source.len())
        }],
        |_, _| Resolution::Global,
    )
    .unwrap();
    let mut live = Runtime::make()
        .clock(FixedClock::utc(0.))
        .live_session("undefined;", &ProgramOptions::new())
        .unwrap();
    live.enter(|ctx| {
        let c = ctx
            .register_host_class(Sequence(RefCell::new(vec![3., 1., 4., 1.])))
            .unwrap();
        let a = ctx.host_object(c, 1).unwrap();
        let loaded = ctx.load_functions(&f, 0).unwrap();
        let v = ctx
            .call_function(&loaded, 0, 55, Val::undefined(), &[a])
            .unwrap_or_else(|e| panic!("{:?}", ctx.error_info(e)));
        assert_eq!(ctx.text(v).unwrap(), expected, "{source}");
    })
    .unwrap();
}
#[test]
fn list_methods() {
    check(
        "return [Array.isArray(a),a instanceof Array,a.join(':'),String(a),a.toString(),a.indexOf(1),a.lastIndexOf(1),a.includes(4),a.at(-2),a.slice(-2),a.concat([7,8]),a.flat(),JSON.stringify(a)].join('|')",
        "false|true|3:1:4:1|3,1,4,1|3,1,4,1|1|3|true|4|4,1|3,1,4,1,7,8|3,1,4,1|[3,1,4,1]",
    );
    check(
        "let n=a.push(5,6),p=a.pop();return [n,p,a,a.length].join('|')",
        "6|6|3,1,4,1,5|5",
    );
    check(
        "let p=a.shift(),n=a.unshift(4,7);return [p,n,a].join('|')",
        "3|5|4,7,1,4,1",
    );
    check(
        "let x=a.splice(1,2,9,8,7),y=a.splice(-3,2);return [x,y,a].join('|')",
        "1,4|8,7|3,9,1",
    );
    check(
        "return [a.fill(7,1,3)===a,a.copyWithin(0,2)===a,a].join('|')",
        "true|true|7,1,7,1",
    );
    check(
        "return [a.sort((x,y)=>x-y)===a,a.reverse()===a,a].join('|')",
        "true|true|4,3,1,1",
    );
    check(
        "let s=0;for(const v of a)s+=v;return [[...a],s,Array.from(a),[...a.keys()],[...a.entries()],a.reduce((s,x,i,l)=>l===a?s+x:-99,0),a.reduceRight((s,x)=>s-x),a.flatMap((x,i,l)=>l===a?[x,x]:[])].join('|')",
        "3,1,4,1|9|3,1,4,1|0,1,2,3|0,3,1,1,2,4,3,1|9|-7|3,3,1,1,4,4,1,1",
    );
    check(
        "a.length=5;a[7]=10;return JSON.stringify(a)",
        "[3,1,4,1,0,0,0,10]",
    );
    // What comparators give, how often they are asked and in which order.
    check(
        "const r=[],t=[];const all=[];for(let i=0;i<60;i++)all.push({k:i*37%11,i:i});for(const c of [(x,y)=>x.k-y.k,(x,y)=>y.k-x.k,(x,y)=>x.k<y.k,(x,y)=>0,(x,y)=>NaN,(x,y)=>String(x.k-y.k),(x,y)=>({valueOf(){return x.k-y.k}}),()=>undefined]){let n=0;const b=all.slice().sort((x,y)=>{n++;return c(x,y)});r.push(n,b.map(x=>x.i).join())}for(let n=0;n<6;n++){const b=all.slice(0,n);b.sort((x,y)=>{t.push(x.i+'-'+y.i);return y.i-x.i});t.push(b.length)}r.push(t.join());let z=0;const q=all.slice(0,20);try{q.sort((x,y)=>{if(++z===30)throw new Error('stop');return x.k-y.k})}catch(e){r.push(e.message,z)}return JSON.stringify(r)",
        r#"[336,"11,55,22,33,0,44,14,47,36,25,58,3,39,28,17,50,6,20,31,53,9,42,34,56,1,12,45,23,48,37,59,4,26,15,18,51,40,7,29,32,43,10,54,21,13,46,35,57,2,24,27,5,49,16,38,41,8,30,19,52",340,"41,8,52,30,19,38,49,16,27,5,35,13,46,2,57,24,21,10,32,43,54,29,18,7,40,51,48,37,59,4,15,26,23,12,45,56,1,34,42,31,9,53,20,6,50,28,17,39,36,25,14,58,47,3,0,33,55,11,44,22",308,"39,59,40,42,43,41,38,31,32,37,33,35,36,34,44,54,45,55,57,58,56,53,46,47,52,48,50,51,49,30,8,29,9,11,12,10,7,0,1,6,2,4,5,3,13,23,24,14,25,27,28,26,22,15,16,21,17,19,20,18",308,"39,59,40,42,43,41,38,31,32,37,33,35,36,34,44,54,45,55,57,58,56,53,46,47,52,48,50,51,49,30,8,29,9,11,12,10,7,0,1,6,2,4,5,3,13,23,24,14,25,27,28,26,22,15,16,21,17,19,20,18",308,"39,59,40,42,43,41,38,31,32,37,33,35,36,34,44,54,45,55,57,58,56,53,46,47,52,48,50,51,49,30,8,29,9,11,12,10,7,0,1,6,2,4,5,3,13,23,24,14,25,27,28,26,22,15,16,21,17,19,20,18",336,"11,55,22,33,0,44,14,47,36,25,58,3,39,28,17,50,6,20,31,53,9,42,34,56,1,12,45,23,48,37,59,4,26,15,18,51,40,7,29,32,43,10,54,21,13,46,35,57,2,24,27,5,49,16,38,41,8,30,19,52",336,"11,55,22,33,0,44,14,47,36,25,58,3,39,28,17,50,6,20,31,53,9,42,34,56,1,12,45,23,48,37,59,4,26,15,18,51,40,7,29,32,43,10,54,21,13,46,35,57,2,24,27,5,49,16,38,41,8,30,19,52",308,"39,59,40,42,43,41,38,31,32,37,33,35,36,34,44,54,45,55,57,58,56,53,46,47,52,48,50,51,49,30,8,29,9,11,12,10,7,0,1,6,2,4,5,3,13,23,24,14,25,27,28,26,22,15,16,21,17,19,20,18","0,1,1-0,2,2-0,1-2,0-1,3,3-0,2-3,0-2,3-2,1-2,2-0,1-2,1-0,4,4-0,2-4,0-2,4-2,1-2,2-3,0-2,3-4,0-1,5","stop",30]"#,
    );
}

#[test]
fn property_writes() {
    check(
        "const r=[],o={x:1,y:'a'},fr=Object.freeze({x:1}),ro=Object.defineProperty({},'x',{value:5,enumerable:true}),g={get x(){r.push('g');return 7},set x(v){r.push('s'+v)}},kid=Object.create(o),arr=[1,2,3];arr.x=1;const inc=q=>{q.x++;return q.x},add=(q,v)=>{q.x+=v;return q.x},put=(q,v)=>(q.x=v);for(const q of [o,fr,ro,g,kid,arr,{},{y:1,x:'2'},{x:null},{x:{valueOf(){return 4}}},o,function(){}])for(const f of [inc,q=>add(q,2),q=>add(q,'b'),q=>put(q,9),q=>put(q,o)])try{const v=f(q);r.push(v===o?'o':String(v))}catch(e){r.push(e.name)}const b=[1,2,3];b[1]=5;b[5]=1;b['2']=7;const last=(b[0]=4);for(let i=0;i<8;i++)b[i]=i;r.push(b,last,Object.keys(kid),o.y);return JSON.stringify(r)",
        r#"["2","4","4b","9","o","1","1","1","9","o","5","5","5","9","o","g","s8","g","7","g","s9","g","7","g","s7b","g","7","s9","9","s[object Object]","o","NaN","NaN","NaNb","9","o","2","4","4b","9","o","NaN","NaN","NaNb","9","o","3","5","5b","9","o","1","3","3b","9","o","5","7","7b","9","o","NaN","NaN","NaNb","9","o","NaN","NaN","NaNb","9","o",[0,1,2,3,4,5,6,7],4,["x"],"a"]"#,
    );
}

#[test]
fn bound_callbacks() {
    check(
        "const r=[],l=[4,3,2,1,7,6],f=function(tag,v){r.push(tag+v+this.q);return v>2},b=f.bind({q:'q'},'t');l.forEach(b);l.map(b);l.filter(b);l.some(b);l.reduce(b);const s=l.slice().sort(function(tag,a,b){if(tag!==9||this.q!==1)r.push('lost');return a-b}.bind({q:1},9));return JSON.stringify([r.join(),s])",
        r#"["t4q,t3q,t2q,t1q,t7q,t6q,t4q,t3q,t2q,t1q,t7q,t6q,t4q,t3q,t2q,t1q,t7q,t6q,t4q,t4q,ttrueq,tfalseq,tfalseq,tfalseq",[1,2,3,4,6,7]]"#,
    );
}

#[test]
fn replaced_methods() {
    check(
        "const p=Date.prototype,orig=p.valueOf,r=[];p.toString=()=>'42';const f=(p,d,z)=>{const before=d-z;p.valueOf=0;return [before,d-z]};for(let i=0;i<3;i++){r.push(f(p,new Date(7),0));p.valueOf=orig}const q={x:0,size(){return 9}},m=Object.setPrototypeOf(new Map(),q),g=o=>{try{return o.size()}catch(e){return e.name}};r.push(g(m),g(Object.create(q)),g(m));return JSON.stringify(r)",
        r#"[[7,42],[7,42],[7,42],"TypeError",9,"TypeError"]"#,
    );
}

#[test]
fn conditions_and_elements() {
    check(
        "const r=[],t=(n,v)=>{r.push(n);return v},V=[0,1,'',NaN,null,'x'];for(const a of V)for(const b of V){if(t('a',a)&&t('b',b))r.push(1);else r.push(0);if(t('a',a)||!t('b',b))r.push(2);if(!(t('a',a)&&b)&&!(a||t('c',b)))r.push(3);r.push((a||b)&&(b||a)?'y':'n',!(a&&b)||b?'y':'n',!!a&&!b?'y':'n')}let i=0;while(i<9&&!(i>3&&i%2===1)||i===5)i++;r.push(i);for(i=0;i<9&&(i<3||t('o',i<5));i++);r.push(i);for(let k=-7;k<8;k+=2.5)r.push(k%3===0,String(k%3));r.push(1/(-0%3),7%4,2147483648%7,-3%3===0,9%3);const o=[1,2],u=null,w=undefined;for(const f of [()=>{o[1+1]=5},()=>{o['x'+1]=i},()=>{u[i+1]=1},()=>{w['a']=1},()=>{u[{toString(){r.push('no');return 'k'}}]=1},()=>{o[i*-1]=2},()=>{'abc'[1+0]=2}])try{f();r.push('ok')}catch(e){r.push(e.name,e.message)}r.push(o.length,Object.keys(o).join());return JSON.stringify(r)",
        r#"["a",0,"a","b",2,"a","c",3,"n","y","n","a",0,"a","b","a","c","y","y","n","a",0,"a","b",2,"a","c",3,"n","y","n","a",0,"a","b",2,"a","c",3,"n","y","n","a",0,"a","b",2,"a","c",3,"n","y","n","a",0,"a","b","a","c","y","y","n","a","b",0,"a",2,"a","y","y","y","a","b",1,"a",2,"a","y","y","n","a","b",0,"a",2,"a","y","y","y","a","b",0,"a",2,"a","y","y","y","a","b",0,"a",2,"a","y","y","y","a","b",1,"a",2,"a","y","y","n","a",0,"a","b",2,"a","c",3,"n","y","n","a",0,"a","b","a","c","y","y","n","a",0,"a","b",2,"a","c",3,"n","y","n","a",0,"a","b",2,"a","c",3,"n","y","n","a",0,"a","b",2,"a","c",3,"n","y","n","a",0,"a","b","a","c","y","y","n","a",0,"a","b",2,"a","c",3,"n","y","n","a",0,"a","b","a","c","y","y","n","a",0,"a","b",2,"a","c",3,"n","y","n","a",0,"a","b",2,"a","c",3,"n","y","n","a",0,"a","b",2,"a","c",3,"n","y","n","a",0,"a","b","a","c","y","y","n","a",0,"a","b",2,"a","c",3,"n","y","n","a",0,"a","b","a","c","y","y","n","a",0,"a","b",2,"a","c",3,"n","y","n","a",0,"a","b",2,"a","c",3,"n","y","n","a",0,"a","b",2,"a","c",3,"n","y","n","a",0,"a","b","a","c","y","y","n","a","b",0,"a",2,"a","y","y","y","a","b",1,"a",2,"a","y","y","n","a","b",0,"a",2,"a","y","y","y","a","b",0,"a",2,"a","y","y","y","a","b",0,"a",2,"a","y","y","y","a","b",1,"a",2,"a","y","y","n",7,"o","o","o",5,false,"-1",false,"-1.5",false,"-2",false,"0.5",true,"0",false,"2.5",null,3,2,true,0,"ok","ok","TypeError","Value is null and could not be converted to an object","TypeError","Value is undefined and could not be converted to an object","TypeError","Value is null and could not be converted to an object","ok","ok",3,"0,1,2,x1,-5"]"#,
    );
}

#[test]
fn error_prototype_locations() {
    check(
        "\nfunction fail(){throw new TypeError('oops')}\ntry{fail()}catch(e){let d=Object.getOwnPropertyDescriptor(Error.prototype,'lineNumber');return [e.fileName,e.lineNumber,e.columnNumber>0,typeof d.get,d.enumerable,Object.hasOwn(e,'lineNumber')].join()}",
        "Test.qml,2,true,function,false,false",
    );
    check(
        "\ntry{missing}catch(e){return [e.fileName,e.lineNumber].join()}",
        "Test.qml,2",
    );
}

#[test]
fn dates_and_cycles() {
    check(
        "const d=new Date(Date.UTC(2020,0,2));return [String(d),d.toISOString(),new Date(NaN).toString()].join('|')",
        "Thu Jan 2 00:00:00 2020 GMT|2020-01-02T00:00:00.000Z|Invalid Date",
    );
    check(
        "const x=[1];x.push(x);try{JSON.stringify(x)}catch(e){return String(e)}",
        "TypeError: Cannot convert circular structure to JSON",
    );
}

#[test]
fn one_job_per_event() {
    let mut live = Runtime::make()
        .live_session("undefined;", &ProgramOptions::new())
        .unwrap();
    live.set_auto_drain_jobs(false);
    let value=live.enter(|ctx|{
        let f=ctx.eval_module("let log='';Promise.resolve().then(()=>{log+='A';Promise.resolve().then(()=>log+='C')});new Promise(r=>{log+='E';r()}).then(()=>log+='B');log+='!';return ()=>log","jobs.js").unwrap();
        ctx.pin(f).unwrap()
    }).unwrap();
    let read = |live: &mut LiveSession| {
        live.enter(|ctx| {
            let f = ctx.get_root(value.root()).unwrap();
            let v = ctx.call(f, Val::undefined(), &[]).unwrap();
            ctx.text(v).unwrap().into_owned()
        })
        .unwrap()
    };
    assert_eq!(read(&mut live), "E!");
    for expected in ["E!A", "E!AB", "E!ABC"] {
        assert!(live.has_jobs());
        live.collect_garbage();
        assert!(live.run_job());
        assert_eq!(read(&mut live), expected);
    }
    assert!(!live.has_jobs());
    assert!(!live.run_job());
}
#[test]
fn shared_jobs() {
    let shared = Runtime::make()
        .live_session("undefined;", &ProgramOptions::new())
        .unwrap()
        .shared();
    shared.set_auto_drain_jobs(false).unwrap();
    shared
        .with(|ctx| {
            ctx.eval_module(
                "Promise.resolve().then(()=>1).then(()=>2);return 1",
                "shared.js",
            )
            .unwrap();
        })
        .unwrap();
    assert!(shared.has_jobs());
    assert!(shared.run_job());
    assert!(shared.has_jobs());
    assert!(shared.run_job());
    assert!(!shared.has_jobs());
}
#[test]
fn date_offset() {
    for (offset, expected) in [
        (-300, "Wed Jan 1 19:00:00 2020 GMT-0500"),
        (345, "Thu Jan 2 05:45:00 2020 GMT+0545"),
    ] {
        let mut live = Runtime::make()
            .clock(FixedClock::with_offset(0., offset as f64 * 60000., "local"))
            .live_session("undefined;", &ProgramOptions::new())
            .unwrap();
        live.enter(|ctx| {
            let v = ctx
                .eval_module("return new Date(Date.UTC(2020,0,2)).toString()", "date.js")
                .unwrap();
            assert_eq!(ctx.text(v).unwrap(), expected);
        })
        .unwrap();
    }
}

#[test]
fn direct_eval() {
    check("let n=2; let code='n+1';return String(eval(code))", "3");
    check(
        "let n=2;const g=eval('n+=3;()=>++n');return [n,g(),n].join()",
        "5,6,6",
    );
    check("let n=2;return (()=>eval('n+1'))().toString()", "3");
    check("let n=2;return (0,eval)('typeof n')", "undefined");
}

#[test]
fn host_type_name() {
    struct Type;
    impl HostClass for Type {
        fn has_instance<'a>(
            &self,
            ctx: &mut HostCtx<'a>,
            handle: u64,
            value: Val<'a>,
        ) -> Option<Result<bool, Val<'a>>> {
            assert_eq!(handle, 42);
            if value.is_undefined() {
                return Some(Err(ctx.error("type lookup failed")));
            }
            if value.as_f64() == Some(-1.) {
                return None;
            }
            Some(Ok(ctx.as_host_object(value).is_some_and(|(_, h)| h == 17)))
        }
    }
    let src = "function(T, obj) {let a = [typeof T, obj instanceof T, null instanceof T, {} instanceof T]; try { undefined instanceof T } catch(e){a.push(e.message)} try { -1 instanceof T } catch(e){a.push(e.name)} return a.join()}";
    let f = compile_functions(
        "Type.qml",
        src,
        &[FunctionSpec {
            body: FunctionBody::Function,
            ..FunctionSpec::expression("test", 0..src.len())
        }],
        |_, _| Resolution::Global,
    )
    .unwrap();
    Runtime::make()
        .live_session("undefined;", &ProgramOptions::new())
        .unwrap()
        .enter(|ctx| {
            let class = ctx.register_host_class(Type).unwrap();
            let t = ctx.host_object(class, 42).unwrap();
            let object = ctx.host_object(class, 17).unwrap();
            let set = ctx.load_functions(&f, 0).unwrap();
            let result = ctx
                .call_function(&set, 0, 0, Val::undefined(), &[t, object])
                .unwrap_or_else(|v| panic!("{:?}", ctx.error_info(v)));
            assert_eq!(
                ctx.text(result).unwrap(),
                "object,true,false,false,type lookup failed,TypeError"
            );
        })
        .unwrap();
}

#[test]
fn qt_failure_messages() {
    check(
        r#"
    let u, v=null, o={}, k="x";
    function probe(f){try{f()}catch(e){return e.name+" "+e.message}}
    return [probe(()=>u.x),probe(()=>v.x),probe(()=>u[k]),probe(()=>v[3]),
        probe(()=>{u.x=1}),probe(()=>{v[k]=1}),probe(()=>{u[k]+=1}),
        probe(()=>o.f()),probe(()=>o["f"]()),probe(()=>({f:3}).f()),
        probe(()=>({})["a.b"]()),probe(()=>o[k]()),probe(()=>[].f()),
        probe(()=>({toString(){return "custom"}}).f()),
        probe(()=>v()),probe(()=>u.x()),probe(()=>v['x']()),probe(()=>x),
        probe(()=>new o.f())].join("\n")
    "#,
        "TypeError Cannot read property 'x' of undefined
TypeError Cannot read property 'x' of null
TypeError Cannot read property 'x' of undefined
TypeError Cannot read property '3' of null
TypeError Value is undefined and could not be converted to an object
TypeError Value is null and could not be converted to an object
TypeError Cannot read property 'x' of undefined
TypeError Property 'f' of object [object Object] is not a function
TypeError Property 'f' of object [object Object] is not a function
TypeError Property 'f' of object [object Object] is not a function
TypeError Property 'a.b' of object [object Object] is not a function
TypeError undefined is not a function
TypeError Property 'f' of object  is not a function
TypeError Property 'f' of object custom is not a function
TypeError null is not a function
TypeError Cannot call method 'x' of undefined
TypeError Cannot call method 'x' of null
ReferenceError x is not defined
TypeError Type error",
    );
}

#[test]
fn list_copies_and_predicates() {
    check(
        "return [a.toReversed(),a.toSorted(),a.toSpliced(1,2,7),a.with(-2,5),a,a.toLocaleString(),[...a.values()]].join('|')",
        "1,4,1,3|1,1,3,4|3,7,1|3,1,5,1|3,1,4,1|3,1,4,1|3,1,4,1",
    );
    check(
        "let s=0;a.forEach((x,i,l)=>s+=l===a?x:-1);return [s,a.map((v,i,l)=>l===a?v+i:-1),a.filter(v=>v>1),a.find(v=>v>1),a.findIndex(v=>v===1),a.findLast(v=>v>1),a.findLastIndex(v=>v===1),a.every(v=>v>0),a.some(v=>v<0)].join('|')",
        "9|3,2,6,4|3,4|3|1|4|3|true|false",
    );
}
