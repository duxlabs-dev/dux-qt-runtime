// Written by make_stubs.py.
pragma Singleton
import QtQuick
import "../../"

QtObject {
    id: root
    enum Enum { Unknown, Charging, Discharging, Empty, FullyCharged, PendingCharge, PendingDischarge }
    function toString(status) { return "" }
}
