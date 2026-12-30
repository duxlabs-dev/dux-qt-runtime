import QtQuick
import QtQuick.Controls.Basic

Window {
    visible: true; width: 240; height: 180
    property var input: ["call openChoices", "wait 100", "call report"]
    ComboBox {
        id: box; width: 160
        textRole: "name"; valueRole: "code"
        model: ListModel {
            ListElement { name: "white"; code: 2 }
            ListElement { name: "black"; code: 4 }
        }
        delegate: ItemDelegate {
            required property int index
            required property string name
            required property int code
            text: name
            Component.onCompleted: console.log(index, name, code)
        }
    }
    function openChoices() { box.popup.open() }
    function report() {
        console.log(box.highlightedIndex, box.down, box.delegateModel.count)
        box.popup.close()
    }
}
