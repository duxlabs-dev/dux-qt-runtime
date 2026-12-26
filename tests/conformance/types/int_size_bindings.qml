import QtQuick
Item { id: r
 component I: Image { property string n; Component.onCompleted: console.log(n, sourceSize) }
 I { n: "a"; sourceSize.width: NaN }
 I { n: "b"; property var u; sourceSize.width: u; sourceSize.height: 3 }
 I { n: "c"; property var u; sourceSize.width: u * 2; }
 I { n: "d"; property real u: 2.5; sourceSize.width: u * 2 + 0.2; }
 Timer { interval: 20; running: true; onTriggered: Qt.quit() } }
