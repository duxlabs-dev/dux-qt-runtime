//! What the short loop (`src/vm/hot.rs`) and the built-ins called straight from it have to get right: what a program
//! changes while a loop runs, array callbacks run again in their frame, copies of records, short replacements. The
//! expected values are what Qt 6.12.1's engine gives, apart from the ones marked.

#![cfg(feature = "compiler")]

use psychoscript::Runtime;

/// A function's body, and its result as JSON.
const CASES: &[(&str, &str)] = &[
    (
        "const r=[];for(const v of [1,NaN,-Infinity,'2','x',null,undefined,{valueOf(){return 3}}])r.push(isFinite(v),isNaN(v));r.push(isFinite(),isNaN());const f=isFinite;r.push(f(1,NaN),typeof f(0));try{isNaN(Symbol())}catch(e){r.push(e.name)}return r",
        r#"[true,false,false,true,false,false,true,false,false,true,true,false,false,true,true,false,false,true,true,"boolean","TypeError"]"#,
    ),
    (
        "const a=new Float64Array(3),b=new Uint8Array(2);for(let i=0;i<4;i++){a[i]+=i+.5;a['1']-=1;a[i%2]++;b[0]+=200}return [[...a],[...b],a[3],Object.keys(a)]",
        r#"[[2.5,-0.5,2.5],[32,0],null,["0","1","2"]]"#,
    ),
    // A call finds nothing of the calls before it in what it isn't given or hasn't set.
    (
        "const r=[],full=(a,b,c)=>{const x=a+1,y=b+1,z=c+1;return x+y+z},bare=function(a,b,c){var x,y,z;return [a,b,c,x,y,z,arguments.length]},o={k:7,m(a){const f=b=>this.k+a+(b===undefined?100:b);return f()+f(1,2,3)}},down=n=>{let t;if(n===0)throw new Error('end');try{t=n;down(n-1)}finally{r.push(t)}return t},sum=(n,...m)=>n?sum(n-1,n,...m):m.length;for(let i=0;i<3;i++){r.push(full(1,2,3),bare(),bare(1,2,3,4),o.m(i));try{down(3)}catch(e){r.push(e.message,bare(i))}r.push(sum(5),[3,1,2].sort((a,b)=>full(a,0,0)-full(b,0,0)))}return r",
        r#"[9,[null,null,null,null,null,null,0],[1,2,3,null,null,null,4],115,1,2,3,"end",[0,null,null,null,null,null,1],5,[1,2,3],9,[null,null,null,null,null,null,0],[1,2,3,null,null,null,4],117,1,2,3,"end",[1,null,null,null,null,null,1],5,[1,2,3],9,[null,null,null,null,null,null,0],[1,2,3,null,null,null,4],119,1,2,3,"end",[2,null,null,null,null,null,1],5,[1,2,3]]"#,
    ),
    // A function goes on where it first needs more than its stack, and does nothing twice.
    (
        "let c=0;const r=[],o={v:2},up=x=>{c++;if(x>1)return [c];return c},bad=x=>{c++;return x.y.z},deep=n=>{c++;return n?deep(n-1):c},mix=x=>{let t=x;t++;c+=t;return x>=200?x+'s':t};for(let i=0;i<4;i++){r.push(up(i),deep(3),mix(i));try{bad(o)}catch(e){r.push(e.name,c)}}for(let i=0;i<250;i++)mix(i);r.push(mix(3),mix(200),c);return r",
        r#"[1,5,1,"TypeError",7,8,12,2,"TypeError",15,[16],20,3,"TypeError",24,[25],29,4,"TypeError",34,4,"200s",31614]"#,
    ),
    // `x++` whose value nobody uses, and loops up to a constant.
    (
        "const r=[],o={v:1,get x(){r.push('get');return {valueOf(){r.push('of');return 5}}},set x(v){r.push('set',v)}},a=['7',null,undefined,true];let c='3',b={valueOf(){r.push('b');return 9}},s=Symbol();const f=()=>{c++;b--;c++};f();o.x++;--o.x;o['v']++;a[0]++;a[1]--;a[2]++;a[3]++;r.push(c,b,o.v,a.map(String));for(const g of [()=>{s++},()=>{o.q.z++},()=>{f.p.q--}])try{g()}catch(e){r.push(e.name)}for(let i=0;i<6;i++){if(i===1){i++;continue}if(i===4)break;r.push(i)}for(let i='1';i<=3;i++){for(let j=0;j<2;j++)r.push(i+j)}for(let i=5;i<5;i++)r.push('never');let n=0;for(let i=0;i<-1;i++)n++;for(var q=0;q<3;q++);r.push(n,q);return r",
        r#"["b","get","of","set",6,"get","of","set",4,5,8,2,["8","-1","NaN","2"],"TypeError","TypeError","TypeError",0,3,"10","11",2,3,3,4,0,3]"#,
    ),
    // Keys and receivers of the collections.
    (
        "const r=[],m=new Map(),s=new Set(),w=new WeakMap(),o={},f=()=>{};for(let i=0;i<3;i++){for(const k of [0,-0,NaN,'1','a'+i,undefined,null,true,o,f]){r.push(m.set(k,i)===m,s.add(k)===s);r.push(m.get(k))}w.set(o,i);w.set(f,w);r.push(w.get(o),w.get(f)===w,w.has(f),w.has({}),w.get('a'),w.has(1),w.get())}r.push(m.size,s.size,m.get('a'+1),m.get('a9'),m.has('a'+2),s.has('b'),m.get(-0),m.get(NaN),m.get(1),[...s].length);for(const g of [()=>w.set(1,2),()=>w.set('a',2),()=>m.set.call(s,1,2),()=>s.add.call(m,1),()=>w.get.call(m,o),()=>w.set.call({},o,1)])try{g();r.push('no')}catch(e){r.push(e.name)}m.set('k');r.push(m.has('k'),m.get('k'),m.delete('k'),m.get('k'));return r",
        r#"[true,true,0,true,true,0,true,true,0,true,true,0,true,true,0,true,true,0,true,true,0,true,true,0,true,true,0,true,true,0,0,true,true,false,null,false,null,true,true,1,true,true,1,true,true,1,true,true,1,true,true,1,true,true,1,true,true,1,true,true,1,true,true,1,true,true,1,1,true,true,false,null,false,null,true,true,2,true,true,2,true,true,2,true,true,2,true,true,2,true,true,2,true,true,2,true,true,2,true,true,2,true,true,2,2,true,true,false,null,false,null,11,11,1,null,true,false,2,2,null,11,"TypeError","TypeError","TypeError","TypeError","TypeError","TypeError",true,null,true,null]"#,
    ),
    // Qt visits the added `d` as well.
    (
        "const o={a:1,b:2,c:3,2:0,1:0},r=[];for(const k in o){r.push(k);if(k==='a'){delete o.b;o.d=4}}return r",
        r#"["1","2","a","c"]"#,
    ),
    (
        "const p={x:1,a:0},o=Object.create(p);o.a=1;o.b=2;const r=[];for(const k in o){r.push(k);for(const j in o){if(j==='b')break;r.push(j)}}for(const k in {})r.push(k);for(const k in [7,8])r.push(k);return r",
        r#"["a","a","b","a","x","a","0","1"]"#,
    ),
    (
        "const o={};Object.defineProperty(o,'h',{value:1,enumerable:false});o.v=1;Object.defineProperty(o,'g',{get(){return 1},enumerable:true});const r=[];for(let i=0;i<3;i++)for(const k in o)r.push(k);return r",
        r#"["v","g","v","g","v","g"]"#,
    ),
    // Qt gives 0 for `-0`.
    (
        "return ['0','-0','-0.0','0.1','1.10','123456.789','-9007199254740993','9007199254740992','0.30000000000000004','123456789012345678','1234567890123456789.5','0.0000000000000000000001','1e3','1.5E-2','4.35','0.000001','179769313486231570000000000000','8.5'].map(t=>{const n=JSON.parse(t);return n===Number(t)&&Object.is(n,+t)&&String(n)===String(Number(t))})",
        "[true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true,true]",
    ),
    // Qt takes `1.`, `.5` and `1.e1`.
    (
        "return ['01','1.','.5','-','1e','1e+','+1','1.e1','--1','0x1','1 2'].map(t=>{try{return JSON.parse(t)}catch(e){return e.name}})",
        r#"["SyntaxError","SyntaxError","SyntaxError","SyntaxError","SyntaxError","SyntaxError","SyntaxError","SyntaxError","SyntaxError","SyntaxError","SyntaxError"]"#,
    ),
    (
        "let s=0;const a=[1,2,3];for(let k=0;k<3;k++){if(k===1)Date.prototype.valueOf=function(){return 7};s+=(new Date(5)-0)}return s",
        "19",
    ),
    (
        "const d=new Date(10),e=new Date(20);const r=[];for(let i=0;i<4;i++){if(i===2)e.valueOf=()=>1;r.push(d<e)}return r",
        "[true,true,false,false]",
    ),
    (
        r#"const d=new Date(10);d.x=1;return [d>9,d-1,new Date(3)>=new Date(3),new Date(3)==new Date(3),d+""===String(d)]"#,
        "[true,9,true,false,true]",
    ),
    (
        "const o={};Object.defineProperty(Object.prototype,'zq',{set(v){this.got=v},configurable:true});const r=[];for(const k of ['a','zq'])o[k]=1;delete Object.prototype.zq;return Object.keys(o)",
        r#"["a","got"]"#,
    ),
    (
        "const o=Object.freeze({a:1});const r=[];for(const k of ['a','b'])try{o[k]=2}catch(e){r.push(e.name)}return [r,Object.keys(o)]",
        r#"[["TypeError","TypeError"],["a"]]"#,
    ),
    (
        "const p=Object.create(Object.freeze({k:1}));let r=0;for(let i=0;i<2;i++)try{p.k=2}catch(e){r++}return [r,Object.keys(p).length]",
        "[2,0]",
    ),
    // Qt: `[[1,2,3,null,null,9,4],false,7]`
    (
        "const a=[1,2,3];const got=[];Array.prototype[5]=9;const n=[...a];a[6]=4;const seen=a.map(x=>x);delete Array.prototype[5];return [seen,5 in a,a.length]",
        "[[1,2,3,null,null,null,4],false,7]",
    ),
    (
        "const a=[];Object.defineProperty(Array.prototype,'2',{set(v){this.taken=v},configurable:true});for(let i=0;i<4;i++)a[i]=i;delete Array.prototype[2];return [a.length,a.taken,2 in a]",
        "[4,2,false]",
    ),
    (
        "const a=[];for(let i=0;i<3;i++)a[i]=i;Object.defineProperty(Object.prototype,'3',{set(v){this.taken=v},configurable:true});a[3]=3;a[4]=4;delete Object.prototype[3];return [a.length,a.taken,3 in a]",
        "[5,3,false]",
    ),
    (
        "const f=[];[1,2,3].forEach(x=>{let y=x*2;f.push(()=>y++)});return [f[0](),f[0](),f[1](),f[2]()]",
        "[2,3,4,6]",
    ),
    (
        "return [1,2,3].map(function(x){return this.k+x},{k:10})",
        "[11,12,13]",
    ),
    (
        "return [1,2,3].map(function(){return arguments.length})",
        "[3,3,3]",
    ),
    (
        "const a=[1,2,3];const r=[];a.forEach(x=>{r.push(x);if(x===1){a.push(4);a[1]=9;a.splice(2,1)}});return [r,a]",
        "[[1,9,4],[1,9,4]]",
    ),
    // Qt: `[1,2,3,"stop"]`
    (
        "const r=[];try{[1,2,3].forEach(x=>{r.push(x);if(x===2)throw new Error('stop')})}catch(e){r.push(e.message)}return r",
        r#"[1,2,"stop"]"#,
    ),
    (
        "const r=[];return [[5,6,7].some(x=>{r.push(x);return x===6}),[5,6].every(x=>x>5),[5,6].find(x=>x>5),[5,6].findIndex(x=>x>6),r]",
        "[true,false,6,-1,[5,6]]",
    ),
    (
        "return [3,1,2].sort((a,b)=>{try{return a-b}finally{}})",
        "[1,2,3]",
    ),
    (
        "return [[1,2],[3]].map(r=>r.map(x=>[x].map(y=>y+1)))",
        "[[[2],[3]],[[4]]]",
    ),
    (
        "function f(n){return n===0?0:1+[n].map(x=>f(x-1))[0]}return f(20)",
        "20",
    ),
    (
        "return [1,2,3].reduce((a,x,i,all)=>a+x*i+all.length,100)",
        "117",
    ),
    (
        "let u;return [1,2].map(x=>{let v;const r=v;v=x;return r===u})",
        "[true,true]",
    ),
    (
        "return [1,2,3,4].filter(x=>{for(const y of [1,2])if(x===y)return true;return false})",
        "[1,2]",
    ),
    (
        "const o={a:1,b:{c:2}};const c=Object.assign({},o);c.a=5;return [o.a,c.a,c.b===o.b,Object.keys(c)]",
        r#"[1,5,true,["a","b"]]"#,
    ),
    (
        "const s={get a(){return 4},b:2};const c=Object.assign({},s);return [c.a,Object.getOwnPropertyDescriptor(c,'a').value,c.b]",
        "[4,4,2]",
    ),
    (
        r#"const s=JSON.parse('{"__proto__":{"x":1},"y":2}');const c=Object.assign({},s);return [c.x,c.y,Object.keys(c)]"#,
        r#"[1,2,["y"]]"#,
    ),
    (
        "return Object.keys(Object.assign({},{b:1,2:1,a:1,1:1}))",
        r#"["1","2","b","a"]"#,
    ),
    // Qt: `[null,1]`
    (
        "const k=Symbol();const c=Object.assign({},{[k]:3,z:1});return [c[k],c.z]",
        "[3,1]",
    ),
    (
        "const t={};Object.defineProperty(t,'a',{value:1});let n;try{Object.assign(t,{a:2})}catch(e){n=e.name}return [n,t.a]",
        r#"["TypeError",1]"#,
    ),
    (
        "const r=[];const t={set a(v){r.push(v)}};Object.assign(t,{a:2,b:3});return [r,t.b]",
        "[[2],3]",
    ),
    // Qt takes these for errors.
    (
        "const s={a:1,b:2};const c={...s,b:3,d:4};delete s.a;return [s,c]",
        r#"[{"b":2},{"a":1,"b":3,"d":4}]"#,
    ),
    // Qt takes these for errors.
    (
        "const s={a:1};Object.defineProperty(s,'h',{value:1,enumerable:false});return [Object.keys({...s}),'h' in Object.assign({},s)]",
        r#"[["a"],false]"#,
    ),
    (
        r#"return ['a.b.c'.replace(/\./g,'$$'),'abc'.replace(/b/,'[$&]'),'abc'.replace(/(b)(c)/,'$2$1$3$0'),'abc'.replace(/b/,"$1$'$`")]"#,
        r#"["a$b$c","a[b]c","acb$3$0","a$1cac"]"#,
    ),
    (
        r#"return ['aXbX'.replace(/x/gi,'-'),'a+b+c'.replace(/\+/g,' '),'ab'.replace(/z/g,'q'),'aaa'.replace(/a/,'b'),''.replace(/^/,'x')]"#,
        r#"["a-b-","a b c","ab","baa","x"]"#,
    ),
    (
        "const r=/a/g;r.lastIndex=2;const a='aaa'.replace(r,'b');const b=/a/;b.lastIndex=2;'aaa'.replace(b,'b');return [a,r.lastIndex,b.lastIndex]",
        r#"["bbb",0,2]"#,
    ),
    (
        r#"return ['abc'.replace(/x*/g,'-'),'a b'.replace(/\b/g,'|'),'été a'.replace(/\w/g,'_'),'x\ny'.replace(/^/gm,'> ')]"#,
        r#"["-a-b-c-","|a| |b|","é_é _","> x\n> y"]"#,
    ),
    (
        r#"return 'one two'.replace(/\b\w/g,(m,i,s)=>m.toUpperCase()+i+s.length)"#,
        r#""O07ne T47wo""#,
    ),
    (
        r#"return 'k1=v1;k2=v2'.replace(/(\w)(\d)=(x)?/g,(m,a,b,c,i,s)=>[a,b,c,i,s.length].join('/'))"#,
        r#""k/1//0/11v1;k/2//6/11v2""#,
    ),
    // Qt: `"\"a1b2\"5\"a1b2\"5"`
    (
        r#"return 'a1b2'.replace(/(?<l>[a-z])(?<d>\d)/g,(...a)=>JSON.stringify(a[a.length-1])+a.length)"#,
        r#""{\"l\":\"a\",\"d\":\"1\"}6{\"l\":\"b\",\"d\":\"2\"}6""#,
    ),
    (
        "return 'aXbXc'.replace('X',(m,i,s)=>'<'+m+i+s+'>')",
        r#""a<X1aXbXc>bXc""#,
    ),
    (
        "return 'éaéa'.replace(/a/g,(m,i)=>m+i)",
        r#""éa1éa3""#,
    ),
    (
        "return 'aXbXc'.replace(/X/g,()=>({toString(){return 'o'}}))",
        r#""aoboc""#,
    ),
    (
        "let n;try{'ab'.replace(/./g,m=>{if(m==='b')throw new TypeError('no');return m})}catch(e){n=e.message}return n",
        r#""no""#,
    ),
    (
        "return 'abab'.replace(/a/g,m=>'xax'.replace(/a/g,n=>n+m))",
        r#""xaaxbxaaxb""#,
    ),
    (
        "const r=/a/g;const o=[];while(true){const m=r.exec('banana');if(!m)break;o.push(m.index,r.lastIndex)}return [o,r.lastIndex]",
        "[[1,2,3,4,5,6],0]",
    ),
    (
        r#"const r=/\d+$/g;return [r.test('a12'),r.lastIndex,r.test('a12'),r.lastIndex]"#,
        "[true,3,false,0]",
    ),
    (
        r#"const m=/^(\w+)@(\w+)?/.exec('me@ x');return [m,m.index,m.input,m.length,m.groups===undefined]"#,
        r#"[["me@","me",null],0,"me@ x",3,true]"#,
    ),
    (
        r#"return ['a, b,c'.split(/, ?/),'abc'.split(/(b)/),'a  b '.split(/\s+/),'ab'.split(/x/),'a1b2c'.split(/\d/,2)]"#,
        r#"[["a","b","c"],["a","b","c"],["a","b",""],["ab"],["a","b"]]"#,
    ),
    (
        r#"return ['a1b22'.match(/\d+/g),'ab'.match(/\d/g),'x y'.search(/\s/),'xy'.search(/\s/),'Ab'.match(/[^a-z]/gi)]"#,
        r#"[["1","22"],null,1,-1,null]"#,
    ),
    (
        "return ['abc'.startsWith('ab'),'abc'.endsWith('bc'),'abc'.includes(''),'abc'.indexOf('c'),'abc'.indexOf('z'),'éa'.indexOf('a'),'abc'.charAt(1),'abc'.charAt(9),'é'.charAt(0),'aé'.toUpperCase(),'AB'.toLowerCase(),'ab'.toLowerCase()]",
        r#"[true,true,true,2,-1,1,"b","","é","AÉ","ab","ab"]"#,
    ),
    (
        "let s='ab';const t=s.toLowerCase();s+='c';const u=String(s);s+='d';return [t,u,s]",
        r#"["ab","abc","abcd"]"#,
    ),
    (
        "Math.floor=x=>'mine';return [Math.floor(1.5),Math.ceil(1.5)]",
        r#"["mine",2]"#,
    ),
    (
        "const f=Math.max;return [f(1,NaN),f(-0,0)===0&&1/f(-0,0),1/Math.min(0,-0),Math.max(),Math.min(3,1,2),Math.round(-0.5)===0&&1/Math.round(-0.5),Math.round(2.5),Math.abs(-3),Math.sqrt(-1),Math.sign(-3),Math.pow(1,Infinity),Math.atan2(1,0)].map(String)",
        r#"["NaN","Infinity","-Infinity","-Infinity","1","-Infinity","3","3","NaN","-1","NaN","1.5707963267948966"]"#,
    ),
    (
        "String.prototype.startsWith=()=>'mine';return 'a'.startsWith('b')",
        r#""mine""#,
    ),
    (
        "const o={};for(let i=0;i<3000;i++){o['k'+i%50]=(o['k'+i%50]||0)+1}return [Object.keys(o).length,o.k0,o.k49]",
        "[50,60,60]",
    ),
    (
        "const a=[];let i=0;function deep(n){return n?[n,...deep(n-1)]:[]}return deep(300).length",
        "300",
    ),
    (
        "return Math.max(1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40)",
        "40",
    ),
    (
        "let r='';for(const [k,v] of Object.entries({a:1,b:2}))r+=k+v;for(const c of 'héy')r+=c;return r",
        r#""a1b2héy""#,
    ),
    (
        "const r=[];for(const x of [1,2,3]){if(x===2)continue;try{r.push(x);if(x===3)break}finally{r.push('f')}}return r",
        r#"[1,"f",3,"f"]"#,
    ),
    (
        "const a=[1,2,3];const r=[];for(const x of a){r.push(x);if(x===1)a.pop()}return r",
        "[1,2]",
    ),
    (
        "const it=[][Symbol.iterator]();const P=Object.getPrototypeOf(it);const old=P.next;let n=0;P.next=function(){n++;return old.call(this)};const r=[];for(const x of [1,2])r.push(x);P.next=old;return [r,n]",
        "[[1,2],3]",
    ),
    // Qt takes these for errors.
    (
        "const u=new Uint8Array(3);u[0]=257;u[5]=1;const f=new Float32Array([1.5]);return [u[0],u[5]===undefined,u.length,f[0]]",
        "[1,true,3,1.5]",
    ),
    // Qt: `["a","z","1","1","undefined"]`
    (
        "const o={a:1};const r=[];for(const k in o){r.push(k);o.z=1}let k='a';for(let i=0;i<3;i++){r.push(o[k]);k=i?'none':'z'}return r.map(String)",
        r#"["a","1","1","undefined"]"#,
    ),
    (
        "const d=new Date(2024,0,31,10);d.setHours(25);const t=d.getTime();d.setMonth(1,30);d.setDate(0);return [d.getDate(),d.getHours(),t===new Date(2024,1,1,1).getTime(),d.valueOf()===+d]",
        "[29,1,true,true]",
    ),
    (
        "const d=new Date(NaN);return [d.getTime()!==d.getTime(),d<1,d>1]",
        "[true,false,false]",
    ),
    (
        "const r=[];const o=(n,v)=>({valueOf(){r.push(n);return v},toString(){r.push('no');return 'no'}});const s='a'+o('x',1)+(r.push('y'),2)+o('z',null)+':'+true+undefined+null;return [s,r]",
        r#"["a12null:trueundefinednull",["x","y","z"]]"#,
    ),
    (
        "const r=[];const o={toString(){r.push('s');return 'S'}};const f=()=>{r.push('f');return 3};return [f()+f()+':'+o+f()+':'+f(),r]",
        r#"["6:S3:3",["f","f","s","f","f"]]"#,
    ),
    (
        "let n=[];for(const x of [Symbol('q'),{valueOf(){throw new Error('v')}}])try{n.push('a'+x+'b')}catch(e){n.push(e.name)}return n",
        r#"["TypeError","Error"]"#,
    ),
    (
        "return [1+2+'a'+1+2,'a'+(1+2)+'b',1.5+'x'+-0+'y'+1e21+'z'+0.1+NaN+-Infinity,'é'+1+'ü'+'日本','a'+[1,[2,3]]+'b'+{}+'c']",
        r#"["3a12","a3b","1.5x0y1e+21z0.1NaN-Infinity","é1ü日本","a1,2,3b[object Object]c"]"#,
    ),
    (
        "const long='x'.repeat(100);const s=long+':'+long+':'+7;const e=''+''+'';return [s.length,s.slice(-4),e,(''+1+'').length]",
        r#"[203,"xx:7","",1]"#,
    ),
    (
        "let s='';for(let i=0;i<300;i++)s+='k'+i+':'+i*0.5+';';let t='';for(let i=0;i<5;i++)t='<'+t+i+'>';return [s.length,s.slice(-12),t]",
        r#"[2670,";k299:149.5;","<<<<<0>1>2>3>4>"]"#,
    ),
    (
        "const d=new Date(0);const s='d'+d+'|'+1;return s==='d'+String(d)+'|1'",
        "true",
    ),
    (
        "const k={};for(const e of [{t:'a',n:1},{t:'b',n:2},{t:'a',n:1}])k['t:'+e.t+':'+e.n]=(k['t:'+e.t+':'+e.n]||0)+1;return k",
        r#"{"t:a:1":2,"t:b:2":1}"#,
    ),
    (
        "const s=['a',1,'b',2.5,'c'];return s[0]+s[1]+s[2]+':'+s[3]+s[4]+(s[1]+s[1])+s[1]+s[1]",
        r#""a1b:2.5c211""#,
    ),
];

#[test]
fn gives_what_qt_gives() {
    let rt = Runtime::make();
    let mut wrong = Vec::new();
    // Miri takes minutes for each run.
    for (code, expected) in CASES.iter().step_by(if cfg!(miri) { 16 } else { 1 }) {
        let out = rt.execute(&format!("const f = () => {{ {code}\n}};\nreturn JSON.stringify(f());"));
        let got = match out.json() {
            Ok(serde_json::Value::String(s)) => s,
            other => format!("{other:?}"),
        };
        if got != *expected {
            wrong.push(format!("{code}\n  expected {expected}\n  got      {got}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
