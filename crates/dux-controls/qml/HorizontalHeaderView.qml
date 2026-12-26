import QtQuick
TableView {
    id: header
    _transpose: true
    property string textRole: typeof model === "number" ? "display" : ""
    property bool movableColumns
    syncDirection: Qt.Horizontal
    model: syncView ? syncView.columns : 0
    delegate: Text {
        required property int column
        required property var modelData
        text: typeof header.model === "number" ? modelData + 1 : typeof modelData === "object" ? modelData[header.textRole] : modelData
        horizontalAlignment: Text.AlignHCenter
    }
}
