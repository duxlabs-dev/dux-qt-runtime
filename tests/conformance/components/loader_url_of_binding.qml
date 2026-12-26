import QtQuick
import "loader_url_of_binding/other"

// A relative url of a binding is meant from the document of the binding, whoever makes it run again.
Item {
    id: root
    property bool shown: false

    Setter { id: setter; target: root }
    Loader { id: loader; source: root.shown ? "loader_url_of_binding/Part.qml" : "" }

    Component.onCompleted: {
        setter.show()
        console.log(loader.status === Loader.Ready, loader.item?.objectName)
        console.log(String(loader.source).split("/").slice(-2))
        Qt.quit()
    }
}
