import QtQuick

Window {
    width: 200
    height: 100
    visible: true
    property var input: ["call check"]
    Item {
        id: panel
        Item {
            id: row
            onEnabledChanged: console.log("row", enabled, field.activeFocus)
            Item {
                id: field
                activeFocusOnTab: row.enabled
                onEnabledChanged: console.log("field", enabled, activeFocus)
                onActiveFocusChanged: console.log("active", activeFocus, enabled)
            }
        }
    }
    function check() {
        field.forceActiveFocus()
        panel.enabled = false
        console.log("tab", field.activeFocusOnTab)
        panel.enabled = true
    }
}
