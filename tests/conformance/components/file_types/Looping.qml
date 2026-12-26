import QtQuick
Item { property int a: b; property int b: 1; onAChanged: b = a + 1 }
