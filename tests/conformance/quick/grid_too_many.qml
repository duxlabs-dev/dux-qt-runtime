import QtQuick
Item { width: 400; height: 400
 Component.onCompleted: console.log("root")
 Grid { rows: 1; columns: 1; onPositioningComplete: console.log("pos", children.length, width); Component.onCompleted: console.log("grid", width); Repeater { model: 3; onItemAdded: console.log("added"); Component.onCompleted: console.log("rep"); Rectangle { width: 5; height: 10; Component.onCompleted: console.log("item") } } }
 Grid { rows: 1; columns: 1; onPositioningComplete: console.log("b pos", children.length, width); Component.onCompleted: console.log("b grid", width);
   Rectangle { width: 5; height: 10; Component.onCompleted: console.log("b item") } Rectangle { width: 5; height: 10; Component.onCompleted: console.log("b item") } }
 Timer { interval: 100; running: true; onTriggered: Qt.quit() }
}
