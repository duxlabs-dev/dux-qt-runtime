import QtQuick
Item {
    component Badge: Item {
        enum Status { Off = 2, On = 4 }
        property int code: Holder.Badge.On
    }
}
