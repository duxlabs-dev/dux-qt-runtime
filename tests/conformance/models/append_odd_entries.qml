import QtQuick
Item {
    ListModel { id: rows }
    ListModel { id: none }
    function show(what, f) {
        try { const r = f(); console.log(what, r) } catch (e) { console.log(what, e.message) }
        const all = []; for (let i = 0; i < rows.count; i++) all.push(JSON.stringify(rows.get(i)));
        console.log(rows.count, all.join(" "));
    }
    Component.onCompleted: {
        show("first", () => rows.append({ n: 1, s: "a" }));
        show("number inside", () => rows.append([{ n: 5 }, 7, { n: 6 }]));
        show("text inside", () => rows.append(["x", null, undefined]));
        show("empty", () => rows.append([]));
        show("number", () => rows.append(3));
        show("text", () => rows.append("x"));
        show("null", () => rows.append(null));
        show("nothing", () => rows.append());
        show("insert", () => rows.insert(1, [{ n: 9 }, 4]));
        show("insert number", () => rows.insert(0, 4));
        show("insert beyond", () => rows.insert(99, { n: 1 }));
        console.log(none.append([1, 2]), none.count, JSON.stringify(none.get(0)));
        Qt.quit()
    }
}
