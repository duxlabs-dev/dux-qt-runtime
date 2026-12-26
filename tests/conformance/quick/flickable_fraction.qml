import QtQuick

// Where a Flickable rests between two pixels.
Window {
    visible: true
    width: 200
    height: 200
    property var input: ["wait 50", "call show", "call plain", "call show", "wait 200", "call show", "call size", "call show", "wait 200", "call show",
        "call plain", "wait 100", "call show", "move 50 50", "wait 100", "call show", "press 50 50", "release 50 50", "wait 100", "call show"]
    function show() { console.log(a.contentY.toFixed(2), b.contentY.toFixed(2), c.contentY.toFixed(2), a.moving, a.contentItem.y.toFixed(2)) }
    function plain() { a.contentY = 38.8; b.contentY = 38.8; c.contentY = 38.8 }
    function size() { a.height = 151; b.contentHeight = 1001; c.height = 151 }
    Flickable { id: a; width: 60; height: 150; contentHeight: 1000; onHeightChanged: if (height == 150) contentY = 20.4 }
    Flickable { id: b; x: 60; width: 60; height: 150; contentHeight: 1000 }
    ListView { id: c; x: 120; width: 60; height: 150; model: 100; delegate: Item { width: 60; height: 20 } }
}
