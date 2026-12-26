import QtQuick
import QtQuick.Controls.Material

Item {
    id: root
    Material.accent: Material.Teal
    Button { id: button; text: "OK" }
    function report() {
        console.log(button.Material.accentColor, button.Material.primaryColor, button.Material.primaryTextColor,
                    button.Material.hintTextColor, button.Material.textSelectionColor, button.Material.dividerColor)
        console.log(button.Material.switchCheckedTrackColor, button.Material.switchCheckedHandleColor, button.Material.toolBarColor)
        console.log(button.Material.buttonHeight, button.Material.touchTarget, button.Material.dialogRoundedScale)
        console.log(button.leftPadding, button.rightPadding, button.Material.elevation, button.Material.roundedScale)
    }
    Component.onCompleted: {
        report()
        Material.theme = Material.Dark
        Material.primary = Material.Orange
        report()
        button.flat = true
        report()
        Qt.quit()
    }
}
