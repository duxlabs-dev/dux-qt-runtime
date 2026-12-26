import QtQuick

// The view is told to show a row as soon as its count changes, as a strip of tiles does.
Window {
    id: window
    width: 400; height: 300; visible: true
    property var input: ["wait 100", "call fill", "wait 50", "call tell", "call more", "wait 50", "call tell", "call none", "wait 50", "call tell", "call fill", "wait 50", "call tell"]

    component Strip: ListView {
        property int show: 0
        property string name
        width: 236; height: 60; spacing: 8; clip: true
        orientation: ListView.Horizontal
        boundsBehavior: Flickable.StopAtBounds
        snapMode: ListView.SnapOneItem
        displayMarginBeginning: 100; displayMarginEnd: 100
        model: visible ? tiles : 0
        property int tiles: 0
        visible: tiles > 1
        onCountChanged: positionViewAtIndex(show, ListView.Contain)
        delegate: Item { width: 61; height: 60 }
        function say(what) { console.log(name, what, contentX, originX, contentWidth, itemAtIndex(show) !== null) }
    }

    Strip { id: four; name: "four"; show: 3 }
    Strip { id: five; name: "five"; show: 4; y: 70 }
    Strip { id: seven; name: "seven"; show: 6; y: 140 }
    Strip { id: middle; name: "middle"; show: 4; y: 210 }

    function fill() { four.tiles = 4; five.tiles = 5; seven.tiles = 7; middle.tiles = 7; }
    function tell() { for (const s of [four, five, seven, middle]) s.say("now") }
    function more() { four.tiles = 5; five.tiles = 4; seven.tiles = 8; middle.tiles = 3; }
    function none() { four.tiles = 0; five.tiles = 0; seven.tiles = 0; middle.tiles = 0 }
}
