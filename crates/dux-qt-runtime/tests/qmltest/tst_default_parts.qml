import QtQuick
import QtQuick.Controls.Basic
import QtTest
Item {
    id: win
    width: 300; height: 300
    property string log
    Popup { id: p; width: 100; height: 100; background.opacity: 0.5; contentItem.objectName: "c" }
    Menu { id: m; background.opacity: 0.4; contentItem.objectName: "m"; MenuItem { text: "a" } }
    Dialog { id: d; title: "t"; background.opacity: 0.3; contentItem.objectName: "d" }
    ToolTip { id: t; text: "x"; background.opacity: 0.2; contentItem.opacity: 0.1 }
    GroupBox { id: g; title: "t"; label.objectName: "l"; background.opacity: 0.7; contentItem.objectName: "g"; Item { objectName: "in" } }
    ScrollView { id: s; width: 50; height: 50; Item { implicitHeight: 90 } }
    SpinBox { id: sp; up.indicator.opacity: 0.5; contentItem.objectName: "sp" }
    ProgressBar { id: pr; contentItem.objectName: "pr"; background.opacity: 0.2 }
    TextField { id: f; background.opacity: 0.6 }
    TextArea { id: a; background.objectName: "a" }
    ScrollBar { id: b; contentItem.opacity: 0.8 }
    RangeSlider { id: r; first.handle.opacity: 0.3; background.opacity: 0.2 }
    ComboBox { id: c; popup.contentItem.objectName: "list"; indicator.opacity: 0.2; popup.background.opacity: 0.3 }
    TestCase { name: "Popups"; when: windowShown
        function test_parts_data() { return [
            { tag: "popup", f: () => [p.background.opacity, p.contentItem.objectName] },
            { tag: "menu", f: () => [m.background.opacity, m.contentItem.objectName] },
            { tag: "dialog", f: () => [d.background.opacity, d.contentItem.objectName] },
            { tag: "tip", f: () => [t.background.opacity, t.contentItem.opacity] },
            { tag: "group", f: () => [g.label.objectName, g.background.opacity, g.contentItem.objectName, g.contentItem.children.length] },
            { tag: "scroll", f: () => [s.contentHeight] },
            { tag: "spin", f: () => [sp.up.indicator.opacity, sp.contentItem.objectName] },
            { tag: "progress", f: () => [pr.contentItem.objectName, pr.background.opacity] },
            { tag: "fields", f: () => [f.background.opacity, b.contentItem.opacity] },
            { tag: "range", f: () => [r.first.handle.opacity, r.background.opacity] },
            { tag: "combo", f: () => [c.popup.contentItem.objectName, c.indicator.opacity, c.popup.background.opacity] },
        ] }
        function test_parts(r) { console.log(JSON.stringify(r.f())) }
    }
}
