import QtQuick

Item {
    signal eventRaised(int x, string s)
    onEventRaised: function(x, s) { console.log(x, s) }

    Component.onCompleted: {
        try { eventRaised(5) } catch (e) { console.log(String(e)) }
        eventRaised(5, "a", 9)
        Qt.quit()
    }
}
