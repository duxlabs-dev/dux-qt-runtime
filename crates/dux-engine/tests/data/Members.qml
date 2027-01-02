import QtQml

QtObject {
    id: root

    property int n: 0
    property int twice: n * 2
    property string text: "a"
    property var any: ({ k: 1 })
    property var call: function () { return "first" }
    property QtObject child: QtObject {
        id: other
        property int n: 7
        property int fromRoot: root.n + 1
        property alias rootN: root.n
        function set(v) { root.n = v }
        function get() { return n }
        function name() { return "child" }
        signal poked(int by)
        onPoked: by => { root.n += by; n += 1 }
    }
    property Component maker: Component { QtObject { property int n: 1; function name() { return "made" + n } } }
    property int seen: 0
    // Reads the same thing again and again, and one more only sometimes.
    property int watch: (() => { let s = 0; for (let i = 0; i < 3; i++) s += root.n; if (root.n > 20) s += other.n; return s })()
    onWatchChanged: root.seen++

    function name() { return "root" }
    function grown(v) { root.n += v; return root.n }

    function own() {
        const r = [], o = root;
        for (const i of [1, 2, 3]) {
            r.push(o.n, o.twice, o.text);
            o.n = o.n + i;
            o.text += i;
            r.push(o.n, o.n, o.twice, o.text, o.text);
        }
        return r.join();
    }
    function byChild() {
        const r = [], c = other;
        [4, 9, 4].forEach(v => { r.push(root.n, c.rootN, c.fromRoot); c.set(v); r.push(root.n, c.rootN, c.fromRoot); c.rootN = v + 1; r.push(root.n, root.twice, c.fromRoot) });
        return r.join();
    }
    function bySignal() {
        const r = [];
        (() => { for (let i = 1; i < 4; i++) { r.push(root.n, other.n); other.poked(i); r.push(root.n, other.n, other.get()) } })();
        return r.join();
    }
    function byMethod() {
        const r = [];
        (() => { for (let i = 1; i < 4; i++) r.push(root.n, root.grown(i), root.n, root.name(), other.name()) })();
        return r.join();
    }
    function byValue() {
        const r = [];
        (() => {
            for (let i = 1; i < 4; i++) {
                r.push(root.any.k, root.call());
                root.any.k++;
                r.push(root.any.k);
                root.any = { k: i * 10 };
                root.call = () => "call" + i;
                r.push(root.any.k, root.call());
            }
        })();
        return r.join();
    }
    function byChild2() {
        const r = [];
        (() => {
            for (let i = 1; i < 4; i++) {
                const a = maker.createObject(root, { n: i }), b = maker.createObject(root, { n: i * 10 });
                r.push(a.n, b.n, a.name(), b.name(), a.n);
                root.child = a;
                r.push(root.child.n, root.child.name());
                root.child = b;
                r.push(root.child.n, root.child.name(), root.child === b, a.name === a.name, a.name === b.name);
            }
            root.child = other;
        })();
        return r.join();
    }
    function byNative() {
        const r = [], o = root;
        (() => {
            o.objectName = "x";
            for (let i = 0; i < 3; i++) { r.push(o.objectName); o.objectName += i; r.push(o.objectName, o["objectName"], "n" in o) }
            r.push(o.missing, o.missing);
        })();
        return r.join();
    }
    function byGarbage() {
        const r = [], o = root;
        let kept = [];
        (() => {
            for (let i = 0; i < 40000; i++) {
                kept.push([i, "s" + i]);
                if (i % 1000 === 0) kept = [];
                if (o.text.length !== root.text.length || o.name() !== "root" || o.child.name() !== "child") r.push(i);
                if (i % 10000 === 0) { o.text = "t" + i; r.push(o.text) }
            }
        })();
        return r.join();
    }
    function byGetter() {
        const r = [], o = { get n() { return root.n++ }, set n(v) { root.n = v } };
        (() => { for (let i = 0; i < 3; i++) { r.push(root.n, o.n, root.n); o.n = i; r.push(root.n) } })();
        return r.join();
    }
    function watched() {
        const r = [];
        (() => { for (const v of [1, 2, 25, 26]) { root.n = v; r.push(root.watch, root.seen > 0); other.n++; r.push(root.watch) } })();
        return r.join();
    }
    // Nobody hears of these before `unheard` listens.
    property int plain: 1
    property string word
    property var free: 0
    property real half
    property alias plainToo: root.plain
    signal quiet
    function unheard() {
        const r = [], o = root, heard = () => r.push("heard", o.plain, plain), told = () => o.plain += 10;
        const all = () => r.push(plain, o.plain, o.plainToo, word, o.word, free === o.free, free === o ? "self" : free, half, o.half);
        (() => {
            for (let i = 0; i < 4; i++) {
                all();
                o.plain++;
                o.word += i;
                o.free = [i, "f", o, null][i];
                o.half -= 0.5;
                o.quiet();
                all();
                o.plain += 1.7;
                o.plainToo += 5;
                o.quiet();
                all();
                if (i === 1) { o.plainChanged.connect(heard); o.quiet.connect(told); }
                if (i === 2) { o.plain = Qt.binding(() => o.n * 3); o.n++; all(); o.plain = 4; o.n++; all(); }
                try { o.plain = "x"; } catch (e) { r.push(e.message); }
                try { o.half = undefined; } catch (e) { r.push(e.message); }
            }
        })();
        o.plainChanged.disconnect(heard);
        o.quiet.disconnect(told);
        return r.join();
    }
    // The same lines read and call a method of something that ends in between.
    property var held: null
    function kinds() {
        const r = [];
        (() => { for (const o of [held.made, held.made, other, held.made]) { const f = o.name; r.push(typeof f, typeof o.n); if (f) r.push(o.name()) } })();
        return r.join();
    }
    function ending() {
        held = { made: maker.createObject(root, { n: 5 }) };
        const r = kinds();
        held.made.destroy();
        return r + ";" + kinds();
    }
    function ended() {
        return kinds() + ";" + ending();
    }
}
