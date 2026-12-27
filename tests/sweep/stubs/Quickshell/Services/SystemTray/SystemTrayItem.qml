// Written by make_stubs.py.
import QtQuick
import "../../"

QtObject {
    id: root
    property string id
    property string title
    property int status
    property int category
    property string icon
    property string tooltipTitle
    property string tooltipDescription
    property bool hasMenu
    property var menu: null
    property bool onlyMenu
    signal ready()
    function activate() {}
    function secondaryActivate() {}
    function scroll(delta, horizontal) {}
    function display(parentWindow, relativeX, relativeY) {}
}
