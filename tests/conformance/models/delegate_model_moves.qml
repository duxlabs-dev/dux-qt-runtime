import QtQuick
import QtQml.Models

// What a group moved stays there when the model moves its row. The row's own place in the model's order goes on without
// it: rows that are inserted or moved next to it go by that.
Item {
    ListModel { id: m }
    DelegateModel { id: d; delegate: Item {} }

    function all() {
        let out = []
        for (let i = 0; i < d.items.count; i++)
            out.push(d.items.get(i).model.a)
        return out.join(" ")
    }

    // Each step: g(roup) or m(odel) move, i(nsert), r(emove).
    function run(steps) {
        d.model = null
        m.clear()
        for (let i = 0; i < 6; i++)
            m.append({ a: i })
        d.model = m
        for (let s of steps.split(";")) {
            let [what, ...n] = s.trim().split(" ")
            n = n.map(Number)
            if (what == "g") d.items.move(...n)
            else if (what == "m") m.move(...n)
            else if (what == "i") m.insert(n[0], { a: n[1] })
            else m.remove(n[0])
            console.log(s.trim(), "|", all())
        }
    }

    Component.onCompleted: {
        run("g 2 0 1; m 3 5 1; m 0 3 1; g 3 4 1; i 0 101; i 4 102; i 3 103; m 5 0 1; g 0 6 2")
        run("g 4 1 2; r 3; i 0 114; g 1 0 1; i 1 115; m 5 3 2; m 5 6 1; i 7 116; g 0 3 2")
        run("g 1 1 1; i 4 124; m 3 1 1; i 2 125; i 1 126; m 8 4 1; m 7 5 2; g 5 0 2; g 5 7 1")
        run("r 0; g 4 2 1; g 4 4 1; m 0 1 2; g 3 0 1; g 0 0 1; m 2 3 1; m 0 4 1; i 2 127")
        run("g 4 1 1; g 2 3 2; i 6 142; r 1; m 3 0 1; i 4 143; r 1; g 0 0 1; m 4 2 1")
        run("i 5 178; i 4 179; g 3 2 2; i 1 180; g 4 3 1; m 4 3 1; m 0 2 2; r 4; g 2 2 2")
        run("m 2 4 1; m 1 4 1; i 5 181; r 5; m 0 4 1; g 1 1 2; g 3 2 1; g 5 2 1; g 4 0 2")
        run("m 0 1 2; m 4 2 2; m 0 2 1; i 1 182; g 2 5 1; m 2 4 1; i 6 183; g 5 2 1; g 0 5 1")
        run("g 0 2 2; g 4 0 1; m 1 3 1; m 1 0 2; i 2 184; g 0 2 1; r 6; m 4 2 1; m 4 4 2")
        run("m 0 4 1; g 0 4 1; g 0 2 1; m 3 1 2; m 2 4 2; m 3 4 2; g 5 3 1; i 3 202; i 5 203")
        run("r 2; m 4 0 1; i 2 204; r 2; g 3 2 1; m 1 1 1; r 1; g 2 2 2; g 1 1 1")
        run("m 5 1 1; g 1 5 1; g 3 3 2; m 4 4 1; g 4 0 2; r 3; g 3 2 1; i 1 205; g 1 2 2")
        run("m 0 4 1; i 1 206; i 0 207; g 4 0 2; m 4 0 1; g 2 2 1; r 1; g 5 4 1; g 4 4 1")
        run("r 0; g 1 2 1; g 4 0 1; m 3 3 1; i 4 101; r 4; r 4; g 0 2 1; m 3 3 1")
        Qt.quit()
    }
}
