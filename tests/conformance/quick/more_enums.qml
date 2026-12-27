import QtQuick

QtObject {
    Component.onCompleted: {
        const all = {
            Gradient: ["NoGradient", "LinearGradient", "RadialGradient", "ConicalGradient", "PadSpread", "ReflectSpread", "RepeatSpread",
                "LogicalMode", "ObjectMode", "StretchToDeviceMode", "ObjectBoundingMode", "NumPresets", "WarmFlame"],
            ColorSpace: ["SRgb", "AdobeRgb", "ProPhotoRgb", "SRgbLinear", "DisplayP3"],
            StandardKey: ["NativeText", "PortableText", "NoMatch", "PartialMatch", "ExactMatch", "Copy"],
            Image: ["NoOption", "HandleDPR", "UseProviderOptions", "Null", "Ready"],
            BorderImage: ["NoOption", "HandleDPR", "UseProviderOptions"],
            AnimatedImage: ["NoOption", "HandleDPR", "UseProviderOptions"],
            Accessible: ["Custom", "Level", "Locale", "Orientation", "Alert", "Focus", "Button"]
        };
        const types = { Gradient, ColorSpace, StandardKey, Image, BorderImage, AnimatedImage, Accessible };
        for (const t in all)
            for (const k of all[t])
                console.log(t, k, types[t][k]);
        console.log(Gradient.Type.LinearGradient, ColorSpace.Primaries.Custom, ColorSpace.TransferFunction.Custom,
            ColorSpace.TransferFunction.Linear, StandardKey.SequenceMatch.ExactMatch);
        console.log(Accessible.Event.Alert, Accessible.Attribute.Level);
        for (const k of ["Custom", "SRgb", "AdobeRgb", "DciP3D65", "ProPhotoRgb"])
            console.log(k, ColorSpace.Primaries[k], ColorSpace.TransferFunction[k]);
        Qt.quit();
    }
}
