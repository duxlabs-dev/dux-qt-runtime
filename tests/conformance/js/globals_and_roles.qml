import QtQuick

// A name that is a global in one instance of a component is a role in the next.
Item {
    id: root

    component Reader: QtObject {
        function read() {
            return typeof isNaN + " " + typeof escape + " " + typeof undefined;
        }
    }
    component Cell: Item {
        readonly property string kind: typeof isNaN + " " + typeof escape + " " + Math.max(1, 2)
        readonly property Reader reader: Reader {}
    }

    Cell {
        id: plain
    }
    Component {
        id: cell
        Cell {}
    }
    Repeater {
        id: roles
        model: ListModel {
            ListElement {
                isNaN: "a role"
                escape: 4
            }
        }
        delegate: Item {
            readonly property string seen: typeof isNaN + " " + typeof escape + " " + typeof parseInt
            readonly property Cell inner: Cell {}
            function late() {
                return typeof isNaN + " " + isNaN + " " + escape + " " + Math.min(3, 4);
            }
        }
    }

    function globals() {
        return typeof isNaN + " " + typeof escape + " " + isNaN(NaN);
    }

    Component.onCompleted: {
        console.log(globals(), "|", plain.kind, "|", plain.reader.read());
        const d = roles.itemAt(0);
        console.log(d.seen, "|", d.inner.kind, "|", d.inner.reader.read(), "|", d.late());
        console.log(globals());
        const made = cell.createObject(root);
        console.log(made.kind, "|", made.reader.read());
        try {
            Math = 3;
        } catch (e) {
            console.log(e);
        }
        console.log(typeof Math, Math.floor(2.5), undefined === void 0);
        console.log(escape("a b+ü€/@*_-.x😀"), unescape("%u20AC%FC%zz%41%u12%"));
        Qt.quit();
    }
}
