import QtQuick

Item {
    component Flag: Item { enum Mode { Idle, Active = 7, Paused } }

    Component.onCompleted: {
        console.log(Flag.Idle, Flag.Active, Flag.Paused, typeof Flag.Mode)
        Qt.quit()
    }
}
