import QtQml
import QtCore
QtObject {
    Component.onCompleted: {
        let p = StandardPaths
        console.log(p.HomeLocation,p.TempLocation,p.GenericDataLocation,p.GenericStateLocation,p.ConfigLocation,p.GenericConfigLocation,p.LocateFile,p.LocateDirectory)
        console.log(p.standardLocations(p.HomeLocation).length,p.writableLocation(p.HomeLocation) === p.standardLocations(p.HomeLocation)[0])
        console.log(typeof p.writableLocation(p.TempLocation), String(p.writableLocation(p.TempLocation)).startsWith("file:///"))
        console.log(String(p.locate(p.HomeLocation,"missing-123451")),p.locateAll(p.HomeLocation,"missing-123451").length)
        for(let i=0;i<23;i++) console.log(i,p.displayName(i))
        Qt.quit()
    }
}
