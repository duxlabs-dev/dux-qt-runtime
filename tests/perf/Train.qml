import QtQuick
import Quickshell

// Keep the workload finite and independent of the frame rate.
ShellRoot {
    id: root
    property int step: 0
    readonly property int page: Math.floor(step / 8) % 4
    readonly property int offset: step % 8

    function options() {
        const labels = TrainTheme.labels
        const items = []
        for (let i = 0; i < 72; ++i) {
            items.push({group: i % labels.length, name: labels[(i + page) % labels.length] + " " + i,
                        enabled: i % 2 === 0, value: (i * 13 + step) % 100})
        }
        return JSON.parse(JSON.stringify(items))
    }

    // Place overlapping appointments in the first available column.
    function schedule(day) {
        const events = []
        for (let i = 0; i < 80; ++i) {
            const start = (i * 43 + day * 17) % 720
            events.push({ start, end: start + 15 + i % 4 * 10, title: "Meet " + i })
        }
        events.sort((a, b) => a.start - b.start)
        const ends = []
        for (const event of events) {
            let lane = 0
            while (lane < ends.length && ends[lane] > event.start)
                ++lane
            ends[lane] = event.end
            event.lane = lane
        }
        return events
    }

    FloatingWindow {
        id: window
        visible: true
        implicitWidth: 1050
        implicitHeight: 780
        color: "#17151c"

        Loader {
            anchors.fill: parent
            sourceComponent: [month, list, grid, agenda][root.page]
        }
        Component { id: month; Month {} }
        Component { id: list; List { still: true; contentY: root.offset * 380 } }
        Component {
            id: grid
            GridView {
                cellWidth: 150
                cellHeight: 96
                model: 600
                contentY: root.offset * 180
                delegate: Rectangle {
                    required property int index
                    width: 144
                    height: 90
                    radius: 8
                    color: index % 2 ? "#332f3b" : "#28252e"
                    Text { anchors.centerIn: parent; color: "white"; text: "Folder " + index }
                }
            }
        }
        Component {
            id: agenda
            Item {
                id: calendar
                function layoutMonth(first) {
                    const days = []
                    for (let i = 0; i < 42; ++i)
                        days.push(root.schedule(first + i))
                    return days
                }
                readonly property var days: layoutMonth(root.step)
                Repeater {
                    model: calendar.days[root.offset]
                    Rectangle {
                        required property var modelData
                        x: modelData.lane * 150
                        y: modelData.start
                        width: 148
                        height: modelData.end - modelData.start
                        color: "#443761"
                        Text { anchors.centerIn: parent; text: modelData.title; color: "white" }
                    }
                }
            }
        }

        PopupWindow {
            anchor.window: window
            anchor.rect.x: 300
            anchor.rect.y: 60
            implicitWidth: 440
            implicitHeight: 600
            visible: root.offset % 4 !== 0
            color: "#241e30"
            Loader {
                anchors.fill: parent
                active: root.offset % 4 !== 0
                sourceComponent: Flickable {
                    id: settings
                    property var options: root.options()
                    property int selection: root.step % options.length
                    readonly property string search: root.offset === 2 ? "ar" : ""
                    readonly property int rounding: root.offset + 4
                    clip: true
                    contentHeight: rows.height
                    contentY: root.offset * 54
                    Column {
                        id: rows
                        width: settings.width
                        Repeater {
                            model: settings.options.length
                            TrainSetting { page: settings }
                        }
                    }
                }
            }
        }
    }

    Timer {
        interval: 70
        running: true
        repeat: true
        onTriggered: {
            TrainTheme.step = ++root.step
            if (root.step === 96) {
                console.info("Training complete")
                Qt.quit()
            }
        }
    }
}
