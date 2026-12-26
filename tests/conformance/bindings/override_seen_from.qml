import QtQuick
Item {
    id: root
    component Base: Item {
        id: me
        property string say: "base"
        property var any: "anybase"
        signal ping(int a)
        signal pong
        property int count: 1
        function turn() { return "base fn"; }
        function hidden() { return "base hidden"; }
        function kept() { return "kept"; }
        property Item child: Item {
            property string seen: me.say + "/" + say + "/" + me.any + "/" + me.turn()
            function ask() { return [me.say, say, me.turn(), turn()].join(); }
        }
        property Component comp: Component { Item { property string seen: me.say + "/" + say + "/" + me.turn()
            function ask() { return [me.say, say, me.turn(), turn()].join(); } } }
        property alias al: me.say
        onSayChanged: console.log("base says", say, me.say)
        function ask() { return [say, me.say, this.say, any, me.any, turn(), me.turn(), typeof hidden, typeof me.hidden, typeof kept, typeof me.kept].join(); }
        function write(v) { say = v; }
        function write2(v) { me.say = v; }
        function keys() { return me["say"] + ("say" in me); }
        Component.onCompleted: { console.log("completed", say, me.say, child.seen, al); const c = comp.createObject(me); console.log(c.seen, c.ask()); }
    }
    component Mine: Base {
        id: mine
        property string say: "mine"
        property var any: "anymine"
        property string hidden: "now a property"
        property alias kept: mine.count
        function turn() { return "my fn"; }
        function mask() { return [say, mine.say, any, turn(), hidden].join(); }
        onSayChanged: console.log("mine says", say)
    }
    component Third: Mine { property string say: "third"; function turn() { return "third fn"; } }
    Mine { id: x }
    Third { id: t }
    Component.onCompleted: {
        for (const o of [x, t]) {
            console.log("---");
            console.log(o.ask()); console.log(o.mask()); console.log(o.say, o.child.ask(), o.al, o.keys());
            o.write("w1"); console.log(o.ask(), o.say, o.al);
            o.write2("w2"); console.log(o.ask(), o.say, o.al);
            o.say = "outside"; console.log(o.ask(), o.mask(), o.say);
        }
        Qt.quit();
    }
}
