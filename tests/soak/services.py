#!/usr/bin/env python3
"""Desktop services made up for the soak, on the private buses soak.py starts. Never on the machine's own.

Obeys lines on stdin and answers each with `ok`, or `error` and what went wrong. The name of a part (`player`, `tray`,
`power`, `network`, `bluetooth`) with `stop` or `start` takes its bus names away and brings them back.
"""
import os
import sys
import time
import traceback

import dbus
import dbus.mainloop.glib
import dbus.service
from gi.repository import GLib

PROPERTIES = "org.freedesktop.DBus.Properties"
MANAGER = "org.freedesktop.DBus.ObjectManager"
dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)


def bus(kind):
    """A connection of its own, so that closing it is what a crash of the service looks like."""
    address = os.environ[f"DBUS_{kind}_BUS_ADDRESS"]
    assert "/soak" in address, "not a private bus"
    return dbus.bus.BusConnection(address)


class Thing(dbus.service.Object):
    """An object with properties: {interface: {name: value}}."""

    def __init__(self, connection, path, properties):
        super().__init__(connection, path)
        self.path, self.properties = path, properties

    @dbus.service.method(PROPERTIES, in_signature="ss", out_signature="v")
    def Get(self, interface, name):
        value = self.properties[interface][name]
        return value() if callable(value) else value

    @dbus.service.method(PROPERTIES, in_signature="s", out_signature="a{sv}")
    def GetAll(self, interface):
        return {k: v() if callable(v) else v for k, v in self.properties.get(interface, {}).items()}

    @dbus.service.method(PROPERTIES, in_signature="ssv")
    def Set(self, interface, name, value):
        self.change(interface, {name: value})

    @dbus.service.signal(PROPERTIES, signature="sa{sv}as")
    def PropertiesChanged(self, interface, changed, gone):
        pass

    def change(self, interface, values):
        self.properties[interface].update(values)
        self.PropertiesChanged(interface, values, [])


PLAYER = "org.mpris.MediaPlayer2.Player"


class Player(Thing):
    def __init__(self, connection):
        self.began, self.song = time.time(), 0
        super().__init__(connection, "/org/mpris/MediaPlayer2", {
            "org.mpris.MediaPlayer2": {
                "Identity": "Soak", "DesktopEntry": "soak", "CanQuit": False, "CanRaise": False, "HasTrackList": False,
                "SupportedUriSchemes": dbus.Array([], signature="s"),
                "SupportedMimeTypes": dbus.Array([], signature="s")},
            PLAYER: {
                "PlaybackStatus": "Playing", "LoopStatus": "None", "Rate": 1.0, "Shuffle": False, "Volume": 0.8,
                "Metadata": self.metadata(""), "MinimumRate": 1.0, "MaximumRate": 1.0,
                "Position": lambda: dbus.Int64(int((time.time() - self.began) * 1e6)),
                **dict.fromkeys(["CanGoNext", "CanGoPrevious", "CanPlay", "CanPause", "CanSeek", "CanControl"], True)}})

    def metadata(self, art):
        data = {"mpris:trackid": dbus.ObjectPath(f"/song/{self.song}"), "mpris:length": dbus.Int64(240_000_000),
                "xesam:title": f"Song {self.song}", "xesam:album": f"Album {self.song // 10}",
                "xesam:artist": dbus.Array([f"Band {self.song % 7}"], signature="s")}
        return dbus.Dictionary(data | ({"mpris:artUrl": art} if art else {}), signature="sv")

    def next(self, art):
        self.song += 1
        self.began = time.time()
        self.change(PLAYER, {"Metadata": self.metadata(art), "PlaybackStatus": "Playing"})
        self.Seeked(0)

    @dbus.service.method(PLAYER)
    def PlayPause(self):
        playing = self.properties[PLAYER]["PlaybackStatus"] == "Playing"
        self.change(PLAYER, {"PlaybackStatus": "Paused" if playing else "Playing"})

    @dbus.service.signal(PLAYER, signature="x")
    def Seeked(self, position):
        pass


ITEM = "org.kde.StatusNotifierItem"
MENU = "com.canonical.dbusmenu"


