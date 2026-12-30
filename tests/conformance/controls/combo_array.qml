import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    ComboBox {
        id: combo; model: ["red", "green", "blue"]
        onActivated: index => console.log("activated", index)
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(combo.count, combo.currentIndex, combo.currentText, combo.find("green"))
            combo.currentIndex = 2
            console.log(combo.currentValue, combo.displayText)
            combo.currentIndex = -1
            console.log(JSON.stringify(combo.currentText), combo.currentValue)
            Qt.quit()
        }
    }
}
