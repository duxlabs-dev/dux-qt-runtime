import QtQuick
import QtQuick.Dialogs
Window {
    MessageDialog {
        id: m
        buttons: MessageDialog.Yes | MessageDialog.No
        onButtonClicked: (button,role)=>console.log("clicked",button,role,result,visible)
        onAccepted: console.log("accept",result,visible)
        onRejected: console.log("reject",result,visible)
    }
    Component.onCompleted: {
        console.log(m.visible,m.result,typeof m.handleClick)
        m.open()
        console.log(m.visible,m.result)
        m.accept()
        console.log(m.visible,m.result)
        m.open()
        m.reject()
        console.log(m.visible,m.result)
        m.open()
        m.close()
        console.log(m.visible,m.result)
        Qt.quit()
    }
}