class Menu(Thing):
    def __init__(self, connection):
        super().__init__(connection, "/Menu", {MENU: {"Version": dbus.UInt32(3), "Status": "normal",
                                                      "TextDirection": "ltr",
                                                      "IconThemePath": dbus.Array([], signature="s")}})

    @dbus.service.method(MENU, in_signature="iias", out_signature="u(ia{sv}av)")
    def GetLayout(self, parent, depth, names):
        rows = [dbus.Struct((dbus.Int32(i), dbus.Dictionary({"label": f"Row {i}"}, signature="sv"),
                             dbus.Array([], signature="v")), signature="ia{sv}av", variant_level=1)
                for i in range(1, 9)]
        root = {"children-display": "submenu"}
        return dbus.UInt32(1), (dbus.Int32(0), dbus.Dictionary(root, signature="sv"), dbus.Array(rows, signature="v"))

    @dbus.service.method(MENU, in_signature="aias", out_signature="a(ia{sv})")
    def GetGroupProperties(self, ids, names):
        return dbus.Array([], signature="(ia{sv})")

    @dbus.service.method(MENU, in_signature="i", out_signature="b")
    def AboutToShow(self, row):
        return False

    @dbus.service.method(MENU, in_signature="isvu")
    def Event(self, row, kind, data, at):
        pass


class Item(Thing):
    def __init__(self, connection, n):
        side = 22
        pixels = dbus.ByteArray(bytes((255, n * 40 % 256, n * 90 % 256, 128)) * side * side)
        icon = dbus.Array([dbus.Struct((side, side, pixels), signature="iiay")], signature="(iiay)")
        none = dbus.Array([], signature="(iiay)")
        super().__init__(connection, "/StatusNotifierItem", {ITEM: {
            "Category": "ApplicationStatus", "Id": f"soak-{n}", "Title": f"Soak {n}", "Status": "Active",
            "WindowId": dbus.Int32(0), "IconName": "", "IconPixmap": icon, "OverlayIconName": "",
            "OverlayIconPixmap": none, "AttentionIconName": "", "AttentionIconPixmap": none, "AttentionMovieName": "",
            "ToolTip": dbus.Struct(("", none, f"Tip {n}", ""), signature="sa(iiay)ss"), "ItemIsMenu": False,
            "Menu": dbus.ObjectPath("/Menu"), "IconThemePath": ""}})

    @dbus.service.signal(ITEM)
    def NewIcon(self):
        pass


class Tray:
    """One item, on a connection of its own as each application has it."""

    def __init__(self, n):
        self.connection = bus("SESSION")
        self.item, self.menu = Item(self.connection, n), Menu(self.connection)
        watcher = self.connection.get_object("org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher")
        watcher.RegisterStatusNotifierItem(self.connection.get_unique_name(),
                                           dbus_interface="org.kde.StatusNotifierWatcher")

    def close(self):
        self.connection.close()


UPOWER = "org.freedesktop.UPower"


class UPower(Thing):
    @dbus.service.method(UPOWER, out_signature="ao")
    def EnumerateDevices(self):
        return [dbus.ObjectPath("/org/freedesktop/UPower/devices/battery_BAT0")]

    @dbus.service.method(UPOWER, out_signature="o")
    def GetDisplayDevice(self):
        return dbus.ObjectPath("/org/freedesktop/UPower/devices/DisplayDevice")

    @dbus.service.method(UPOWER, out_signature="s")
    def GetCriticalAction(self):
        return "PowerOff"


class Power:
    names = [UPOWER]

    def __init__(self, connection):
        self.main = UPower(connection, "/org/freedesktop/UPower", {UPOWER: {
            "DaemonVersion": "1.90", "OnBattery": True, "LidIsClosed": False, "LidIsPresent": True}})
        self.batteries = [Thing(connection, f"/org/freedesktop/UPower/devices/{n}", {f"{UPOWER}.Device": self.state()})
                          for n in ("battery_BAT0", "DisplayDevice")]

    def state(self):
        u = dbus.UInt32
        return {"NativePath": "BAT0", "Vendor": "", "Model": "Soak", "Serial": "", "Type": u(2), "PowerSupply": True,
                "UpdateTime": dbus.UInt64(1), "HasHistory": False, "HasStatistics": False, "Online": False,
                "Energy": 40.0, "EnergyEmpty": 0.0, "EnergyFull": 60.0, "EnergyFullDesign": 65.0, "EnergyRate": 9.0,
                "Voltage": 12.0, "ChargeCycles": 10, "TimeToEmpty": dbus.Int64(14000), "TimeToFull": dbus.Int64(0),
                "Percentage": 66.0, "Temperature": 30.0, "IsPresent": True, "State": u(2), "IsRechargeable": True,
                "Capacity": 92.0, "Technology": u(1), "WarningLevel": u(1), "BatteryLevel": u(1),
                "IconName": "battery-good-symbolic"}

    def step(self, n):
        charging = n % 20 >= 10
        for b in self.batteries:
            b.change(f"{UPOWER}.Device", {"Percentage": 30.0 + n % 60, "Energy": 18.0 + n % 60 * 0.6,
                                          "State": dbus.UInt32(1 if charging else 2)})
        self.main.change(UPOWER, {"OnBattery": not charging})


