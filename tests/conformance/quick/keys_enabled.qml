import QtQuick

Window {
    id: win
    visible: true; width: 120; height: 80
    property var input: ["key A", "call off", "key A", "call on", "call cycle", "key A", "call mute", "key A"]
    function off() { item.Keys.enabled = false; console.log("off") }
    function on() { item.Keys.enabled = true; console.log("on") }
    function cycle() { item.Keys.forwardTo = [first, second]; first.Keys.forwardTo = [item]; console.log("cycle") }
    function mute() { first.enabled = false; second.visible = false; first.Keys.forwardTo = []; console.log("mute") }
    Item { id: first; Keys.onPressed: e => console.log("first") }
    Item { id: second; Keys.onPressed: e => { console.log("second"); e.accepted = true } }
    Item {
        id: item; focus: true
        Keys.onPressed: e => console.log("item", Keys.enabled, Keys.priority, e.accepted)
    }
}
