import QtQuick

Window {
    visible: true; width: 100; height: 100
    property var input: ["press 10 10", "wait 40", "release"]
    TapHandler {
        longPressThreshold: Infinity
        onLongPressed: console.log("held")
        onPressedChanged: console.log(pressed, longPressThreshold)
    }
}
