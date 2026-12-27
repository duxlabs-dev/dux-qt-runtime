import QtQuick
Window { visible: true; width: 100; height: 100
  Loader { id: l; sourceComponent: Item { focus: true } }
  Item { id: other; focus: true }
  function p() { console.log(l.item.focus, l.item.activeFocus, l.focus, l.activeFocus, other.focus, other.activeFocus) }
  Timer { interval: 60; running: true; onTriggered: { p(); l.focus = true; p(); other.focus = true; p(); l.item.forceActiveFocus(); p(); Qt.quit() } }
}
