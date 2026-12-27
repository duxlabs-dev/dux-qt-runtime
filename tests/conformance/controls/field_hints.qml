import QtQuick
import QtQuick.Controls.Basic as B
import QtQuick.Controls.Fusion as F
import QtQuick.Controls.Material as M

// A field is as wide as its background, or without one as the wider of its text and its hint. Material's hint stands in
// the middle of the field, and becomes a smaller label once there is text.
Item {
    component B1: B.TextField { font.family: "Google Sans Flex"; font.pixelSize: 14 }
    component F1: F.TextField { font.family: "Google Sans Flex"; font.pixelSize: 14 }
    component M1: M.TextField { font.family: "Google Sans Flex"; font.pixelSize: 14 }
    B1 { objectName: "B bare"; background: null; placeholderText: "paste path..." }
    B1 { objectName: "B bare, text"; background: null; placeholderText: "paste path..."; text: "abc" }
    B1 { objectName: "B bare, tall"; background: null; placeholderText: "ab"; height: 60; width: 200 }
    B1 { objectName: "B"; placeholderText: "paste path..." }
    B1 { objectName: "B long"; placeholderText: "ab"; text: "a long text that is wider than the background is by itself, much" }
    B1 { objectName: "B middle"; placeholderText: "ab"; text: "abc"; horizontalAlignment: TextInput.AlignHCenter }
    F1 { objectName: "F bare"; background: null; placeholderText: "paste path..." }
    F1 { objectName: "F bare, text"; background: null; placeholderText: "paste path..."; text: "abc" }
    F1 { objectName: "F bare, tall"; background: null; placeholderText: "ab"; height: 60; width: 200 }
    F1 { objectName: "F"; placeholderText: "paste path..." }
    F1 { objectName: "F long"; placeholderText: "ab"; text: "a long text that is wider than the background is by itself, much" }
    F1 { objectName: "F middle"; placeholderText: "ab"; text: "abc"; horizontalAlignment: TextInput.AlignHCenter }
    M1 { objectName: "M bare"; background: null; placeholderText: "paste path..." }
    M1 { objectName: "M bare, text"; background: null; placeholderText: "paste path..."; text: "abc" }
    M1 { objectName: "M bare, tall"; background: null; placeholderText: "ab"; height: 60; width: 200 }
    M1 { objectName: "M"; placeholderText: "paste path..." }
    M1 { objectName: "M long"; placeholderText: "ab"; text: "a long text that is wider than the background is by itself, much" }
    M1 { objectName: "M middle"; placeholderText: "ab"; text: "abc"; horizontalAlignment: TextInput.AlignHCenter }
    B1 { objectName: "B narrow"; placeholderText: "ab"; width: 5; height: 3 }
    F1 { objectName: "F narrow"; placeholderText: "ab"; width: 5; height: 3 }
    Timer {
        interval: 100; running: true
        onTriggered: {
            for (const f of parent.children) {
                const hint = [...f.children].find(c => c?.text !== undefined && c !== f.background)
                console.log(f.objectName + ":", f.implicitWidth, f.implicitHeight, "|", hint.x, hint.y, hint.width, hint.height,
                    hint.scale, hint.horizontalAlignment, hint.visible)
            }
            Qt.quit()
        }
    }
}
