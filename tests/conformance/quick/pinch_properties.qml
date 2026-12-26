import QtQuick
Item {
 PinchHandler { id: p; onMinimumScaleChanged: console.log("ms"); onScaleChanged: d => console.log("sc", d); onRotationChanged: d => console.log("rc", d); onTranslationChanged: d => console.log("tc", d)
  onUpdated: console.log("up") }
 Rectangle { id: r; width: 10; height: 10; PinchHandler { id: q } }
 Component.onCompleted: {
  console.log(p.minimumScale, p.maximumScale, p.minimumRotation, p.maximumRotation, p.scale, p.rotation, p.translation, p.activeScale, p.activeRotation, p.activeTranslation, p.persistentTranslation, p.acceptedButtons, p.minimumPointCount, p.maximumPointCount, p.target === this, p.grabPermissions)
  for (const a of [p.xAxis, p.yAxis, p.scaleAxis, p.rotationAxis]) console.log(a.minimum, a.maximum, a.enabled, a.activeValue)
  p.minimumScale = 0.5; console.log(p.scaleAxis.minimum); p.scaleAxis.maximum = 3; console.log(p.maximumScale); p.rotationAxis.minimum = -9; console.log(p.minimumRotation); p.maximumRotation = 9; console.log(p.rotationAxis.maximum)
  p.persistentScale = 5; console.log(p.persistentScale, p.scale, p.activeScale); p.persistentRotation = 20; console.log(p.persistentRotation, p.rotation); p.persistentTranslation = Qt.point(3, 4); console.log(p.persistentTranslation, p.translation)
  q.persistentScale = 2; q.persistentRotation = 5; q.persistentTranslation = Qt.point(3, 4); console.log(r.scale, r.rotation, r.x)
    Qt.quit() } }
