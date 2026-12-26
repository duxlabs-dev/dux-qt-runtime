import QtQuick
Item {
    ListModel { id: lm; ListElement { name: "a"; n: 1 } ListElement { name: "b"; n: 2 } }
    Repeater { id: r0; model: lm; delegate: Item { required property int n; required property string name; function t(){ n = 10; name = "z" } } }
    Repeater { id: r1; model: lm; delegateModelAccess: DelegateModel.ReadOnly; delegate: Item { required property int n; function t(){ n = 20 } } }
    Repeater { id: r2; model: lm; delegateModelAccess: DelegateModel.ReadWrite; delegate: Item { required property int n; function t(){ n = 30 } } }
    Repeater { id: r3; model: lm; delegate: Item { property int m: model.n; function t(){ model.n = 40 } function u(){ n = 41 } } }
    Repeater { id: r4; model: lm; delegateModelAccess: DelegateModel.ReadOnly; delegate: Item { property int m: model.n; function t(){ model.n = 50 } function u(){ n = 51 } } }
    Repeater { id: r5; model: lm; delegateModelAccess: DelegateModel.ReadWrite; delegate: Item { property int m: model.n; function t(){ model.n = 60 } function u(){ n = 61 } } }
    Component.onCompleted: {
        console.log(r0.delegateModelAccess, r1.delegateModelAccess, r2.delegateModelAccess)
        for (let r of [r0, r1, r2, r3, r4, r5]) {
            let i = r.itemAt(0)
            try { i.t() } catch (e) { console.log("t", e) }
            console.log(lm.get(0).n, lm.get(0).name, i.n, i.m)
            if (i.u) { try { i.u() } catch (e) { console.log("u", e) } console.log(lm.get(0).n, i.m) }
        }
        lm.setProperty(0, "n", 99)
        for (let r of [r0, r1, r2, r3, r4, r5]) console.log(r.itemAt(0).n, r.itemAt(0).m)
        r0.delegateModelAccess = DelegateModel.ReadWrite
        r0.itemAt(1).t(); console.log(lm.get(1).n)
    }
 Timer { interval: 50; running: true; onTriggered: Qt.quit() }
}
