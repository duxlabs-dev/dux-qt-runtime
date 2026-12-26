import QtQuick

Item {
    property string title: "root"
    Loader {
        property string title: "loader"
        source: "loader_context/Part.qml"
    }
    Component.onCompleted: Qt.quit()
}
