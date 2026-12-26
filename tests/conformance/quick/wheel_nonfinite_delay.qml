import QtQuick

Window {
    visible: true; width: 100; height: 100
    property var input: ["wheel 10 10 0 120", "wait 40", "call report"]
    function report() {
        if (w.rotation !== 15) console.log("unexpected rotation", w.rotation)
        console.log(w.active, w.activeTimeout)
    }
    WheelHandler { id: w; activeTimeout: NaN }
}
