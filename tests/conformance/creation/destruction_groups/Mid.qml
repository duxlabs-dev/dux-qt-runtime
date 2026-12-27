import QtQuick
Inner { id: mid; Item { Component.onDestruction: console.log("  mid child") } property QtObject q: QtObject { Component.onDestruction: console.log("  mid prop") } Component.onDestruction: console.log("  mid") }
