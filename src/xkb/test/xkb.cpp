#include "../xkb.hpp"

#include <qobject.h>
#include <qstring.h>
#include <qtest.h>
#include <qtestcase.h>

using namespace Qt::StringLiterals;

class TestXkb: public QObject {
	Q_OBJECT;

private slots:
	void name();
	void fromName();
	void caseMapping();
	void fromUnicode();
};

void TestXkb::name() {
	qs::xkb::Xkb xkb;
	QCOMPARE(xkb.name(0), QString());
	QCOMPARE(xkb.name(0xdead), QString());
	QCOMPARE(xkb.name(0x01000100), QString());
	QCOMPARE(xkb.name(0x0101f600), QString());
	QCOMPARE(xkb.name(0x01001eaf), u"abreveacute"_s);
	QCOMPARE(xkb.name(0x61), u"a"_s);
	QCOMPARE(xkb.name(0xff1b), u"Escape"_s);
	QCOMPARE(xkb.name(0x5b), u"bracketleft"_s);
	QCOMPARE(xkb.name(0x1008ff13), u"XF86AudioRaiseVolume"_s);
}

void TestXkb::fromName() {
	qs::xkb::Xkb xkb;
	QCOMPARE(xkb.fromName(u"Escape"_s), 0xff1bu);
	QCOMPARE(xkb.fromName(u"escape"_s), 0xff1bu);
	QCOMPARE(xkb.fromName(u"bracketleft"_s), 0x5bu);
	QCOMPARE(xkb.fromName(u"BracketLeft"_s), 0x5bu);
	QCOMPARE(xkb.fromName(u"not_a_keysym"_s), 0u);
	QCOMPARE(xkb.fromName(QString()), 0u);
}

void TestXkb::caseMapping() {
	qs::xkb::Xkb xkb;
	QCOMPARE(xkb.lower(0x41), 0x61u);
	QCOMPARE(xkb.upper(0x61), 0x41u);
	QCOMPARE(xkb.lower(0xff1b), 0xff1bu);
	QCOMPARE(xkb.upper(0xff1b), 0xff1bu);
	QCOMPARE(xkb.lower(0), 0u);
	QCOMPARE(xkb.upper(0), 0u);
}

void TestXkb::fromUnicode() {
	qs::xkb::Xkb xkb;
	QCOMPARE(xkb.fromUnicode(0x61), 0x61u);
	QCOMPARE(xkb.fromUnicode(0x1f600), 0x0101f600u);
	QCOMPARE(xkb.fromUnicode(0x110000), 0u);
	QCOMPARE(xkb.fromUnicode(0), 0u);
	QCOMPARE(xkb.fromUnicode(0xd800), 0u);
	QCOMPARE(xkb.fromUnicode(0xdfff), 0u);
	QCOMPARE(xkb.fromUnicode(0xfdd0), 0x0100fdd0u);
	QCOMPARE(xkb.fromUnicode(0xffff), 0x0100ffffu);
}

QTEST_GUILESS_MAIN(TestXkb)
#include "xkb.moc"
