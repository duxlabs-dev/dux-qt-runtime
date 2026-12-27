#pragma once

#include <qcontainerfwd.h>
#include <qhash.h>
#include <qobject.h>
#include <qpointer.h>
#include <qqmlcomponent.h>
#include <qquickitem.h>
#include <qset.h>
#include <qtclasshelpermacros.h>
#include <qtmetamacros.h>
#include <qvariant.h>

#include "layershell.hpp"

namespace qs::sandbox {

class ClientSession;
class Toplevel; // NOLINT(cppcoreguidelines-virtual-class-destructor)

// Shows the windows a worker puts on the screens itself. For each layer surface, a
// layer-shell window of the shell's own with the worker's surface in it, set up the way the
// worker asked. For each window it means to stand among the user's own, one of the shell's
// that does.
class LayerHost: public QObject {
	Q_OBJECT;

public:
	// The windows are made in the QML context `owner` was made in. Goes with the session.
	// Each of them, and each popup of the worker's, gets an instance of `mark`, if there is one.
	LayerHost(ClientSession* session, QObject* owner, QQmlComponent* mark = nullptr);
	~LayerHost() override;
	Q_DISABLE_COPY_MOVE(LayerHost);

private slots:
	void onLayerReady(qs::sandbox::LayerSurface* layer);
	void onToplevelsChanged();
	void onHostWindowHidden();
	void onPopupWindowMade(QObject* window);
	// Sets the windows and their marks up for what the worker asks for now.
	void refresh();
	void refreshMarks();

private:
	// A layer surface the way the shell shows it.
	struct Placement {
		LayerState state;
		// If the top of the window can end up above the screen.
		bool atBottom = false;
	};

	void place();
	// Shows the worker's window in the shell's or, while the worker's are hidden, nothing of it.
	void show(LayerSurface* layer, QObject* window);
	void drop(LayerSurface* layer);
	void addMark(QObject* window);
	[[nodiscard]] QVariantMap markProperties(QObject* window) const;
	[[nodiscard]] bool hasRoom() const;
	void onToplevelMapped(Toplevel* toplevel);
	void dropFloating(Toplevel* toplevel);
	// Null, after logging why, if the window could not be made.
	QObject* create(const char* source, const QVariantMap& properties);

	QPointer<ClientSession> session;
	QPointer<QObject> owner;
	QPointer<QQmlComponent> mark;
	// The shell's window for each of the worker's, null while it is being made.
	QHash<LayerSurface*, QObject*> windows;
	QHash<LayerSurface*, Placement> placements;
	// Each is a child of the window it is in.
	QList<QPointer<QQuickItem>> marks;
	QHash<Toplevel*, QObject*> floating;
	// The worker's windows this watches, and the ones the user closed the shell's window of.
	QSet<Toplevel*> watched;
	QSet<Toplevel*> dismissed;
};

} // namespace qs::sandbox
