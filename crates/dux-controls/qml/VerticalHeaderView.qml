import QtQuick
TableView {
    id: header
    property string textRole: typeof model === "number" ? "display" : ""
    property bool movableRows
    syncDirection: Qt.Vertical
    model: syncView ? syncView.rows : 0
    delegate: Text {
        required property int row
        required property var modelData
        text: typeof header.model === "number" ? modelData + 1 : typeof modelData === "object" ? modelData[header.textRole] : modelData
        horizontalAlignment: Text.AlignHCenter
    }
}
