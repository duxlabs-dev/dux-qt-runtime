import QtQuick
import QtQuick.Controls.Basic
Item { id: r; width: 200; height: 200
 property list<Item> os: [Item { objectName: "inlist" }]
 property Item inprop: Item { objectName: "inprop" }
 Component { id: c; Item { objectName: "made"; property Item ch: Item { objectName: "madechild" } Item { objectName: "madeitem" } } }
 Item { objectName: "child"; id: named } Item { objectName: "anon" }
 Row { objectName: "row"; Repeater { objectName: "rep"; model: 2; Item { objectName: "del" + index; Item { objectName: "in del" } } } }
 Repeater { objectName: "rep2"; model: ListModel { ListElement { a: 1 } } delegate: Text { required property int a; objectName: "del2" } }
 Repeater { id: rn; model: 1; Item { objectName: "first"; visible: false } }
 ListView { id: lv; width: 100; height: 100; model: 3; delegate: Item { objectName: "lvdel"; height: 10 } }
 Loader { id: ld; sourceComponent: c } Loader { id: ld2; sourceComponent: Item { objectName: "inl" } }
 Flickable { id: fl; Item { objectName: "flitem" } }
 StackView { id: sv; initialItem: c }
 Timer { id: tm } QtObject { id: q } Instantiator { id: ins; model: 1; QtObject { objectName: "insobj" } }
 function t(n, o) { let x; try { x = "" + o.destroy() } catch (e) { x = "" + e } console.log(n, x) }
 Timer { interval: 50; running: true; onTriggered: {
  const m = c.createObject(r), i = c.incubateObject(r); i.forceCompletion()
  t("made", m); t("madech", m.ch); t("madeitem", m.children[0]); t("incubated", i.object); t("qml", Qt.createQmlObject("import QtQuick; Item {}", r)); t("parentless", c.createObject()); t("child", named); t("anon", r.children[1]); t("rep in", r.children[2].children[0].children[0]); t("rep", r.children[2].children[0]); t("rep2", r.children[3]); t("rn", rn.itemAt(0)); t("lv", lv.itemAtIndex(0)); t("lvc", lv.contentItem); t("ld", ld.item); t("ld2", ld2.item); t("fl", fl.contentItem.children[0]); t("flc", fl.contentItem); t("sv", sv.currentItem); t("tm", tm); t("q", q); t("ins", ins.objectAt(0)); t("inlist", os[0]); t("inprop", inprop); t("root", r); t("comp", c); t("model", r.children[4]?.model); t("res", r.resources[0]); t("anim", Qt.createQmlObject("import QtQuick; NumberAnimation {}", r)); t("twice", m); Qt.quit() } }
}
