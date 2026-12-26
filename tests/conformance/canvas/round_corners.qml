import QtQuick

// The corners of roundedRect() with two radii: the first and last covered column of some rows.
Window {
    visible: true
    width: 100; height: 50
    Canvas {
        width: 100; height: 50
        contextType: "2d"
        onPaint: {
            const c = context;
            const covered = (...box) => {
                c.clearRect(0, 0, 100, 50);
                c.beginPath();
                c.roundedRect(...box);
                c.fill();
                const rows = [2, 5, 10, 20, 25].map(y => {
                    const d = c.getImageData(0, y, 100, 1).data;
                    const on = Array.from({length: 100}, (_, x) => x).filter(x => d[x * 4 + 3] > 127);
                    return on.length ? on[0] + ".." + on[on.length - 1] : "none";
                });
                console.log(box.join(" ") + ":", rows.join(" "));
            };
            c.fillStyle = "red";
            covered(0, 0, 100, 50, 10, 25);
            covered(0, 0, 100, 50, 25, 10);
            covered(0, 0, 100, 50, 10, 10);
            covered(0, 0, 100, 50, 80, 80);
            covered(0, 0, 100, 50, 10, 0);
            covered(0, 0, 100, 50, 0, 10);
            covered(0, 0, 100, 50, -5, 10);
            covered(0, 0, 100, 50, 10);
            c.translate(20, 5);
            c.scale(0.5, 1);
            covered(0, 0, 100, 40, 20, 10);
            Qt.callLater(Qt.quit);
        }
    }
}
