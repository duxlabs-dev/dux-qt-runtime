import QtQuick

Window {
    visible: true; width: 400; height: 200
    property var input: ["press 150 50", "move 161 50", "move 171 50", "move 181 50", "release 181 50", "call report"]
    function report() { console.log(view.maximumFlickVelocity, view.dragging, view.flicking) }
    PathView {
        id: view
        width: 300; height: 100; model: 10; dragMargin: 10
        maximumFlickVelocity: NaN
        path: Path { startX: 0; startY: 50; PathLine { x: 300; y: 50 } }
        delegate: Item { width: 10; height: 20 }
    }
}
