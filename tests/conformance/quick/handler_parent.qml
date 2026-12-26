import QtQuick

Window {
    id: win
    visible: true; width: 200; height: 100
    property var input: ["click 10 10", "after 600", "call move", "click 10 10", "after 600", "click 110 10", "after 600", "call hide", "click 110 10"]
    function move() { t.parent = b; console.log(t.parent === b, t.target === a) }
    function hide() { b.enabled = false; console.log("hide") }
    Item { id: a; width: 50; height: 50; TapHandler { id: t; onTapped: p => console.log("tapped", p.position); onParentChanged: console.log("parent") } }
    Item { id: b; x: 100; width: 50; height: 50 }
}
