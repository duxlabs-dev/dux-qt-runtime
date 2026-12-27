import QtQuick

/// Does `act` once a turn, `steps` times, and says where the view ended. run.py also runs it with no steps, to leave
/// out what the start costs.
Item {
    id: root
    property int steps
    property var act
    property var view: children[0]
    property int step: 0
    /// While what the last step asked for isn't there yet. Asking for it again and again would count as well.
    property bool waits: false
    /// Between two steps, in milliseconds: room for the rows out of sight, which are made 16 ms later and need more under
    /// valgrind. Otherwise two builds make them at different steps, and that is what would count.
    property int rest: 40
    readonly property int seconds: 120
    width: 400
    height: 800
    Timer {
        interval: root.rest
        repeat: true
        running: !root.waits
        onTriggered: {
            if (root.step >= root.steps) {
                console.log(root.view.count, root.view.currentIndex, Math.round(root.view.contentY));
                return Qt.quit();
            }
            root.step++;
            root.act(root.step);
        }
    }
}
