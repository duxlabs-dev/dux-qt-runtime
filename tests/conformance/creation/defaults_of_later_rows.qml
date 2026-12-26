// What rows made in the place of destroyed ones leave unsaid is the same as in the first ones.
import QtQuick

Item {
    id: root
    property var first
    property int turn: 0
    Loader { id: loader }

    function plain(v) {
        return typeof v === "object" && v !== null ? String(v).replace(/0x[0-9a-f]+/g, "") : String(v);
    }
    function look(o, path, out, depth) {
        for (const name in o) {
            const v = o[name];
            if (typeof v === "function" || /^(parent|activeFocus|window|target|anchors)/.test(name))
                continue;
            out[path + "." + name] = plain(v);
            if (depth < 4 && v && typeof v === "object" && v.length > 0 && /^(data|transform|states|transitions|pathElements|stops|changes)$/.test(name))
                for (let i = 0; i < v.length; i++)
                    look(v[i], path + "." + name + i, out, depth + 1);
        }
        return out;
    }
    Timer {
        interval: 10
        repeat: true
        running: true
        onTriggered: {
            if (loader.item) {
                const row = loader.item.rows.itemAt(2), now = look(row, "", {}, 0), p = row.mapToItem(root, 2, 3);
                if (!root.first) {
                    root.first = now;
                    console.log(Object.keys(now).length > 1000);
                }
                const other = Object.keys(now).filter(k => now[k] !== root.first[k]);
                console.log(root.turn, Math.round(p.x * 100), Math.round(p.y * 100), other.length === 0 ? "the same" : other.map(k => `${k}: ${root.first[k]}, now ${now[k]}`).join("; "));
                loader.source = "";
                if (++root.turn === 6)
                    Qt.quit();
            } else {
                loader.source = "later_rows/Rows.qml";
            }
        }
    }
}
