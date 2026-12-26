import QtQuick
Item { id: r; property list<int> ints: [1, 2]; property list<int> other: [1, 2]; property list<var> vs: [1]
 function f() { const l = ints; l[1] = 8; ints = [7]; return [l, ints, l === l, l == ints, l === ints] }
 Component.onCompleted: { console.log(JSON.stringify(f())); const l = ints, m = ints; console.log(ints == ints, ints === ints, l == m, l === m, l == ints, ints == other, l === l, vs == vs, vs === vs, [l].includes(ints), [l].indexOf(m)); const k = ints; ints = [9]; console.log(k == ints, k, k == [9]); Qt.quit() }
}
