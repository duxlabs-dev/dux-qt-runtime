import QtQml
import QtQml.Models
ListModel {
    Component.onCompleted: {
        let calls = 0
        append({get quantity() { return ++calls }, label: "apple"})
        console.log(calls, get(0).quantity, get(0).label)
        set(0, {get quantity() { return ++calls }})
        console.log(calls, get(0).quantity, get(0).label)
        set(count, {get quantity() { return ++calls }})
        console.log(calls, get(1).quantity)
        Qt.quit()
    }
}
