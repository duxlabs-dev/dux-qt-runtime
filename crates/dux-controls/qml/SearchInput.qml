import QtQuick
import QtQuick.Templates as T
import Dux.Controls.Parts

T.TextField {
    id: editor
    required property Item field
    implicitWidth: 0
    implicitHeight: contentHeight + topPadding + bottomPadding
    verticalAlignment: TextInput.AlignVCenter
    text: field.text
    placeholderText: field.placeholderText
    selectByMouse: field.selectTextByMouse
    onTextEdited: {
        field.text = text
        field.textEdited()
        if (field.live) field.searchTriggered()
    }
    onAccepted: {
        field.accepted()
        field.searchTriggered()
    }
    FieldHint { field: editor }
}
