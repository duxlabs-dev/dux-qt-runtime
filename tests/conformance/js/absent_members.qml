import QtQuick

// Reads of names an object doesn't have, one by one and while walking up the parents.
Item {
    id: root

    property bool marked: true
    property var seen: []
    property int turns: 0

    signal poked()

    function markedAbove(item) {
        for (let at = item; at; at = at.parent) {
            if (typeof at.isMarked === "boolean")
                return at.isMarked;
            if (at.marked === true)
                return at === root ? "root" : "other";
        }
        return false;
    }

    function depth(item, name) {
        let n = 0;
        while (item) {
            if (item.stop !== undefined)
                return "stopped at " + n;
            n++;
            item = item.parent;
        }
        return n;
    }

    function missing(o) {
        return typeof o.nothing + " " + (o.nothing === undefined) + " " + (o._nothing ?? "none") + " " + !!o.nothing;
    }

    function known(o) {
        return [typeof o.toString, typeof o.destroy, typeof o.hasOwnProperty, typeof o.constructor, typeof o.valueOf,
            typeof o.objectName, typeof o.objectNameChanged, typeof o.poked, typeof o.isPrototypeOf].join(" ");
    }

    function defined(o) {
        return typeof o.later + " " + o.later;
    }

    readonly property var fromBinding: leaf.nothing
    readonly property string kindFromBinding: typeof leaf.nothing
    readonly property bool sameFromBinding: leaf.nothing === undefined
    readonly property string above: String(markedAbove(leaf)) + turns
    readonly property string chosen: leaf.nothing ? "there" : "absent"

    Item {
        id: branch

        property bool stop: true

        Item {
            id: middle

            property bool isMarked: false

            Text {
                id: leaf
            }
        }
        Rectangle {
            id: other
        }
    }

    Component {
        id: maker

        Item {
            property string stop: "made"
        }
    }

    Repeater {
        id: rows
        model: ListModel {
            ListElement { label: "a"; amount: 1 }
        }
        delegate: Item {
            required property var model
            readonly property string says: typeof model.label + " " + typeof model.nothing + " " + (model.nothing === undefined)
        }
    }

    Component.onCompleted: {
        console.log(markedAbove(leaf), markedAbove(other), markedAbove(null));
        console.log(depth(leaf), depth(root), depth(null));
        console.log(missing(leaf), "|", missing(root), "|", missing(branch));
        console.log(known(leaf));
        console.log(known(root));
        console.log(fromBinding, kindFromBinding, sameFromBinding, above, chosen);
        console.log(rows.itemAt(0).says);

        console.log(defined(leaf));
        try {
            Object.defineProperty(leaf, "later", { value: 5 });
        } catch (e) {
            console.log(e.name);
        }
        console.log(defined(leaf), "|", defined(other));
        try {
            leaf.isMarked = true;
        } catch (e) {
            console.log(e.message);
        }
        console.log(markedAbove(leaf), leaf.isMarked);

        const made = maker.createObject(middle);
        console.log(depth(made), missing(made), markedAbove(made));
        made.parent = other;
        console.log(markedAbove(made));
        turns++;
        console.log(above);
        middle.isMarked = true;
        console.log(above);
        for (let i = 0; i < 20; ++i)
            markedAbove(other);
        console.log(markedAbove(other), missing(other));
        try {
            Object.prototype.nothing = 7;
        } catch (e) {
            console.log(e.name);
        }
        console.log(missing(other), missing(root));
        Qt.quit();
    }
}
