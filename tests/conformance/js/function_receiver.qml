import QtQuick

// What a program puts on a function of an item changes nothing about how it is called, and its name and its item give the same one.
Item {
    id: root
    function f() { return this === root }
    function g() { return this === root }
    function h() { }
    function fib(n) { return n < 2 ? n : fib[n] || (fib[n] = fib(n - 1) + fib(n - 2)) }
    Item { id: child; function check() { return this === child } function other() { return this === child } }
    Item { id: other }

    Component.onCompleted: {
        const c = child.check, o = { check: c };
        console.log("weak", c(), child.check(), c.call(other), o.check());
        new WeakSet().add(c);
        console.log("weak", c(), child.check(), c.call(other), o.check());
        const named = child.other;
        named.count = 1;
        console.log("named", named(), child.other(), named.call(other), child.other.count);
        f.n = 1;
        root.g.n = 1;
        console.log("bare", f(), root.f(), f.call(other), root.f.call(other), root.f.n);
        console.log("bare", g(), root.g(), g.call(other), root.g.call(other), g.n);
        const a = h, b = root.h, m = new Map([[b, 1]]), m2 = new Map([[a, 2]]);
        Object.defineProperty(a, "x", { value: 7 });
        console.log("one", a === b, b.x, h.x, root.h.x, m.get(h), m.get(root.h), m2.get(h), m2.get(root.h));
        f[0] = 42;
        f[1.5] = 3;
        console.log("index", f[0], root.f[1.5], fib(40), root.fib[40]);
        Qt.quit();
    }
}
