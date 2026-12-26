pragma Singleton
import QtQuick
QtObject { property int n: 5; Component.onCompleted: console.log("single made") }
