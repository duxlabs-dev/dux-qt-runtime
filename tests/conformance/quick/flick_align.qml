import QtQuick
Flickable {
    id: f; width: 100; height: 100; contentWidth: 1000; contentHeight: 1000
    Item { id: a; x: 500; y: 500; width: 40; height: 40 }
    Item { id: b; x: 950; y: 10; width: 40; height: 40 }
    Item { id: big; x: 300; y: 300; width: 200; height: 200; Item { id: inner; x: 5; y: 6; width: 10; height: 10 } }
    function go(name, item, mode, from, off) { contentX = from; contentY = from; if (off) positionViewAtChild(item, mode, off); else positionViewAtChild(item, mode); console.log(name, mode, from, contentX, contentY) }
    Component.onCompleted: {
        for (const m of [1, 2, 4, 32, 64, 128, 132, 33, 66, 4096, 8192]) go("a", a, m, 200)
        for (const m of [33, 66, 132, 4096, 8192]) go("b", b, m, 200)
        for (const m of [33, 66, 132, 4096, 8192]) go("big", big, m, 200)
        for (const from of [420, 450, 480, 510, 530, 541, 600]) for (const m of [4096, 8192]) go("a", a, m, from)
        for (const from of [180, 280, 310, 350, 450, 501]) for (const m of [4096, 8192]) go("big", big, m, from)
        go("inner", inner, 33, 0); go("a", a, 33, 0, Qt.point(5, 6)); go("a", a, 8192, 0, Qt.point(5, 6)); go("a", a, 8192, 480, Qt.point(5, 6)); go("b", b, 33, 0, Qt.point(-500, 6)); go("b", b, 33, 0, Qt.point(20, -50))
        Qt.quit()
    }
}
