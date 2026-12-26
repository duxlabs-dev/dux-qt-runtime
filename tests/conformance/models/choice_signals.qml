import QtQuick
import QtQml.Models

Item {
    property bool done: false

    DelegateChoice {
        id: choice
        onChanged: console.log("changed")
        onRoleValueChanged: console.log("role value")
        onRowChanged: console.log("row", row, index)
        onColumnChanged: console.log("column")
        onDelegateChanged: console.log("delegate")
    }
    Component { id: thing; Item {} }
    DelegateModel {
        id: model
        model: 2
        delegate: Item {}
        onFilterGroupChanged: console.log("filter", filterOnGroup)
        groups: DelegateModelGroup {
            id: group
            name: "mine"
            onDefaultIncludeChanged: console.log("include", includeByDefault)
        }
    }

    Component.onCompleted: {
        choice.roleValue = "a";
        choice.roleValue = "a";
        choice.row = 2;
        choice.index = 1;
        choice.column = 3;
        choice.delegate = thing;
        model.filterOnGroup = "mine";
        group.includeByDefault = true;
        done = true;
    }
}
