import QtQuick
import QtQuick.Window
import QtQuick.Layouts
Window {
    id: w; width: 200; height: 200; visible: true
    component P: Rectangle { implicitWidth: 20; implicitHeight: 20 }
    function say(t) { let r = []; for (const c of st.children) if (!(c instanceof Repeater)) r.push(c.objectName + ":" + (c.visible ? 1 : 0) + "/" + c.StackLayout.index + (t[0] !== " " && c.StackLayout.isCurrentItem ? "*" : "")); console.log(t, st.currentIndex, st.count, r.join(" ")); }
    ListModel { id: m; ListElement { t: "a" } ListElement { t: "b" } ListElement { t: "c" } }
    Item { id: box
    StackLayout { id: st; width: 100; height: 100; onCurrentIndexChanged: w.say("  index"); onCountChanged: w.say("  count")
        Repeater { model: m; P { required property string t; objectName: t } } } }
    property int n: -1
    function add(i, t) { m.insert(i, { t: t }) }
    property var steps: [
        () => { st.currentIndex = 1 }, () => { add(0, "d") }, () => { add(2, "e") }, () => { add(5, "f") }, () => { m.remove(0) }, () => { m.move(0, 2, 1) }, () => { m.remove(st.currentIndex) },
        () => { m.remove(3) },
        () => { box.visible = false }, () => { add(0, "g") }, () => { m.remove(1) }, () => { m.remove(0) }, () => { m.move(0, 1, 1) }, () => { box.visible = true }, () => { st.currentIndex = 1 }, () => { m.clear() }, () => { add(0, "x") }, () => { add(1, "y") }, () => { st.children[0].z = 3 }, () => {}]
    Timer { interval: 100; running: true; repeat: true; onTriggered: { if (w.n >= 0) w.say(w.n); w.n++; if (w.n == w.steps.length) { Qt.quit(); return } try { w.steps[w.n]() } catch (e) { console.log(e) } w.say(" now") } }
}
