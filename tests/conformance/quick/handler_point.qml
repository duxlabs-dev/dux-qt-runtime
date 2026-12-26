import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["press 10 10", "move 20 20", "move 150 20", "release", "press 10 10 right", "release"]
    Item { width: 100; height: 100
        PointHandler {
            onActiveChanged: console.log("active", active, point.position, point.pressedButtons)
            onPointChanged: console.log("point", point.position, point.scenePosition, point.pressPosition, point.pressedButtons)
            onTranslationChanged: console.log("translation", translation)
        }
    }
}
