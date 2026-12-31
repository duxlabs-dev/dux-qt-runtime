import QtQuick

// Placing the view from onCurrentIndexChanged takes the highlight to the new current item at once.
Window {
    id: root

    width: 200
    height: 200
    visible: true

    property var steps: [["grid", grid, 1], ["grid", grid, 5], ["grid", grid, 40], ["grid", grid, 0], ["list", list, 1], ["list", list, 3], ["list", list, 30], ["list", list, 0]]

    function tell(name, view) {
        const at = view.highlightItem;
        console.log(name, view.currentIndex, "highlight", Math.round(at.x), Math.round(at.y), at.width, at.height, "content", Math.round(view.contentY));
    }

    component Mark: Item {
        z: 2
    }

    GridView {
        id: grid

        width: 200
        height: 100
        cellWidth: 50
        cellHeight: 50
        model: 60
        highlightMoveDuration: 100
        highlight: Mark {}
        delegate: Item {
            width: 50
            height: 50
        }
        onCurrentIndexChanged: positionViewAtIndex(currentIndex, GridView.Contain)
    }

    ListView {
        id: list

        y: 100
        width: 200
        height: 100
        model: 60
        highlightMoveDuration: 100
        highlight: Mark {}
        delegate: Item {
            required property int index

            width: 200
            height: 20 + index % 2 * 10
        }
        onCurrentIndexChanged: positionViewAtIndex(currentIndex, ListView.Beginning)
    }

    Timer {
        id: later

        interval: 250
        onTriggered: {
            const [name, view] = root.steps.shift();
            root.tell(name + " later", view);
            root.next();
        }
    }

    function next() {
        if (!steps.length)
            return Qt.quit();
        const [name, view, index] = steps[0];
        view.currentIndex = index;
        tell(name, view);
        later.start();
    }

    Component.onCompleted: Qt.callLater(next)
}
