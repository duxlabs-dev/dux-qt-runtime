#![cfg(feature = "compiler")]
use psychoscript::*;
fn check(js: &str, expected: &str) {
    let mut s = Runtime::make()
        .live_session("undefined;", &ProgramOptions::new())
        .unwrap();
    let set = compile_functions(
        "Example.qml",
        js,
        &[FunctionSpec {
            body: FunctionBody::Statements,
            ..FunctionSpec::expression("run", 0..js.len())
        }],
        |_, _| Resolution::Global,
    )
    .unwrap();
    let set = CompiledFunctions::from_bytes(&set.to_bytes()).unwrap();
    s.enter(|c| {
        let loaded = c.load_functions(&set, 9).unwrap();
        let v = c
            .call_function(&loaded, 0, 0, Val::undefined(), &[])
            .unwrap_or_else(|e| panic!("{:?}", c.error_info(e)));
        assert_eq!(c.text(v).unwrap(), expected);
    })
    .unwrap();
}
#[test]
fn constructors() {
    check(
        "function F(x){this.x=x} F.prototype.y=2; let B=F.bind(null,5); let o=new B();return [o.x,o.y,o instanceof F,o instanceof B,o.constructor===F,(''+F)==='function F() { [native code] }',isNaN(+F)].join()",
        "5,2,true,true,true,true,true",
    );
}
#[test]
fn sloppy() {
    check(
        "a=4;function f(){'use strict';return this} return [a,globalThis.a,this===globalThis,f()===undefined,(function(){return this})()===this].join()",
        "4,4,true,true,true",
    );
}
#[test]
fn compound_assignment_reads_its_target_first() {
    check(
        "let x=1;x+=x++;let y=1;y+=y+=2;let s='a';s+=(s='b');s+=`${s='c'}d`;return [x,y,s].join()",
        "2,4,abcd",
    );
}
#[test]
fn symbols() {
    check(
        "let s=Symbol('x'),a=Symbol.for('y'),o={[s]:3,[a]:5,x:1},z={...o};return [s!==Symbol('x'),String(s),s.description,Symbol().description===undefined,Symbol.for('y')===a,Symbol.keyFor(a),z[s],Object.keys(o),Object.getOwnPropertySymbols(o).length,JSON.stringify(o),typeof Symbol.match].join('|')",
        r#"true|Symbol(x)|x|true|true|y|3|x|2|{"x":1}|symbol"#,
    );
}
#[test]
fn dynamic() {
    check(
        "let add=new Function('x','return x+1'); return [add(3),(0,eval)('1+2')].join()",
        "4,3",
    );
}
#[test]
fn generic() {
    check(
        "let a={length:2,0:1,1:2};function f(){return Array.prototype.slice.call(arguments,1)}let b=Array.prototype.map.call(a,x=>x*3);Array.prototype.reverse.call(a);Array.prototype.push.call(a,4);return [f(0,2,3),b,Array.prototype.join.call(a),a.length].join()",
        "2,3,3,6,2,1,4,3",
    );
}
#[test]
fn properties() {
    check(
        "let o={a:1,b:2};let s='';for(let k in o){s+=k;delete o.b}o.__proto__={x:4};o.__defineGetter__('y',function(){return this.x});return [s,o.x,o.y,o.__proto__.x,o.__lookupGetter__('y').call(o)].join()",
        "a,4,4,4,4",
    );
}
#[test]
fn classes() {
    check(
        "class A{#x=1;static #y=2;static {let c=3;this.z=c+this.#y} #f(){return this.#x++} run(){this.#x+=3;return [this.#f(),this.#x,#x in this,A.z, Object.getOwnPropertySymbols(this).length].join()}} return new A().run()",
        "4,5,true,5,0",
    )
}
#[test]
fn reflection() {
    check(
        "let a={x:2};let p=new Proxy(a,{get(t,k,r){return Reflect.get(t,k,r)*2},set(t,k,v,r){return Reflect.set(t,k,v+1,r)}});p.x=4;let f=new Proxy((x)=>x+1,{apply(t,o,args){return Reflect.apply(t,o,args)*2}});let r=Proxy.revocable(a,{});r.revoke();let e;try{r.proxy.x}catch(x){e=x.name}return [a.x,p.x,Object.keys(p),'x' in p,Reflect.ownKeys(p),f(3),e,delete p.x,'x' in a].join()",
        "5,10,x,true,x,8,TypeError,true,false",
    );
}
#[test]
fn weak() {
    let mut s = Runtime::make()
        .live_session("undefined;", &ProgramOptions::new())
        .unwrap();
    let root=s.enter(|c|{
 let f=c.eval_module("let result='';let r=new FinalizationRegistry(v=>result+=v);let token={};function make(){let a={},b={};r.register(a,'a');r.register(b,'b',token);r.unregister(token);return new WeakRef(a)}let w=make();return ()=>[w.deref()===undefined,result,typeof r].join()","weak.js").unwrap();
 c.pin(f).unwrap()
 }).unwrap();
    for _ in 0..2 {
        s.collect_garbage();
        s.enter(|_| {}).unwrap();
    }
    s.enter(|c| {
        let f = c.get_root(root.root()).unwrap();
        let v = c.call(f, Val::undefined(), &[]).unwrap();
        assert_eq!(c.text(v).unwrap(), "true,a,object")
    })
    .unwrap()
}
#[test]
fn index_descriptors() {
    check(
        "let a=[3,4],x=5;Object.defineProperty(a,'0',{get(){return x},set(v){x=v},enumerable:true});a[0]=7;Object.defineProperty(a,'1',{value:2,enumerable:false});return [a[0],a[1],x,Object.keys(a),Object.getOwnPropertyDescriptor(a,'0').get()].join()",
        "7,2,7,0,7",
    );
}
#[test]
fn wrappers() {
    check(
        "let n=new Number(4),s=new String('abc'),b=Object(true),a=Object(Symbol('hello'));return [n+1,s[1],s.length,s.toString(),b.valueOf(),String(a.valueOf()),JSON.stringify(n),typeof (function(){return this}).call(4)].join()",
        "5,b,3,abc,true,Symbol(hello),4,object",
    );
}
#[test]
fn derived() {
    check(
        "function F(x){this.x=x}class B extends F{}let b=new B(3);let c=Reflect.construct(F,[4],B);return [b instanceof B,b instanceof F,b.x,c.x,c instanceof B].join()",
        "true,true,3,4,true",
    );
}
#[test]
fn typed_shared() {
    check(
        "let p=Object.getPrototypeOf(Uint8Array.prototype);let g=Object.getOwnPropertyDescriptor(p,'byteLength').get;let a=new Uint16Array(2);return [g.call(a),p===Object.getPrototypeOf(Uint16Array.prototype),Object.getPrototypeOf(Uint8Array)===Object.getPrototypeOf(Uint16Array)].join()",
        "4,true,true",
    );
}
#[test]
fn prototypes() {
    check(
        "function F(){this.f=new.target}let o={__proto__:null,x:1};return [new F().f===F,Object.getPrototypeOf(o)===null,globalThis.Math===Math,Object.getOwnPropertyDescriptor(F,'prototype').enumerable].join()",
        "true,true,true,false",
    );
}
#[test]
fn new_target_is_the_constructed_class() {
    check(
        "class A{constructor(){this.t=new.target}}class B extends A{}class C extends B{constructor(...a){super(...a);this.own=(()=>new.target)()}}function F(){this.t=new.target}let c=new C(1,2);return [new A().t===A,new B().t===B,c.t===C,c.own===C,Reflect.construct(A,[],F).t===F,Reflect.construct(F,[1,2],A).t===A,new (F.bind(null,1))().t===F].join()",
        "true,true,true,true,true,true,true",
    );
}
#[test]
fn new_target_in_arrows() {
    check(
        "function F(a=(()=>new.target)()){this.a=a;this.read=()=>()=>new.target}class A{constructor(){this.read=()=>()=>new.target}}class B extends A{constructor(){super((()=>new.target)())}}let f=new F();F();return [f.a===F,f.read()()===F,new A().read()()===A,new B().read()()===B,(function(){return (()=>new.target)()})()].join()",
        "true,true,true,true,",
    );
}
#[test]
fn new_target_outside_of_constructors() {
    check(
        "function plain(){return new.target}function F(){class In{x=new.target;y=(()=>new.target)();static z=new.target;[new.target.name]=1}this.i=new In();this.z=In.z;this.plain=plain();this.method={read(){return new.target}}.read();this.mapped=[1,2].map(plain)}let f=new F();return JSON.stringify([f.i.x,f.i.y,f.z,f.i.F,f.plain,f.method,f.mapped].map(v=>v===undefined?'none':v))",
        "[\"none\",\"none\",\"none\",1,\"none\",\"none\",[null,null]]",
    );
}
#[test]
fn traps() {
    check(
        "let o={};Object.defineProperty(o,'x',{value:3});let p=new Proxy(o,{get(){return 4}});let e;try{p.x}catch(x){e=x.name}return [Object.hasOwn(p,'x'),e,4 instanceof {[Symbol.hasInstance](x){return x===4}},Array.prototype.map.call({get 0(){return 5},length:1},x=>x*2)].join()",
        "true,TypeError,true,10",
    );
}
#[test]
fn mapped_arguments() {
    check(
        "function f(x,y){arguments[0]=5;y=9;const a=Array.prototype.slice.call(arguments); delete arguments[1];y=0;return [x,a,arguments[1]===undefined,arguments.callee===f,[...arguments][0]].join()}return f(1,2)",
        "5,5,9,true,true,5",
    );
    check(
        "function f(x){'use strict'; arguments[0]=5;try{arguments.callee}catch(e){return [x,e.name].join()}}return f(1)",
        "1,TypeError",
    );
    check(
        "function f(x){return [arguments,v=>x=v]}let [args,write]=f(1);write(8);return String(args[0])",
        "8",
    );
}
#[test]
fn sloppy_global_is_a_property() {
    check(
        "x=1; globalThis.x++; (function(){'use strict'; x++})();let old=x;delete globalThis.x;return [old,typeof x].join()",
        "3,undefined",
    );
}

