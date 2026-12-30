import QtQuick
import QtQuick.Controls.Basic
Window {
    visible: true; width: 400; height: 400
    property var input: ["wait 50", "call show"]
    component Separated: Menu {
        popupType: Popup.Item
        enter: null; exit: null
        MenuSeparator {}
        MenuItem { height: 30 }
        MenuSeparator {}
        MenuSeparator {}
        MenuItem { height: 30 }
        MenuSeparator {}
    }
    Separated { id: collapsing }
    Separated { id: complete; separatorsCollapsible: false }
    function report(name, menu) {
        let rows = []
        for (let n = 0; n < menu.count; n++)
            rows.push(menu.itemAt(n).visible + " " + menu.itemAt(n).height)
        console.log(name, rows.join(", "))
    }
    function show() {
        collapsing.open()
        report("collapsing", collapsing)
        collapsing.separatorsCollapsible = false
        report("no longer", collapsing)
        collapsing.close()
        complete.open()
        report("complete", complete)
        complete.separatorsCollapsible = true
        report("now collapsing", complete)
    }
}
