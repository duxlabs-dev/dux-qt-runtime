import QtQuick
Item {
    id: root
    component Base: Item {
        id: me
        property int say: 1
        signal ping(string a)
        property int over: 5
        function turn() { return "base fn"; }
        function go() {
            sayChanged.connect(() => console.log("changed heard", say));
            me.pingx?.connect(() => 0);
            say = 2;
            sayChanged();
            console.log(typeof over, typeof me.over, over, derivedOnly, typeof derivedFn, derivedFn(), me.derivedOnly);
        }
        function anon() { console.log(typeof missing === "undefined" ? "no missing" : missing); }
        onPing: a => console.log("base ping", a)
        Item { id: kid; function sees() { console.log(say, over, turn(), typeof derivedOnly, me.derivedOnly); } }
        function kids() { kid.sees(); }
        readonly property string bound: say + turn() + over
    }
    component Mine: Base {
        property string say: "mine"
        property string derivedOnly: "only"
        property string missing: "found"
        function derivedFn() { return "dfn"; }
        function turn() { return "my fn"; }
        function over() { return "function over"; }
        onSayChanged: console.log("mine changed", say)
    }
    component Two: Base {
        property int pad
        property string derivedOnly: "two"
        function pads() {}
        function derivedFn() { return "dfn2"; }
        function turn() { return "two fn"; }
    }
    Mine { id: x }
    Two { id: y }
    Base { id: z; property string derivedOnly: "z"; function derivedFn() { return "z"; } }
    Base { id: w }
    Component.onCompleted: {
        for (const o of [x, y, z, w]) {
            console.log("---", o.bound);
            o.anon();
            o.kids();
            try { o.go(); } catch (e) { console.log(e); }
            console.log(o.bound);
        }
        Qt.quit();
    }
}
