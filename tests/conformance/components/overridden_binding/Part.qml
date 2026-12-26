import QtQuick
Item {
    property int n: 2
    property int value: { console.log("base binding"); return n * 2 }
}
