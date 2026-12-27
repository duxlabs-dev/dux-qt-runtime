import QtQuick
import QtQml.Models

Item {
    Repeater {
        model: 3
        delegate: DelegateChooser {
            DelegateChoice { index: 1; Item { Component.onCompleted: console.log("middle", index) } }
            DelegateChoice { Item { Component.onCompleted: console.log("other", index) } }
        }
    }
    Component.onCompleted: Qt.quit()
}
