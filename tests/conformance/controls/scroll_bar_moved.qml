import QtQuick
import QtQuick.Controls
Window {
    id: root
    visible: true; width: 300; height: 200
    component Bar: ScrollBar {
        id: bar
        property Flickable view: null
        property bool primed
        readonly property Item target: view ?? parent
        readonly property bool scrollable: !!target && target.contentHeight > target.height
        readonly property var place: { return view && policy !== ScrollBar.AlwaysOff ? ({host: view.parent, x: view.x}) : null }
        readonly property real thumb: place && primed ? 50 : 0
        Component.onCompleted: { console.log(objectName, "completed", x); primed = true }
        Binding on parent { when: bar.view !== null; value: bar.place?.host ?? bar.view }
        Binding on x { when: bar.place !== null; value: bar.place ? bar.place.x + bar.thumb - bar.leftPadding : 0 }
        Binding on height { when: bar.view !== null; value: bar.view?.height ?? 0 }
        policy: scrollable ? ScrollBar.AsNeeded : ScrollBar.AlwaysOff
        padding: 0; leftPadding: side; rightPadding: side; property int side: 4
        contentItem: Rectangle { implicitWidth: 6 }
    }
    component F: Flickable { id: f; property alias b: b; required property string n; ScrollBar.vertical: Bar { id: b; objectName: f.n; view: f } }
    F { id: f1; n: "a"; width: 100; height: 50; contentHeight: 20 }
    Item { width: 100; height: 50; F { id: f2; n: "b"; anchors.fill: parent; contentHeight: 20 } }
    F { id: f3; n: "c"; width: 100; height: 50; contentHeight: 200 }
    Timer { interval: 100; running: true; onTriggered: { console.log(f1.b.x, f2.b.x, f3.b.x); f1.width = 80; f3.width = 70; console.log(f1.b.x, f2.b.x, f3.b.x); f1.contentHeight = 100; console.log(f1.b.x); f1.contentHeight = 10;  console.log(f1.b.x); Qt.quit() } }
}