NM = "org.freedesktop.NetworkManager"
NM_PATH = "/org/freedesktop/NetworkManager"


class NetworkObject(Thing):
    @dbus.service.method(NM, out_signature="ao")
    def GetDevices(self):
        return self.properties[NM]["Devices"]

    @dbus.service.method(NM, out_signature="ao")
    def GetAllDevices(self):
        return self.properties[NM]["Devices"]

    @dbus.service.method(f"{NM}.Settings", out_signature="ao")
    def ListConnections(self):
        return self.properties[f"{NM}.Settings"]["Connections"]

    @dbus.service.method(f"{NM}.Settings.Connection", out_signature="a{sa{sv}}")
    def GetSettings(self):
        return {"connection": {"id": "home", "uuid": "u", "type": "802-11-wireless"},
                "802-11-wireless": {"ssid": dbus.ByteArray(b"home")}}

    @dbus.service.method(f"{NM}.Device.Wireless", out_signature="ao")
    def GetAccessPoints(self):
        return self.properties[f"{NM}.Device.Wireless"]["AccessPoints"]

    @dbus.service.method(f"{NM}.Device.Wireless", out_signature="ao")
    def GetAllAccessPoints(self):
        return self.properties[f"{NM}.Device.Wireless"]["AccessPoints"]

    @dbus.service.method(f"{NM}.Device.Wireless", in_signature="a{sv}")
    def RequestScan(self, options):
        pass

    @dbus.service.signal(f"{NM}.Device.Wireless", signature="o")
    def AccessPointAdded(self, path):
        pass

    @dbus.service.signal(f"{NM}.Device.Wireless", signature="o")
    def AccessPointRemoved(self, path):
        pass


class SecretAgents(dbus.service.Object):
    @dbus.service.method(f"{NM}.AgentManager", in_signature="s")
    def Register(self, name):
        pass

    @dbus.service.method(f"{NM}.AgentManager", in_signature="su")
    def RegisterWithCapabilities(self, name, capabilities):
        pass


class Network:
    names = [NM]

    def __init__(self, connection):
        self.connection, self.others = connection, []
        u, wifi = dbus.UInt32, "802-11-wireless"
        path = lambda p: dbus.ObjectPath(NM_PATH + p)
        paths = lambda *p: dbus.Array(map(path, p), signature="o")
        self.radio = f"{NM}.Device.Wireless"
        NM_ = {"Devices": paths("/Devices/1"), "AllDevices": paths("/Devices/1"),
               "ActiveConnections": paths("/ActiveConnection/1"), "PrimaryConnection": path("/ActiveConnection/1"),
               "PrimaryConnectionType": wifi, "WirelessEnabled": True, "WirelessHardwareEnabled": True,
               "NetworkingEnabled": True, "State": u(70), "Connectivity": u(4), "ConnectivityCheckEnabled": False,
               "ConnectivityCheckAvailable": False, "Version": "1.46"}
        make = lambda p, properties: NetworkObject(connection, NM_PATH + p, properties)
        self.main = make("", {NM: NM_})
        self.agents = SecretAgents(connection, NM_PATH + "/AgentManager")
        self.settings = make("/Settings", {f"{NM}.Settings": {
            "Connections": paths("/Settings/1"), "Hostname": "soak", "CanModify": True}})
        self.saved = make("/Settings/1", {f"{NM}.Settings.Connection": {
            "Unsaved": False, "Flags": u(0), "Filename": ""}})
        self.device = make("/Devices/1", {
            f"{NM}.Device": {
                "Udi": "", "Interface": "wlan0", "IpInterface": "wlan0", "Driver": "", "State": u(100),
                "StateReason": dbus.Struct((u(100), u(0)), signature="uu"), "Managed": True, "Autoconnect": True,
                "ActiveConnection": path("/ActiveConnection/1"), "DeviceType": u(2), "Capabilities": u(1),
                "HwAddress": "02:00:00:00:00:01", "AvailableConnections": paths("/Settings/1"),
                "Ip4Config": path("/IP4Config/1"), "Ip6Config": dbus.ObjectPath("/")},
            self.radio: {
                "HwAddress": "02:00:00:00:00:01", "Mode": u(2), "Bitrate": u(300000), "LastScan": dbus.Int64(1),
                "AccessPoints": paths("/AccessPoint/1"), "ActiveAccessPoint": path("/AccessPoint/1"),
                "WirelessCapabilities": u(1)}})
        self.address = make("/IP4Config/1", {f"{NM}.IP4Config": {
            "AddressData": dbus.Array([{"address": "10.0.0.2", "prefix": u(24)}], signature="a{sv}"),
            "Gateway": "10.0.0.1"}})
        self.point = make("/AccessPoint/1", {f"{NM}.AccessPoint": self.access_point("home", 1)})
        self.active = make("/ActiveConnection/1", {f"{NM}.Connection.Active": {
            "Connection": path("/Settings/1"), "SpecificObject": path("/AccessPoint/1"), "Id": "home", "Uuid": "u",
            "Type": wifi, "Devices": paths("/Devices/1"), "State": u(2), "StateFlags": u(0), "Default": True,
            "Default6": False, "Vpn": False}})

    def access_point(self, name, n):
        u = dbus.UInt32
        return {"Flags": u(1), "WpaFlags": u(0), "RsnFlags": u(392), "Ssid": dbus.ByteArray(name.encode()),
                "Frequency": u(5180), "HwAddress": f"02:00:00:00:{n // 256:02x}:{n % 256:02x}", "Mode": u(2),
                "MaxBitrate": u(540000), "Strength": dbus.Byte(70), "LastSeen": dbus.Int32(1)}

    def step(self, n):
        self.point.change(f"{NM}.AccessPoint", {"Strength": dbus.Byte(30 + n % 70)})
        for old in self.others:
            self.device.AccessPointRemoved(old.path)
            old.remove_from_connection()
        self.others = [NetworkObject(self.connection, f"{NM_PATH}/AccessPoint/{n * 4 + i + 2}", {
            f"{NM}.AccessPoint": self.access_point(f"net-{n}-{i}", n * 4 + i + 2)}) for i in range(4)]
        all_points = [dbus.ObjectPath(p.path) for p in [self.point, *self.others]]
        self.device.change(self.radio, {"AccessPoints": dbus.Array(all_points, signature="o")})
        for new in self.others:
            self.device.AccessPointAdded(new.path)
        connected = n % 5 != 0
        self.main.change(NM, {"State": dbus.UInt32(70 if connected else 20),
                              "Connectivity": dbus.UInt32(4 if connected else 1)})


