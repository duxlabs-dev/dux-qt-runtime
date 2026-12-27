import QtQuick
import Qt.labs.synchronizer

Item {
    id: root
    objectName: "root"
    property bool done: false
    property string model: "m"

    component Say: Synchronizer {
        property string name
        onValueBounced: (o, p) => console.log(name, "bounced", o.objectName, p)
        onValueIgnored: (o, p) => console.log(name, "ignored", o.objectName, p)
    }

    // The alias called `source` starts.
    Item {
        id: a
        property string text: "a"
        Say on text { name: "alias"; property alias source: root.model }
    }
    // Without one, and without a source object, the property it's on does.
    Item {
        id: b
        objectName: "b"
        property string text: "b"
        onTextChanged: console.log("b.text", text)
        Say on text { name: "on"; targetObject: c; targetProperty: "text" }
    }
    Item {
        id: c
        objectName: "c"
        property string text: "c"
        onTextChanged: {
            console.log("c.text", text);
            if (text === "no")
                text = "yes";
        }
    }
    Item {
        id: d
        objectName: "d"
        property real real: 1
        property int whole: 1
        property string text: "d"
        onRealChanged: console.log("d.real", real)
        onWholeChanged: console.log("d.whole", whole)
        onTextChanged: console.log("d.text", text)
    }
    Say { id: pair; name: "pair"; sourceProperty: "real"; targetObject: d; targetProperty: "whole" }
    Say { name: "free"; property alias one: e.text; property alias two: f.text; property int three: 4 }
    Item { id: e; property string text: "e" }
    Item { id: f; property string text: "f" }
    Item {
        id: g
        property int bound: root.model.length
        property int other: 5
        Say on bound { name: "bound"; targetObject: g; targetProperty: "other" }
    }

    Component.onCompleted: {
        const say = (what, act) => {
            console.log("--", what);
            act();
            console.log(root.model, a.text, "|", b.text, c.text, "|", d.real, d.whole, d.text, "|", e.text, f.text, "|",
                g.bound, g.other);
        };
        say("start", () => {});
        say("source object", () => { pair.sourceObject = d; });
        say("model", () => { root.model = "nn"; });
        say("a", () => { a.text = "ooo"; });
        say("refused", () => { b.text = "no"; });
        say("target", () => { c.text = "z"; });
        say("changed by its handler", () => { c.text = "no"; });
        say("fraction", () => { d.real = 13.7; });
        say("the same whole number", () => { d.real = 13.6; });
        say("whole", () => { d.whole = 4; });
        say("aliases", () => { e.text = "1"; f.text = "2"; });
        say("binding stays", () => { g.other = 9; root.model = "abcd"; });
        say("other type", () => { pair.targetProperty = "text"; d.real = 6; d.text = "33"; });
        say("not a number", () => { d.text = "bad"; });
        say("no object", () => { pair.targetObject = null; d.real = 7; });
        say("missing", () => { pair.targetObject = d; pair.targetProperty = "gone"; d.real = 8; });
        done = true;
    }
}
