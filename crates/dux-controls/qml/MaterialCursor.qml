import QtQuick
import QtQuick.Controls.Material

Rectangle {
    id: caret
    width: 2
    color: parent.Material.accentColor
    visible: parent.activeFocus && !parent.readOnly && parent.selectionStart === parent.selectionEnd
    onXChanged: restart()
    onYChanged: restart()
    onVisibleChanged: restart()
    function restart() {
        opacity = 1
        if (flash.running) flash.restart()
    }
    Timer {
        id: flash
        interval: Qt.styleHints.cursorFlashTime / 2
        repeat: true
        running: caret.visible && interval > 0
        onTriggered: caret.opacity = 1 - caret.opacity
    }
}
