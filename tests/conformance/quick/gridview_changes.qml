import QtQuick
import QtQuick.Window
// A scrolled grid whose model changes in several places at once, as when a script model takes in a new list.
Window {
    id: win
    width: 300; height: 200; visible: true
    // Columns, rows, where it is scrolled to, and the changes: r(emove) at, count; i(nsert) at, count; m(ove) from, to, count.
    readonly property var tales: [
        [2, 21, 50, "r1,1 r2,2 r10,1 r13,1"],
        [4, 15, 10, "r6,1 r9,2"],
        [4, 15, 10, "r3,1 r5,1 r8,1 r9,1"],
        [3, 12, 10, "r2,2 r3,1 r8,1"],
        [2, 19, 50, "r0,1 r7,2 r8,1 r13,2"],
        [4, 19, 10, "r3,1 r5,1 r9,1 r13,2"],
        [2, 19, 130, "r0,5 r1,1 r3,4 r4,5"],
        [3, 12, 10, "r4,1 r6,4"],
        [4, 21, 10, "r1,2 r2,2 r3,6 r5,3 r7,1"],
        [2, 9, 30, "r2,2 r3,2"],
        [3, 18, 20, "r0,2 r4,4 r6,1 r7,1 r8,2"],
        [2, 19, 70, "r0,1 r3,2 r5,1 r7,7"],
        [3, 12, 10, "r0,4 r1,6"],
        [4, 25, 70, "r0,12 r1,12"],
        [2, 18, 20, "r0,12 r1,5"],
        [2, 11, 20, "r1,7 r2,1"],
        [4, 14, 10, "r0,5 r1,5 r2,2"],
        [2, 9, 30, "r0,9"],
        [2, 8, 10, "m7,0,1 m7,1,1 m7,2,1 m7,3,1 m7,4,1 m7,5,1 m7,6,1"],
        [3, 11, 10, "m5,0,3 m7,4,2 m8,6,3"],
        [3, 11, 10, "m3,0,1 m8,1,1 m5,3,1 m7,4,1 m7,5,1 m10,6,1 m10,7,1 m10,9,1"],
        [2, 11, 30, "m2,0,1 m4,1,1 m3,2,1 m8,3,1 m7,4,1 m10,5,1 m8,6,1"],
        [2, 10, 10, "m2,0,1 m6,1,1 m9,2,1 m5,3,1 m9,4,1 m6,5,3"],
        [3, 12, 10, "m6,0,1 m5,1,1 m9,2,1 m6,3,1 m9,5,1 m10,7,2"],
        [2, 8, 10, "m2,0,1 m7,1,1 m5,2,1 m7,4,1 m6,5,2"],
        [3, 19, 70, "m17,10,1 m13,12,2"],
        [4, 18, 30, "m1,0,1 m3,2,13"],
        [4, 21, 50, "m15,5,1 m18,9,1"],
        [2, 13, 10, "m8,1,1 m3,2,8"],
        [3, 16, 30, "m10,0,1 m15,6,1"],
        [2, 24, 70, "m18,2,1 m16,15,8"],
        [2, 17, 30, "i5,1 r6,1"],
        [4, 23, 30, "i2,1 r3,1 i8,3 r11,3 i12,1 r13,1 i14,1 r15,1 i16,1 r17,1"],
        [2, 21, 30, "i1,1 r2,1 i3,1 r4,1 i6,2 r8,2 i11,2 r13,2 i14,1 r15,1"],
        [4, 15, 10, "i4,1 r5,1 i7,1 r8,1 i12,1 r13,1 i14,1 r15,1"],
        [2, 23, 10, "i0,2 r2,2 i7,1 r8,1 i13,1 r14,1 i16,4 r20,4"],
        [3, 11, 10, "i2,1 r3,1 i5,1 r6,1 i8,2 r10,2"],
        [4, 19, 30, "i0,1 r1,1 i2,1 r3,1 i5,1 r6,1 i7,1 r8,1 i10,8 r18,8"],
        [3, 12, 10, "i2,1 r3,1 i4,5 r9,5 i11,1 r12,1"],
        [3, 10, 10, "i0,2 r2,2 i3,3 r6,3 i7,3 r10,3"],
        [3, 14, 20, "i0,5 r5,5 i7,5 r12,5 i13,1 r14,1"],
        [3, 18, 50, "i2,3 r5,3 i6,6 r12,6 i13,5 r18,5"],
        [4, 15, 10, "i0,3 r3,3 i4,8 r12,8 i13,1 r14,1"],
        [3, 20, 20, "r1,1 r2,1 i4,1 r6,4 r8,1 i9,1 r10,2 r11,1 i12,1"],
        [4, 21, 10, "r0,3 r1,1 r2,6 r4,1 r5,1 i8,3"],
        [2, 22, 150, "r0,2 r3,2 i5,1 r6,4 r8,1 i9,2 r11,2 r12,2"],
        [4, 20, 10, "i5,2 r7,1 r8,4 i10,1 r13,1 r16,1"],
        [3, 13, 20, "i0,1 r1,4 r5,2 i6,1 i9,1"],
        [2, 18, 30, "i2,2 r6,2 r8,1 i11,1 r12,1 r16,1"]]
    component M: ListModel { property int n: 0; function row() { return { v: n++ } } }
    Component { id: gv; GridView { property var tale; width: tale[0] * 40; height: 70; cacheBuffer: 0; model: M { } cellWidth: 40; cellHeight: 20; currentIndex: -1
        delegate: Item { required property int index; required property int v; width: 40; height: 20 } } }
    property var all: []
    function state(v) { let rows = []; for (let i = 0; i < v.count; i++) { const r = v.itemAtIndex(i); if (r) rows.push(i + ":" + r.v + "@" + r.y) } return v.contentY + " o" + v.originY + " " + rows.join(" ") }
    Component.onCompleted: { for (const tale of tales) {
        const v = gv.createObject(contentItem, { tale })
        for (let k = 0; k < tale[1]; k++) v.model.append(v.model.row())
        all.push(v)
    } }
    property int step: 0
    Timer { interval: 130; running: true; repeat: true; onTriggered: { step++
        for (const v of win.all) {
            const m = v.model
            if (step == 1) v.contentY = v.tale[2]
            else if (step == 2) for (const op of v.tale[3].split(" ")) {
                const [a, b, c] = op.slice(1).split(",").map(Number)
                if (op[0] == "r") m.remove(a, b)
                else if (op[0] == "m") m.move(a, b, c)
                else for (let i = 0; i < b; i++) m.insert(a + i, m.row())
            } else console.log(v.tale[0], v.tale[1], v.tale[3], "=", win.state(v))
        }
        if (step == 3) Qt.quit()
    } }
}
