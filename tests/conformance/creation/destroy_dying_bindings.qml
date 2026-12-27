import QtQuick

Item {
    id: root
    property int source: 1
    property var branch
    onBranchChanged: console.log("branch", !!branch)
    property int outside: branch ? branch.value : -1
    onOutsideChanged: console.log("outside", outside)
    Component {
        id: make
        Item {
            property int value: second.copy
            Item { id: first; property int n: root.source }
            Item {
                id: second
                property int copy: { console.log("read", first.n); return first.n }
            }
            Component.onDestruction: {
                console.log("start", value, root.outside, !!parent)
                root.source++
                console.log("end", value, root.outside)
            }
        }
    }
    Component.onCompleted: {
        branch = make.createObject(root)
        branch.destroy()
        source++
        console.log("queued", outside)
        delay.start()
    }
    Timer {
        id: delay
        interval: 30
        onTriggered: {
            console.log("later", outside, !!root.branch)
            Qt.quit()
        }
    }
}
