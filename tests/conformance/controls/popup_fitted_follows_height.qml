import QtQuick
import QtQuick.Controls.Basic

// Only the width has no room: the height still follows the content.
Window {
    id: root

    width: 200
    height: 400
    visible: true

    Popup {
        id: popup

        margins: 0
        padding: 0
        popupType: Popup.Item
        contentItem: Item {
            id: content

            implicitWidth: 300
            implicitHeight: 40
        }
    }

    function show(what) {
        console.log(what, popup.width, popup.height);
    }

    Component.onCompleted: Qt.callLater(() => {
        popup.open();
        Qt.callLater(() => {
            show("open");
            content.implicitHeight = 90;
            Qt.callLater(() => {
                show("higher");
                Qt.quit();
            });
        });
    })
}
