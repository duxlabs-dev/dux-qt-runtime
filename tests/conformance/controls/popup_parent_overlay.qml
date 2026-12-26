import QtQuick
import QtQuick.Controls

// A popup whose parent is the overlay of its own window, declared in what only later gets a window.
Window {
    id: root
    visible: true
    width: 100
    height: 100

    Component {
        id: page
        Item {
            property alias first: one
            Popup {
                id: one
                parent: Overlay.overlay
                width: parent?.width ?? 0
                onParentChanged: console.log("parent", parent === root.Overlay.overlay, width)
                Overlay.onOverlayChanged: console.log("overlay", Overlay.overlay === root.Overlay.overlay)
            }
        }
    }
    Item { id: place }
    Loader { id: loader }

    Component.onCompleted: {
        loader.sourceComponent = page
        console.log("loaded", loader.item.first.parent === Overlay.overlay)
        loader.sourceComponent = null
        const loose = page.createObject(null)
        console.log("loose", loose.first.parent === loose)
        loose.parent = place
        console.log("placed", loose.first.parent === Overlay.overlay, loose.first.width)
        loose.parent = null
        console.log("taken", loose.first.parent === Overlay.overlay)
        loose.parent = place
        console.log("back", loose.first.parent === Overlay.overlay)
        Qt.quit()
    }
}