#[test]
fn reflect_uses_receiver_and_live_argument_getters() {
    check(
        "let base={x:1},o={};let ok=Reflect.set(base,'x',2,o);let p=new Proxy(o,{});p.y=3;let y=Reflect.apply(Math.max,null,{get length(){return 1},get 0(){return 7}});return [ok,base.x,o.x,o.y,y,Reflect.set(o,'x',5,0)].join()",
        "true,1,2,3,7,false",
    );
}

#[test]
fn sloppy_writes_and_deletes() {
    check(
        r#"
        const o = Object.freeze({a:1}), g = {get x(){return 4}};
        const q = Object.defineProperty({}, "z", {value:1});
        let calls = 0, key = {toString(){ calls++; return "a" }};
        let result = (o.a = 2);
        o.b = 3;
        o[key] += 1;
        g.x = 5;
        q.z = 3; q.z += 1; q.z++;
        const s = "abc";
        s.length = 1; s[0] = "x"; s.foo = 1; (5).foo = 1;
        const f = function nm(){nm=3;return typeof nm};
        return [result,o.a,o.b,delete o.a,delete o[key],calls,g.x,q.z,s,s.foo,(5).foo,f()].join("|")
        "#,
        "2|1||false|false|2|4|1|abc|||number",
    );
}

