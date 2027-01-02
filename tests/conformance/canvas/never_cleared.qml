import QtQuick

// Each paint draws thousands of shapes over the last ones, for a while.
Window {
    visible: true
    width: 64; height: 64
    Canvas {
        id: canvas
        width: 64; height: 64
        property int turn: 0
        function state(c) {
            const all = c.getImageData(0, 0, 64, 64).data;
            let hash = 0;
            for (let i = 0; i < all.length; i++) hash = (hash * 31 + all[i]) % 1000003;
            return hash;
        }
        onPaint: {
            const c = getContext("2d");
            const colors = ["red", "blue", "lime", "#123456", "white"];
            for (let i = 0; i < 1500; i++) {
                c.fillStyle = colors[(i + turn) % 5];
                const x = i * 7 % 61, y = i * 13 % 59 + turn;
                if (i % 2) {
                    c.fillRect(x, y, 3, 2);
                } else {
                    c.beginPath();
                    c.rect(x, y, 2, 3);
                    c.fill();
                }
            }
            if (turn == 3) c.clearRect(8, 8, 40, 40);
            if (turn == 5) c.clearRect(0, 0, 64, 64);
            if (turn == 6) colorsOf(c);
            console.log(turn, state(c));
            if (++turn < 9) Qt.callLater(requestPaint); else Qt.callLater(Qt.quit);
        }
        // Colours that were given before, over what isn't one, and back.
        function colorsOf(c) {
            const pixel = () => { c.fillRect(0, 0, 1, 1); return Array.from(c.getImageData(0, 0, 1, 1).data).join() };
            c.fillStyle = "red";
            console.log(c.fillStyle, pixel());
            c.save();
            c.fillStyle = "blue";
            console.log(c.fillStyle, pixel());
            c.fillStyle = "none of them";
            console.log(c.fillStyle, pixel());
            c.restore();
            console.log(c.fillStyle, pixel());
            const shade = c.createLinearGradient(0, 0, 8, 0);
            shade.addColorStop(0, "lime");
            shade.addColorStop(1, "lime");
            c.fillStyle = shade;
            console.log(c.fillStyle === shade, pixel());
            c.fillStyle = "red";
            console.log(c.fillStyle, pixel());
            c.globalAlpha = 0.5;
            c.fillStyle = "blue";
            console.log(c.fillStyle, pixel());
            c.reset();
            console.log(c.fillStyle, pixel());
        }
    }
}
