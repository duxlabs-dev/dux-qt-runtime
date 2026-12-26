import QtQuick
import QtQuick.Controls
import QtQuick.Window
Window {
    id: root
    visible: true; width: 300; height: 200
    component Bar: ScrollBar {
        id: bar
        property Flickable view: null
        property bool on: true
        property var place: view && policy !== ScrollBar.AlwaysOff ? ({x: 5}) : null
        policy: on && view && view.contentHeight > view.height ? ScrollBar.AsNeeded : ScrollBar.AlwaysOff
        padding: 0; leftPadding: 4; rightPadding: 4
        contentItem: Rectangle { implicitWidth: 6 }
        Binding on x { when: bar.place !== null; value: bar.place ? bar.place.x - bar.leftPadding : 0 }
    }
    Flickable { id: f1; width: 100; height: 50; contentHeight: 20; ScrollBar.vertical: Bar { id: a; view: f1 } }
    Flickable { id: f2; width: 100; height: 50; contentHeight: 200; ScrollBar.vertical: Bar { id: b; view: f2 } }
    Flickable { id: f3; width: 100; height: 50; contentHeight: k.height; ScrollBar.vertical: Bar { id: c; view: f3 } Item { id: k; height: 90 } }
    Flickable { id: f4; anchors.fill: parent; contentHeight: 20; ScrollBar.vertical: Bar { id: d; view: f4 } }
    function all(t) { console.log(t, [a, b, c, d].map(o => [o.x, o.width, o.policy].join()).join(" | ")) }
    Component.onCompleted: all("done")
    Timer { interval: 100; running: true; onTriggered: { all("1"); f1.contentHeight = 200; f2.contentHeight = 5; all("2"); f1.contentHeight = 5; f2.contentHeight = 200; f3.width = 80; all("3"); Qt.quit() } }
}
