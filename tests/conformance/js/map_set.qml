import QtQuick

Item {
    Component.onCompleted: {
        let set = new Set([3,2,3,1])
        let m = new Map([["a",1], ["b",2]])
        console.log(set.size, Array.from(set), m.size, m.get("a"), Array.from(m.keys()))
        Qt.quit()
    }
}
