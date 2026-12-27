import QtQuick
import QtQuick.Shapes

// In a window a shape has a size as soon as it enters, before its lines have their places.
Window { visible: true; width: 300; height: 200
 Shape { id: s0; property var log: []; onImplicitWidthChanged: log.push("w" + implicitWidth.toFixed(2)); onBoundingRectChanged: log.push("b" + boundingRect.width.toFixed(2)); ShapePath { id: p0; onShapePathChanged: s0.log.push("spc");  onChanged: s0.log.push("ch"); PathLine { x: { s0.log.push("line " + s0.width.toFixed(2)); return 20 } y: 10 } } }
 Shape { id: s1; property var log: []; onImplicitWidthChanged: log.push("w" + implicitWidth.toFixed(2)); onBoundingRectChanged: log.push("b" + boundingRect.width.toFixed(2)); ShapePath { id: p1; strokeWidth: 8; onShapePathChanged: s1.log.push("spc");  onChanged: s1.log.push("ch"); PathLine { x: { s1.log.push("line " + s1.width.toFixed(2)); return 20 } y: 10 } } }
 Shape { id: s2; property var log: []; onImplicitWidthChanged: log.push("w" + implicitWidth.toFixed(2)); onBoundingRectChanged: log.push("b" + boundingRect.width.toFixed(2)); ShapePath { id: p2; strokeWidth: 8; capStyle: ShapePath.RoundCap; onShapePathChanged: s2.log.push("spc");  onChanged: s2.log.push("ch"); PathLine { x: { s2.log.push("line " + s2.width.toFixed(2)); return 20 } y: 10 } } }
 Shape { id: s3; property var log: []; onImplicitWidthChanged: log.push("w" + implicitWidth.toFixed(2)); onBoundingRectChanged: log.push("b" + boundingRect.width.toFixed(2)); ShapePath { id: p3; capStyle: ShapePath.RoundCap; onShapePathChanged: s3.log.push("spc");  onChanged: s3.log.push("ch"); PathLine { x: { s3.log.push("line " + s3.width.toFixed(2)); return 20 } y: 10 } } }
 Shape { id: s4; property var log: []; onImplicitWidthChanged: log.push("w" + implicitWidth.toFixed(2)); onBoundingRectChanged: log.push("b" + boundingRect.width.toFixed(2)); ShapePath { id: p4; strokeWidth: 8; capStyle: ShapePath.FlatCap; onShapePathChanged: s4.log.push("spc");  onChanged: s4.log.push("ch"); PathLine { x: { s4.log.push("line " + s4.width.toFixed(2)); return 20 } y: 10 } } }
 Shape { id: s5; property var log: []; onImplicitWidthChanged: log.push("w" + implicitWidth.toFixed(2)); onBoundingRectChanged: log.push("b" + boundingRect.width.toFixed(2)); ShapePath { id: p5; strokeWidth: 8; capStyle: ShapePath.SquareCap; onShapePathChanged: s5.log.push("spc");  onChanged: s5.log.push("ch"); PathLine { x: { s5.log.push("line " + s5.width.toFixed(2)); return 20 } y: 10 } } }
 Shape { id: s6; property var log: []; onImplicitWidthChanged: log.push("w" + implicitWidth.toFixed(2)); onBoundingRectChanged: log.push("b" + boundingRect.width.toFixed(2)); ShapePath { id: p6; strokeWidth: -1; onShapePathChanged: s6.log.push("spc");  onChanged: s6.log.push("ch"); PathLine { x: { s6.log.push("line " + s6.width.toFixed(2)); return 20 } y: 10 } } }
 Shape { id: s7; property var log: []; onImplicitWidthChanged: log.push("w" + implicitWidth.toFixed(2)); onBoundingRectChanged: log.push("b" + boundingRect.width.toFixed(2)); ShapePath { id: p7; strokeWidth: -1; capStyle: ShapePath.RoundCap; onShapePathChanged: s7.log.push("spc");  onChanged: s7.log.push("ch"); PathLine { x: { s7.log.push("line " + s7.width.toFixed(2)); return 20 } y: 10 } } }
 Shape { id: s8; property var log: []; onImplicitWidthChanged: log.push("w" + implicitWidth.toFixed(2)); onBoundingRectChanged: log.push("b" + boundingRect.width.toFixed(2)); ShapePath { id: p8; strokeColor: "transparent"; onShapePathChanged: s8.log.push("spc");  onChanged: s8.log.push("ch"); PathLine { x: { s8.log.push("line " + s8.width.toFixed(2)); return 20 } y: 10 } } }
 Shape { id: s9; property var log: []; onImplicitWidthChanged: log.push("w" + implicitWidth.toFixed(2)); onBoundingRectChanged: log.push("b" + boundingRect.width.toFixed(2)); ShapePath { id: p9; strokeWidth: 8; strokeColor: "red"; onShapePathChanged: s9.log.push("spc");  onChanged: s9.log.push("ch"); PathLine { x: { s9.log.push("line " + s9.width.toFixed(2)); return 20 } y: 10 } } }
 Shape { id: s10; property var log: []; onImplicitWidthChanged: log.push("w" + implicitWidth.toFixed(2)); onBoundingRectChanged: log.push("b" + boundingRect.width.toFixed(2)); ShapePath { id: p10; fillColor: "red"; onShapePathChanged: s10.log.push("spc");  onChanged: s10.log.push("ch"); PathLine { x: { s10.log.push("line " + s10.width.toFixed(2)); return 20 } y: 10 } } }
 Shape { id: s11; property var log: []; onImplicitWidthChanged: log.push("w" + implicitWidth.toFixed(2)); onBoundingRectChanged: log.push("b" + boundingRect.width.toFixed(2)); ShapePath { id: p11; startX: 5; onShapePathChanged: s11.log.push("spc");  onChanged: s11.log.push("ch"); PathLine { x: { s11.log.push("line " + s11.width.toFixed(2)); return 20 } y: 10 } } }
 Shape { id: s12; property var log: []; onImplicitWidthChanged: log.push("w" + implicitWidth.toFixed(2)); onBoundingRectChanged: log.push("b" + boundingRect.width.toFixed(2)); ShapePath { id: p12; strokeWidth: 8; joinStyle: ShapePath.RoundJoin; onShapePathChanged: s12.log.push("spc");  onChanged: s12.log.push("ch"); PathLine { x: { s12.log.push("line " + s12.width.toFixed(2)); return 20 } y: 10 } } }
 Shape { id: s13; property var log: []; onImplicitWidthChanged: log.push("w" + implicitWidth.toFixed(2)); onBoundingRectChanged: log.push("b" + boundingRect.width.toFixed(2)); ShapePath { id: p13; strokeWidth: 8; capStyle: ShapePath.RoundCap; startX: 5; onShapePathChanged: s13.log.push("spc");  onChanged: s13.log.push("ch"); PathLine { x: { s13.log.push("line " + s13.width.toFixed(2)); return 20 } y: 10 } } }
 Shape { id: s14; property var log: []; onImplicitWidthChanged: log.push("w" + implicitWidth.toFixed(2)); onBoundingRectChanged: log.push("b" + boundingRect.width.toFixed(2)); ShapePath { id: p14; strokeWidth: 8+0*parseInt("1"); onShapePathChanged: s14.log.push("spc");  onChanged: s14.log.push("ch"); PathLine { x: { s14.log.push("line " + s14.width.toFixed(2)); return 20 } y: 10 } } }
 Shape { id: s15; property var log: []; onImplicitWidthChanged: log.push("w" + implicitWidth.toFixed(2)); onBoundingRectChanged: log.push("b" + boundingRect.width.toFixed(2)); ShapePath { id: p15; startX: 5; capStyle: ShapePath.RoundCap; strokeWidth: 8; strokeColor: "red"; onShapePathChanged: s15.log.push("spc");  onChanged: s15.log.push("ch"); PathLine { x: { s15.log.push("line " + s15.width.toFixed(2)); return 20 } y: 10 } } }
 Component.onCompleted: {
  console.log('', s0.log.join(" "), s0.width.toFixed(2));
  console.log('strokeWidth: 8', s1.log.join(" "), s1.width.toFixed(2));
  console.log('strokeWidth: 8; capStyle: ShapePath.RoundCap', s2.log.join(" "), s2.width.toFixed(2));
  console.log('capStyle: ShapePath.RoundCap', s3.log.join(" "), s3.width.toFixed(2));
  console.log('strokeWidth: 8; capStyle: ShapePath.FlatCap', s4.log.join(" "), s4.width.toFixed(2));
  console.log('strokeWidth: 8; capStyle: ShapePath.SquareCap', s5.log.join(" "), s5.width.toFixed(2));
  console.log('strokeWidth: -1', s6.log.join(" "), s6.width.toFixed(2));
  console.log('strokeWidth: -1; capStyle: ShapePath.RoundCap', s7.log.join(" "), s7.width.toFixed(2));
  console.log('strokeColor: "transparent"', s8.log.join(" "), s8.width.toFixed(2));
  console.log('strokeWidth: 8; strokeColor: "red"', s9.log.join(" "), s9.width.toFixed(2));
  console.log('fillColor: "red"', s10.log.join(" "), s10.width.toFixed(2));
  console.log('startX: 5', s11.log.join(" "), s11.width.toFixed(2));
  console.log('strokeWidth: 8; joinStyle: ShapePath.RoundJoin', s12.log.join(" "), s12.width.toFixed(2));
  console.log('strokeWidth: 8; capStyle: ShapePath.RoundCap; startX: 5', s13.log.join(" "), s13.width.toFixed(2));
  console.log('strokeWidth: 8+0*parseInt("1")', s14.log.join(" "), s14.width.toFixed(2));
  console.log('startX: 5; capStyle: ShapePath.RoundCap; strokeWidth: 8; strokeColor: "red"', s15.log.join(" "), s15.width.toFixed(2));
 Qt.quit() }
}
