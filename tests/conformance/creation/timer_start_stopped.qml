import QtQuick

// What a timer triggers as it starts waits for the next turn: not if it stops before, and once for two starts.
Item {
    id: root

    property var steps: [
        ["stopped at once", t => { t.start(); t.stop(); }],
        ["stopped and started", t => { t.start(); t.stop(); t.start(); }],
        ["started twice", t => { t.start(); t.start(); }],
        ["restarted", t => { t.restart(); t.restart(); }],
        ["restarted while it runs", t => t.restart(), true],
        ["another interval", t => t.interval = 20000, true],
        ["another interval twice", t => { t.interval = 30000; t.interval = 20000; }, true],
        ["the same interval", t => t.interval = 10000, true],
        ["repeats", t => t.repeat = true, true],
        ["started, another interval", t => { t.start(); t.interval = 20000; }],
        ["the flag taken away", t => { t.start(); t.triggeredOnStart = false; }],
        ["the flag late", t => { t.triggeredOnStart = false; t.start(); t.triggeredOnStart = true; }],
        ["the flag while it runs", t => { t.triggeredOnStart = false; t.triggeredOnStart = true; }, true],
        ["gone", t => { t.start(); t.destroy(); }],
        ["destroyed in a loader", () => { loader.active = true; loader.item.go = true; loader.active = false; }],
        ["destroyed in a repeater", () => {
            repeater.model = 1;
            root.kept = repeater.itemAt(0);
            root.kept.go = true;
            repeater.model = 0;
        }],
        ["stops itself", t => { t.triggered.connect(() => t.stop()); t.start(); }],
    ]
    property int step: 0
    property var made
    property var kept

    component Inner: Item {
        property bool go: false

        Timer {
            interval: 10000
            running: parent.go
            triggeredOnStart: true
            onTriggered: console.log("inner")
        }
        Component.onDestruction: console.log("inner gone")
    }
    Loader {
        id: loader

        active: false
        sourceComponent: Inner {}
    }
    Repeater {
        id: repeater

        model: 0
        delegate: Inner {}
    }

    Component {
        id: timer

        Timer {
            property bool quiet: false

            interval: 10000
            triggeredOnStart: true
            onTriggered: if (!quiet) console.log("triggered", running, interval)
        }
    }
    Timer {
        id: bound

        interval: 10000
        running: root.step === 1
        triggeredOnStart: true
        onTriggered: console.log("bound", root.step)
    }
    Timer {
        interval: 10000
        running: true
        triggeredOnStart: true
        onTriggered: console.log("from the start", running)
        Component.onCompleted: stop()
    }

    // Each step has a turn or two for itself.
    Timer {
        property bool second: false

        interval: 20
        running: true
        repeat: true
        onTriggered: {
            const [name, act, runs] = root.steps[root.step];
            if (!second) {
                root.made = timer.createObject(root, {running: !!runs, quiet: true});
            } else {
                console.log("--", name);
                root.made.quiet = false;
                act(root.made);
                if (++root.step === root.steps.length) {
                    running = false;
                    last.start();
                }
            }
            second = !second;
        }
    }
    Timer {
        id: last

        interval: 40
        onTriggered: Qt.quit()
    }
}
