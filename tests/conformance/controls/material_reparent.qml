import QtQuick
import QtQuick.Controls.Material

Window {
    id: win
    Material.primary: Material.Lime
    Item {
        id: first
        Material.accent: Material.Teal
        Item {
            id: group
            Button {
                id: button
                readonly property color accent: Material.accent
                readonly property color inheritedPrimary: Material.primary
                readonly property color label: Material.foreground
            }
        }
    }
    Item {
        id: second
        Material.accent: Material.Blue
        Material.theme: Material.Dark
    }
    function report() {
        console.log(button.accent, button.inheritedPrimary, button.label, button.Material.theme)
    }
    Component.onCompleted: {
        report()
        button.parent = second
        report()
        win.Material.primary = Material.Red
        report()
        button.Material.accent = Material.Pink
        button.parent = first
        report()
        button.Material.accent = undefined
        report()
        Qt.quit()
    }
}
