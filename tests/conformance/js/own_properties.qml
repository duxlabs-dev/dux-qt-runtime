import QtQuick

// What a program puts on an object or a function itself stays as long as the object, whatever the collector does.
Item {
    id: root

    property int ended: 0
    property var steps: []
    property var held
    property var keys: new WeakMap()
    property var members: new WeakSet()
    readonly property var symbol: Symbol.for("mark")

    Component {
        id: part
        Item {
            property Item child: Item { function tell() { return "told" } }
            function run() { return "ran" }
            Component.onDestruction: root.ended++
        }
    }
    Component { id: plain; QtObject { } }
    Item { id: a }
    Item { id: b }
    Item { id: c }
    Item { id: d }
    QtObject { id: object }
    Timer { id: timer }
    Flickable { id: flick }
    ListModel { id: rows; ListElement { n: 1 } }
    property var given: part.createObject(root)
    property var written: Qt.createQmlObject("import QtQuick; QtObject { }", root)

    function collect() {
        for (let i = 0; i < 20000; i++)
            ({ i: [i] });
        gc();
    }
    function attempt(f) {
        try {
            return String(f());
        } catch (e) {
            return e.name;
        }
    }
    function all(f) { return f.map(attempt).join(" ") }

    function count() { count.calls = (count.calls || 0) + 1; return count.calls }
    function bare() { }
    function twice() { }

    // By name only what no document made takes one. A function takes any.
    function named() {
        const places = { item: a, object, timer, given, written, part, anchors: a.anchors, content: flick.contentItem,
            application: Qt.application, hints: Qt.styleHints, run: given.run, bare };
        for (const name in places) {
            const o = places[name];
            console.log(name, attempt(() => { o.extra = 1; return o.extra }), attempt(() => Object.assign(o, { more: 2 }).more),
                "extra" in o, Object.keys(o).includes("extra"));
        }
        console.log("Qt", attempt(() => { Qt.extra = 1; return Qt.extra }));
    }

    function put() {
        Object.defineProperty(a, "later", { value: 5 });
        Object.defineProperty(a, "list", { value: [1], enumerable: true });
        Object.defineProperty(a, "changing", { value: 1, writable: true });
        Object.defineProperty(a, "own", { get() { return this === a }, set(v) { }, configurable: true });
        Object.defineProperties(object, { one: { value: 1 }, two: { value: { deep: 2 }, enumerable: true } });
        Object.defineProperty(part, "later", { value: "component" });
        Object.defineProperty(root, "later", { value: "root" });
        Object.defineProperty(a.anchors, "later", { value: "group" });
        Object.defineProperty(given.child, "later", { value: "child" });
        a[symbol] = "symbol";
        rows.get(0)[symbol] = "row";
        Object.setPrototypeOf(b, { inherited: 7 });
        Object.preventExtensions(b);
        Object.freeze(c);
        Object.seal(object);
        keys.set(d, "value");
        keys.set(bare, d);
        members.add(d);
        Object.defineProperty(twice, "total", { get() { return this.sum }, set(v) { this.sum = v * 2 } });
        twice.total = 4;
        given.run.count = 3;
        given.child.tell.count = 4;
    }
    function show(when) {
        console.log(when, all([() => a.later, () => a.list, () => a.changing, () => a.own, () => a[symbol], () => rows.get(0)[symbol],
            () => b.inherited, () => object.one + object.two.deep, () => part.later, () => root.later, () => a.anchors.later, () => given.child.later]));
        console.log(when, all([() => Object.isExtensible(b), () => Object.isFrozen(c), () => Object.isSealed(object), () => Object.isExtensible(a),
            () => keys.get(d), () => keys.get(bare) === d, () => keys.get(root.bare) === d, () => members.has(d), () => members.has(a),
            () => twice.total, () => root.twice.sum, () => given.run.count, () => given.child.tell.count, () => given.run(), () => bare === root.bare]));
        console.log(when, all([() => count(), () => root.count(), () => count.calls, () => root.count.calls, () => Object.keys(twice),
            () => JSON.stringify(Object.getOwnPropertyDescriptor(a, "later")), () => Object.keys(a).includes("list"), () => a.propertyIsEnumerable("list"),
            () => Object.getOwnPropertyNames(a).includes("later"), () => Object.getOwnPropertySymbols(a).length]));
    }
    function change() {
        console.log("change", all([() => { a.changing = 2; return a.changing }, () => { a.later = 6; return a.later }, () => delete a.own, () => a.own,
            () => delete a.later, () => delete bare.extra, () => "extra" in bare, () => { const l = []; for (const k in twice) l.push(k); return l }]));
    }

    // What scripts alone own ends with the last of them, though what was put on it leads back.
    function make(f) {
        ended = 0;
        for (let i = 0; i < 5; i++)
            f(part.createObject(null));
    }
    function items() { return Array.from(root.children).filter(o => o.objectName === "item") }
    function next() {
        const step = steps.shift();
        if (!step) {
            Qt.quit();
            return;
        }
        step();
        collect();
        Qt.callLater(() => { collect(); Qt.callLater(next) });
    }

    Component.onCompleted: {
        named();
        put();
        show("at once");
        steps = [
            () => show("collected"), () => show("again"), change, () => show("changed"),
            () => make(o => Object.defineProperty(o, "self", { value: o })),
            () => { console.log("self", ended); make(o => Object.defineProperty(o.child, "owner", { value: o })) },
            () => { console.log("child", ended); make(o => { o.run.owner = o; o.child.tell.owner = o }) },
            () => { console.log("functions", ended); held = part.createObject(null); held.run.count = 1; Object.defineProperty(held.child, "owner", { value: held }) },
            () => { console.log("held", held.run.count, held.child.owner === held); held = null }, () => { },
            // What only an item leads to goes with it.
            () => make(o => {
                const item = part.createObject(root);
                Object.defineProperty(item, "last", { value: o });
                item.objectName = "item";
            }),
            () => { console.log("kept", ended, items().map(o => o.last.run())); items().forEach(o => o.destroy()) },
            () => { }, () => console.log("freed", ended > 5, items().length)
        ];
        next();
    }
}
