import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["press 50 180", "move 50 150", "move 50 125", "move 50 100", "move 50 70", "move 50 40", "release", "call report"]
    function report() { console.log(f.maximumFlickVelocity, f.flicking, f.verticalVelocity.toFixed(2)) }
    Flickable {
        id: f
        width: 200; height: 200; contentWidth: 200; contentHeight: 1000
        maximumFlickVelocity: NaN
    }
}
