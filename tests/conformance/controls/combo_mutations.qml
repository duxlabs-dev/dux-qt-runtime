import QtQuick
import QtQuick.Controls.Basic
Item {
    ComboBox {
        id: box
        model: ListModel {
            id: rows
            ListElement { title: "A"; code: 1 }
            ListElement { title: "B"; code: 2 }
        }
        textRole: "title"
        valueRole: "code"
        delegate: ItemDelegate {
            required property string title
            required property int code
            text: title + code
        }
    }
    function report() {
        console.log(box.count, box.currentIndex, box.currentText, box.currentValue, box.delegateModel.count)
    }
    Component.onCompleted: Qt.callLater(() => {
        report()
        box.currentIndex = 1
        rows.insert(0, {title: "C", code: 3})
        report()
        rows.setProperty(1, "title", "changed")
        report()
        rows.remove(0)
        report()
        rows.remove(1)
        report()
        rows.clear()
        report()
        rows.append({title:"Z", code:9})
        report()
        Qt.quit()
    })
}
