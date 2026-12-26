import QtQuick
Item {
    id: root
    ListModel { id: lm; ListElement { name: "a"; n: 1 } ListElement { name: "b"; n: 2 } }
    component D: Item {
        required property int n; required property string name; required property int index; required property var model
        onNChanged: console.log(tag, index, "n", n)
        property string tag
        Component.onCompleted: console.log(tag, index, "made", n)
        Component.onDestruction: console.log(tag, "gone")
    }
    Repeater { id: r1; model: lm; delegateModelAccess: DelegateModel.ReadOnly; D { tag: "ro" } }
    Repeater { id: r2; model: lm; delegateModelAccess: DelegateModel.ReadWrite; D { tag: "rw" } }
    Repeater { id: r0; model: lm; D { tag: "q5" } }
    function s(what, f) { console.log("--", what); try { f() } catch (e) { console.log(e) }
        console.log("  ", lm.count ? lm.get(0).n : "-", r0.itemAt(0)?.n, r1.itemAt(0)?.n, r2.itemAt(0)?.n) }
    Component.onCompleted: {
        s("set 5", () => lm.setProperty(0, "n", 5))
        s("ro 6", () => r1.itemAt(0).n = 6)
        s("set 5 again", () => lm.setProperty(0, "n", 5))
        s("name", () => lm.setProperty(0, "name", "q"))
        s("rw 7", () => r2.itemAt(0).n = 7)
        s("q5 8", () => r0.itemAt(0).n = 8)
        s("rw 9", () => r2.itemAt(0).n = 9)
        s("ro model 10", () => r1.itemAt(0).model.n = 10)
        s("rw model 11", () => r2.itemAt(0).model.n = 11)
        s("index", () => { r2.itemAt(0).index = 4; console.log(r2.itemAt(0).index) })
        s("insert", () => { lm.insert(0, {name: "z", n: 100}); console.log(r2.itemAt(1).index, r2.itemAt(0).index) })
        s("rw bound", () => { r2.itemAt(0).n = Qt.binding(() => root.width) ; root.width = 33 })
        s("set 12", () => lm.setProperty(0, "n", 12))
        s("width 34", () => root.width = 34)
        s("q5 bound", () => { r0.itemAt(0).n = Qt.binding(() => root.height) ; root.height = 3 })
        s("access ro", () => r0.delegateModelAccess = DelegateModel.ReadOnly)
        s("q5 20", () => r0.itemAt(0).n = 20)
        s("set 21", () => lm.setProperty(0, "n", 21))
        Qt.quit()
    }
}
