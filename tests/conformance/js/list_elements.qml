import QtQuick
Item {
    id: root
    Item { id: it; x: 5; y: 6; width: 7; height: 8 }
    QtObject { id: t
    property list<int> li
    property list<real> lr
    property list<bool> lb
    property list<string> ls
    property list<url> lu
    property list<date> ld
    property list<point> lp
    property list<size> lz
    property list<rect> lt
    property list<color> lc
    property list<vector3d> l3
    }
    function pi(x: list<int>): var { return x }
    function ps(x: list<string>): var { return x }
    function pr(x: list<rect>): var { return x }
    readonly property var values: [undefined, null, true, 3.7, "x", "1.5", "", { x: 1 }, [1, 2], ["a"], new Date(5), it, /a/, Qt.point(1, 2), Qt.color("red"), "blue"]
    function show(v) { return typeof v + " " + String(v).replace(/\(0x\w+\)/, "") }
    function shows(v) { return Array.from(v).map(x => show(x)).join(" | ") }
    Component.onCompleted: {
        for (const n in t) {
            if (n === "objectName" || n.endsWith("Changed")) continue
            for (let i = 0; i < values.length; i++) {
                try { t[n] = [values[i]]; console.log(n, i, "set", shows(t[n])) } catch (e) { console.log(n, i, "set !", e) }
                try { t[n] = []; t[n].push(values[i]); console.log(n, i, "push", shows(t[n])) } catch (e) { console.log(n, i, "push !", e) }
            }
        }
        for (const f of [pi, ps, pr]) for (let i = 0; i < values.length; i++) try { console.log(f.name, i, shows(f([values[i]]))) } catch (e) { console.log(f.name, i, e) }
        Qt.quit()
    }
}
