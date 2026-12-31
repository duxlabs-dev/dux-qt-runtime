#include "xkb.hpp"

#include <qbytearray.h>
#include <qstring.h>
#include <vector>
#include <xkbcommon/xkbcommon.h>

namespace qs::xkb {

Xkb::Xkb(QObject* parent): QObject(parent) {}

QString Xkb::name(quint32 keysym) const {
	if (keysym == XKB_KEY_NoSymbol) return {};

	char buffer[64];
	auto length = xkb_keysym_get_name(keysym, buffer, sizeof(buffer));
	if (length < 0) return {};

	QString result;
	if (static_cast<size_t>(length) < sizeof(buffer)) {
		result = QString::fromLatin1(buffer, length);
	} else {
		std::vector<char> larger(static_cast<size_t>(length) + 1);
		length = xkb_keysym_get_name(keysym, larger.data(), larger.size());
		if (length < 0) return {};
		result = QString::fromLatin1(larger.data(), length);
	}

	// libxkbcommon formats unnamed keysyms as hex and algorithmically named
	// Unicode keysyms as Uxxxx; those are not explicit keysym names. Versions
	// before 1.9 pad non-BMP names to eight hex digits (U0001F600).
	if (result.startsWith(QStringLiteral("0x"))) return {};
	if (result.size() >= 5 && result.size() <= 9 && result[0] == u'U') {
		bool placeholder = true;
		for (qsizetype i = 1; i < result.size(); i++) {
			const auto c = result[i];
			if (!((c >= u'0' && c <= u'9') || (c >= u'A' && c <= u'F'))) {
				placeholder = false;
				break;
			}
		}
		if (placeholder) return {};
	}
	return result;
}

quint32 Xkb::fromName(const QString& name) const {
	auto utf8 = name.toUtf8();
	return xkb_keysym_from_name(utf8.constData(), XKB_KEYSYM_CASE_INSENSITIVE);
}

quint32 Xkb::lower(quint32 keysym) const { return xkb_keysym_to_lower(keysym); }

quint32 Xkb::upper(quint32 keysym) const { return xkb_keysym_to_upper(keysym); }

quint32 Xkb::fromUnicode(quint32 codepoint) const {
	if (codepoint == 0 || codepoint > 0x10ffff || (codepoint >= 0xd800 && codepoint <= 0xdfff))
		return XKB_KEY_NoSymbol;

	auto keysym = xkb_utf32_to_keysym(codepoint);
	// libxkbcommon < 1.9 rejected Unicode noncharacters, while newer versions
	// encode them directly; normalize to the newer behavior.
	if (keysym == XKB_KEY_NoSymbol
	    && ((codepoint >= 0xfdd0 && codepoint <= 0xfdef) || (codepoint & 0xfffe) == 0xfffe)) {
		return codepoint | 0x01000000U;
	}
	return keysym;
}

} // namespace qs::xkb
