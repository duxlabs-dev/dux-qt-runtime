import QtQuick
import QtQuick.Layouts
Item {
    width: 200; height: 200
    ColumnLayout {
        id: column
        Rectangle { id: a; implicitWidth: 20; implicitHeight: 10 }
        Rectangle { id: b; implicitWidth: 40; implicitHeight: 10; Layout.fillWidth: true }
    }
    function show(t) { console.log(t, a.x, a.y, a.width, b.x, b.y, b.width) }
    property int step: 0
    Timer {
        interval: 60; running: true; repeat: true
        onTriggered: {
            show(step);
            if (step === 0) b.width = 30;
            // Neither moves anything in the layout.
            if (step === 1) a.z = 1;
            if (step === 2) column.z = 2;
            if (step === 3) a.implicitWidth = 25;
            if (step === 4) Qt.quit();
            step++;
        }
    }
}
