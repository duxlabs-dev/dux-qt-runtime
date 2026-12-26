import QtQuick

// The places of an error: `name@file:line`, the innermost first and nothing else.
Item {
    id: root

    property var arrow: () => new TypeError("x").stack

    signal poked

    function f() {
        return new Error("boo");
    }
    function rethrows(reads: bool) {
        try {
            null.x;
        } catch (e) {
            if (reads)
                console.log(plain(e.stack));
            throw e;
        }
    }
    function plain(stack) {
        return stack.replace(/file:.*\//g, "");
    }

    onPoked: console.log(plain(f().stack))

    Component.onCompleted: {
        const e = f();
        console.log(plain(e.stack));
        console.log(plain(arrow()));
        console.log(plain([1].map(x => new Error().stack)[0]));
        console.log(plain([1].map(function named(x) { return new Error("two\nlines").stack })[0]));
        try { null.x } catch (e) { console.log(plain(e.stack), e.lineNumber) }
        try { undefinedThing() } catch (e) { console.log(plain(e.stack)) }
        try { JSON.parse("{") } catch (e) { console.log(plain(e.stack)) }
        console.log(plain(new Error().stack.split("\n")[0]));
        poked();
        Qt.callLater(() => rethrows(true));
        Qt.callLater(() => rethrows(false));
        Qt.callLater(() => {
            console.log(plain(new Error().stack));
            Qt.quit();
        });
    }
}
