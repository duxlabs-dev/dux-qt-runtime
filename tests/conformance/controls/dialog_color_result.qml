import QtQuick
import QtQuick.Dialogs
Window {
    ColorDialog { id:c; options: ColorDialog.DontUseNativeDialog
        onVisibleChanged: console.log("visible",visible,result)
        onAccepted: console.log("accept",visible,result)
        onRejected: console.log("reject",visible,result)
    }
    Component.onCompleted: {
        c.accept()
        console.log(c.result)
        c.open()
        c.accept()
        c.open()
        c.done(7)
        c.open()
        c.close()
        console.log(c.result)
        Qt.quit()
    }
}
