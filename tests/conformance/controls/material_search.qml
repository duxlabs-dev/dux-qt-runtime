import QtQuick
import QtQuick.Controls.Material
Item {
    SearchField { id: field; placeholderText: "Search" }
    Component.onCompleted: {
        console.log(field.implicitWidth, field.implicitHeight, field.leftPadding, field.rightPadding, field.implicitContentHeight)
        field.text = "Meeting"
        console.log(field.rightPadding, field.contentItem.text)
        Qt.quit()
    }
}
