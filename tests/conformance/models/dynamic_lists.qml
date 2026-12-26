import QtQuick

// A list in a dynamic role has a row for each of its values, whatever they are.
Item {
    ListModel { id: m; dynamicRoles: true }
    Component.onCompleted: {
        m.append({ a: [1, "x", { q: 1 }], b: [] })
        console.log(m.get(0).a.count, m.get(0).a.get(2).q, m.get(0).a.get(0)?.q, m.get(0).b.count, m.get(0).a.dynamicRoles)
        Qt.quit()
    }
}
