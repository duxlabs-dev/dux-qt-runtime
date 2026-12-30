import QtQuick
import QtQuick.Controls
Item {
    ComboBox {
        id: box
        model: ["one","two","three"]
        onActivated: index => console.log("activate", index)
    }
    Component.onCompleted: {
        console.log(box.popup !== null, box.currentIndex, box.highlightedIndex)
        box.incrementCurrentIndex()
        box.incrementCurrentIndex()
        box.incrementCurrentIndex()
        console.log(box.currentIndex, box.currentText)
        box.decrementCurrentIndex()
        console.log(box.currentIndex, box.currentText)
        Qt.quit()
    }
}
