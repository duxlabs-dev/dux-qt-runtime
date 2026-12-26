import QtQuick

Window {
    visible: true
    width: 100; height: 100
    property var input: ["wait 50", "call a", "wait 50", "call b", "wait 50", "call c", "wait 50", "call d", "wait 50"]
    function a() { console.log("a"); t.text = "longer text"; e.text = "longer"; i.text = "longer"; m.text = "longer"; }
    function b() { console.log("b"); t.text = "x\ny"; e.text = "x\ny"; m.font.pixelSize = 31; i.font.pixelSize = 30; }
    function c() { console.log("c"); t.elide = Text.ElideRight; im.width = 40; im.fillMode = Image.PreserveAspectFit; m.elide = Text.ElideLeft; m.elideWidth = 3; }
    function d() { console.log("d"); im.height = 10; t.width = 5; m.text = m.text; sp.colorGroup = SystemPalette.Disabled; }
    Text { id: t; text: "a"; onContentSizeChanged: console.log("text", contentWidth > 0, contentHeight > 0) }
    Text { text: t.text; onContentWidthChanged: console.log("width"); onContentHeightChanged: console.log("height"); onElideModeChanged: console.log("elide") }
    TextEdit { id: e; text: "a"; onContentSizeChanged: console.log("edit") }
    TextInput { id: i; text: "a"; onContentSizeChanged: console.log("input") }
    TextMetrics { id: m; text: "a"; onMetricsChanged: console.log("metrics") }
    Image { id: im; width: 20; height: 20; onPaintedGeometryChanged: console.log("painted", paintedWidth, paintedHeight) }
    SystemPalette { id: sp; onPaletteChanged: console.log("palette") }
}
