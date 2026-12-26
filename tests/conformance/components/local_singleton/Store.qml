pragma Singleton
import QtQuick
QtObject {
    property int count: 2
    function increment() { count++ }
}
