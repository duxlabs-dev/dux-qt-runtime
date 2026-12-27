import QtQuick

Flipable {
    id: f; width: 100; height: 100
    front: Item { id: a } back: Item { id: b }
    transform: Rotation { origin.x: 50; axis { x: 0; y: 1; z: 0 } angle: f.back ? 180 : 0 }
    Component.onCompleted: {
        console.log(side, a.opacity, b.opacity, data.length, children.length)
        front = b; console.log(front === b, back === b); front = null; console.log(front, a.parent === f)
        Qt.quit()
    }
}
