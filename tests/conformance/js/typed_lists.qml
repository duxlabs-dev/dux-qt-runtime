import QtQuick

// Lists that go through functions with types: a property's own stays tied to it, any other becomes one of its own.
Item {
    id: root
    property list<int> ints: [3, 1, 2]
    property list<string> texts: ["a", "b"]
    property list<real> reals: [1.5, 2.5]
    property int held: reals.length
    property var arr: [1, 2, 3]
    property list<point> points: [Qt.point(1, 2)]
    property list<int> unset
    property alias named: root.ints
    onUnsetChanged: console.log("  unset", unset)
    onIntsChanged: console.log("  ints", ints)
    onTextsChanged: console.log("  texts", texts)
    onRealsChanged: console.log("  reals", reals)
    onArrChanged: console.log("  arr", arr)
    function give(x: list<int>): list<int> { return x }
    function own(): list<int> { return ints }
    function fresh(): list<int> { return [1.5, "2", null] }
    function loose(x: list<int>) { return x }
    function open(x): list<int> { return x }
    function add(x: list<int>): void { x.push(9) }
    function addText(x: list<string>): void { x.push(9); x[0] = 1; console.log("  in", x) }
    function addReal(x: list<real>): void { x.push(9); console.log("  in", x) }
    function kept(x: list<int>): var { const y = x; root.ints = [8, 8]; return y }
    function any(x: var): var { return x }
    function step(n, f) { console.log("-", n); try { console.log(n, f()) } catch (x) { console.log(x) } }
    function facts(l) { return [Array.isArray(l), typeof l, l instanceof Array, String(l), JSON.stringify(l), Object.prototype.toString.call(l), l.length, l.constructor === Array, Object.keys(l).join()].join("|") }
    QtObject { id: other; property list<int> a; property list<int> b: root.ints }
    Component.onCompleted: {
        step("facts own", () => facts(ints))
        step("facts give", () => facts(give(ints)))
        step("facts give array", () => facts(give([1, 2])))
        step("facts fresh", () => facts(fresh()))
        step("facts open", () => facts(open([1, "x"])))
        step("facts open none", () => facts(open()))
        step("facts open text", () => facts(open("12")))
        step("facts points", () => facts(points))
        step("add own", () => { add(ints); return ints })
        step("add array", () => { const a = [1]; add(a); return a })
        step("add var", () => { add(arr); return arr })
        step("add reals", () => { add(reals); return reals })
        step("reals ints", () => { addReal(ints); return ints })
        step("text ints", () => { addText(ints); return ints })
        step("text own", () => { addText(texts); return texts })
        step("own push", () => { own().push(4); return ints })
        step("own set", () => { own()[0] = 4; return ints })
        step("own length", () => { own().length = 1; return ints })
        step("own sort", () => { ints = [3, 1, 2]; own().sort(); return ints })
        step("give push", () => { give(ints).push(4); return ints })
        step("open push", () => { open(ints).push(4); return ints })
        step("kept", () => { const l = kept(ints); l.push(1); return [l, ints].join(" ") })
        step("same", () => [give(ints) === ints, own() === ints, give(ints) == ints, own() === own(), ints === ints, fresh() === fresh()])
        step("fresh push", () => { const l = fresh(); l.push(4.5, "7", "x"); l[7] = 2; return l })
        step("fresh length", () => { const l = fresh(); l.length = 1; return l })
        step("fresh sort", () => { const l = open([3, 1, 2]); l.sort(); return l.concat([1]) })
        step("fresh splice", () => { const l = open([3, 1, 2]); const g = l.splice(1, 1, 5, 6); return [facts(g), l].join(" ") })
        step("fresh delete", () => { const l = open([3, 1, 2]); delete l[1]; l.x = 4; return [l.x, l[1], 1 in l, 3 in l, l] })
        step("fresh kept", () => { const l = open([3, 1, 2]); arr = l; l.push(4); return [facts(l), facts(arr)].join(" ") })
        step("fresh in ints", () => { const l = open([3, 1, 2]); ints = l; l.push(4); return [l, ints].join(" ") })
        step("var any", () => { const l = any(ints); l.push(6); return [l, ints].join(" ") })
        step("twice", () => { const l = open([1]); const m = give(l); m.push(2); return [l, m, l === m].join(" ") })
        step("spread", () => [...open([1, 2]), Math.max(...open([4, 3]))])
        step("slice", () => facts(open([1, 2, 3]).slice(1)))
        step("map", () => facts(open([1, 2, 3]).map(x => x)))
        step("destroyed", () => { const o = Qt.createQmlObject("import QtQml; QtObject { property list<int> a: [1, 2]; function f(): list<int> { return a } }", root); const l = o.f(); o.destroy(); return facts(l) })
        // Who is told, and who else keeps what was there.
        step("as it is", () => { ints = [3, 1, 2]; ints[1] = 1; ints.length = 3; ints.splice(1, 1, 1); return ints })
        step("no number", () => { reals = [NaN, 1]; reals[1] = 1; reals[1] = 2; return reals })
        step("first", () => { unset.length = 0; unset.push(0); unset.pop(); unset.pop(); return unset.length })
        step("copies", () => { const a = [...ints]; arr = ints; other.a = ints; ints[0] = 7; ints.reverse(); return [a, arr, other.a, other.b, ints].join(" ") })
        step("named", () => { named[0] = 6; named.sort(); return [named, ints].join(" ") })
        // A value that changes the list while it is converted.
        const emptying = { valueOf() { reals.length = 0; return 9.5 } }
        step("same again", () => { reals = [9.5, 2]; reals[0] = emptying; return [reals, held] })
        step("push emptying", () => { reals = [1, 2, 3]; return [reals.push(emptying), reals].join(" ") })
        step("unshift emptying", () => { reals = [1, 2, 3]; return [reals.unshift(emptying), reals].join(" ") })
        step("splice emptying", () => { reals = [1, 2, 3]; return [reals.splice(1, 1, emptying, 4), reals].join(" ") })
        step("set emptying", () => { reals = [1, 2, 3]; reals[2] = emptying; return reals })
        step("zero", () => { reals = [0, 1]; reals[0] = -0; return 1 / reals[0] })
        step("bound", () => { other.b.push(5); const b = other.b.join(); ints.push(1); return [b, other.b].join(" ") })
        Qt.quit()
    }
}
