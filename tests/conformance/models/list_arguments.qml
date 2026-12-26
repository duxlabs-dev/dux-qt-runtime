import QtQuick
import QtQml.Models

// Calls with too few arguments or none.
Item {
    ListModel { id: m; onCountChanged: console.log("count", count) }
    ObjectModel { id: om; Item { objectName: "a" } Item { objectName: "b" } }

    function t(name, f) {
        let v
        try { v = f() } catch (e) { v = String(e) }
        console.log(name, v)
    }

    Component.onCompleted: {
        m.append({ a: "x", n: 1 })
        t("insert", () => m.insert(0, { n: 2 }))
        t("insert 1", () => m.insert(0))
        t("append", () => m.append())
        t("append null", () => m.append(null))
        t("set", () => m.set())
        t("set 1", () => m.set(0))
        t("setProperty 1", () => m.setProperty(0))
        t("setProperty 2", () => m.setProperty(0, "a"))
        t("remove", () => m.remove())
        t("remove 3", () => m.remove(0, 1, 2))
        t("remove 0", () => m.remove(0, 0))
        t("move", () => m.move(0))
        t("move 2", () => m.move(0, 1))
        t("get", () => m.get())
        t("on", () => { m.dynamicRoles = true; return m.dynamicRoles })
        m.clear()
        t("on, empty", () => { m.dynamicRoles = true; return m.dynamicRoles })
        t("object get", () => om.get())
        t("object get 9", () => om.get(9))
        t("object insert", () => om.insert(0))
        t("object remove", () => om.remove())
        t("object move", () => om.move(0))
        Qt.quit()
    }
}