#[test]
fn strict_writes_and_deletes() {
    check(
        r#"
        const o = Object.freeze({a:1}), g = {get x(){return 4}};
        function strict() {
            "use strict";
            return [() => o.a=2, () => o.b=3, () => delete o.a, () => g.x=5,
                () => "abc"[0]="x", () => (5).foo=1, () => o[{toString(){return "a"}}]=9];
        }
        let count=0;
        for (const f of strict()) {
            try { f() } catch (e) { if(e.name==="TypeError") count++ }
        }
        o.a=9;
        return [count,o.a].join()
        "#,
        "7,1",
    );
}

#[test]
fn sloppy_writes_preserve_exceptions_and_effects() {
    check(
        r#"
        let seen = 0, caught = 0;
        const o = {set p(x){seen+=x; throw new TypeError("from setter")}};
        Object.freeze(o);
        try { o.p = 5 } catch (e) { if(e.message==="from setter") caught++ }
        try { null.x = 1 } catch (e) { caught++ }
        try { undefined[0] = 1 } catch (e) { caught++ }
        try { o[{toString(){seen++;throw 1}}] = 3 } catch (e) { caught++ }
        try { Object.freeze([1]).push(2) } catch (e) { caught++ }
        const a=Object.freeze([1]); a[0]=2;
        return [seen,caught,a[0]].join()
        "#,
        "6,5,1",
    );
}

