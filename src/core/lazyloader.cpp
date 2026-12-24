#include "lazyloader.hpp"
#include <utility>

#include <qlogging.h>
#include <qnamespace.h>
#include <qobject.h>
#include <qqmlcomponent.h>
#include <qqmlcontext.h>
#include <qqmlengine.h>
#include <qqmlincubator.h>
#include <qtmetamacros.h>

#include "generation.hpp"
#include "incubator.hpp"
#include "reload.hpp"

LazyLoader::~LazyLoader() { this->dropIncubator(); }

void LazyLoader::onReload(QObject* oldInstance) {
	auto* old = qobject_cast<LazyLoader*>(oldInstance);

	this->incubateIfReady(true);

	if (old != nullptr && old->mItem != nullptr && this->incubator != nullptr) {
		this->incubator->forceCompletion();
	}

	if (this->mItem != nullptr) {
		if (auto* reloadable = qobject_cast<Reloadable*>(this->mItem)) {
			reloadable->reload(old == nullptr ? nullptr : old->mItem);
		} else {
			Reloadable::reloadRecursive(this->mItem, old);
		}
	}
}

QObject* LazyLoader::item() {
	// A component that is still loading can't be forced, so reading the item doesn't activate it.
	if (this->incubator != nullptr) this->setActive(true);
	return this->mItem;
}

void LazyLoader::setItem(QObject* item) {
	if (item == this->mItem) return;

	if (this->mItem != nullptr) {
		this->mItem->deleteLater();
		EngineGeneration::settleLater(this);
	}

	this->mItem = item;

	if (item != nullptr) {
		item->setParent(this);
	}

	this->targetActive = this->isActive();

	emit this->itemChanged();
	emit this->activeChanged();
}

bool LazyLoader::isLoading() const { return this->incubator != nullptr || this->loadPending; }

void LazyLoader::setLoading(bool loading) {
	if (loading == this->targetLoading || this->isActive()) return;
	this->targetLoading = loading;

	if (loading) {
		this->incubateIfReady();
	} else if (!this->targetActive) {
		this->abandonLoad();
	}
}

bool LazyLoader::isActive() const { return this->mItem != nullptr; }

void LazyLoader::setActive(bool active) {
	if (active == this->targetActive) return;
	this->targetActive = active;

	if (active) {
		if (this->incubator != nullptr) {
			this->incubator->forceCompletion();
		} else if (!this->isActive()) {
			this->incubateIfReady();
		}
	} else if (this->isActive()) {
		this->setItem(nullptr);
	} else if (this->isLoading()) {
		this->abandonLoad();
	}
}

void LazyLoader::setActiveAsync(bool active) {
	if (active == (this->targetActive || this->targetLoading)) return;
	if (active) {
		this->setLoading(true);
	} else {
		// setActive() doesn't cancel a load that was only requested as an asynchronous one.
		this->setLoading(false);
		this->setActive(false);
	}
}

QQmlComponent* LazyLoader::component() const {
	return this->cleanupComponent ? nullptr : this->mComponent;
}

void LazyLoader::setComponent(QQmlComponent* component) {
	if (this->cleanupComponent) this->setSource(nullptr);
	if (component == this->mComponent) return;
	this->cleanupComponent = false;
	this->restartLoad();

	if (this->mComponent != nullptr) {
		QObject::disconnect(this->mComponent, nullptr, this, nullptr);
	}

	this->mComponent = component;

	if (component != nullptr) {
		QObject::connect(
		    this->mComponent,
		    &QObject::destroyed,
		    this,
		    &LazyLoader::onComponentDestroyed
		);
	}

	emit this->componentChanged();
}

void LazyLoader::onComponentDestroyed() {
	this->mComponent = nullptr;
	this->recheckPendingLoad();
	// A running incubator keeps what it needs of the component and completes.
}

QString LazyLoader::source() const { return this->mSource; }

void LazyLoader::setSource(QString source) {
	if (!this->cleanupComponent) this->setComponent(nullptr);
	if (source == this->mSource) return;
	this->cleanupComponent = true;
	this->restartLoad();

	this->mSource = std::move(source);
	this->dropSourceComponent();

	emit this->sourceChanged();
}

void LazyLoader::dropSourceComponent() {
	if (this->mComponent == nullptr) return;
	QObject::disconnect(this->mComponent, nullptr, this, nullptr);
	// May be called from the component's own status callback, or while it creates the item.
	this->mComponent->deleteLater();
	this->mComponent = nullptr;
}

