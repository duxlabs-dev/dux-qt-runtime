import QtQml
QtObject {
    property url nativeCall: Qt.resolvedUrl("entries")
    property string asString: Qt.resolvedUrl("entries").toString()
    Component.onCompleted: {
        console.log(nativeCall, asString, Qt.resolvedUrl("entries"))
        Qt.callLater(function() { console.log(Qt.resolvedUrl("deferred")); Qt.quit() })
    }
}
