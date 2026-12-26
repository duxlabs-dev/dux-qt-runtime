import QtQuick
Item {
    ListModel { id: lm; ListElement { n: 1 } ListElement { n: 2 } }
    DelegateModel { id: dm; model: lm; delegate: Item {} }
    DelegateModel { id: d2; model: 3; delegate: Item {} }
    function s(what, f) { try { console.log(what, f()) } catch (e) { console.log(what, "throws", e) } }
    Component.onCompleted: {
        s("mi", () => dm.modelIndex(1)); s("mi", () => dm.modelIndex(1).row); s("mi bad", () => dm.modelIndex(9)); s("mi valid", () => dm.modelIndex(9).valid)
        s("d2", () => d2.modelIndex(1)); s("p", () => dm.parentModelIndex()); s("root", () => dm.rootIndex)
        s("lm index", () => lm.index(1, 0)); s("data", () => lm.data(lm.index(1, 0), 0)); s("data", () => lm.data(dm.modelIndex(0), 0))
        s("set root", () => { dm.rootIndex = dm.modelIndex(0); return dm.count }); s("root", () => dm.rootIndex)
        s("rowCount", () => lm.rowCount()); s("col", () => lm.columnCount()); s("hasIndex", () => lm.hasIndex(1, 0)); s("flags", () => lm.flags(lm.index(0, 0)))
        Qt.quit()
    }
}
