import QtQuick
import QtQuick.Controls.Basic
Item {
    id: root
    ListModel { id: lm }
    Timer { id: tm; interval: 100000 }
    TextInput { id: ti; text: "abc" }
    Text { id: tx }
    Button { id: bt }
    Rectangle { id: rc }
    ListView { id: lv }
    NumberAnimation { id: na }
    Image { id: im }
    function t(n, f) { try { console.log(n, f()) } catch (e) { console.log(n, "threw", e) } }
    Component.onCompleted: {
        t("timer", () => tm.restart(1))
        t("focus", () => root.forceActiveFocus(1, 2))
        t("focus", () => root.forceActiveFocus("a"))
        t("focus", () => root.forceActiveFocus({}))
        t("childAt", () => root.childAt(1))
        t("childAt", () => root.childAt("a", {}))
        t("childAt", () => tx.childAt(1, 2, 3))
        t("contains", () => root.contains(1))
        t("contains", () => root.contains("a"))
        t("contains", () => root.contains({}))
        t("contains", () => root.contains("1,2"))
        t("contains", () => root.contains(Qt.point(1, 1), 4))
        t("contains", () => root.contains())
        t("contains", () => root.contains(null))
        t("contains", () => root.contains(undefined))
        t("contains", () => root.contains(Qt.size(1, 1)))
        t("insert", () => ti.insert("a", 1))
        t("insert", () => ti.insert(0, 1, 2))
        t("insert", () => ti.insert(0, null))
        t("insert", () => ti.insert(0, undefined))
        t("insert", () => ti.insert(0, {}))
        t("text", () => ti.text)
        t("select", () => ti.select(1))
        t("select", () => ti.select("1", "2"))
        t("selected", () => ti.selectedText)
        t("getText", () => ti.getText({}, 2))
        t("remove", () => ti.remove(NaN, undefined))
        t("text", () => ti.text)
        t("positionAt", () => ti.positionAt())
        t("positionAt", () => ti.positionAt(1, 2, 3, 4))
        t("positionAt", () => ti.positionAt("x"))
        t("ensureVisible", () => ti.ensureVisible())
        t("copy", () => ti.copy(1))
        t("toggle", () => bt.toggle(1))
        t("destroy", () => rc.destroy("a"))
        t("toString", () => typeof rc.toString(1))
        t("connect", () => na.start(1))
        t("indexAt", () => lv.indexAt(1))
        t("indexAt", () => lv.indexAt(1, 2, 3))
        t("itemAtIndex", () => lv.itemAtIndex({}))
        t("itemAtIndex", () => lv.itemAtIndex())
        t("lm", () => lm.clear(1))
        t("lm", () => lm.append())
        t("lm", () => lm.append(1))
        t("lm", () => lm.get())
        t("lm", () => lm.get("a"))
        t("lm", () => lm.remove())
        t("lm", () => lm.insert(0))
        t("lm", () => lm.move(0, 1))
        t("lm", () => lm.setProperty(0, "a"))
        t("map", () => root.mapToItem(1, 2, 3))
        t("map", () => root.mapToItem(null, 2, 3, 4, 5, 6))
        t("map", () => root.mapFromItem("a", 2, 3))
        t("map", () => root.mapToGlobal(1))
        t("next", () => root.nextItemInFocusChain(1, 2) === root)
        t("next", () => root.nextItemInFocusChain("") === root)
        t("polish", () => root.ensurePolished(3))
        Qt.quit()
    }
}
