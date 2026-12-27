import QtQuick

QtObject {
    property LoggingCategory cat: LoggingCategory { name: "test.cat"; defaultLogLevel: LoggingCategory.Warning }
    Component.onCompleted: {
        console.log(cat,"quiet")
        console.warn(cat,"loud")
        console.error(cat,"error")
        console.log(cat.name,cat.defaultLogLevel,LoggingCategory.Debug,LoggingCategory.Info,LoggingCategory.Warning,LoggingCategory.Critical)
        Qt.quit()
    }
}
