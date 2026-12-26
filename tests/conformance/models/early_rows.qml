import QtQuick

// Rows that a script appends before the model is complete.
Item {
    property int filled: {
        plain.append({});
        plain.append({});
        roled.append({ "a": 1 });
        return plain.count;
    }

    ListModel { id: plain }
    ListModel { id: roled }

    Component.onCompleted: {
        console.log(filled, plain.count, roled.count);
        Qt.quit();
    }
}
