import QtQuick
Item { property var svc: null; property string name; onSvcChanged: console.log("svc", svc !== null, name); property bool has: svc !== null }
