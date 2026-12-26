import QtQuick

// What shows through is black in a JPEG, which has no alpha.
Window {
    visible: true
    width: 16; height: 16
    Canvas {
        id: canvas
        width: 16; height: 16
        property string url
        contextType: "2d"
        onImageLoaded: requestPaint()
        onPaint: {
            const c = context;
            const pixel = () => Array.from(c.getImageData(8, 8, 1, 1).data).map(v => Math.round(v / 32)).join(" ");
            if (url === "") {
                c.fillStyle = "rgba(255, 0, 0, 0.5)";
                c.fillRect(0, 0, 16, 16);
                url = toDataURL("image/jpeg");
                console.log(url.slice(0, 23));
                return loadImage(url);
            }
            if (!isImageLoaded(url)) return;
            c.clearRect(0, 0, 16, 16);
            c.drawImage(url, 0, 0);
            console.log(pixel());
            Qt.callLater(Qt.quit);
        }
    }
}
