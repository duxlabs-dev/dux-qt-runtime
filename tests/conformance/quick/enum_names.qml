import QtQuick

Item {
    property bool done: false

    Component.onCompleted: {
        console.log(Gradient.LinearGradient, Gradient.RadialGradient, Gradient.ConicalGradient, Gradient.NoGradient);
        console.log(Gradient.PadSpread, Gradient.ReflectSpread, Gradient.RepeatSpread, Gradient.NumPresets);
        console.log(Gradient.LogicalMode, Gradient.StretchToDeviceMode, Gradient.ObjectBoundingMode, Gradient.ObjectMode);
        console.log(StandardKey.NativeText, StandardKey.PortableText);
        console.log(StandardKey.NoMatch, StandardKey.PartialMatch, StandardKey.ExactMatch);
        console.log(ImageBase.NoOption, ImageBase.HandleDPR, ImageBase.UseProviderOptions);
        // Those of these two are only found behind their names.
        const primaries = ColorSpace.Primaries;
        const transfer = ColorSpace.TransferFunction;
        console.log(primaries.Custom, primaries.SRgb, primaries.AdobeRgb, primaries.DciP3D65, primaries.ProPhotoRgb);
        console.log(transfer.Custom, transfer.Linear, transfer.Gamma, transfer.SRgb, transfer.ProPhotoRgb);
        console.log(ColorSpace.Primaries.DciP3D65, ColorSpace.TransferFunction.Gamma, ColorSpace.NamedColorSpace.SRgb);
        console.log(ColorSpace.Custom, ColorSpace.Linear, ColorSpace.SRgb, ColorSpace.ProPhotoRgb);
        console.log(Accessible.Custom, Accessible.Level, Accessible.Locale, Accessible.Orientation);
        console.log(Accessible.Alert, Accessible.Focus, Accessible.NameChanged, Accessible.Announcement,
            Accessible.RoleChanged, Accessible.TextUpdated);
        done = true;
    }
}
