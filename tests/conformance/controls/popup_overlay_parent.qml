import QtQuick
import QtQuick.Controls

Window {
    id: w

    component Shown: Popup {
        parent: Overlay.overlay
        width: 100
        height: 50
        onParentChanged: console.log(objectName, "parent", parent)
        Component.onCompleted: console.log(objectName, "completed", parent)
    }

    width: 300
    height: 200
    visible: true

    Shown { objectName: "in window" }
    Item { Shown { objectName: "in item" } }
    Item { id: host }
    Loader {
        id: loader
        active: false
        sourceComponent: Shown { objectName: "loaded" }
    }
    Loader {
        id: plain
        active: false
        sourceComponent: Popup {
            onParentChanged: console.log("plain parent", parent)
            onWindowChanged: w => console.log("plain window", !!w)
        }
    }
    Component { id: shown; Shown { objectName: "made" } }
    Component { id: bare; Popup {} }
    Timer {
        interval: 60
        running: true
        onTriggered: {
            loader.active = true;
            plain.active = true;
            console.log(plain.item.parent === plain, plain.width, plain.implicitWidth);
            console.log(shown.createObject(host).parent === w.Overlay.overlay);
            console.log(shown.createObject(null).parent);
            const b = bare.createObject(host);
            console.log(b.parent === host, b.Overlay.overlay === w.Overlay.overlay);
            b.parent = null;
            console.log(b.Overlay.overlay);
            Qt.quit();
        }
    }
}
