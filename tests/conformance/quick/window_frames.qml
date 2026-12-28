import QtQuick

Window {
    width: 200; height: 100; visible: true
    property int swapped
    property var input: ["wait 60", "call ask", "wait 80", "call report"]
    property bool asked: false
    onAfterAnimating: if (asked) { asked = false; console.log("animating") }
    onFrameSwapped: ++swapped
    function ask() { asked = true; requestUpdate(); console.log(swapped > 0) }
    function report() { console.log(asked) }
}
