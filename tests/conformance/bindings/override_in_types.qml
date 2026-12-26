import QtQuick
Item {
    id: root
    component Base: QtObject {
        property string say: "base"
        property int size: 1
        signal told
        onTold: console.log("told", load(), say)
        function load() { return "base load"; }
        function go() { console.log(load(), say, size, this.load(), this.say); told(); }
        property string shown: say + size
    }
    component Mine: Base {
        property bool extra
        property string say: "mine"
        signal more
        function first() {}
        function load() { return "my load"; }
        function up() { console.log("up", load(), say); go(); }
    }
    component Other: Base {
        property int a
        property int b
        property real size: 7.5
        function x() {}
        function y() { return "wrong"; }
        function load() { return "other load"; }
    }
    Component { id: b; Base {} }
    Component { id: m; Mine {} }
    Component { id: o; Other {} }
    Component { id: inline; Base { property string say: "inline"; function load() { return "inline load"; } } }
    Component.onCompleted: {
        for (const c of [m, b, o, b, inline, m, b]) {
            const x = c.createObject(root);
            x.go();
            if (x.up) x.up();
            console.log(x.shown, x.say, x.size);
        }
        Qt.quit();
    }
}
