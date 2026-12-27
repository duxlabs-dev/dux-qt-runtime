import QtQuick
import QtQuick.Controls.Basic

Item {
    ToolTip {
        id: tip
        text: "first"
        contentItem: Text { text: "[" + tip.text + "]" }
    }
    Component.onCompleted: {
        console.log(tip.contentItem.text)
        tip.text = "next"
        console.log(tip.contentItem.text)
        Qt.quit()
    }
}
