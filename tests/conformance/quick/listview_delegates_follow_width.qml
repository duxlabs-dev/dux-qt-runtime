import QtQuick

// The rows are as wide as a part of the view, which gets wider and narrower while it is scrolled.
Window {
    id: window
    width: 400; height: 100; visible: true
    property var input: ["wait 100", "call middle", "wait 50",
        "call wider", "wait 50", "call settled", "call narrower", "wait 50", "call settled", "call back", "wait 50", "call settled",
        "call wide", "wait 50", "call settled", "call back", "wait 50", "call end", "wait 50", "call wide", "wait 50", "call settled", "call back", "wait 50", "call settled"]

    function say(what) { console.log(what, list.contentX.toFixed(1), list.originX.toFixed(1), list.contentWidth.toFixed(1), list.indexAt(list.contentX + 1, 5)) }
    function wider() { list.width = 284 }
    function narrower() { list.width = 260 }
    function back() { list.width = 236 }
    function wide() { list.width = 328 }
    function settled() { say("settled") }
    function middle() { list.contentX = 138; say("middle") }
    function end() { list.positionViewAtEnd(); say("end") }

    ListView {
        id: list
        width: 236; height: 60; spacing: 8; clip: true
        orientation: ListView.Horizontal
        boundsBehavior: Flickable.StopAtBounds
        snapMode: ListView.SnapOneItem
        displayMarginBeginning: 100; displayMarginEnd: 100
        model: 7
        delegate: Rectangle { required property int index; width: list.width / 4 + 2; height: 60; color: "steelblue" }
    }
}
