import QtQuick
import QtQuick.Controls as QQC
import QtQuick.Controls.Material
Item { id: root; width: 300; height: 200
  Rectangle { width: 1; height: 1 }
  QQC.SpinBox { id: spin; width: 120
    font.family: "Google Sans Flex"; font.pixelSize: 14
    leftPadding: 2 + (down.indicator ? down.indicator.width : 7)
    rightPadding: 2 + (up.indicator ? up.indicator.width : 7)
    topPadding: 1
    contentItem: TextEdit { text: "x"; font: spin.font }
  }
  Timer { running: true; interval: 50; onTriggered: { console.log(spin.leftPadding, spin.rightPadding, spin.implicitWidth, spin.implicitHeight, spin.down.indicator.width); Qt.quit() } }
}
