import QtQuick
import QtQuick.Window

// What a program puts on an object that only native code keeps stays too, and a name that `eval` calls has its item.
Window {
    id: w
    width: 20; height: 20
    title: "window"
    property var keys: new WeakMap()
    property int ended: 0
    property var steps: []
    property var held: f
    Component { id: part; Item { property var back; Component.onDestruction: w.ended++ } }
    function f() { return this.title }
    function places() { return [w.contentItem, Qt.styleHints, Application.screens[0], Qt.application] }

    function collect() {
        for (let i = 0; i < 20000; i++)
            ({ i: [i] });
        gc();
    }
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
    function show() { console.log(places().map(o => o.mark), places().map(o => keys.get(o))) }

    Component.onCompleted: {
        console.log(f(), eval("f()"), eval("(() => f())()"), held(), eval("held()"), eval("const g = f; g()"));
        places().forEach((o, i) => { Object.defineProperty(o, "mark", { value: i }); keys.set(o, i) });
        Object.assign(f, "ab");
        f[Symbol.for("s")] = 1;
        console.log(Object.prototype.propertyIsEnumerable.call(f, Symbol.for("s")), f.propertyIsEnumerable("0"));
        steps = [() => { }, show, () => console.log(f[0], f[1]), show];
        next();
    }
}
