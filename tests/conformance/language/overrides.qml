import QtQuick

Item {
    id: root

    component Base: Item {
        virtual property int a: 1
        property int b: 2
        final property int c: 3
        readonly virtual property int d: 4
    }
    component Silent: Base {
        property int a: 11
        property int b: 12
        override property int d: 14
    }
    component Again: Silent {
        property int a: 21
        override property string d: "24"
    }
    component Closed: Base {
        final property int a: 31
        override required property int d
    }
    component Alias: Base {
        override property alias a: inner.width
        property int enabled: 5
        override property int focusPolicy: 6

        Item {
            id: inner
            width: 41
        }
    }

    Alias { id: other }
    Silent { id: silent }
    Again { id: again }
    Closed { id: closed; d: 34 }

    function attempt(text) {
        try {
            const o = Qt.createQmlObject("import QtQuick\n" + text, root, "made");
            console.log("made", text);
            o.destroy();
        } catch (e) {
            for (const x of e.qmlErrors)
                console.log(text, "->", x.lineNumber, x.columnNumber, x.message);
        }
    }

    Component.onCompleted: {
        console.log(silent.a, silent.b, silent.d, again.a, again.d, typeof again.d, closed.a, closed.d);
        console.log(other.a, other.enabled, other.focusPolicy);
        attempt("Item { override final property int a }");
        attempt("Item { virtual override property int a }");
        attempt("Item { virtual final property int a }");
        attempt("Item { override override property int a }");
        attempt("Item { property int virtual; property int override; virtual: 3; override: 4 }");
        attempt("Item { virtual default property list<Item> a }");
        attempt("Item { override property int enabled }");
        attempt("Item { final property int enabled }");
        Qt.quit();
    }
}
