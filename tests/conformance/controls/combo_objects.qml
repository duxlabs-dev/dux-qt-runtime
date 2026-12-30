import QtQuick
import QtQuick.Controls

Item {
    ComboBox {
        id: box
        model: [{ city: "London", n: 5 }, { city: "Lima", n: 8 }]
        textRole: "city"
        valueRole: "n"
    }
    Component.onCompleted: {
        console.log(box.count, box.currentIndex, box.currentText, box.currentValue)
        console.log(box.indexOfValue(8), box.textAt(1), box.valueAt(0))
        box.currentIndex = 1
        console.log(box.currentText, box.displayText, box.currentValue)
        Qt.quit()
    }
}
