import QtQuick

// destroy and toString keep to their object wherever they are called from.
Item {
    id: root
    Component {
        id: maker
        QtObject {
            property int number
            signal told(int a)
            onTold: a => console.log("told", number, a)
            Component.onDestruction: console.log("gone", number)
        }
    }
    Component.onCompleted: {
        const [a, b, c] = [1, 2, 3].map(number => maker.createObject(root, { number }))
        const { destroy, toString, told } = a
        console.log(typeof destroy, toString() === String(a), toString() === String(b))
        told(5)
        destroy()
        Qt.callLater(b.destroy)
        for (const f of [c.destroy]) f()
        Qt.callLater(() => console.log("later"))
    }
    Timer { interval: 60; running: true; onTriggered: Qt.quit() }
}
