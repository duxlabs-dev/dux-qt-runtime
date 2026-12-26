import QtQuick
import QtQuick.Controls

Window {
    visible: true
    width: 400
    height: 350
    title: "Access"
    Component.onCompleted: {
        Qt.application.name = "accessible-demo"
        Qt.application.displayName = "Display Demo"
    }
    Column {
        TextEdit { text: "abc\nxyz"; Accessible.name: "editor" }
        TextInput { text: "abc"; Accessible.name: "single" }
        TextInput { text: "ABC"; Accessible.name: "multi"; Accessible.multiLine: true }
        Button { text: "Open"; onClicked: overlay.open() }
        Button { text: "Rename"; onClicked: Qt.application.name = "changed" }
    }
    Popup {
        id: overlay
        width: 160
        height: 100
        modal: true
        enter: null
        exit: null
        Button { text: "Done"; onClicked: overlay.close() }
    }
}
