// Written by make_stubs.py.
import QtQuick
import "../../"

QtObject {
    id: root
    property int id
    property bool tracked
    property bool lastGeneration
    property real expireTimeout
    property string appName
    property string appIcon
    property string summary
    property string body
    property int urgency
    property var actions: []
    property bool hasActionIcons
    property bool resident
    property bool transient
    property string desktopEntry
    property string image
    property bool hasInlineReply
    property string inlineReplyPlaceholder
    property var hints
    signal closed(var reason)
    function expire() {}
    function dismiss() {}
    function sendInlineReply(replyText) {}
}