#[test]
fn dates_compare_and_subtract_as_their_times() {
    check(
        r#"
        const a = new Date(1000), b = new Date(4000), bad = new Date(NaN);
        const ops = (x, y) => [x < y, x <= y, x > y, x >= y, x - y, x * y, y / x, y % x, x == y, x === y].join();
        const out = [ops(a, b), ops(b, b), ops(a, 4000), ops(9, b), ops(a, bad), typeof (a + b), a + 1 === String(a) + "1"];
        let left = b;
        left -= a;
        let n = 0;
        for (let i = 3998; i < b; i++) n++;
        out.push(left, n);
        // Another conversion of its own, of a kind of date, or of all of them.
        const own = new Date(5);
        own.valueOf = () => 70;
        const keyed = new Date(5);
        keyed[Symbol.toPrimitive] = hint => hint === "number" ? 80 : "k";
        class Late extends Date { valueOf() { return 90 } }
        out.push(own - 1, keyed - 1, new Late(5) - 1, new Late(5) < 6);
        const kept = Date.prototype.valueOf;
        Date.prototype.valueOf = function () { return -kept.call(this) };
        out.push(a - 0, a < b);
        Date.prototype.valueOf = kept;
        out.push(a - 0);
        Date.prototype[Symbol.toPrimitive] = () => 3;
        out.push(a - 0);
        delete Date.prototype[Symbol.toPrimitive];
        Object.prototype[Symbol.toPrimitive] = () => 4;
        out.push(a - 0);
        delete Object.prototype[Symbol.toPrimitive];
        Object.defineProperty(Date.prototype, "valueOf", {get() { return () => 6 }, configurable: true});
        out.push(a - 0);
        Object.defineProperty(Date.prototype, "valueOf", {value: kept, configurable: true, writable: true});
        out.push(a - b);
        return out.join(" ")
        "#,
        "true,true,false,false,-3000,4000000,4,0,false,false false,true,false,true,0,16000000,1,0,true,true \
         true,true,false,false,-3000,4000000,4,0,false,false true,true,false,false,-3991,36000,444.44444444444446,4,false,false \
         false,false,false,false,NaN,NaN,NaN,NaN,false,false string true 3000 2 69 79 89 false -1000 false 1000 3 4 6 -3000",
    );
}

#[test]
fn refused_deletes_in_builtins() {
    check(
        "let p=new Proxy({x:1,y:2},{deleteProperty(){return false}});let r=JSON.parse('{\"a\":1,\"b\":2}',function(k,v){if(k==='a')this.b=p;if(k==='b')Object.freeze(this);return k==='x'||k==='b'?undefined:v});return [JSON.stringify(r),r.b===p].join('|')",
        r#"{"a":1,"b":{"x":1,"y":2}}|true"#,
    );
}
#[test]
fn concat_of_a_revoked_proxy() {
    check(
        "let {proxy,revoke}=Proxy.revocable([1],{});revoke();try{return [].concat.call(proxy)}catch(e){return e.name}",
        "TypeError",
    );
}

#[test]
fn a_symbol_of_the_program_is_named_in_errors() {
    check(
        "try{(function(){'use strict';Symbol('x').y=1})()}catch(e){return e.message}",
        "Cannot create property 'y' on symbol 'Symbol(x)'.",
    );
}
