import QtQuick
import "alias_list_levels"

// Each type of the chain adds its objects to a list, also through aliases.
Item {
    Base { id: base }
    Derived { id: derived }
    Derived {
        id: more
        actions: [Item { objectName: "one" }, Item { objectName: "two" }]
        direct: Item { objectName: "here" }
        plain: Item { objectName: "here" }
    }
    function names(list) { return Array.from(list, o => o.objectName).join(" ") }
    Component.onCompleted: {
        for (const o of [base, derived, more])
            console.log(names(o.actions), "|", names(o.direct), "|", names(o.plain))
        Qt.quit()
    }
}
