import QtQuick
import QtQuick.Controls.Material

Item {
    property bool done: false

    Item {
        id: outer
        Material.onThemeOrAccentChanged: ++count
        property int count
        Item {
            id: inner
            Material.onThemeOrAccentChanged: ++count
            property int count
        }
    }

    Component.onCompleted: {
        outer.count = inner.count = 0;
        outer.Material.theme = Material.Dark;
        console.log(outer.count > 0, inner.count > 0);
        outer.count = inner.count = 0;
        outer.Material.accent = Material.Red;
        outer.Material.accent = Material.Red;
        console.log(outer.count, inner.count);
        inner.Material.accent = Material.Blue;
        console.log(outer.count, inner.count);
        outer.Material.primary = Material.Green;
        console.log(outer.count, inner.count);
        console.log(Material.Normal, Material.Dense, Material.Variant.Dense);
        done = true;
    }
}
