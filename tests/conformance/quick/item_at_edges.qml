import QtQuick

// An item itself ends before the points on its right and lower edge. Only what clips it has them.
Window {
    visible: true
    width: 420; height: 200
    property var input: [].concat(...[[20, 100], [100, 20], [99, 99], [120, 100], [220, 100], [230, 110], [240, 110.5], [320, 100], [330, 99.6]].map(([x, y]) => ["move " + x + " " + y, "wait 30", "click " + x + " " + y, "call look"]))
    function look() { console.log("  now", a.containsMouse, h.hovered, m.hovered) }
    MouseArea { id: a; width: 100; height: 100; hoverEnabled: true; onPressed: console.log("area pressed") }
    Item { x: 110; width: 90; height: 100; HoverHandler { id: h } TapHandler { onPressedChanged: console.log("tap", pressed) } }
    Item { x: 210; width: 90; height: 100; HoverHandler { id: m; margin: 10 } TapHandler { margin: 10; onPressedChanged: console.log("wide tap", pressed) } }
    TextInput { x: 310; width: 90; height: 100; text: "text"; onActiveFocusChanged: console.log("field", activeFocus) }
}
