import QtQuick
Item { width: 400; height: 400
 Row { id: r; Rectangle { id: ra; width: 5; height: 5 } Rectangle { width: 5; height: 5 } }
 Column { id: c; Rectangle { width: 5; height: 5 } Rectangle { width: 5; height: 5 } }
 Flow { id: f; Rectangle { width: 5; height: 5 } Rectangle { width: 5; height: 5 } }
 Grid { id: g; Rectangle { width: 5; height: 5 } Rectangle { width: 5; height: 5 } Rectangle { width: 5; height: 9 }}
 Timer { interval: 100; running: true; onTriggered: { let l = (w) => console.log(w, r.width, c.height, f.width, f.height, g.width, g.height, g.children[1].x, g.children[1].y,g.children[2].y);
   l(0); r.spacing = 3; c.spacing = 3; f.spacing = 3; g.spacing = 3; l(1);
   r.padding = 1; r.leftPadding = 4; c.padding = 1; f.padding = 1; g.padding = 1; l(2);
   f.width = 6; l(3); f.flow = Flow.TopToBottom; l(4); f.width = undefined; l(5);
   g.columns = 2; l(6); g.rows = 1; l(7); g.rows = 3; l(7.5); g.flow = Grid.TopToBottom; l(8); g.rowSpacing = 9; l(9); g.columnSpacing = 1; l(10); g.rowSpacing = undefined; l(11);
   g.verticalItemAlignment = Grid.AlignBottom; l(12); g.horizontalItemAlignment = Grid.AlignRight; l(13); g.layoutDirection = Qt.RightToLeft; l(14); r.layoutDirection = Qt.RightToLeft; console.log(r.children[0].x); 
   ra.width = 50; l(15); ra.visible = false; l(16); r.forceLayout(); l(17); Qt.quit()} }
}
