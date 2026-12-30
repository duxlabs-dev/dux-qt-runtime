import QtQuick
import QtQuick.Controls.Basic
Item {
    ComboBox {
        id: box
        model: ["A", "B"]
        currentValue: "B"
    }
    function report(){ console.log(box.count,box.currentIndex,box.currentValue,box.currentText) }
    Component.onCompleted: {
        report()
        box.model = ["B","C"]
        report()
        box.currentValue = "Z"
        report()
        box.model = ["A","B","Z"]
        report()
        box.currentIndex=1
        box.model=["C"]
        report()
        Qt.quit()
    }
}
