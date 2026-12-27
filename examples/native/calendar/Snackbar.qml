import QtQuick
import qs.Common
import qs.Services
import Companion

Item {
    z: 1000
    visible: bar.opacity > 0

    SnackbarView {
        id: bar

        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: Theme.spacingL
        theme: Theme
        message: ToastService.message
        action: ToastService.actionLabel
        opacity: ToastService.active ? 1 : 0
        onTriggered: ToastService.runAction()

        Behavior on opacity {
            NumberAnimation {
                duration: 150
            }
        }
    }
}
