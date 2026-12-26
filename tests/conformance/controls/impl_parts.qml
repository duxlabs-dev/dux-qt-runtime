import QtQuick
import QtQuick.Controls.impl
Item {
    PaddedRectangle {id:p;padding:8;leftPadding:2}
    IconLabel {id:l; text:"A"}
    MnemonicLabel {id:m;text:"&Hello && File"}
    ClippedText {id:c;width:90;height:40}
    Component.onCompleted: {
        console.log(p.leftPadding,p.topPadding,p.rightPadding,p.bottomPadding,l.display,l.spacing,l.alignment,l.icon.name,l.mirrored)
        console.log(m.text,m.mnemonicVisible,c.clipX,c.clipY,c.clipWidth,c.clipHeight)
        Qt.quit()
    }
}
