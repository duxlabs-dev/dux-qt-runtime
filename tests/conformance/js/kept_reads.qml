import QtQuick

// A property read again in the same function gives what it holds by then, whoever changed it.
Item {
    id: root

    property int count: 0
    property var list: [1, 2, 3]
    property bool on: false
    property int doubled: count * 2
    property var made: null
    property int fromBinding: {
        let n = 0;
        for (let i = 0; i < list.length; i++)
            n += list[i] * count;
        return n;
    }
    signal bump(int by)
    onBump: by => count += by
    onOnChanged: list = on ? [10, 20] : [1]

    QtObject {
        id: other
        property int count: 100
        function raise() {
            root.count++;
            return count;
        }
    }
    Component {
        id: maker
        QtObject {
            property int count: 7
            function both() {
                const before = count + root.count;
                root.count = 50;
                count = 8;
                return before + " " + count + " " + root.count;
            }
        }
    }

    function setBy(name, v) {
        root[name] = v;
    }
    function run() {
        const out = [];
        for (let i = 0; i < 3; i++) {
            out.push(count, doubled);
            count = count + 1;
        }
        for (let i = 0; i < 2; i++) {
            out.push(count, doubled);
            bump(5);
        }
        for (let i = 0; i < 2; i++) {
            out.push(count, other.raise());
        }
        for (let i = 0; i < 2; i++) {
            out.push(list.length, on);
            on = !on;
        }
        setBy("count", 1);
        out.push(count, count);
        [1, 2].forEach(v => {
            out.push(count);
            count += v;
        });
        out.push(count);
        Object.defineProperty(out, "late", {
            get: () => {
                count = 30;
                return count;
            }
        });
        out.push(count, out.late, count);
        const old = list;
        list.push(4);
        out.push(list === old, list.length, old.length);
        list = null;
        out.push(list, count);
        list = [5];
        return out.join(" ");
    }
    function sorted() {
        const seen = [];
        [3, 1, 2].sort((a, b) => {
            seen.push(count);
            count++;
            return a - b;
        });
        return new Set(seen).size === seen.length;
    }
    function* counts() {
        for (let i = 0; i < 3; i++)
            yield count;
    }

    Component.onCompleted: {
        console.log(run());
        console.log(sorted());
        const g = counts();
        const got = [];
        for (const v of g) {
            got.push(v);
            count = v + 100;
        }
        console.log(got.map((v, i) => v - got[0]));
        made = maker.createObject(root);
        console.log(made.both(), count);
        count = 2;
        list = [1, 2];
        console.log(fromBinding);
        list = [4];
        console.log(fromBinding, doubled);
        made.destroy();
        Qt.callLater(() => {
            console.log(made, count);
            count = 3;
            console.log(count, fromBinding);
            Qt.quit();
        });
    }
}
