import QtQuick

// The bindings of a font's fields write one after the other, so where two mean the same the later one counts.
Item {
    id: root
    property int n: 1
    function f(name, v) { console.log("  run", name); return v }
    Component { id: c1; Text { font.bold: root.f("bold", root.n > 9); font.weight: root.f("weight", 500 + root.n - 1) } }
    Component { id: c2; Text { font.weight: root.f("weight", 500 + root.n - 1); font.bold: root.f("bold", root.n > 9) } }
    Component { id: c3; Text {
        font.bold: root.f("bold", root.n > 9); font.italic: root.f("italic", root.n == 1)
        font.weight: root.f("weight", 500 + root.n - 1)
    } }
    component Bold: Text { font.bold: root.f("bold", root.n > 9) }
    component Weight: Text { font.weight: root.f("weight", 500 + root.n - 1) }
    Component { id: c4; Bold { font.weight: root.f("weight", 500 + root.n - 1) } }
    Component { id: c5; Weight { font.bold: root.f("bold", root.n > 9) } }
    Component { id: c6; Bold { font.weight: 500 } }
    Component { id: c7; Weight { font.bold: false } }
    Component.onCompleted: {
        for (const c of [c1, c2, c3, c4, c5, c6, c7]) {
            const o = c.createObject(root);
            console.log(o.font.weight, o.font.bold, o.font.italic);
            root.n = 10;
            console.log(o.font.weight, o.font.bold, o.font.italic);
            root.n = 1;
            console.log(o.font.weight, o.font.bold, o.font.italic);
            o.destroy();
        }
        Qt.quit();
    }
}
