import QtQuick

// fillText() with a width at most: where the text is and how wide.
Window {
    visible: true
    width: 200; height: 40
    FontLoader { id: loaded; source: "../fonts/GoogleSansFlex-500.ttf" }
    Canvas {
        width: 200; height: 40
        contextType: "2d"
        onPaint: {
            const c = context;
            const covered = (align, ...most) => {
                c.clearRect(0, 0, 200, 40);
                c.textAlign = align;
                c.fillText("HHHHHHHH", 100, 25, ...most);
                const d = c.getImageData(0, 0, 200, 40).data;
                const on = Array.from({length: 200}, (_, x) => x).filter(x => {
                    for (let y = 0; y < 40; ++y)
                        if (d[(y * 200 + x) * 4 + 3] > 127) return true;
                    return false;
                });
                return on[0] + ".." + on[on.length - 1];
            };
            c.fillStyle = "red";
            c.font = `16px "${loaded.name}"`;
            for (const align of ["left", "center", "right"])
                console.log(align, covered(align) === covered(align, 40));
            Qt.callLater(Qt.quit);
        }
    }
}
