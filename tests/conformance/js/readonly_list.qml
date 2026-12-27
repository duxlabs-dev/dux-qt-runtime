import QtQuick

// What a read-only list says to the ways of changing it.
QtObject {
    readonly property list<int> l: [3, 1]
    Component.onCompleted: {
        const v = l
        for (const f of [() => l[0] = 4, () => v[0] = 4, () => v[5] = 4, () => l.splice(0, 1), () => l.sort(), () => v.reverse()]) {
            try { f(); console.log("went") } catch (e) { console.log(e) }
        }
        console.log(l)
        Qt.quit()
    }
}
