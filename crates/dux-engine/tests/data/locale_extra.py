"""Record QLocale's additional symbols and unit and currency patterns."""
from pathlib import Path
from PySide6.QtCore import QLocale as L

root = Path(__file__).resolve().parents[2] / "src"
with (root / "locale_extra.in").open("w") as out:
    print("&[", file=out)
    for line in (root / "locales.tsv").read_text().splitlines():
        name = line.split("\t")[0]
        l = L(name)
        fields = [str(l.measurementSystem().value), l.percent(), l.exponential(),
                  *[l.currencySymbol(f) for f in [L.CurrencyIsoCode,L.CurrencySymbol,L.CurrencyDisplayName]],
                  ",".join(l.uiLanguages()),l.bcp47Name()]
        currency = l.toCurrencyString(123.0, "@")
        digits = next((p for p in range(5) if l.toString(123.0,"f",p) in currency and
                       currency == l.toCurrencyString(123.0, "@", p)),2)
        fields.append(str(digits))
        for n in (123.0, -123.0):
            fields.append(l.toCurrencyString(n, "@", 2).replace(l.toString(123.0, "f", 2), "#"))
        for fmt, base in [(L.DataSizeIecFormat,1024),(L.DataSizeSIFormat,1000)]:
            for i in range(7):
                fields.append(l.formattedDataSize(base**i,0,fmt).replace(l.toString(1),"",1))
        fields.append(f"QLocale({L.languageToString(l.language())}, {L.scriptToString(l.script())}, {L.territoryToString(l.territory())})")
        for size in (2, 3, 4):
            items = [f"{{{i}}}" for i in range(size)]
            fields.append(l.createSeparatedList(items))
        row = "\t".join(fields).replace('"','\\"')
        row = row.replace("\u200b", r"\u{200b}")
        print(f'    ("{name}", "{row}"),',file=out)
    print("]", file=out)
