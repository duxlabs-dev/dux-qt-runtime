import QtQuick
import QtQuick.Controls.Material

Control {
    font.family: "Google Sans Flex"
    Button { id: button }
    CheckBox { id: check }
    RadioButton { id: radio }
    Switch { id: toggle }
    ToolButton { id: tool }
    TabButton { id: tab }
    RoundButton { id: roundButton }
    Slider { id: slider }
    ProgressBar { id: progress }
    SpinBox { id: spin }
    ComboBox { id: combo }
    ScrollBar { id: bar }
    Pane { id: pane }
    Page { id: page }
    Component.onCompleted: {
        for (let c of [button, tool, tab, roundButton, slider, progress, spin, combo, bar, pane, page, check, radio, toggle])
            console.log(c.implicitWidth, c.implicitHeight, c.padding, c.leftPadding, c.rightPadding, c.spacing, c.topPadding,c.bottomPadding,c.topInset,c.bottomInset,c.implicitBackgroundWidth)
        Qt.quit()
    }
}
