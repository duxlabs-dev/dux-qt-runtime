import QtQuick

Item {
    Text {
        id: t
        font.family: "Google Sans Flex"
        font.pixelSize: 13
        text: "x"
    }


    Component.onCompleted: {
        t.text = 12;
        console.log(t.text);
        t.text = null;
        console.log("'" + t.text + "'");
        t.renderType = Text.NativeRendering;
        t.renderTypeQuality = Text.HighRenderTypeQuality;
        console.log(t.renderType, t.renderTypeQuality);
        t.renderType = 99;
        console.log(t.renderType);
        t.style = Text.Outline;
        t.styleColor = "red";
        console.log(t.style, t.styleColor);
        t.wrapMode = Text.WordWrap;
        console.log(t.wrapMode, Text.Wrap, Text.WrapAtWordBoundaryOrAnywhere);
        t.font.pixelSize = -5;
        console.log(t.font.pixelSize);
        Qt.quit();
    }
}
