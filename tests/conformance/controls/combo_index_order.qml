// Qt 6.8
import QtQuick
import QtQuick.Controls.Basic

Item {
    property var seen: []
    ComboBox {
        id: box
        model: ["a", "b", "c"]
        onCurrentIndexChanged: seen.push("index " + currentIndex + currentText + displayText)
        onCurrentTextChanged: seen.push("text " + currentText)
        onCurrentValueChanged: seen.push("value " + currentValue)
        onDisplayTextChanged: seen.push("display " + displayText)
        onEditTextChanged: seen.push("edit " + editText)
    }
    function report(what) { console.log(what, seen.join(", ")); seen = [] }
    Component.onCompleted: {
        report("made")
        box.currentIndex = 2
        report("set")
        box.currentIndex = -1
        report("none")
        box.incrementCurrentIndex()
        report("next")
        box.model = ["x", "y"]
        report("model")
        Qt.quit()
    }
}
