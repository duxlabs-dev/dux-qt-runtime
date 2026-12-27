import QtQuick
Item {
    id: root
    property color c: "red"
    property url u: "file:///x y"
    property list<int> ints: [1, 2]
    Timer { id: tm }
    Item { id: it; x: 5; Item { id: inner } }
    TextInput { id: ti }
    FontMetrics { id: fm }
    TextMetrics { id: tmm }
    ListView { id: lv; model: 3; delegate: Item {} }
    Component { id: comp; Item {} }
    function t(n, f) { try { console.log(n, f()) } catch (e) { console.log(n, "threw", e) } }
    Component.onCompleted: {
        const all = { num: 1.5, nan: NaN, big: 1e21, str: "x", nul: null, und: undefined, obj: {}, vo: { valueOf() { return 7 }, toString() { return "ts" } }, arr: [1], arr2: [1, 2], item: root, bool: true, color: root.c, date: new Date(0), fn: x => x, re: /a/, sym: Math, pt: Qt.point(1, 2), rect: Qt.rect(1, 2, 3, 4), list: root.ints, type: Text, en: Text.AlignRight }
        for (const [n, v] of Object.entries(all)) {
            t("string " + n, () => { ti.text = ""; ti.insert(0, v); return ti.text })
            t("int " + n, () => { ti.text = "abcdefghijkl"; ti.cursorPosition = 0; ti.select(0, 0); ti.moveCursorSelection(v); return ti.selectedText })
            t("double " + n, () => Qt.point(v, 1).x)
            t("point " + n, () => it.contains(v))
            t("item " + n, () => it.mapToItem(v, 1, 1))
            t("item2 " + n, () => it.mapToItem(null, v))
            t("item3 " + n, () => it.mapToItem(null, 1, v))
            t("url " + n, () => Qt.url(v))
            t("var " + n, () => Qt.isQtObject(v))
        }
        t("item", () => it.mapToItem(tm, 1, 1))
        t("item", () => it.mapToItem(null, 1))
        t("item", () => it.mapToItem(null))
        t("item", () => it.mapToItem())
        t("item", () => it.mapToItem(null, 1, 2, 3))
        t("item", () => it.mapToItem(null, 1, 2, 3, 4))
        t("item", () => it.mapToItem(null, Qt.rect(1, 2, 3, 4)))
        t("item", () => it.mapToItem(null, Qt.point(1, 2)))
        t("item", () => it.mapToItem(null, Qt.size(1, 2)))
        t("item", () => it.mapFromGlobal("a", 1))
        Qt.quit()
    }
}
