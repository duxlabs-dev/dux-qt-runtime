import QtQuick

Flipable {
    id: f; width: 100; height: 100
    front: Item { id: a; onEnabledChanged: console.log("a", enabled); onVisibleChanged: console.log("a visible", visible) }
    back: Item { id: b; onEnabledChanged: console.log("b", enabled) }
    property alias angle: r.angle
    transform: Rotation { id: r; origin.x: 50; origin.y: 50; axis { x: 0; y: 1; z: 0 } }
    onSideChanged: console.log("side", side)
    Component.onCompleted: {
        console.log(side, a.parent === f, b.parent === f, a.visible, b.visible, a.opacity, b.opacity, a.enabled, b.enabled, Flipable.Back)
        angle = 180; console.log(side, a.opacity, b.opacity, a.enabled, b.enabled)
        angle = 89; console.log(side, a.opacity, b.opacity)
        Qt.quit()
    }
}
