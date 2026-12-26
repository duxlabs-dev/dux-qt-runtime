import QtQuick
import "inline_through_import" as Ui

// An inline component of a type from an import with a name.
Item {
    id: root
    Ui.Motion.Tint { id: a; ink: "blue" }
    property Ui.Motion.Tint kept: Ui.Motion.Deep {}
    property list<Ui.Motion.Tint> all: [Ui.Motion.Tint { time: 1 }, Ui.Motion.Deep {}]
    Ui.Motion.Tint { id: b; time: Ui.Motion.Fast }
    function take(t: Ui.Motion.Tint): int { return t ? t.time : -1 }
    Component.onCompleted: {
        console.log(a.ink, a.time, kept.time, all.length, all[0].time, all[1].time, b.time)
        console.log(take(a), take(kept), take(root))
        Qt.quit()
    }
}
