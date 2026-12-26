import QtQuick.Controls.Material
import QtQuick.Templates as T
T.Label {
    color: enabled ? Material.foreground : Material.hintTextColor
    linkColor: Material.accent
}
