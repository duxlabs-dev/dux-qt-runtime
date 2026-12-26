import QtQuick

Item {
    ListModel { id: trackers }
    property int setup: {
        trackers.append({})
        return 1
    }
    Component.onCompleted: {
        console.log(setup, trackers.count)
        trackers.append({ label: "second" })
        console.log(trackers.count, trackers.get(1).label)
        Qt.quit()
    }
}
