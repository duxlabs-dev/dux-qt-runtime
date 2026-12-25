#pragma once

#include <qobject.h>
#include <qproperty.h>
#include <qqmlintegration.h>
#include <qstring.h>
#include <qtmetamacros.h>
#include <qtypes.h>

#include "../window/proxywindow.hpp"
#include "../window/windowinterface.hpp"

namespace qs::sandbox {

class ProxySandboxWindow: public ProxyWindowBase {
	Q_OBJECT;

public:
	explicit ProxySandboxWindow(QObject* parent = nullptr);

	void connectWindow() override;
	// The shell lays the window out by the size its content asks for, so unlike a floating
	// window it follows its implicit size while shown, except while the shell's item sizes it.
	void trySetWidth(qint32 implicitWidth) override;
	void trySetHeight(qint32 implicitHeight) override;

signals:
	void nameChanged();

private slots:
	void onVisibleChanged();
	void onWindowStateChanged();
	void markSurface();

private:
	void onNameChanged();
	[[nodiscard]] bool isFilled() const;

public:
	Q_OBJECT_BINDABLE_PROPERTY(
	    ProxySandboxWindow,
	    QString,
	    bName,
	    &ProxySandboxWindow::onNameChanged
	);
};

///! A window of a sandboxed worker, shown by the shell.
/// Used in the QML a @@Sandbox worker runs. The shell shows the window in the @@SandboxSurface
/// that has the same @@name, wherever it puts that item: a worker has no say in where its
/// windows go, and cannot open any other kind.
///
/// The window is transparent by default and as large as @@implicitWidth and @@implicitHeight,
/// which it follows as they change, unless the shell's @@SandboxSurface.fill sizes it instead.
///
/// ```qml
/// SandboxWindow {
///   name: "pill"
///   implicitWidth: label.implicitWidth + 16
///   implicitHeight: 28
///
///   Text {
///     id: label
///     anchors.centerIn: parent
///     text: SandboxHost.context.label ?? ""
///   }
/// }
/// ```
class SandboxWindowInterface: public WindowInterface {
	Q_OBJECT;
	// clang-format off
	/// The name the shell finds the window by.
	Q_PROPERTY(QString name READ default WRITE default NOTIFY nameChanged BINDABLE bindableName);
	// clang-format on
	QML_NAMED_ELEMENT(SandboxWindow);

public:
	explicit SandboxWindowInterface(QObject* parent = nullptr);

	void onReload(QObject* oldInstance) override;
	[[nodiscard]] ProxyWindowBase* proxyWindow() const override;

	[[nodiscard]] QBindable<QString> bindableName() { return &this->window->bName; }

signals:
	void nameChanged();

private:
	ProxySandboxWindow* window;
};

} // namespace qs::sandbox
