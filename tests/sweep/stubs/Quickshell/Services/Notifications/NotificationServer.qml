// Written by make_stubs.py.
import QtQuick
import "../../"

QtObject {
    id: root
    property bool keepOnReload
    property bool persistenceSupported
    property bool bodySupported
    property bool bodyMarkupSupported
    property bool bodyHyperlinksSupported
    property bool bodyImagesSupported
    property bool actionsSupported
    property bool actionIconsSupported
    property bool imageSupported
    property bool inlineReplySupported
    property var trackedNotifications: ({ values: [] })
    property var extraHints: []
    signal notification(var notification)
    function postReload() {}
}
