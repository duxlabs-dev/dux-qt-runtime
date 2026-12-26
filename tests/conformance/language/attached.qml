import QtQuick

Item {
    Item {
        id: child
        Keys.enabled: false
        KeyNavigation.priority: KeyNavigation.BeforeItem
    }

    Component.onCompleted: {
        console.log(Keys.enabled, child.Keys.enabled, child.KeyNavigation.priority)
        Qt.quit()
    }
}
