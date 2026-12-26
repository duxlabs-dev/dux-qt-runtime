import QtQuick

// A pattern's stroke reaches as far beyond a sharp corner as a plain one.
Window {
    visible: true
    width: 140; height: 60
    Canvas {
        width: 140; height: 60
        contextType: "2d"
        onPaint: {
            const c = context;
            const reach = style => {
                c.clearRect(0, 0, 140, 60);
                c.strokeStyle = style;
                c.lineWidth = 10;
                c.miterLimit = 10;
                c.beginPath();
                c.moveTo(20, 30 - 80 * Math.tan(Math.PI / 18));
                c.lineTo(100, 30);
                c.lineTo(20, 30 + 80 * Math.tan(Math.PI / 18));
                c.stroke();
                const d = c.getImageData(0, 30, 140, 1).data;
                return Math.max(...Array.from({length: 140}, (_, x) => d[x * 4 + 3] > 127 ? x : 0));
            };
            const dot = c.createImageData(1, 1);
            dot.data[0] = dot.data[3] = 255;
            const plain = reach("red"), pattern = reach(c.createPattern(dot, "repeat"));
            console.log(plain > 122, Math.abs(plain - pattern) < 2);
            Qt.callLater(Qt.quit);
        }
    }
}
