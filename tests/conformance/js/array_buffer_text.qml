import QtQuick

// An `ArrayBuffer` as text is what it holds, read as UTF-8.
Item {
    Component.onCompleted: {
        const buffer = new Uint8Array([72, 195, 169, 33]).buffer;
        console.log(buffer);
        console.log(String(buffer).length, `${buffer}`, "" + buffer, [buffer, 1]);
        console.log(buffer.toString(), new ArrayBuffer(0).toString().length);
        console.log(String(new Uint8Array([72, 200, 33]).buffer).length);
        console.log(Object.prototype.toString.call(buffer), new Uint8Array(buffer), String(new DataView(buffer)));
        console.log(JSON.stringify({buffer}));
        Qt.quit();
    }
}
