import QtQuick
import QtQuick.Templates as T
import QtQuick.Controls.Basic as Basic

Item {
    T.Control { id: control; contentItem: Item { implicitWidth: 20; implicitHeight: 12 } }
    T.CheckBox { id: check }
    T.Pane { id: pane }
    Basic.Button { id: button }
    Component.onCompleted: {
        console.log(control.implicitWidth, control.implicitHeight, control.implicitContentWidth, control.implicitContentHeight)
        console.log(check.padding, check.spacing, check.implicitWidth, check.contentItem === null, check.checkable)
        console.log(pane.padding, pane.implicitHeight, pane.contentItem === null)
        console.log(button.padding, button.implicitWidth)
        Qt.quit()
    }
}
