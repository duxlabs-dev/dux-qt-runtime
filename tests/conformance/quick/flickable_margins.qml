import QtQuick
Window { visible: true; width: 200; height: 200
  Flickable { id: f; width: 90; height: 60; leftMargin: 5; topMargin: 3 }
  ListView { id: v; width: 90; height: 60; model: 2; delegate: Item { height: 20 } }
  ListView { id: h; width: 90; height: 60; model: 2; orientation: ListView.Horizontal; delegate: Item { width: 20 } }
  GridView { id: g; width: 90; height: 60; model: 2; flow: GridView.FlowTopToBottom }
  Component.onCompleted: { console.log(f.contentItem.width, f.contentItem.height, f.contentX, f.contentY, f.originX); for (let k of [f, v, h, g]) console.log(k.flickableDirection, k.boundsBehavior, k.maximumFlickVelocity, k.flickDeceleration, k.pressDelay, k.interactive, k.contentX, k.contentWidth, k.contentHeight); h.orientation = ListView.Vertical; console.log(h.flickableDirection); h.flickableDirection = Flickable.HorizontalFlick; h.orientation = ListView.Horizontal; h.orientation = ListView.Vertical; console.log(h.flickableDirection); Qt.quit() }
}
