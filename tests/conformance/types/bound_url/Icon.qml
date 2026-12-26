import QtQuick
Item {
    property string name: "test"
    property url pack: Qt.resolvedUrl("../shaders/icon.qsb")
    property url file: Qt.resolvedUrl(name + ".svg")
}
