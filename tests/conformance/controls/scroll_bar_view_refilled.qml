import QtQuick
import QtQuick.Controls.Basic

// New rows in a view that was scrolled to its end: the bar gets another size and place, and doesn't move the view. And
// content that a handler of the bar makes longer. Margins are part of what the bar shows, and so is the room that a
// highlight with a fixed place leaves at the ends.
Window {
    id: root

    width: 200
    height: 200
    visible: true

    property var steps: [["end", () => both(v => v.positionViewAtEnd())], ["50 others", () => fill(50)], ["500 more", () => add(500)], ["end", () => both(v => v.positionViewAtEnd())], ["the last 300 go", () => rows.remove(250, 300)], ["bar to the middle", () => both(v => v.ScrollBar.vertical.position = 0.5)], ["5 others", () => fill(5)], ["pages end", () => pages.contentY = pages.contentHeight - pages.height], ["pages bar end", () => pages.ScrollBar.vertical.position = 1 - pages.ScrollBar.vertical.size], ["margins below", () => margins.contentY = 850], ["margins shorter", () => margins.contentHeight = 800], ["margins bar", () => margins.ScrollBar.vertical.position = 0], ["margins, no height", () => margins.contentHeight = -1], ["bound", () => {}], ["bound start", () => bound.contentY = 0], ["fixed down", () => fixed.contentY = 130], ["fixed margin", () => fixed.bottomMargin = 10], ["fixed bar", () => fixed.ScrollBar.vertical.position = 0.2], ["late", () => {}], ["late to the start", () => late.contentY = 0], ["led", () => {}], ["led by its bar", () => led.place = 0.5], ["reversed", () => reversed.contentX = -500], ["reversed margin", () => reversed.leftMargin = 70], ["reversed bar", () => reversed.ScrollBar.horizontal.position = 0.5]]

    function both(f) {
        f(list);
        f(grid);
    }

    function add(n) {
        for (let i = 0; i < n; i++)
            rows.append({ v: i });
    }

    function fill(n) {
        rows.clear();
        add(n);
    }

    function tell(what) {
        const one = [pages, margins, bound, fixed, late, led].find(v => what.startsWith(v.objectName));
        if (what.startsWith("reversed"))
            return console.log(what, Math.round(reversed.contentX - reversed.originX), "of", reversed.contentWidth, "bar", show(reversed.ScrollBar.horizontal));
        for (const v of one ? [one] : [list, grid])
            console.log(what, v === list ? "list" : v === grid ? "grid" : "", Math.round(v.contentY - v.originY), "of", v.contentHeight, "bar", show(v.ScrollBar.vertical));
    }

    function show(bar) {
        return bar.position.toFixed(3) + " " + bar.size.toFixed(3);
    }

    ListModel {
        id: rows
    }

    component Cell: Item {
        required property int v

        width: 50
        height: 20
    }

    ListView {
        id: list

        width: 100
        height: 200
        model: rows
        delegate: Cell {}
        ScrollBar.vertical: ScrollBar {}
    }

    GridView {
        id: grid

        x: 100
        width: 100
        height: 200
        cellWidth: 50
        cellHeight: 20
        model: rows
        delegate: Cell {}
        ScrollBar.vertical: ScrollBar {}
    }

    Flickable {
        id: pages

        objectName: "pages"

        property int lines: 50

        width: 50
        height: 200
        contentHeight: lines * 20
        ScrollBar.vertical: ScrollBar {
            onPositionChanged: {
                if (position + size > 0.95 && pages.lines < 200)
                    pages.lines += 50;
            }
        }
    }

    Flickable {
        id: margins

        objectName: "margins"
        x: 50
        width: 50
        height: 200
        contentHeight: 1000
        topMargin: 30
        bottomMargin: 100
        ScrollBar.vertical: ScrollBar {}
    }

    Item {
        property real h: 1000
        property real y0: 200

        Flickable {
            id: bound

            objectName: "bound"
            width: 50
            height: 200
            topMargin: 30
            ScrollBar.vertical: ScrollBar {}
            contentHeight: parent.h
            contentY: parent.y0
        }
    }

    ListView {
        id: fixed

        objectName: "fixed"
        width: 50
        height: 50
        model: 8
        delegate: Item {
            width: 50
            height: 20
        }
        highlightRangeMode: ListView.StrictlyEnforceRange
        preferredHighlightBegin: 10
        preferredHighlightEnd: 30
        highlightMoveDuration: 0
        ScrollBar.vertical: ScrollBar {}
    }

    // Its bar comes once it is complete.
    Flickable {
        id: late

        objectName: "late"
        width: 50
        height: 100
        contentHeight: 400
        contentY: 100
        Component.onCompleted: ScrollBar.vertical = bar.createObject(late)

        Component {
            id: bar

            ScrollBar {}
        }
    }

    Flickable {
        id: led

        property real place: 0

        objectName: "led"
        width: 50
        height: 100
        contentHeight: 400
        contentY: 200
        ScrollBar.vertical: ScrollBar {
            position: led.place
        }
    }

    ListView {
        id: reversed

        width: 200
        height: 20
        orientation: ListView.Horizontal
        layoutDirection: Qt.RightToLeft
        leftMargin: 30
        rightMargin: 100
        model: 20
        delegate: Item {
            width: 60
            height: 20
        }
        ScrollBar.horizontal: ScrollBar {}
    }

    Timer {
        interval: 150
        running: true
        repeat: true
        onTriggered: {
            if (root.told)
                root.tell(root.told);
            if (!root.steps.length)
                return Qt.quit();
            const [what, go] = root.steps.shift();
            root.told = what;
            go();
        }
    }

    property string told

    Component.onCompleted: add(500)
}
