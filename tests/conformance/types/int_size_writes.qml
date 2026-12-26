import QtQuick
Item { id: r; width: 100; height: 100
 ShaderEffectSource { id: s; Component.onCompleted: console.log(textureSize) }
 ShaderEffect { id: e; mesh: GridMesh { id: g; Component.onCompleted: console.log(resolution) } }
 Canvas { id: c; Component.onCompleted: console.log(canvasSize, tileSize, canvasWindow) }
 Item { id: l; Drag.imageSourceSize: Qt.size(2.5, 3); Component.onCompleted: console.log(layer.textureSize, Drag.imageSourceSize) }
 property size zz; property var u
 function t(s, f) { try { console.log(s, f()) } catch (e) { console.log(s, e.message) } }
 Component.onCompleted: {
  t("eq", () => s.textureSize == l.layer.textureSize); t("eq2", () => { s.textureSize = Qt.size(3, 4); return [s.textureSize == Qt.size(3, 4), Qt.size(3, 4) == s.textureSize, s.textureSize === Qt.size(3,4)] });
  t("json", () => JSON.stringify(s.textureSize)); t("half", () => { const o = []; for (const n of [0.5, 1.5, 2.5, -0.5, -1.5, -2.5, 2.49]) { s.textureSize = Qt.size(n, n); o.push(String(s.textureSize)) } return o.join(" ") });
  t("obj", () => { s.textureSize = { width: 5.5, height: 6 }; return s.textureSize }); t("obj1", () => { s.textureSize = { width: 5 }; return s.textureSize });
  t("point", () => { s.textureSize = Qt.point(5, 6); return s.textureSize }); t("null", () => { s.textureSize = null; return s.textureSize });
  t("z", () => { r.zz = s.textureSize; return r.zz }); t("u", () => { r.u = s.textureSize; return typeof r.u + r.u }); t("str", () => { s.textureSize = "7.5x8"; return s.textureSize });
  t("str bad", () => { s.textureSize = "7"; return s.textureSize }); t("res", () => { g.resolution = Qt.size(3.7, 2); return g.resolution });
  t("m bool", () => { s.textureSize.width = true; return s.textureSize }); t("m null", () => { s.textureSize.width = null; return s.textureSize });
  t("m str", () => { s.textureSize.width = "abc"; return s.textureSize }); t("m undef", () => { s.textureSize.width = undefined; return s.textureSize });
  t("m big", () => { s.textureSize.width = 1e12; return s.textureSize }); t("instance", () => s.textureSize.toString()); t("in", () => "width" in s.textureSize); Qt.quit() } }
