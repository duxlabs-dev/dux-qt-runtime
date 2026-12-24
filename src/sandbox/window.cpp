#include "window.hpp"

#include <private/qwaylandshellsurface_p.h>
#include <private/qwaylandwindow_p.h>
#include <qminmax.h>
#include <qnamespace.h>
#include <qobject.h>
#include <qqmlengine.h>
#include <qstring.h>
#include <qtmetamacros.h>
#include <qtypes.h>

#include "../window/proxywindow.hpp"
#include "../window/windowinterface.hpp"
#include "launcher.hpp"

namespace qs::sandbox {

ProxySandboxWindow::ProxySandboxWindow(QObject* parent): ProxyWindowBase(parent) {
	this->setColor(Qt::transparent);
}

void ProxySandboxWindow::connectWindow() {
	this->ProxyWindowBase::connectWindow();
	this->window->setTitle(this->bName);

	QObject::connect(
	    this->window,
	    &QWindow::visibleChanged,
	    this,
	    &ProxySandboxWindow::onVisibleChanged
	);

	QObject::connect(
	    this->window,
	    &QWindow::windowStateChanged,
	    this,
	    &ProxySandboxWindow::onWindowStateChanged
	);

	this->onVisibleChanged();
}

// The shell says so with the state of a maximized window.
bool ProxySandboxWindow::isFilled() const {
	return this->window && this->window->windowStates().testFlag(Qt::WindowMaximized);
}

void ProxySandboxWindow::onWindowStateChanged() {
	if (!this->window || this->isFilled()) return;
	this->trySetWidth(this->implicitWidth());
	this->trySetHeight(this->implicitHeight());
}

// Tells the shell that this window is one it shows by its name, each time it gets the
// protocol object that says what it is.
void ProxySandboxWindow::onVisibleChanged() {
	if (!this->window || !this->window->isVisible()) return;
	if (!this->window->handle()) this->window->create();

	auto* platform = dynamic_cast<QtWaylandClient::QWaylandWindow*>(this->window->handle());
	if (!platform) return;

	// Before its first commit, so the shell knows before it shows anything of it.
	QObject::connect(
	    platform,
	    &QtWaylandClient::QWaylandWindow::surfaceRoleCreated,
	    this,
	    &ProxySandboxWindow::markSurface,
	    Qt::UniqueConnection
	);

	this->markSurface();
}

void ProxySandboxWindow::markSurface() {
	if (!this->window) return;

	auto* platform = dynamic_cast<QtWaylandClient::QWaylandWindow*>(this->window->handle());
	auto* shellSurface = platform ? platform->shellSurface() : nullptr;
	if (shellSurface) shellSurface->setAppId(QString::fromLatin1(SURFACE_APP_ID));
}

// A window cannot be empty, and a size of zero would leave its last frame showing.
void ProxySandboxWindow::trySetWidth(qint32 implicitWidth) {
	if (!this->isFilled()) this->window->setWidth(qMax(1, implicitWidth));
}

void ProxySandboxWindow::trySetHeight(qint32 implicitHeight) {
	if (!this->isFilled()) this->window->setHeight(qMax(1, implicitHeight));
}

void ProxySandboxWindow::onNameChanged() {
	if (this->window) this->window->setTitle(this->bName);
	emit this->nameChanged();
}

SandboxWindowInterface::SandboxWindowInterface(QObject* parent)
    : WindowInterface(parent)
    , window(new ProxySandboxWindow(this)) {
	this->connectSignals();

	QObject::connect(
	    this->window,
	    &ProxySandboxWindow::nameChanged,
	    this,
	    &SandboxWindowInterface::nameChanged
	);
}

void SandboxWindowInterface::onReload(QObject* oldInstance) {
	QQmlEngine::setContextForObject(this->window, QQmlEngine::contextForObject(this));

	auto* old = qobject_cast<SandboxWindowInterface*>(oldInstance);
	this->window->reload(old != nullptr ? old->window : nullptr);
}

ProxyWindowBase* SandboxWindowInterface::proxyWindow() const { return this->window; }

} // namespace qs::sandbox