// Building the component loads every type the document names, so it waits for the first use.
void LazyLoader::loadSource() {
	if (this->mComponent != nullptr || !this->cleanupComponent || this->mSource.isEmpty()) return;

	auto* context = QQmlEngine::contextForObject(this);
	this->mComponent = new QQmlComponent(
	    context == nullptr ? nullptr : context->engine(),
	    context == nullptr ? this->mSource : context->resolvedUrl(this->mSource),
	    this
	);
}

void LazyLoader::incubateIfReady(bool overrideReloadCheck) {
	if (!(this->reloadComplete || overrideReloadCheck) || !(this->targetLoading || this->targetActive)
	    || this->incubator != nullptr)
	{
		return;
	}

	this->loadSource();

	if (this->mComponent == nullptr) {
		this->abandonPendingLoad();
		return;
	}

	if (this->mComponent->isError() || this->mComponent->isNull()) {
		qWarning().noquote() << "Failed to load LazyLoader component:"
		                     << this->mComponent->errorString();

		// Drop our own component so the next attempt loads the source again.
		if (this->cleanupComponent) this->dropSourceComponent();

		this->targetLoading = false;
		this->abandonPendingLoad();
		return;
	}

	// Announced before anything is started, as handlers may cancel the load or change its component.
	if (!this->loadPending) {
		this->loadPending = true;
		emit this->loadingChanged();
		if (this->loadPending) this->incubateIfReady(overrideReloadCheck);
		return;
	}

	// create() does nothing on a component that is still loading, and never reports it.
	if (this->mComponent->isLoading()) {
		QObject::connect(
		    this->mComponent,
		    &QQmlComponent::statusChanged,
		    this,
		    &LazyLoader::onPendingLoadChanged,
		    Qt::UniqueConnection
		);

		return;
	}

	auto* incubator = new QsQmlIncubator(
	    this->targetActive ? QQmlIncubator::Synchronous : QQmlIncubator::Asynchronous,
	    this
	);

	// clang-format off
	QObject::connect(incubator, &QsQmlIncubator::completed, this, &LazyLoader::onIncubationCompleted);
	QObject::connect(incubator, &QsQmlIncubator::failed, this, &LazyLoader::onIncubationFailed);
	// clang-format on

	this->incubator = incubator;
	this->loadPending = false;
	this->mComponent->create(*incubator, QQmlEngine::contextForObject(this->mComponent));

	// create() refuses some components, such as one without a valid context, without reporting it.
	if (this->incubator == incubator && incubator->isNull()) this->abandonLoad();
}

void LazyLoader::onIncubationCompleted() {
	// Cleared first, as handlers of the new item may start another load.
	auto* incubator = std::exchange(this->incubator, nullptr);
	this->targetLoading = false;
	// The incubator is not necessarily inert at the time of this callback,
	// so deleteLater is required.
	incubator->deleteLater();
	this->setItem(incubator->object());
	emit this->loadingChanged();
}

void LazyLoader::onIncubationFailed() {
	qWarning() << "Failed to create LazyLoader component";

	for (auto& error: this->incubator->errors()) {
		qWarning() << error;
	}

	this->abandonLoad();
}

void LazyLoader::onPendingLoadChanged() {
	if (this->loadPending) this->incubateIfReady();
}

// Queued, as source and component setters pass through empty states.
void LazyLoader::recheckPendingLoad() {
	if (!this->loadPending) return;
	QMetaObject::invokeMethod(this, &LazyLoader::onPendingLoadChanged, Qt::QueuedConnection);
}

// Creates the item from the new component instead when the current one is replaced.
void LazyLoader::restartLoad() {
	if (this->incubator != nullptr) {
		this->dropIncubator();
		this->loadPending = true;
	}

	this->recheckPendingLoad();
}

void LazyLoader::dropIncubator() {
	auto* incubator = std::exchange(this->incubator, nullptr);
	if (incubator == nullptr) return;

	QObject::disconnect(incubator, nullptr, this, nullptr);
	// Deleting a loading incubator leaks the unfinished object and the engine's count of creations.
	if (incubator->isLoading()) incubator->clear();
	// May be called from the incubator's own status callback.
	incubator->deleteLater();
}

// Ends a load that has no item to show, so that a later request starts over.
void LazyLoader::abandonLoad() {
	this->targetLoading = false;
	if (!this->isLoading()) return;

	this->dropIncubator();
	this->loadPending = false;
	emit this->loadingChanged();
}

void LazyLoader::abandonPendingLoad() {
	if (this->loadPending) this->abandonLoad();
}
