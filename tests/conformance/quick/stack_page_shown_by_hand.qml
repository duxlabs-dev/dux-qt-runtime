import QtQuick
import QtQuick.Window
import QtQuick.Layouts
Window {
    id: w; width: 200; height: 200; visible: true
    component P: Rectangle { implicitWidth: 20; implicitHeight: 20 }
    function say(t) { let r = []; for (const c of st.children) r.push(c.objectName + ":" + (c.visible ? 1 : 0)); console.log(t, st.currentIndex, st.count, r.join(" ")); }
    StackLayout { id: st; width: 100; height: 100
        P { objectName: "a" } P { id: b; objectName: "b" } P { id: c; objectName: "c" } }
    Item { P { id: x; objectName: "x" } }
    property int n: -1
    property var steps: [
        () => { b.visible = true }, () => { x.parent = st }, () => { b.visible = true }, () => { c.parent = w.contentItem },
        () => { b.visible = true }, () => { st.width = 90 }, () => { x.Layout.minimumWidth = 9 }, () => { b.implicitWidth = 30 }, () => { x.visible = true }, () => { st.currentIndex = 2 }, () => { st.children[0].visible = true }, () => { b.destroy() }]
    Timer { interval: 200; running: true; repeat: true; onTriggered: { if (w.n >= 0) w.say(w.n); w.n++; if (w.n == w.steps.length) { Qt.quit(); return } try { w.steps[w.n]() } catch (e) { console.log(e) } w.say(" now") } }
}
