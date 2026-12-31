#pragma once

#include <qobject.h>
#include <qqmlintegration.h>
#include <qtmetamacros.h>

namespace qs::xkb {

///! Xkb keysym resolution
/// Resolves keysym names and case mappings through libxkbcommon.
class Xkb: public QObject {
	Q_OBJECT;
	QML_NAMED_ELEMENT(Xkb);
	QML_SINGLETON;

public:
	explicit Xkb(QObject* parent = nullptr);

	/// Returns the canonical name of a keysym, or an empty string when it has none.
	Q_INVOKABLE [[nodiscard]] QString name(quint32 keysym) const;

	/// Resolves a keysym name case-insensitively, returning 0 when unknown.
	Q_INVOKABLE [[nodiscard]] quint32 fromName(const QString& name) const;

	/// Returns the lowercase keysym, or the input when it has no lowercase form.
	Q_INVOKABLE [[nodiscard]] quint32 lower(quint32 keysym) const;

	/// Returns the uppercase keysym, or the input when it has no uppercase form.
	Q_INVOKABLE [[nodiscard]] quint32 upper(quint32 keysym) const;

	/// Returns the keysym for a Unicode codepoint, or 0 when it has none.
	Q_INVOKABLE [[nodiscard]] quint32 fromUnicode(quint32 codepoint) const;
};

} // namespace qs::xkb
