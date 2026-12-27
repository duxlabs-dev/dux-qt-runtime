import QtQml

QtObject {
    function f0() {
        const r=[];for(const v of [1,NaN,-Infinity,'2','x',null,undefined,{valueOf(){return 3}}])r.push(isFinite(v),isNaN(v));r.push(isFinite(),isNaN());const f=isFinite;r.push(f(1,NaN),typeof f(0));try{isNaN(Symbol())}catch(e){r.push(e.name)}return r
    }
    function f1() {
        const a=new Float64Array(3),b=new Uint8Array(2);for(let i=0;i<4;i++){a[i]+=i+.5;a['1']-=1;a[i%2]++;b[0]+=200}return [[...a],[...b],a[3],Object.keys(a)]
    }
    function f3() {
        const p={x:1,a:0},o=Object.create(p);o.a=1;o.b=2;const r=[];for(const k in o){r.push(k);for(const j in o){if(j==='b')break;r.push(j)}}for(const k in {})r.push(k);for(const k in [7,8])r.push(k);return r
    }
    function f4() {
        const o={};Object.defineProperty(o,'h',{value:1,enumerable:false});o.v=1;Object.defineProperty(o,'g',{get(){return 1},enumerable:true});const r=[];for(let i=0;i<3;i++)for(const k in o)r.push(k);return r
    }
    Component.onCompleted: {
        for (const f of [f0, f1, f3, f4])
            console.log(JSON.stringify(f()));
        Qt.quit();
    }
}