BLUEZ = "org.bluez"


class Bluez(dbus.service.Object):
    def __init__(self, connection):
        super().__init__(connection, "/")
        self.things = []

    @dbus.service.method(MANAGER, out_signature="a{oa{sa{sv}}}")
    def GetManagedObjects(self):
        return {dbus.ObjectPath(t.path): t.properties for t in self.things}

    @dbus.service.signal(MANAGER, signature="oa{sa{sv}}")
    def InterfacesAdded(self, path, interfaces):
        pass

    @dbus.service.signal(MANAGER, signature="oas")
    def InterfacesRemoved(self, path, interfaces):
        pass


class BluetoothObject(Thing):
    @dbus.service.method(f"{BLUEZ}.Adapter1")
    def StartDiscovery(self):
        self.change(f"{BLUEZ}.Adapter1", {"Discovering": True})

    @dbus.service.method(f"{BLUEZ}.Adapter1")
    def StopDiscovery(self):
        self.change(f"{BLUEZ}.Adapter1", {"Discovering": False})

    @dbus.service.method(f"{BLUEZ}.AgentManager1", in_signature="os")
    def RegisterAgent(self, path, capability):
        pass

    @dbus.service.method(f"{BLUEZ}.AgentManager1", in_signature="o")
    def RequestDefaultAgent(self, path):
        pass


class Bluetooth:
    names = [BLUEZ]

    def __init__(self, connection):
        self.connection, self.main = connection, Bluez(connection)
        self.agents = BluetoothObject(connection, "/org/bluez", {f"{BLUEZ}.AgentManager1": {}})
        self.main.things.append(BluetoothObject(connection, "/org/bluez/hci0", {f"{BLUEZ}.Adapter1": {
            "Address": "02:00:00:00:00:03", "AddressType": "public", "Name": "soak", "Alias": "soak", "Powered": True,
            "Discoverable": False, "Pairable": True, "Discovering": False, "Class": dbus.UInt32(0),
            "DiscoverableTimeout": dbus.UInt32(0), "PairableTimeout": dbus.UInt32(0), "PowerState": "on",
            "UUIDs": dbus.Array([], signature="s")}}))

    def step(self, n):
        for old in self.main.things[1:]:
            self.main.InterfacesRemoved(old.path, list(old.properties))
            old.remove_from_connection()
        del self.main.things[1:]
        for i in range(3):
            address = f"02:00:01:{n // 256 % 256:02X}:{n % 256:02X}:{i:02X}"
            new = BluetoothObject(self.connection, "/org/bluez/hci0/dev_" + address.replace(":", "_"), {
                f"{BLUEZ}.Device1": {
                    "Address": address, "AddressType": "public", "Name": f"Thing {n}-{i}", "Alias": f"Thing {n}-{i}",
                    "Icon": "audio-headset", "Paired": i == 0, "Bonded": i == 0, "Trusted": i == 0, "Blocked": False,
                    "Connected": i == 0, "RSSI": dbus.Int16(-50), "LegacyPairing": False, "WakeAllowed": False,
                    "ServicesResolved": True, "Adapter": dbus.ObjectPath("/org/bluez/hci0"),
                    "UUIDs": dbus.Array([], signature="s")},
                f"{BLUEZ}.Battery1": {"Percentage": dbus.Byte(50 + n % 50)}})
            self.main.things.append(new)
            self.main.InterfacesAdded(new.path, new.properties)


