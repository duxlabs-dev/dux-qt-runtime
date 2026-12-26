pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: body
    property string label: "outer"
    Component {
        id: factory
        Item {
            property var body: body
            property string label: "inner"
            Component.onCompleted: console.log(body === parent, label)
        }
    }
    Loader {
        id: loaded
        sourceComponent: Item {
            property var body: body
            property string label: "loaded"
            Component.onCompleted: console.log(body === parent.parent, label)
        }
    }
    Component.onCompleted: {
        factory.createObject(body)
        Qt.quit()
    }
}
