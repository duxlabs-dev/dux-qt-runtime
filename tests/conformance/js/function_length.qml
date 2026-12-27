import QtQuick

// What callers look at to see whether a function takes a callback.
Item {
    id: root

    signal told(int a, string b)

    function none() {}
    function three(a, b, c) {}
    function defaults(a, b = 2, c) {}
    function rest(a, ...others) {}
    function typed(a: int, b: string): int { return 1; }
    function check(done) { done("called"); }

    Component.onCompleted: {
        console.log(none.length, three.length, defaults.length, rest.length, typed.length);
        console.log(root.none.length, root.three.length, root.typed.length);
        console.log(told.length, root.told.length, root.forceActiveFocus.length);
        const f = root?.check;
        console.log(typeof f.length, "length" in f, f.hasOwnProperty("length"), f.name);
        f.length = 7;
        if (f.length >= 1)
            f(x => console.log(x));
        console.log(f.length, three.bind(null, 1).length, ((a, b) => 1).length);
        Qt.quit();
    }
}
