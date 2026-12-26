import QtQuick

// One item of a scope is the focused one, and code moves that also while the items are hidden or in no window.
Item {
    id: root
    width: 200; height: 200
    component Part: Item { id: p; property string n; width: 10; height: 10 }
    function told(s, ...l) { console.log(s, ...l.map(i => i.n + ":" + i.focus + "/" + i.activeFocus)) }
    Item { id: hidden; visible: false
        FocusScope { id: s1; focus: true
            Part { id: a; n: "a"; focus: true; Part { id: b; n: "b"; focus: true; Part { id: c; n: "c"; focus: true } } } } }
    Component { id: tree; FocusScope { property alias a: ta; property alias b: tb; property alias c: tc
        Part { id: ta; n: "ta"; focus: true; Part { id: tb; n: "tb"; focus: true; Part { id: tc; n: "tc"; focus: true } } } } }
    Part { id: off; n: "off"; enabled: false }
    Part { id: alone; n: "alone"; visible: false }
    Component.onCompleted: {
        told("start", a, b, c);
        a.forceActiveFocus(); told("a", a, b, c);
        b.forceActiveFocus(); told("b", a, b, c);
        const t = tree.createObject(null);
        told("unplaced", t.a, t.b, t.c);
        t.a.forceActiveFocus(); told("ta", t.a, t.b, t.c);
        t.b.forceActiveFocus(); told("tb", t.a, t.b, t.c);
        t.parent = hidden; told("placed", t.a, t.b, t.c);
        t.a.forceActiveFocus(); told("ta", t.a, t.b, t.c);
        t.b.forceActiveFocus(); told("tb", t.a, t.b, t.c);
        s1.forceActiveFocus(); told("s1", a, b, c); console.log(s1.focus, t.focus);
        hidden.visible = true; told("shown", a, b, c, t.a, t.b, t.c);
        off.forceActiveFocus(); told("off", off, b); off.enabled = true; told("on", off, b);
        alone.forceActiveFocus(); told("alone", alone, off); alone.visible = true; told("alone", alone, off);
        hidden.visible = false; told("hidden", b, alone); a.forceActiveFocus(); told("a", a, b, alone); a.focus = true; hidden.visible = true; told("shown", a, b, alone);
        t.b.focus = true; told("t", t.a, t.b, t.c); t.focus = true; told("t", t.a, t.b, t.c, a, alone);
        Qt.quit();
    }
}
