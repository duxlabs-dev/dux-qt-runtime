import QtQml
import Qt.labs.settings
QtObject {
    property Settings store: Settings {
        fileName: Qt.resolvedUrl("settings/sample.ini").toString().slice(7)
        property bool enabled: true
    }
    Component.onCompleted: {
        console.log(store.enabled,store.category,store.value("missing",7))
        store.sync()
        console.log(store.value("extra"))
        Qt.quit()
    }
}
