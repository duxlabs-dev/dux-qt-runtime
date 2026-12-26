import QtQuick
Item { id: r; property int shared: 1; property int n: 0
 component B: Binding { property string t; onValueChanged: console.log("  value", t, value); onWhenChanged: console.log("  when", t, when); onTargetChanged: console.log("  target", t, target) }
 Item { id: a } Item { id: b }
 B { t: "bound"; target: a; property: "x"; value: r.shared * 3 }
 B { t: "literal"; target: a; property: "y"; value: 5 }
 B { t: "off"; target: b; property: "x"; value: r.shared * 3; when: false }
 B { t: "undef"; target: b; property: "y"; value: undefined }
 B { t: "null"; target: b; property: "z"; value: null }
 B { t: "text"; target: b; property: "objectName"; value: "x" + r.shared }
 B { t: "text literal"; target: b; property: "objectName"; value: "x" }
 B { t: "notarget"; property: "x"; value: r.shared }
 B { t: "object"; target: b; property: "x"; value: ({}) }
 B { t: "group"; a.width: r.shared * 2 }
 B { t: "nothing"; target: b; property: "x" }
 Component { id: c; B { t: "made"; target: a; property: "width"; value: r.shared * 4 } }
 Repeater { model: 2; Item { id: row; required property int index; Item { id: s } B { t: "row" + index; target: s; property: "height"; value: r.shared * 3 } } }
 ListView { width: 100; height: 100; model: 2; delegate: Item { id: row2; required property int index; height: 20; width: r.shared; Item { id: s2 } B { t: "view" + row2.index; target: s2; property: "height"; value: row2.width * 3 } } }
 Component.onCompleted: { console.log("complete"); const o = c.createObject(r); console.log("made"); const q = c.createObject(r, { value: 7 }); console.log("made with"); r.shared = 2; Qt.callLater(() => { r.shared = 3; Qt.quit() }) }
}
