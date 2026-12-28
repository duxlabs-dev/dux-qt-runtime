import QtQuick
Window {
    width: 200; height: 200; visible: true
    property int k: 0
    property var steps: [1, 2, 3, 4]
    component L: ListView {
        width: 100; height: 60; cacheBuffer: 0; model: 12
        highlightMoveDuration: 0; highlightResizeDuration: 0
        delegate: Item { required property int index; width: 40; height: 20 + index % 3 * 5 }
        function say() { let a = []; for (let i = 0; i < count; i++) { const r = itemAtIndex(i); if (r) a.push(i + "@" + r.y) } return contentY + " o" + originY + " h" + contentHeight + " " + a.join(" ") + " hl " + (currentItem && itemAtIndex(currentIndex) ? highlightItem.y : "") }
    }
    L { id: a }
    L { id: b; reuseItems: true }
    L { id: c; highlightRangeMode: ListView.ApplyRange; preferredHighlightBegin: 10; preferredHighlightEnd: 40 }
    L { id: e; spacing: 3; topMargin: 5; bottomMargin: 7 }
    L { id: g; snapMode: ListView.SnapToItem }
    L { id: h; delegate: Item { required property int index; width: 40; height: index % 4 * 15 } }
    Timer { interval: 130; running: true; repeat: true
        onTriggered: {
            const all = [a, b, c, e, g, h]
            if (k) { console.log(steps[k - 1]); all.forEach((v, i) => console.log(" ", i, v.say())) }
            if (k == steps.length) { Qt.quit(); return }
            for (const v of all) (k % 2 ? v.positionViewAtEnd() : v.positionViewAtBeginning())
            k++
        }
    }
}
