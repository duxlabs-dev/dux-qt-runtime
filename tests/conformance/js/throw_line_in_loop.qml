import QtQuick
Item {
    id: root
    property int q: 0
    function a(list) {
        for (const e of list) {
            root.q = 1;
            throw e;
            q = Qt.binding(() => 3);
            q = 4;
        }
        list = 0;
    }
    function b(list) {
        for (const e of list) {
            throw e;
        }
        list = 0;
    }
    function c(list) {
        for (const e of list)
            throw e;
        return 1;
    }
    function d(list) {
        for (const e of list) {
            root.q = 2;
            throw e
        }
    }
    function e(list) {
        for (const e of list) {
            if (root.q)
                throw e
            root.q = 3;
        }
        root.q = 5;
        root.q = 6;
    }
    Timer { interval: 1; running: true; onTriggered: root.a(["x"]) }
    Timer { interval: 5; running: true; onTriggered: root.b(["x"]) }
    Timer { interval: 9; running: true; onTriggered: root.c(["x"]) }
    Timer { interval: 14; running: true; onTriggered: root.d(["x"]) }
    Timer { interval: 19; running: true; onTriggered: root.e(["x"]) }
    Timer { interval: 39; running: true; onTriggered: Qt.quit() }
}
