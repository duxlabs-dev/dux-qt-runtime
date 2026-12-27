import QtQuick
import QtQuick as Q

Item {
    id: root
    property bool active: Application.active
    property string shown: Application.displayName
    property int drag: Application.styleHints.startDragDistance
    onShownChanged: if (ready) console.log("shown", shown)
    property bool ready: false

    Connections {
        target: Application
        function onNameChanged() { console.log("name", Application.name) }
        function onVersionChanged() { console.log("version", Application.version) }
    }

    Component.onCompleted: {
        ready = true;
        console.log(typeof Application, active, drag, Application.state, Application.layoutDirection, Application.supportsMultipleWindows);
        console.log(Application.styleHints === Qt.styleHints, Application.styleHints === Qt.application.styleHints);
        console.log(Application.screens.length, Application.screens[0].name === Qt.application.screens[0].name);
        console.log(Application.font.family === Qt.application.font.family, Q.Application === Application);
        Application.name = "one";
        console.log(Qt.application.name, Qt.application.displayName);
        Qt.application.version = "2.1";
        Application.displayName = "Shown";
        Application.name = "two";
        console.log(Qt.application.name, Qt.application.displayName);
        Application.organization = "org";
        Application.domain = "example.org";
        console.log(Qt.application.organization, Qt.application.domain);
        for (const f of [() => Application.state = 4, () => Application.font = Qt.font({ family: "X" }), () => Application.active = true]) {
            try {
                f();
            } catch (e) {
                console.log(e);
            }
        }
        console.log(Application.nothing);
        const h = Application.styleHints;
        console.log(h.contextMenuTrigger, h.menuSelectionWraps, h.toolTipWakeUpDelayAsMSec, h.accessibility.contrastPreference, h.accessibility.motionPreference, h.tabFocusBehavior, h.wheelScrollLines);
        Qt.quit();
    }
}
