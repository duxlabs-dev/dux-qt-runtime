import QtQuick

// Loops that call methods of strings, and texts an expression isn't found in.
Item {
    id: root

    property int asked: 0
    property var rules: [
        { type: "exact", pattern: "one", replacement: "1" },
        { type: "contains", pattern: "wo", replacement: "2" },
        { type: "regex", pattern: "^thr(e+)$", replacement: "3$1" }
    ]
    property string name: "zero"
    readonly property string changed: rename(name)
    onChangedChanged: console.log("changed", changed)

    function rename(id: string): string {
        const all = root.rules || [];
        for (let i = 0; i < all.length; i++) {
            const rule = all[i];
            if (rule.type === "exact" && id === rule.pattern) {
                return rule.replacement;
            } else if (rule.type === "contains" && id.includes(rule.pattern)) {
                return rule.replacement;
            } else if (rule.type === "regex") {
                const match = id.match(new RegExp(rule.pattern));
                if (match)
                    return rule.replacement.replace(/\$(\d+)/g, (_, n) => match[n] || "");
            }
        }
        const app = id.match(/^app_(\d+)$/);
        if (app)
            return `icon_${app[1]}`;
        return id;
    }

    function has(values, what) {
        let n = 0;
        for (let i = 0; i < values.length; i++) {
            if (values[i].includes(what))
                n++;
        }
        return n;
    }

    function ask() {
        asked++;
        return asked % 2 === 0;
    }

    function asking(texts) {
        let n = 0;
        for (let i = 0; i < texts.length; i++) {
            if (texts[i].startsWith("a") && ask())
                n += i;
        }
        return n;
    }

    function letters(text) {
        let out = "";
        let i = 0;
        while (i < text.length) {
            const c = text.charAt(i++);
            if (c === " ")
                continue;
            out = c.toUpperCase() + out;
            if (text.slice(i).length < 2)
                break;
        }
        return out + text.indexOf("b") + text.charCodeAt(0);
    }

    function found(text) {
        const a = text.match(/b+/);
        const g = text.match(/[bc]/g);
        const i = text.match(/B/i);
        return a + "|" + (a ? a.index : "-") + "|" + g + "|" + i + "|" + (text.match("c") === null) + "|" + (text.match(/^$/) !== null);
    }

    function attempt(f) {
        try {
            return f();
        } catch (e) {
            return e.name + ": " + e.message;
        }
    }

    Component.onCompleted: {
        for (const id of ["one", "two", "three", "app_42", "app_x", "zero", "", "é one"])
            console.log(rename(id), rename(id));
        rules = [{ type: "regex", pattern: "(" }];
        console.log(attempt(() => rename("one")).split(":")[0]);
        rules = [{ type: "regex", pattern: undefined }, { type: "regex", pattern: 7, replacement: "seven" }];
        console.log(attempt(() => rename("one")), attempt(() => rename("a7")));
        rules = [{ type: "regex", pattern: "a|b", replacement: "$1!" }, { type: "exact", pattern: "one", replacement: "1" }];
        for (const next of ["one", "app_7", "zwoo", "other"])
            name = next;
        rules = null;
        console.log(rename("one"), changed);
        console.log(has(["ab", "b", "c"], "b"), has([["b"], "b", ["ab"]], "b"), has([], "b"));
        console.log(attempt(() => has(["b", 3], "b")), attempt(() => has(["b", null], "b")), attempt(() => has(["b", { includes: () => true }], "b")));
        console.log(asking(["a", "b", "a", "a", "ba", "a"]), asked);
        console.log(attempt(() => asking(["a", "a", 7])), asked);
        console.log(attempt(() => asking(["a", { startsWith: () => ask() }, "a"])), asked);
        console.log(letters("ab cd e"), letters(""), letters("béb"), letters("x"));
        for (const text of ["abbc", "", "xyz", "ébb", "aB"])
            console.log(found(text));
        for (let i = 0; i < 10; ++i)
            has([["b"], ["a"]], "b");
        console.log(has(["b", ["b"]], "b"));
        Qt.quit();
    }
}
