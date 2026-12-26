import QtQuick
Window { visible: true; width: 300; height: 200
 property var input: ["click 10 10", "click 10 10", "click 10 10", "after 600", "click 10 10", "wait 600", "click 60 10", "wait 600", "click 60 10", "click 60 10", "wait 600"]

 Item { width: 50; height: 50; TapHandler { onTapped: console.log("tap", tapCount); onSingleTapped: console.log("s"); onDoubleTapped: console.log("d"); onTapCountChanged: console.log("count", tapCount) } }
 Item { x: 50; width: 50; height: 50; TapHandler { exclusiveSignals: TapHandler.SingleTap | TapHandler.DoubleTap; onTapped: console.log("xtap", tapCount); onSingleTapped: console.log("xs"); onDoubleTapped: console.log("xd"); onTapCountChanged: console.log("xcount", tapCount) } } }
