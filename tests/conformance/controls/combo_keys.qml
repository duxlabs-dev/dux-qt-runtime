import QtQuick
import QtQuick.Controls.Basic

Window {
    width: 300; height: 300; visible: true
    property var input: ["key Down", "call report", "key Space", "wait 120", "call report",
                         "key Down", "call report", "key Return", "wait 160", "call report",
                         "key Space", "key Up", "key Escape", "wait 160", "call report"]
    ComboBox {
        id: box; focus: true
        model: ["One","Two","Three"]
        onActivated: i => console.log("activated",i)
        onHighlighted: i => console.log("highlighted",i)
    }
    function report() {
        console.log(box.currentIndex, box.highlightedIndex, box.popup.visible, box.down)
    }
}
