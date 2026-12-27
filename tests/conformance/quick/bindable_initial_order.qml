import QtQuick

Item {
    id: view
    property var host: null
    readonly property bool settled: { console.log("settled"); return !!host }
    readonly property real hostHeight: { console.log("hostHeight"); return host?.height ?? 0 }
    readonly property real target: settled && host.visible ? hostHeight : -1
    clip: { console.log("clip"); return hostHeight > height }
    Item {
        height: { console.log("height"); return view.clip ? view.height : view.height * 2 }
    }
    Component.onCompleted: {
        host = view
        host = null
        Qt.quit()
    }
}
