import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Basic as Basic
import QtQuick.Controls.Fusion as Fusion
import QtQuick.Controls.Material as Material
Window {
    id: win
    width: 400; height: 300; visible: true
    property var input: ["call focus", "key A", "key B", "key Return", "key Enter", "call still", "key C", "key Return", "click 14 20", "call next",
        "call focus", "key A", "key B", "key Return", "key Enter", "call still", "key C", "key Return", "click 14 120", "call next",
        "call focus", "key A", "key B", "key Return", "key Enter", "call still", "key C", "key Return", "click 14 220"]
    property int current: 0
    readonly property var field: [basic, fusion, material][current]
    function focus() { field.contentItem.forceActiveFocus() }
    function still() { console.log("not live"); field.live = false }
    function next() { current++; console.log("next") }
    function tell(what) { console.log(what, field.text) }
    Basic.SearchField {
        id: basic
        width: 200; height: 40
        onTextChanged: win.tell("text")
        onTextEdited: win.tell("edited")
        onAccepted: win.tell("accepted")
        onSearchTriggered: win.tell("search")
        onSearchButtonPressed: win.tell("button")
    }
    Fusion.SearchField {
        id: fusion
        y: 100; width: 200; height: 40
        onTextChanged: win.tell("text")
        onTextEdited: win.tell("edited")
        onAccepted: win.tell("accepted")
        onSearchTriggered: win.tell("search")
        onSearchButtonPressed: win.tell("button")
    }
    Material.SearchField {
        id: material
        y: 200; width: 200; height: 40
        onTextChanged: win.tell("text")
        onTextEdited: win.tell("edited")
        onAccepted: win.tell("accepted")
        onSearchTriggered: win.tell("search")
        onSearchButtonPressed: win.tell("button")
    }
}
