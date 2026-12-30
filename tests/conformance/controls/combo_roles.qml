import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    ComboBox {
        id: combo; textRole: "name"; valueRole: "code"
        model: ListModel {
            ListElement { name: "Paris"; code: 3 }
            ListElement { name: "Oslo"; code: 7 }
        }
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(combo.currentText, combo.currentValue, combo.valueAt(1))
            combo.currentIndex = combo.indexOfValue(7)
            console.log(combo.currentIndex, combo.currentText, combo.currentValue)
            Qt.quit()
        }
    }
}
