import QtQuick
import QtQuick.Effects

Window {
    id: root
    visible: true
    width: 200
    height: 200
    property var input: ["wait 50", "call drag", "wait 50", "call effect", "wait 50"]

    function drag() {
        console.log("-- drag");
        dragged.Drag.active = true;
        dragged.x = 20;
        dragged.Drag.active = false;
    }
    function effect() {
        console.log("-- effect");
        effect.width = 60;
    }

    DropArea {
        width: 100
        height: 100
        onSourceChanged: console.log("source")
        drag.onSourceChanged: console.log("drag source", drag.source !== null)
        onEntered: console.log("entered")
        onExited: console.log("exited")
    }
    Rectangle { id: dragged; width: 10; height: 10 }
    Rectangle { id: shown; width: 30; height: 30; y: 100 }
    MultiEffect {
        id: effect
        y: 150
        source: shown
        width: 50
        height: 50
        property string last
        // Qt repeats it at the start.
        onItemSizeChanged: {
            const now = itemRect.width + " " + itemRect.height;
            if (now !== last)
                console.log("item size", now);
            last = now;
        }
    }
}
