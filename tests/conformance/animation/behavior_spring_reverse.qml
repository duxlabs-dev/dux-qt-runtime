import QtQuick

Item {
    id: root
    // A frame that comes late takes several steps at once: then another box starts from the beginning.
    Component {
        id: component
        Item {
            id: box
            property int samples: 0
            property var said: []
            property double last: Date.now()
            property bool late: false
            Behavior on x {
                SpringAnimation {
                    spring: 3; damping: 0.6
                    onRunningChanged: box.said.push("running " + running)
                }
            }
            onXChanged: {
                if (late) return
                late = Date.now() - last > 28
                last = Date.now()
                if (late) return Qt.callLater(root.start)
                samples++
                if (samples <= 3) said.push(samples + " " + Math.round(x * 10000))
                if (samples === 1) x = -16
                if (samples === 3) {
                    said.forEach(line => console.log(line))
                    late = true
                    Qt.quit()
                }
            }
            Component.onCompleted: x = 16
        }
    }
    property Item box
    function start() {
        box?.destroy()
        box = component.createObject(root)
    }
    Component.onCompleted: start()
}
