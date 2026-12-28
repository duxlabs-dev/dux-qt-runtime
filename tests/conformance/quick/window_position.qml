import QtQuick
Window {
    id: w; x: 40; width: 100; height: 100
    onXChanged: console.log("x", x, y)
    onYChanged: console.log("y", x, y)
    Item { id: i; x: 5; y: 6 }
    Window { id: v; width: 50; height: 50; onXChanged: console.log("v.x", x); onYChanged: console.log("v.y", y) }
    property int n
    function at(s) { console.log(s, x, y, i.mapToGlobal(0, 0), v.x, v.y) }
    Component.onCompleted: {
        at("start")
        w.y = 50
        at("set")
        w.show()
        v.show()
        at("shown")
        console.log(JSON.stringify([Screen.name, Screen.manufacturer, Screen.model, Screen.serialNumber]))
    }
    Timer {
        interval: 60; repeat: true; running: true
        onTriggered: {
            at("turn " + n)
            switch (n++) {
            case 0: w.x = 70; console.log("now", w.x); w.y = 71; break
            case 1: w.setGeometry(10, 20, 100, 100); console.log("geometry", w.x, w.y); break
            case 2: w.hide(); w.x = 90; console.log("hidden", w.x); break
            case 3: w.show(); break
            case 4: v.x = 7; v.y = 8; break
            case 5: v.x = 7.6; console.log(v.x); break
            case 6: Qt.quit()
            }
        }
    }
}
