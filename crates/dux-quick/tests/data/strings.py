"""Record QLocale's tables and Qt Quick's string results."""
from qt import make
from PySide6.QtCore import QLocale as L, QDate, QTime, QDateTime, QTimeZone
from pathlib import Path

root = Path(__file__).resolve().parents[2]
locales = L.matchingLocales(L.AnyLanguage, L.AnyScript, L.AnyTerritory)
names = sorted({l.name() for l in locales} | {"C"})
formats = [L.LongFormat, L.ShortFormat, L.NarrowFormat]
dt = QDateTime(QDate(2024,3,4),QTime(14,5,9,120),QTimeZone.utc())
offset = 0
offsets = {}
with (root.parent/"dux-engine/src/locales.tsv").open("w") as data:
    for name in names:
        l = L(name)
        offsets[name] = offset
        week = l.firstDayOfWeek().value % 7
        fields = [name, l.nativeLanguageName(), l.nativeTerritoryName(), l.decimalPoint(),
                  l.groupSeparator(), l.zeroDigit(), l.negativeSign(), l.positiveSign(),
                  l.amText(), l.pmText(), str(week),
                  l.toString(dt,"tttt"),str(int(l.textDirection().value == 1)),
                  "".join(str(d.value%7) for d in l.weekdays())]
        number = l.toString(1234567890.12,'f',2).split(fields[3])[0]
        groups = number.split(fields[4]) if fields[4] else [number]
        fields.extend([str(len(groups[-2]) if len(groups)>1 else 0),
                       str(next((i for i in range(4,11) if fields[4] in l.toString(10**(i-1))),11))])
        for fn in [l.dateFormat,l.timeFormat,l.dateTimeFormat]:
            fields.extend(fn(f) for f in formats)
        for fn,n in [(l.monthName,12),(l.dayName,7),(l.standaloneMonthName,12),(l.standaloneDayName,7)]:
            for f in formats:
                values = [fn(i,f) for i in range(1,n+1)]
                fields.extend(values)
        assert len(fields)==139 and all('\n' not in s and '\t' not in s for s in fields)
        line = "\t".join(fields+["."])+"\n"
        data.write(line)
        offset += len(line.encode())
aliases = {n.lower():n for n in names}
for l in locales:
    for n in [l.name().split('_')[0],l.bcp47Name().replace('-','_')]:
        aliases[n.lower()] = L(n).name()
with (root.parent/"dux-engine/src/locale_index.in").open("w") as index:
    print("&[",file=index)
    for alias,name in sorted(aliases.items()):
        print(f'    ("{alias}", {offsets[name]}),',file=index)
    print("]",file=index)
print(len(names),"Qt names")
obj = make('''QtObject {
 function number(n:string,x:real,p:int):string{return x.toLocaleString(Qt.locale(n),'f',p)}
 function date(n:string,f:int):string{
    let d = new Date(2024,2,4,14,5,9,120), l=Qt.locale(n)
    return [Qt.formatDate(d,l,f),Qt.formatTime(d,l,f),Qt.formatDateTime(d,l,f)].join("|")
 }
 function custom(f:string):string{return Qt.formatDateTime(new Date(2024,2,4,14,5,9,120),f)}
 function realarg(x:real):string{return "%1".arg(x)}
 function bare(f:int):string{return Qt.formatDateTime(new Date(2024,2,4,14,5,9,120),f)}
 function sub(f:string):string{return f.arg("X")}
}''')
with (root.parent/"dux-engine/tests/data/strings.txt").open("w") as out:
    for n in "C en_US en_GB de_DE ar_EG hi_IN zh_TW fr_FR ru_RU es_ES fa_IR pl_PL ja_JP".split():
        for x,p in [(-12345678.125,2),(1000,0),(2.675,2),(-0.0001,2)]:
            print("num",n,x,p,obj.number(n,x,p),sep="|",file=out)
        for f in range(3):
            print("date",n,f,obj.date(n,f),sep="|",file=out)
    for f in ["yyyy-MM-dd'T'HH:mm:ss.zzz", "h hh H m s z zz AP ap t tt ttt tttt", "yy yyy ddddd 'o''clock'"]:
        print("fmt",f,obj.custom(f),sep="|",file=out)
    for f in ["%1%1%2","%2 %10 %02","%0 %1 %L0","%%1 %L1 %100"]:
        print("arg",f,obj.sub(f),sep="|",file=out)
    for f in range(3):
        print("bare",f,obj.bare(f),sep="|",file=out)
    for x in [0.,1.234567,0.0000625,1000000.,-123.0001,999999.75,1.234565e9]:
        print("real",x,obj.realarg(x),sep="|",file=out)
