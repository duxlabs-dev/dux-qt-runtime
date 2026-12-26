import QtQuick

// What may be written in a ListElement, and in a ListModel.
Item {
    id: root

    function of(text) {
        let m
        try {
            m = Qt.createQmlObject(`import QtQuick\nListModel { ${text} }`, root, "made")
        } catch (e) {
            console.log(text, "|", e.qmlErrors.map(q => `${q.lineNumber}:${q.columnNumber} ${q.message}`).join("; "))
            return
        }
        let v = m.count ? m.get(0).x : undefined
        console.log(text, "|", m.count, m.dynamicRoles, typeof v, typeof v == "object" && v ? v.count : String(v))
        m.destroy()
    }

    Component.onCompleted: {
        for (let e of ["x: 3", "x: -3", "x: \"a\"", "x: true", "x: Qt.red", "x: Text.AlignRight", "x: []", "x: ListElement { y: 1 }",
                "x: [ListElement { y: 1 }, ListElement { y: 2 }]", "x: 1 + 2", "x: undefined", "x: [1]", "x: {}", "x: -(4)",
                "x: Item {}", "x: [ListElement {}, Item {}]", "x.y: 3", "Item {}", "ListElement {}"])
            of(`ListElement { ${e} }`)
        of("nope: 3; ListElement { x: 3 }")
        of("onNope: x()")
        of("Item {}")
        of("ListElement {} ListElement {}")
        of("dynamicRoles: true; ListElement { x: 1 } ListElement { x: \"a\"; y: 2 }")
        of("ListElement { x: 1 } dynamicRoles: false")
        Qt.quit()
    }
}
