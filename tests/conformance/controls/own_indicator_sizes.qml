import QtQuick
import QtQuick.Controls.Basic as B
import QtQuick.Controls.Fusion as F
import QtQuick.Controls.Material as M

// An indicator from outside counts for the size of its control as the style's own does, and so does having none.
Item {
    id: root
    width: 400; height: 300
    Component { id: tall; Rectangle { implicitWidth: 18; implicitHeight: 70 } }
    Component { id: sized; Rectangle { width: 33; height: 77 } }
    Component { id: b1; B.CheckBox {} }
    Component { id: b2; B.RadioButton {} }
    Component { id: b3; B.Switch {} }
    Component { id: b4; B.CheckDelegate {} }
    Component { id: b5; B.RadioDelegate {} }
    Component { id: b6; B.SwitchDelegate {} }
    Component { id: b7; B.MenuItem { checkable: true } }
    Component { id: f1; F.CheckBox {} }
    Component { id: f2; F.RadioButton {} }
    Component { id: f3; F.Switch {} }
    Component { id: f4; F.CheckDelegate {} }
    Component { id: f5; F.RadioDelegate {} }
    Component { id: f6; F.SwitchDelegate {} }
    Component { id: m1; M.CheckBox {} }
    Component { id: m2; M.RadioButton {} }
    Component { id: m3; M.Switch {} }
    Component { id: m4; M.CheckDelegate {} }
    Component { id: m5; M.RadioDelegate {} }
    Component { id: m6; M.SwitchDelegate {} }
    component Written: B.CheckBox {
        id: w
        padding: 4
        spacing: 8
        indicator: Rectangle { x: w.leftPadding; y: (w.height - height) / 2; implicitWidth: 18; implicitHeight: 18 }
        contentItem: Text { text: w.text; leftPadding: w.indicator.width + w.spacing; font: w.font }
    }
    Written { id: written; text: "Hello"; font.family: "Google Sans Flex"; font.pixelSize: 13 }
    function show(what, o) {
        const c = o.contentItem, r = x => x === undefined ? "-" : Math.round(x * 4) / 4;
        console.log(" ", what, r(o.implicitWidth), r(o.implicitHeight), "indicator", r(o.implicitIndicatorWidth), r(o.implicitIndicatorHeight),
            r(o.indicator?.x), r(o.indicator?.y), "content", r(c.x), r(c.y), r(c.width), r(c.height), r(c.implicitWidth), r(c.implicitHeight));
    }
    Component.onCompleted: {
        const all = { b1, b2, b3, b4, b5, b6, b7, f1, f2, f3, f4, f5, f6, m1, m2, m3, m4, m5, m6 };
        for (const n in all) for (const text of ["", "Hello"]) {
            if (n == "b7" && !text) continue;
            console.log(n, text);
            const o = all[n].createObject(root, { text, "font.family": "Google Sans Flex", "font.pixelSize": 13 });
            show("own", o);
            o.indicator = tall.createObject(null);
            show("tall", o);
            o.indicator = sized.createObject(null);
            show("sized", o);
            o.indicator.width = 40;
            show("wider", o);
            if (!(n[1] > 3)) {
                o.indicator = null;
                show("none", o);
            }
            o.destroy();
        }
        show("written", written);
        Qt.quit();
    }
}
