import QtQuick
import "Counter.js" as Counter
Item { function next() { return Counter.increment() } }
