import QtQuick
import QtQuick.Controls.Basic

Item {
    TextArea { id: area; text: "Note"; placeholderText: "Notes" }
    Text { id: measure; font: area.font; text: area.placeholderText }
    Component.onCompleted: {
        console.log(area.implicitWidth === measure.implicitWidth + area.leftPadding + area.rightPadding,
                    area.implicitWidth > area.contentWidth + area.leftPadding + area.rightPadding)
        area.text = "longer notes"
        console.log(area.implicitWidth === area.contentWidth + area.leftPadding + area.rightPadding)
        Qt.quit()
    }
}
