import QtQuick

Item {
    id: root
    objectName: "root"
    width: 200
    height: 100

    signal poked(int n)
    property var marks: [1, 2, 3, 4, 5, 6, 7, 8]
    property int seen: 0
    property Item inner: leaf
    readonly property string path: pathOf(inner)
    readonly property real across: leftOf(inner)
    onPathChanged: console.log("path", path)
    onAcrossChanged: console.log("across", across)

    Item {
        objectName: "a"
        x: 5
        Item {
            objectName: "b"
            x: 7
            property bool isWindow: true
            Rectangle {
                id: leaf
                objectName: "c"
                x: 11
                function itemAt(n) { return n }
            }
        }
    }

    function pathOf(item) {
        let text = "";
        for (let current = item; current; current = current.parent)
            text = current.objectName + "/" + text;
        return text;
    }

    function leftOf(item) {
        let x = 0;
        while (item.parent) {
            x += item.x;
            item = item.parent;
        }
        return x;
    }

    function windowOf(item) {
        for (let current = item; current; current = current.parent) {
            if (typeof current.isWindow === "boolean")
                return current.objectName;
            if (current.disabled === true)
                return "disabled";
        }
        return "none";
    }

    function managed(item) {
        return typeof item.itemAt === "function" || typeof item.poked === "function" || item.color !== undefined;
    }

    function hostOf(item) {
        let result = null;
        let room = 0;
        while (item.parent) {
            const parent = item.parent;
            room += item.x;
            if (!managed(parent)) {
                result = { host: parent.objectName, room: room };
                if (room > 11)
                    return result;
            }
            item = parent;
        }
        return result;
    }

    function counts(n) {
        let out = 0;
        for (let i = 0; i < n; i++) {
            if (i % 2)
                continue;
            for (let j = i; ; j++) {
                if (j > i + 2)
                    break;
                if (j === 3)
                    continue;
                out += i * 10 + j;
            }
        }
        var k = 0;
        do {
            k++;
            if (k === 2)
                continue;
            out += k;
        } while (k < 4);
        return out;
    }

    function sum(list) {
        let total = 0;
        for (let i = 0; i < list.length; i++)
            total += list[i];
        return total;
    }

    function units(value) {
        let unit = 0;
        while (value >= 1000 && unit < 4) {
            value /= 1000;
            unit++;
        }
        return value + ":" + unit;
    }

    function switched(n) {
        let text = "";
        for (let i = 0; i < n; i++) {
            switch (i) {
            case 1:
                continue;
            case 3:
                text += "three";
                break;
            default:
                text += i;
            }
            text += ",";
        }
        return text;
    }

    function rare(flag, list) {
        if (typeof flag === "number") {
            const all = [];
            for (const v of list)
                all.push(v * flag);
            return all.join("-");
        }
        return flag ? "yes" : "no";
    }

    function rareIn(n) {
        let i = 0;
        while (i < n) {
            if (i === 5) {
                for (const v of [1])
                    seen += v;
            }
            i++;
        }
        return i + " " + seen;
    }

    function effects(n) {
        let out = "";
        for (let i = 0; i < n; i++) {
            note(i);
            out += seen + " ";
        }
        return out;
    }

    function note(i) { seen += i }

    function failing(n) {
        let i = 0;
        try {
            while (true) {
                if (i === n)
                    note(null.x);
                i++;
            }
        } catch (e) {
            return i + " " + e.name;
        }
    }

    function shadowed(i) {
        const out = [];
        for (let i = 0; i < 2; i++) {
            const j = i * 2;
            out[i] = j;
        }
        for (let i = 5; i > 3; i--) {
            const j = i;
            out[i] = j;
        }
        return out.join() + i;
    }

    function longWalk(list) {
        let best = 0;
        for (let i = 0; i < 200; i++)
            best = Math.max(best, list[i % 8] * i);
        return best;
    }

    Component.onCompleted: {
        for (let i = 0; i < 7; i++) {
            console.log(windowOf(leaf), windowOf(root), JSON.stringify(hostOf(leaf)), counts(i), sum(marks), units(12345 * i * i * i));
            console.log(switched(i), rare(i, marks), rare(true), rare(undefined), rareIn(i), effects(i), failing(i));
            console.log(shadowed(i), longWalk(marks));
        }
        console.log(managed(leaf), managed(root), typeof root.poked, typeof root.nothing, typeof leaf.itemAt, typeof root.x);
        inner = leaf.parent;
        leaf.parent = root;
        inner = leaf;
        leaf.x = 1;
        root.objectName = "top";
        Qt.quit();
    }
}
