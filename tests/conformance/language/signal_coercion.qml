import QtQuick

Item {
    signal changed(int number, bool yes, string label)
    onChanged: function(a,b,c) { console.log(a, b, c, typeof a, typeof b, typeof c) }

    Component.onCompleted: {
        changed(3.8, 1, 12)
        changed("9", false, "x")
        Qt.quit()
    }
}
