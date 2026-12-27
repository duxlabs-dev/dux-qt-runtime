import QtQuick
Item {
    id: root
    property string s
    property int i
    property real d
    property bool b
    property date w
    property size sz
    property point p
    property rect r
    property color c
    property vector2d v2
    property vector4d v4
    property quaternion q
    property matrix4x4 m
    property list<real> lr
    property list<bool> lb
    property list<url> lu
    property list<point> lp
    property list<color> lc
    property list<var> lv
    property var a
    property size z0
    Item { id: it; x: 5; y: 6; width: 7; height: 8 }
    Image { id: img }
    function fs(x: string): string { return x }
    function fi(x: int): int { return x }
    function fd(x: real): real { return x }
    function fb(x: bool): bool { return x }
    function fu(x: url): url { return x }
    function fc(x: color): color { return x }
    function fp(x: point): point { return x }
    function fz(x: size): size { return x }
    function fr(x: rect): rect { return x }
    function fw(x: date): date { return x }
    function fl(x: list<int>): list<int> { return x }
    function fo(x: Item): Item { return x }
    readonly property var values: ({ undef: undefined, nul: null, yes: true, num: 3.7, text: "x", numr: "1.5", obj: { x: 1 }, arr: [1, 2], arrs: ["a"], one: [1], strs: ["a", "b"], mixed: ["a", 1], date: new Date(5), item: it, re: /a/, url: Qt.url("file:///a"), pt: Qt.point(1, 2) })
    function show(v) {
        if (v === null || v === undefined) return String(v)
        if (typeof v === "object" && typeof v.length === "number" && typeof v !== "string") return "[" + Array.from(v).map(x => show(x)) + "]"
        return typeof v + " " + String(v).replace(/\(0x\w+\)/, "")
    }
    Component.onCompleted: {
        console.log("zero", sz, z0, p, r, root.w)
        for (const f of [fs, fi, fd, fb, fu, fc, fp, fz, fr, fw, fl, fo])
            for (const v in values) { try { console.log(f.name, v, show(f(values[v]))) } catch (e) { console.log(f.name, v, "!", String(e).replace(/\(0x\w+\)/, "")) } }
        for (const n of ["s", "v2", "v4", "q", "m", "lr", "lb", "lu", "lp", "lc"])
            for (const v in values) { let said = ""; try { root[n] = values[v] } catch (e) { said = " ! " + String(e).replace(/\(0x\w+\)/, "") }
              console.log(n, v, show(root[n]) + said) }
        for (const n of ["p", "sz"]) { root[n] = it; console.log(n, root[n]) }
        for (const x of [Qt.size(3, 4), "3x4", { width: 5 }, it, 3]) { try { img.sourceSize = x } catch (e) { console.log(e) } console.log(img.sourceSize) }
        for (const x of [Qt.vector3d(1,2,3), Qt.vector4d(1,2,3,4), Qt.rect(1,2,3,4), Qt.font({family:"A", pointSize: 9}), Qt.matrix4x4(), Qt.quaternion(1,2,3,4)])
            for (const n of ["s", "p", "sz", "r", "c", "v2", "v4", "q", "m", "w", "i", "d", "b"]) { let said = ""; try { root[n] = x } catch (e) { said = " ! " + e }
              console.log(n, x, show(root[n]) + said) }
        Qt.quit()
    }
}
