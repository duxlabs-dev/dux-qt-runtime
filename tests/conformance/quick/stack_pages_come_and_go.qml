import QtQuick
import QtQuick.Window
import QtQuick.Layouts
Window {
    id: w; width: 200; height: 200; visible: true
    component P: Rectangle { implicitWidth: 20; implicitHeight: 20 }
    function say(t) { let r = []; for (const c of st.children) r.push(c.objectName + ":" + (c.visible ? 1 : 0)); console.log(t, st.currentIndex, st.count, r.join(" ")); }
    StackLayout { id: st; width: 100; height: 100; onCurrentIndexChanged: w.say("  index"); onCountChanged: w.say("  count") }
    Component { id: k; P {} }
    Item { id: out }
    property var a: []
    function make() { a = []; for (let i = 0; i < 5; i++) a.push(k.createObject(st, { objectName: "p" + i })); }
    property int n: -1
    property var steps: [
        () => { make(); st.currentIndex = 3 },
        () => { a[1].parent = out }, () => { a[0].destroy() }, () => { a[4].destroy() }, () => { a[3].destroy() }, () => { a[2].destroy() },
        () => { make() }, () => { st.currentIndex = 3 }, () => { a[4].parent = out }, () => { a[3].parent = out }, () => { a[2].parent = out }, () => { a[0].parent = out }, () => { a[1].parent = out },
        () => { make(); st.currentIndex = 1 }, () => { a[1].destroy() }, () => { a[2].destroy() }, () => { st.currentIndex = -1 }, () => { a[4].visible = true }, () => { a[0].parent = out }, () => {}]
    Timer { interval: 100; running: true; repeat: true; onTriggered: { if (w.n >= 0) w.say(w.n); w.n++; if (w.n == w.steps.length) { Qt.quit(); return } try { w.steps[w.n]() } catch (e) { console.log(e) } w.say(" now") } }
}
