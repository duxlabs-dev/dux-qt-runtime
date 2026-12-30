import QtQuick
import QtQuick.Controls.Basic

// An entry is as wide as the menu and as high as it wants to be, also when that changes later.
Window {
    id: root

    width: 400
    height: 400
    visible: true

    function show(what) {
        console.log(what, entry.width, entry.height, below.y, menu.height);
    }

    Menu {
        id: menu

        width: 100
        padding: 0
        popupType: Popup.Item

        MenuItem {
            id: entry

            implicitWidth: 50
            implicitHeight: 30
        }
        MenuItem {
            id: below

            implicitHeight: 20
        }
    }

    Component.onCompleted: {
        menu.open();
        Qt.callLater(() => {
            show("open");
            menu.width = 200;
            show("wider");
            entry.implicitHeight = 50;
            Qt.callLater(() => {
                show("higher");
                Qt.quit();
            });
        });
    }
}
