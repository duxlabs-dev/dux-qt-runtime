import QtQuick

// What `this` is in a function of an item: its item where it is called on it or by its bare name. As a value it has none.
Item {
    id: root
    width: 9
    signal raised(int a)
    property int source: 1
    property var held: which
    property string bare: which(1)
    property string inArrow: [1].map(() => which(1))[0]
    property string given: [1].map(which)[0]
    property string parens: (which)(1)
    property string comma: (0, which)(1)
    property string chosen: (source ? which : null)(1)
    property string called: which.call(child, 1) + which.call(null, 1) + which.bind(child)(1)
    property var bound: which.bind(child)
    property var plain: function (a) { return name(this) }
    property var arrow: a => name(this)
    property var childs: child.mine
    property alias takes: child.taken
    property string inBinding: held(1) + plain(1) + arrow(1) + childs(1) + takes(1) + (held)(1) + (() => plain(1))()
    function name(t) { return t === root ? "root" : t === child ? "child" : t && t.name || (t === undefined ? "undefined" : typeof t) }
    function which(a) { return name(this) }
    function typed(a: int): string { return name(this) }
    function call(f) { return f(1) }
    function again(n) { return n ? again(n - 1) : name(this) }
    function forms() { const o = { name: "object", which, m() { return which(1) } }; return [which(1), which?.(1), which`x`, (which)(1), (0, which)(1), (source && which)(1), which(...[1]), o.which(1), o.m(), root.which(1), root["which"](1)] }
    function values() { const f = which, o = { name: "object" }; return [f(1), f?.(1), f`x`, call(which), call(root.which), f.call(o, 1), f.apply(null, [1]), f.bind(o)(1), f.bind(o).bind(child)(1), f.bind(o).call(child, 1), [1].map(f)[0], [1].map(f, o)[0], [1].map(f.bind(o), child)[0]] }
    // By the name of a property: on the item that has it.
    function kept() { return [held(1), plain(1), arrow(1), childs(1), takes(1), bound(1), held?.(1), (held)(1), (0, held)(1), held(...[1]), (() => plain(1))(), [1].map(plain)[0], plain.call(child)] }
    function types() { const f = typed, o = { name: "object" }; return [typed(1), (() => typed(1))(), f(1), f.call(o, 1), f.bind(o)(1), [1].map(typed, o)[0]] }
    function tell(a) { console.log("told", name(this)) }
    function compare(a, b) { console.log("sort", name(this)); return a - b }
    onRaised: console.log("handler", which(1), (() => which(1))())
    Item {
        id: child; width: 3
        property string outer: which(1)
        property string own: mine()
        property var taken: which
        function mine() { return root.name(this) }
        function kept() { let s = ""; for (let i = 0; i < 3; i++) s += " " + taken(1) + held(1) + plain(1); return s }
        // Another function each time, by its name and through its item.
        function turns() {
            let s = "";
            for (const f of [which, mine, null, a => 1, plain, which]) {
                taken = f; for (let i = 0; i < 2; i++) { try { s += " " + taken(1) } catch (e) { s += " " + e.name } }
                root.held = f; for (let i = 0; i < 2; i++) { try { s += " " + held(1) } catch (e) { s += " " + e.name } }
                child.taken = mine; s += " " + taken(1);
            }
            return s;
        }
        function both() { return [which(1), mine(), (() => mine())(), taken(1)] }
    }

    Component.onCompleted: {
        child.height = Qt.binding(function() { return this.width * 2 })
        console.log(child.height)
        child.width = 5
        console.log(child.height)
        console.log(bare, inArrow, given, parens, comma, chosen, called, held(1), bound(1))
        console.log(forms()); console.log(values()); console.log(types())
        console.log(child.outer, child.own, child.both(), child.taken(1), again(2), which === root.which, held === which)
        raised.connect(tell); raised(1); raised.disconnect(tell)
        raised.connect(child, tell); raised(1); raised.disconnect(child, tell)
        console.log(kept()); console.log(child.kept()); inBinding = inBinding; console.log(child.turns()); console.log(inBinding); [2, 1].sort(compare)
        Qt.callLater(tell); Qt.callLater(Qt.quit)
    }
}
