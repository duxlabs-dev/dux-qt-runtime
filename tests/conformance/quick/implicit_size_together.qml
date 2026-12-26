import QtQuick
import QtQuick.Layouts

// Both sizes that follow the implicit ones are there before anything is told of either.
Item {
    function l(w, o) { console.log(w, o.width, o.height, o.implicitWidth, o.implicitHeight) }
    component Seen: QtObject {
        required property Item o
        property real w: { l(" rw", o); return o.width }
        property real h: { l(" rh", o); return o.height }
        property real iw: { l(" riw", o); return o.implicitWidth }
        property real ih: { l(" rih", o); return o.implicitHeight }
        property Connections c: Connections {
            target: o
            function onWidthChanged() { l("w", o) }
            function onHeightChanged() { l("h", o) }
            function onImplicitWidthChanged() { l("iw", o) }
            function onImplicitHeightChanged() { l("ih", o) }
        }
    }
    Image { id: image }
    Item { id: wide; width: 5 }
    Text { id: text; font.family: "Google Sans Flex"; font.pixelSize: 20 }
    RowLayout { id: layout; Rectangle { id: inner; implicitWidth: 10; implicitHeight: 20 } }
    Seen { o: image }
    Seen { o: text }
    Seen { o: layout }
    Image { source: "visual_image/sample.png"; onStatusChanged: if (status === Image.Ready) Qt.callLater(go) }
    function go() {
        console.log("-- image");
        image.source = "visual_image/sample.png";
        console.log("-- text");
        text.text = "abc\ndef";
        console.log("-- layout");
        inner.implicitWidth = 30;
        console.log(layout.width, layout.implicitWidth);
        Qt.quit();
    }
}
