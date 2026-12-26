import QtQuick

// An alias with a handler of its own, bindings that read it and handlers in Connections made before and after them.
Item {
    id: root

    property alias both: inner.value
    property string log
    onBothChanged: log += " own:" + words
    readonly property string words: root.both + "/" + root.both.length
    readonly property string longer: words + "+" + root.both
    property bool on: true

    QtObject { id: inner; property string value: "a"; onValueChanged: root.log += " inner:" + root.words }

    Connections { target: root; enabled: root.on; function onBothChanged() { root.log += " one:" + root.words + "," + root.longer } }

    Component { id: more; QtObject { property string seen: root.both + "!"; property var c: Connections { target: root; function onBothChanged() { root.log += " more:" + parent_.seen } } property var parent_: this } }
    Component { id: reader; QtObject { property string seen: root.both + "?" } }

    function tell(what) { console.log(what + log); log = "" }
    function js() { root.log += " js:" + root.words }

    Component.onCompleted: {
        root.both = "bb"; tell("both");
        inner.value = "ccc"; tell("inner");
        const r = reader.createObject(root);
        const m = more.createObject(root);
        root.both = "dddd"; tell("more");
        root.bothChanged.connect(js);
        root.both = "e"; tell("again " + r.seen);
        root.on = false; m.destroy(); r.destroy();
        root.both = "ff"; tell("fewer");
        root.bothChanged();
        tell("told");
        Qt.callLater(Qt.quit);
    }
}