class Notifier:
    NAME = "org.freedesktop.Notifications"

    def __init__(self):
        self.connection, self.ids = bus("SESSION"), []

    def service(self):
        found = self.connection.get_object(self.NAME, "/org/freedesktop/Notifications", introspect=False)
        return dbus.Interface(found, self.NAME)

    def send(self, n, picture, expires):
        hints = {"urgency": dbus.Byte(n % 3), "category": "im.received"}
        if n % 2 and picture:
            hints["image-path"] = picture
        elif n % 4 == 0:
            side = 48
            pixels = dbus.ByteArray(bytes((n % 256, n // 7 % 256, 90)) * side * side)
            hints["image-data"] = dbus.Struct((side, side, side * 3, False, 8, 3, pixels), signature="iiibiiay")
        self.ids.append(self.service().Notify(
            f"App {n % 9}", dbus.UInt32(0), "dialog-information", f"Message {n}", f"<b>Text</b> of message {n}\n" * 3,
            ["default", "Open", "reply", "Reply"], dbus.Dictionary(hints, signature="sv"), expires,
            signature="susssasa{sv}i"))

    def close_all(self):
        for i in self.ids:
            self.service().CloseNotification(dbus.UInt32(i))
        self.ids.clear()


class Session:
    names = ["org.mpris.MediaPlayer2.soak"]

    def __init__(self, connection):
        self.player = Player(connection)


class Services:
    KINDS = {"player": ("SESSION", Session), "power": ("SYSTEM", Power), "network": ("SYSTEM", Network),
             "bluetooth": ("SYSTEM", Bluetooth)}

    def __init__(self):
        self.running, self.tray, self.notifier, self.count = {}, [], Notifier(), 0
        for kind in self.KINDS:
            self.start(kind)

    def start(self, kind):
        which, make = self.KINDS[kind]
        connection = bus(which)
        service = make(connection)
        for name in service.names:
            connection.request_name(name)
        self.running[kind] = (connection, service)

    def stop(self, kind):
        self.running.pop(kind)[0].close()

    def obey(self, line):
        word, *rest = line.split("\t")
        if word in self.KINDS:
            return getattr(self, rest[0])(word)
        self.count += 1
        if word == "song":
            self.running["player"][1].player.next(rest[0])
        elif word == "pause":
            self.running["player"][1].player.change(PLAYER, {"PlaybackStatus": "Paused"})
        elif word == "step":
            for kind in ("power", "network", "bluetooth"):
                self.running[kind][1].step(self.count)
        elif word == "tray":
            wanted = int(rest[0])
            while len(self.tray) < wanted:
                self.tray.append(Tray(self.count * 10 + len(self.tray)))
            while len(self.tray) > wanted:
                self.tray.pop(0).close()
            for t in self.tray:
                t.item.NewIcon()
        elif word == "notify":
            self.notifier.send(self.count, rest[0], int(rest[1]))
        elif word == "unnotify":
            self.notifier.close_all()
        else:
            raise ValueError(line)


def main():
    services, loop = Services(), GLib.MainLoop()

    def read(source, condition):
        line = sys.stdin.readline()
        if not line:
            loop.quit()
            return False
        try:
            services.obey(line.rstrip("\n"))
            print("ok", flush=True)
        except Exception as e:
            traceback.print_exc()
            print(f"error {e!r}".replace("\n", " "), flush=True)
        return True

    # One line is asked for at a time, so nothing waits unseen in the reader's buffer.
    GLib.io_add_watch(sys.stdin, GLib.IO_IN | GLib.IO_HUP, read)
    print("ok", flush=True)
    loop.run()


main()
