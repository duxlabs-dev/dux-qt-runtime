import QtQuick

// Points are for font sizes only.
Item {
    component T: Text { textFormat: Text.RichText; font.family: "Google Sans Flex"; font.pixelSize: 16 }
    T { id: points; text: "<span style='font-size:20pt'>Points</span>" }
    Text { id: sized; font.pointSize: 24 }
    T { id: pixels; text: "<span style='font-size:20px'>Points</span>" }
    T { id: left; text: "<p style='margin-left:15pt'>x</p>" }
    T { id: plain; text: "<p>x</p>" }
    T { id: top; text: "a<p style='margin-top:30pt'>x</p>" }
    T { id: usual; text: "a<p>x</p>" }
    T { id: none; text: "a<p style='margin-top:0px'>x</p>" }
    T { id: height; text: "<p style='line-height:30pt'>x</p>" }
    Component.onCompleted: {
        const perPoint = sized.font.pixelSize / 24
        console.log(Math.abs(points.implicitWidth / pixels.implicitWidth - perPoint) < 0.05)
        console.log(left.implicitWidth === plain.implicitWidth)
        console.log(top.implicitHeight === usual.implicitHeight, top.implicitHeight === none.implicitHeight)
        console.log(height.implicitHeight === plain.implicitHeight)
        Qt.quit()
    }
}
