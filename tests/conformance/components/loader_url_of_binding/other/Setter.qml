import QtQuick

QtObject {
    property Item target
    function show() { target.shown = true }
}
