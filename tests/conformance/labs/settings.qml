import QtQml
import QtCore
QtObject {
    property Settings store: Settings {
        category: "ui"
        location: Qt.resolvedUrl("settings/sample.ini")
        property int count: 4
        property string title: "title"
    }
    Component.onCompleted: {
        console.log(store.category,store.count,store.title,store.value("missing",7))
        store.sync()
        console.log(store.value("count"),store.value("extra"))
        store.category = "other"
        console.log(store.value("extra","none"),store.count)
        Qt.quit()
    }
}
