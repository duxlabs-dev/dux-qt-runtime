import QtQuick

QtObject {
    Component.onCompleted: {
        console.log(Locale.LongFormat,Locale.ShortFormat,Locale.NarrowFormat,Locale.CurrencyIsoCode,Locale.CurrencySymbol,Locale.CurrencyDisplayName)
        console.log(Locale.MetricSystem,Locale.ImperialSystem,Locale.ImperialUSSystem,Locale.ImperialUKSystem)
        console.log(Locale.DataSizeIecFormat, Locale.DataSizeTraditionalFormat, Locale.DataSizeSIFormat)
        console.log(Locale.Sunday,Locale.Monday,Locale.Tuesday,Locale.Wednesday,Locale.Thursday,Locale.Friday,Locale.Saturday)
        console.log(Locale.DefaultNumberOptions,Locale.OmitGroupSeparator,Locale.RejectGroupSeparator,Locale.OmitLeadingZeroInExponent,Locale.RejectLeadingZeroInExponent,Locale.IncludeTrailingZeroesAfterDot,Locale.RejectTrailingZeroesAfterDot)
        Qt.quit()
    }
}
