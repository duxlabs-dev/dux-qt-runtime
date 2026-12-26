import QtQuick
Item {
    id: root
    property var arr: [{n: 1}, {n: 2}]
    property var nums: [5, 6]
    component D: Item { required property int n; function t(){ n = 7 } }
    component M: Item { required property int modelData; function t(){ modelData = 7 } }
    component V: Item { required property var modelData; function t(){ modelData.n = 8 } }
    Repeater { id: a0; model: arr; D {} }
    Repeater { id: a1; model: arr; delegateModelAccess: DelegateModel.ReadOnly; D {} }
    Repeater { id: a2; model: arr; delegateModelAccess: DelegateModel.ReadWrite; D {} }
    Repeater { id: b0; model: nums; M {} }
    Repeater { id: b1; model: nums; delegateModelAccess: DelegateModel.ReadOnly; M {} }
    Repeater { id: b2; model: nums; delegateModelAccess: DelegateModel.ReadWrite; M {} }
    Repeater { id: c0; model: arr; V {} }
    Repeater { id: c1; model: arr; delegateModelAccess: DelegateModel.ReadOnly; V {} }
    Repeater { id: c2; model: arr; delegateModelAccess: DelegateModel.ReadWrite; V {} }
    ListView { id: lv; width: 100; height: 100; model: 2; delegateModelAccess: DelegateModel.ReadOnly; delegate: Item { height: 10 } }
    DelegateModel { id: dm; delegateModelAccess: DelegateModel.ReadWrite; onDelegateModelAccessChanged: console.log("dm", delegateModelAccess) }
    Component.onCompleted: {
        for (let r of [a0, a1, a2, b0, b1, b2, c0, c1, c2]) {
            let i = r.itemAt(0)
            try { i.t() } catch (e) { console.log("t", e) }
            console.log(JSON.stringify(arr), JSON.stringify(nums), i.n, JSON.stringify(i.modelData))
        }
        console.log(lv.delegateModelAccess, dm.delegateModelAccess)
        dm.delegateModelAccess = DelegateModel.Qt5ReadWrite
    }
 Timer { interval: 50; running: true; onTriggered: Qt.quit() }
}
