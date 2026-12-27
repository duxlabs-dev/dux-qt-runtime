import QtQuick
import QtCore

// What the system answers isn't recorded, nor asked.
Item {
    id: root
    property bool done: false

    BluetoothPermission {
        id: bluetooth
        onStatusChanged: console.log("status")
        onCommunicationModesChanged: console.log("modes", communicationModes)
    }
    CalendarPermission { id: calendar; onAccessModeChanged: console.log("calendar", accessMode) }
    ContactsPermission { id: contacts; onAccessModeChanged: console.log("contacts", accessMode) }
    CameraPermission { id: camera }
    MicrophonePermission { id: microphone }

    Component.onCompleted: {
        for (const o of [bluetooth, calendar, contacts, camera, microphone])
            console.log(typeof o.status, typeof o.request, o.accessMode, o.communicationModes);
        console.log(BluetoothPermission.Access, BluetoothPermission.Advertise, BluetoothPermission.Default);
        console.log(CalendarPermission.ReadOnly, CalendarPermission.ReadWrite, CalendarPermission.WriteOnly);
        console.log(ContactsPermission.ReadOnly, ContactsPermission.ReadWrite, ContactsPermission.WriteOnly);
        console.log(LocationPermission.Approximate, LocationPermission.Precise, LocationPermission.WhenInUse,
            LocationPermission.Always, LocationPermission.Precise === LocationPermission.Accuracy.Precise);
        console.log(CameraPermission.Granted, Qt.Undetermined, Qt.Granted, Qt.Denied);
        bluetooth.communicationModes = BluetoothPermission.Access;
        bluetooth.communicationModes = BluetoothPermission.Access;
        bluetooth.communicationModes = BluetoothPermission.Access | BluetoothPermission.Advertise;
        calendar.accessMode = CalendarPermission.WriteOnly;
        contacts.accessMode = ContactsPermission.ReadWrite;
        try {
            camera.status = Qt.Granted;
        } catch (e) {
            console.log(e);
        }
        done = true;
    }
}
