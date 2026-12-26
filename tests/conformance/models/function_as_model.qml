import QtQuick
import QtQml.Models
Item {
    id: root
    property var list: [1, 2]
    ListView { id: v; model: list; width: 10; height: 100; delegate: Item { width: 5; height: 5 } }
    Repeater { id: r; model: list; Item {} }
    PathView { id: p; model: list; delegate: Item {} }
    Instantiator { id: i; model: list; delegate: QtObject {} }
    DelegateModel { id: d; model: list; delegate: Item {} }
    function t(n, f) { try { f() } catch (e) { console.log(n, e.message) } console.log(n, typeof v.model, v.count, typeof r.model, r.count, typeof p.model, p.count, typeof i.model, i.count, typeof d.model, d.count) }
    Component.onCompleted: {
        t("start", () => 1);
        t("bound", () => { root.list = () => 5 });
        Qt.callLater(later);
    }
    function later() {
        t("refused", () => { root.list = () => 5 });
        list = [1];
        t("again", () => 1);
        t("list", () => { v.model = () => 1 });
        t("repeater", () => { r.model = () => 1 });
        t("path", () => { p.model = () => 1 });
        t("inst", () => { i.model = () => 1 });
        t("delegates", () => { d.model = () => 1 });
        Qt.quit()
    }
}
