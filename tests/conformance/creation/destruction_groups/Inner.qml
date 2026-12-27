import QtQuick
Item { id: base; default property alias data2: hold.data; Item { id: hold; Component.onDestruction: console.log("  hold") } Component.onDestruction: console.log("  base") }
