import QtQuick

// positionViewAtIndex in every range mode, with ranges that begin inside a row.
Item {
    width: 200
    height: 200

    PathView {
        id: v
        width: 200
        height: 200
        path: Path {
            startX: 0; startY: 100
            PathLine { x: 100; y: 100 }
            PathLine { x: 200; y: 100 }
        }
        delegate: Item { width: 1; height: 1 }
    }

    function run(n, k, begin, end, mode) {
        v.model = 0
        v.highlightRangeMode = mode
        v.pathItemCount = k
        v.preferredHighlightBegin = begin
        v.preferredHighlightEnd = end
        v.model = n
        for (let from of [0, 1, 2.6, 4]) {
            let out = []
            for (let i = 0; i < n; i++) {
                v.offset = from
                v.positionViewAtIndex(i, PathView.Contain)
                out.push(+v.offset.toFixed(3))
            }
            console.log("contain", n, k, begin, mode, from, "|", out.join(" "))
        }
        let out = []
        for (let m of ["Beginning", "Center", "End", "SnapPosition"]) {
            v.offset = 1.25
            v.positionViewAtIndex(1, PathView[m])
            out.push(m, v.offset.toFixed(3))
        }
        console.log(n, k, begin, mode, "|", out.join(" "))
    }

    Timer {
        interval: 40
        running: true
        onTriggered: {
            for (let mode of [PathView.NoHighlightRange, PathView.ApplyRange, PathView.StrictlyEnforceRange])
                for (let [n, k] of [[7, 3], [7, 4], [5, 2], [5, 5], [8, undefined]])
                    for (let [b, e] of [[0, 0], [0.5, 0.5], [0.3, 0.6]])
                        run(n, k, b, e, mode)
            for (let i of [-1, 7, 33]) {
                v.positionViewAtIndex(i, PathView.Beginning)
                console.log(i, v.offset)
            }
            v.positionViewAtIndex(2, 77)
            console.log(v.offset)
            try { v.positionViewAtIndex(2) } catch (e) { console.log(e) }
            Qt.quit()
        }
    }
}
