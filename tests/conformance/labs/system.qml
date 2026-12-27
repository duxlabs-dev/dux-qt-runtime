import QtQml
import QtCore
QtObject {
    Component.onCompleted: {
        let s = SystemInformation
        console.log(s.wordSize > 0, s.byteOrder === s.Little || s.byteOrder === s.Big, s.Big, s.Little)
        console.log(s.buildCpuArchitecture.length > 0, s.currentCpuArchitecture.length > 0, s.buildAbi.length > 0)
        console.log(s.kernelType.length > 0, s.kernelVersion.length > 0, s.productType.length > 0)
        Qt.quit()
    }
}
