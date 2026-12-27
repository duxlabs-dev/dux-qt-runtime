// Keys and categories with characters that mean something in the file.
import QtQml
import QtCore
QtObject {
    property Settings store: Settings { location: Qt.resolvedUrl("settings/keys.ini") }
    Component.onCompleted: {
        for (const key of ["#a", ";a", " a", "[x", "a\tb", "raw key", "raw[key", "#comment", "comment"])
            console.log(JSON.stringify(key), store.value(key))
        store.category = "my #g[x]"
        console.log(store.value("in"))
        Qt.quit()
    }
}
