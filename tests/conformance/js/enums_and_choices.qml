import QtQuick
import "enums_and_choices"

// Enums of a singleton, and comparisons whose outcome only decides where code goes on or is itself the value.
Item {
    id: root

    property var any: null
    property string token: "ui"
    property real number: 2
    property int turn: 0

    readonly property int chosen: {
        switch (Look.side) {
        case Look.Side.Left:
            return Text.AlignLeft;
        case Look.Side.Right:
            return Text.AlignRight;
        case Look.Side.Far:
            return Text.AlignHCenter;
        default:
            return -1;
        }
    }
    readonly property bool plain: token === "ui" || token === "mono"
    readonly property var kept: any === null && token
    readonly property var either: number > 2 || any
    readonly property string kind: any === undefined ? "none" : any === null ? "null" : any === true ? "true" : any === 0 ? "zero" : any === "" ? "empty" : "other"
    readonly property bool still: !(number < 3) === !(number <= 2.5)

    function enums() {
        const out = [];
        for (let i = 0; i < 3; i++)
            out.push(Look.Side.Left, Look.Side.Right, Look.Side.Far, Look.Size.Large, Look.Large, Look.Right);
        return out.join();
    }
    function missing() {
        const out = [];
        for (let i = 0; i < 2; i++)
            out.push(typeof Look.Side.Nowhere, typeof Look.Nothing, Look.sizes.Large, Look.lengths.small, Look.lengths.none);
        return out.join();
    }
    function deep() {
        return Look.Nothing.Left;
    }
    function same(v) {
        return [v === "ui", v !== "ui", v === 0, v !== 0, v === null, v !== null, v === undefined, v !== undefined, v === true, v !== false].map(Number).join("");
    }
    function branch(v) {
        let s = "";
        if (v === "ui")
            s += "a";
        if (v !== 0)
            s += "b";
        if (!(v === null))
            s += "c";
        if (v == null)
            s += "d";
        if (v != "2")
            s += "e";
        s += v === undefined ? "f" : "g";
        while (s.length < 8 && v !== true)
            s += "-";
        return s;
    }
    function order(a, b) {
        let s = "";
        if (a < b)
            s += "<";
        if (a <= b)
            s += "<=";
        if (a > b)
            s += ">";
        if (a >= b)
            s += ">=";
        if (!(a < 2))
            s += "n";
        const least = a > 1 && b > 1;
        const some = a > 1 || b;
        return s + " " + least + " " + some;
    }

    Component.onCompleted: {
        console.log(chosen, plain, kept, either, kind, still);
        for (const side of [Look.Side.Left, Look.Side.Far, 77]) {
            Look.side = side;
            console.log(chosen);
        }
        console.log(enums());
        console.log(missing());
        console.log(missing());
        for (let i = 0; i < 2; i++) {
            try {
                deep();
            } catch (e) {
                console.log(e);
            }
        }
        const values = ["ui", "", 0, -0, 2, NaN, null, undefined, true, false, Look, [], ({}), Qt.point(1, 2), Qt.url("ui"), new String("ui"), Qt.rgba(0, 0, 0, 1), root.turn, root.token];
        for (const v of values)
            console.log(same(v), branch(v));
        for (const [a, b] of [[1, 2], [2, 1], [2, 2], [NaN, 1], ["10", "9"], ["10", 9], [null, 0], [undefined, 0], [true, 1]])
            console.log(order(a, b));
        for (const v of [undefined, true, 0, "", "x", []]) {
            any = v;
            console.log(kept, either, kind);
        }
        number = 3;
        token = "mono";
        console.log(plain, still, either, Look.named(token), Look.named("x"), Look.asked);
        token = "serif";
        console.log(plain);
        Qt.quit();
    }
}
