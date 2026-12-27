import QtQuick

Item {
    property var request: new XMLHttpRequest()
    Component.onCompleted: {
        request.onreadystatechange = function() { console.log("change", request.readyState) }
        request.open("GET", Qt.resolvedUrl("xhr_file_denied.qml"))
        request.send()
        console.log("sent", request.readyState)
        let head = new XMLHttpRequest()
        head.open("HEAD", Qt.resolvedUrl("xhr_file_denied.qml"))
        head.send()
        console.log("head", head.readyState)
    }
    Timer {
        interval: 20
        running: true
        onTriggered: { console.log("later", request.readyState); Qt.quit() }
    }
}
