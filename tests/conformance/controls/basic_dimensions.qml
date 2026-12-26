import QtQuick
import QtQuick.Controls.Basic

Item {
    Button { id: button; font.family: "Google Sans Flex"; font.pixelSize: 12 }
    ToolButton { id: tool; font.family: "Google Sans Flex"; font.pixelSize: 12 }
    TabButton { id: tab; font.family: "Google Sans Flex"; font.pixelSize: 12 }
    RoundButton { id: roundButton; font.family: "Google Sans Flex"; font.pixelSize: 12 }
    Slider { id: slider; font.family: "Google Sans Flex"; font.pixelSize: 12 }
    ProgressBar { id: progress; font.family: "Google Sans Flex"; font.pixelSize: 12 }
    SpinBox { id: spin; font.family: "Google Sans Flex"; font.pixelSize: 12 }
    ComboBox { id: combo; font.family: "Google Sans Flex"; font.pixelSize: 12 }
    ScrollBar { id: bar; font.family: "Google Sans Flex"; font.pixelSize: 12 }
    Pane { id: pane; font.family: "Google Sans Flex"; font.pixelSize: 12 }
    Page { id: page; font.family: "Google Sans Flex"; font.pixelSize: 12 }
    Component.onCompleted: {
        for (let c of [button, tool, tab, roundButton, slider, progress, spin, combo, bar, pane, page])
            console.log(c.implicitWidth, c.implicitHeight, c.padding, c.leftPadding, c.rightPadding, c.spacing)
        Qt.quit()
    }
}
