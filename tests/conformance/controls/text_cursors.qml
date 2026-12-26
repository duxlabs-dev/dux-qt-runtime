import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Templates as T

Window {
    visible: true; width: 340; height: 140
    property var input: ["move 30 20", "cursor", "move 220 20", "cursor", "move 30 95", "cursor", "move 300 125", "cursor"]
    TextField { width: 150; height: 40; placeholderText: "Notes" }
    T.TextField { x: 170; width: 150; height: 40 }
    Flickable {
        y: 55; width: 150; height: 70
        TextArea.flickable: TextArea { text: "Short" }
    }
}
