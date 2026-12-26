import QtQuick
import QtQuick.Window

Window {
    id: top
    visible: true
    width: 900; height: 300
    property real wide: 900
    property var views: []
    component Strip: ListView {
        property string name
        readonly property real cell: width > 0 ? (width - 100) / 4 : 0
        property bool upright: false
        orientation: upright ? ListView.Vertical : ListView.Horizontal
        width: 200; height: 200
        spacing: 8
        boundsBehavior: Flickable.StopAtBounds
        model: ListModel { ListElement { n: 0 } ListElement { n: 0 } ListElement { n: 0 } ListElement { n: 0 } ListElement { n: 0 } ListElement { n: 0 } ListElement { n: 0 } ListElement { n: 0 } ListElement { n: 0 } ListElement { n: 0 } ListElement { n: 0 } ListElement { n: 0 } }
        delegate: Item {
            width: ListView.view.upright ? 10 : ListView.view.cell
            height: ListView.view.upright ? (ListView.view.height - 100) / 4 : 10
        }
    }
    Component { id: strip; Strip {} }
    function add(name, props) {
        const v = strip.createObject(top.contentItem, Object.assign({ name }, props));
        views.push(v);
        return v;
    }
    function tell(when) {
        for (const v of views) {
            const at = v.upright ? v.contentY - v.originY : v.contentX - v.originX;
            const row = v.upright ? (v.height - 100) / 4 + 8 : v.cell + 8;
            console.log(when, v.name, at.toFixed(1), (at / row).toFixed(2));
        }
    }
    Component.onCompleted: {
        for (const snap of [ListView.SnapToItem, ListView.SnapOneItem]) {
            const wide = Qt.binding(() => top.wide);
            add(snap + " row 1", { snapMode: snap, width: wide }).contentX = 208;
            add(snap + " row 4", { snapMode: snap, width: wide }).contentX = 832;
            add(snap + " off", { snapMode: snap, width: wide }).contentX = 50;
            add(snap + " from the start", { snapMode: snap, width: wide, contentX: 150 });
            add(snap + " narrow", { snapMode: snap, width: Qt.binding(() => top.wide - (top.wide > 900 ? 150 : 1050)) }).contentX = 32;
            add(snap + " upright", { snapMode: snap, upright: true, height: wide }).contentY = 416;
            add(snap + " mirrored", { snapMode: snap, width: wide, layoutDirection: Qt.RightToLeft });
            add(snap + " current", { snapMode: snap, width: wide }).currentIndex = 6;
        }
        tell("made");
        next.start();
    }
    property var steps: [
        () => {},
        () => { for (const v of views) v.model.append({ n: 1 }) },
        () => wide = 1000,
        () => wide = 1100,
        () => wide = 1050
    ]
    property int at: 0
    Timer {
        id: next
        interval: 300; repeat: true
        onTriggered: {
            top.tell("step " + top.at);
            if (top.at === top.steps.length)
                return Qt.quit();
            top.steps[top.at++]();
        }
    }
}
