import random
from PySide6.QtGui import *
from PySide6.QtCore import *
a=QGuiApplication([]); QLocale.setDefault(QLocale("en_US"))
S=["","-","+","5","-5","-6","+7","0","00","300","301","3000","007"," 5","5 ","5.","5.1","5.12","5.123","5.1234",".5","-.5",".","-.","-0.5","1e","1e2","1e+","1e-","1E-2","1e1","1e0","1e5","e","e5","10.5","10","1,000","1,00","1,","10,00","1,0000",",5","1,000.5","abc","0x1","--1","-+1","5-","1000","1001","999","99999999999","-1","-1.5","-2","-3000","5.0","5..1","5.1.2","5,1","12345678901234567890","0.001","0.0","-0","1.5e3","1.5e-3","9","99","4","12","-12","-4"]
random.seed(1)
for _ in range(120): S.append("".join(random.choice("0123456789-.,e") for _ in range(random.randint(1,5))))
ints=[(-2147483648,2147483647),(-5,300),(5,120),(0,10),(-300,-20)]
inf=float("inf")
dbl=[(-inf,inf,-1,1),(-inf,inf,-1,0),(0,10,2,1),(0,10,2,0),(-1,1000,-1,0),(-1,1000,-1,1),(-10,99.5,2,0),(5,1000,0,0),(-300,-20,1,0),(0.5,1,3,1)]
st=lambda r:"012"[(r[0] if isinstance(r,tuple) else r).value]
vs=[QIntValidator(*r) for r in ints]
for b,t,d,n in dbl:
    v=QDoubleValidator(b,t,d); v.setNotation(QDoubleValidator.Notation(n)); vs.append(v)
print(f"# Qt {qVersion()}. For each text, the state every validator of validator.rs gives it: 0 invalid, 1 intermediate, 2 acceptable")
for s in S: print("".join(st(v.validate(s,0)) for v in vs)+"\t"+s)
