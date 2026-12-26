import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Material

Item {
    width: 300; height: 150
    property string description: "Meeting notes on a long line that should wrap"
    ColumnLayout {
        anchors.fill: parent
        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Flickable {
                id: view
                anchors.fill: parent
                anchors.margins: 8
                clip: true
                contentWidth: width
                TextArea.flickable: TextArea {
                    id: edit
                    wrapMode: TextEdit.Wrap
                    background: null
                    font.family: "Google Sans Flex"
                    font.pixelSize: 16
                    text: description
                    onTextChanged: description = text
                    Text {
                        anchors.fill: parent
                        anchors.leftMargin: edit.leftPadding
                        anchors.topMargin: edit.topPadding
                        visible: edit.length === 0 && edit.preeditText.length === 0
                        text: "Notes"
                        font: edit.font
                        wrapMode: Text.Wrap
                    }
                }
            }
        }
    }
    Component.onCompleted: Qt.callLater(function(){
        console.log(edit.width,edit.height,edit.topInset,edit.topPadding,edit.bottomPadding,edit.implicitHeight,edit.lineCount,edit.cursorDelegate !== null)
        Qt.quit()
    })
}
