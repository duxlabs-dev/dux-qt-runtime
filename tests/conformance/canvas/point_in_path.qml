import QtQuick

// isPointInPath() takes a point of the canvas, whatever the transformation is.
Window {
    visible: true
    width: 40; height: 40
    Canvas {
        width: 40; height: 40
        contextType: "2d"
        onPaint: {
            const c = context;
            const inside = (...points) => points.map(([x, y]) => c.isPointInPath(x, y)).join(" ");
            c.save();
            c.translate(5, 5);
            c.beginPath();
            c.rect(0, 0, 4, 4);
            console.log(inside([6, 6], [1, 1], [11, 11]));
            c.restore();
            console.log(inside([6, 6], [1, 1], [11, 11]));
            c.beginPath();
            c.rect(0, 0, 4, 4);
            c.scale(3, 3);
            console.log(inside([1, 1], [3, 3], [6, 6]));
            Qt.callLater(Qt.quit);
        }
    }
}
