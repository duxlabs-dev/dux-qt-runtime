#include "clipboard.hpp"
#include <algorithm>
#include <array>
#include <cerrno>
#include <chrono>
#include <csignal> // NOLINT
#include <cstddef>
#include <cstdint>
#include <utility>

#include <fcntl.h>
#include <qbytearray.h>
#include <qbytearrayview.h>
#include <qclipboard.h>
#include <qguiapplication.h>
#include <qlatin1stringview.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qmimedata.h>
#include <qobject.h>
#include <qsocketnotifier.h>
#include <qstring.h>
#include <qtimer.h>
#include <qtmetamacros.h>
#include <qtypes.h>
#include <qwayland-server-wayland.h>
#include <sys/stat.h>
#include <unistd.h>
#include <wayland-server-core.h>

#include "../core/logcat.hpp"
#include "compositor.hpp"
#include "seat.hpp"
#include "sentfiles.hpp"

namespace qs::sandbox {

namespace {
QS_LOGGING_CATEGORY(logClipboard, "quickshell.sandbox.clipboard", QtWarningMsg);

// Bytes of text a worker can put on the user's clipboard.
constexpr qsizetype MAX_COPY = 64LL * 1024;
// A longer text is not offered at all, as half of one is not what the user pasted.
constexpr qsizetype MAX_PASTE = 1024LL * 1024;
constexpr auto PIPE_TIMEOUT = std::chrono::milliseconds(2000);
// Copies that come faster are not lost: the last of them is read when it is time again.
constexpr auto COPY_INTERVAL = std::chrono::milliseconds(500);
// How long the worker can read what the user pasted. Long enough for one that is busy.
constexpr auto PASTE_LIFETIME = std::chrono::milliseconds(2000);
// For this long after a copy the shell may not have put it on the user's clipboard yet, and a
// paste is of the worker's own.
constexpr auto OWN_COPY_LIFETIME = std::chrono::milliseconds(2000);
constexpr int MAX_WRITERS = 4;

const auto TEXT_TYPES = std::to_array<QLatin1StringView>({
    QLatin1StringView("text/plain;charset=utf-8"),
    QLatin1StringView("text/plain"),
});

bool isText(const QString& mimeType) {
	return std::ranges::any_of(TEXT_TYPES, [&](const auto& type) { return mimeType == type; });
}
} // namespace

DataDeviceManager::DataDeviceManager(wl_display* display)
    : QtWaylandServer::wl_data_device_manager(display, std::min(3, interfaceVersion())) {
	// A worker can close a pipe the shell is about to write to. QProcess does the same.
	signal(SIGPIPE, SIG_IGN); // NOLINT
}

void DataDeviceManager::data_device_manager_create_data_source(Resource* resource, uint32_t id) {
	new DataSource(resource->client(), id, resource->version());
}

void DataDeviceManager::data_device_manager_get_data_device(
    Resource* resource,
    uint32_t id,
    wl_resource* /*seat*/
) {
	auto* session = ClientSession::fromClient(resource->client());
	if (session) session->clipboard()->add(resource->client(), id, resource->version());
}

DataSource::DataSource(wl_client* client, uint32_t id, int version)
    : QtWaylandServer::wl_data_source(client, id, version) {}

DataSource::~DataSource() {
	if (this->clipboard) this->clipboard->sourceDestroyed();
}

DataSource* DataSource::fromResource(wl_resource* resource) {
	if (!resource) return nullptr;
	auto* object = QtWaylandServer::wl_data_source::Resource::fromResource(resource);
	return object ? static_cast<DataSource*>(object->data_source_object) : nullptr; // NOLINT
}

void DataSource::data_source_offer(Resource* /*resource*/, const QString& mimeType) {
	const auto better = mimeType == TEXT_TYPES.front() || this->mTextType.isEmpty();
	if (better && isText(mimeType)) this->mTextType = mimeType;
}

void DataSource::data_source_destroy_resource(Resource* /*resource*/) { delete this; }
void DataSource::data_source_destroy(Resource* resource) { wl_resource_destroy(resource->handle); }

DataOffer::DataOffer(Clipboard* clipboard, wl_client* client, int version, quint32 paste)
    : QtWaylandServer::wl_data_offer(client, 0, version)
    , clipboard(clipboard)
    , paste(paste) {}

void DataOffer::data_offer_receive(Resource* /*resource*/, const QString& mimeType, int32_t fd) {
	if (this->clipboard && isText(mimeType)) {
		this->clipboard->give(this->paste, fd);
	} else {
		closeSent(fd);
	}
}

void DataOffer::data_offer_destroy_resource(Resource* /*resource*/) { delete this; }
void DataOffer::data_offer_destroy(Resource* resource) { wl_resource_destroy(resource->handle); }

PipeReader::PipeReader(int fd, QObject* parent)
    : QObject(parent)
    , fd(fd)
    , notifier(new QSocketNotifier(fd, QSocketNotifier::Read, this)) {
	fcntl(fd, F_SETFL, O_NONBLOCK); // NOLINT(*-vararg)
	QObject::connect(this->notifier, &QSocketNotifier::activated, this, &PipeReader::onReadable);

	QTimer::singleShot(PIPE_TIMEOUT, this, [this] {
		qCWarning(logClipboard) << "A sandboxed worker did not hand over what it copied in time.";
		this->finish({});
	});
}

PipeReader::~PipeReader() {
	delete this->notifier;
	if (this->fd != -1) close(this->fd);
}

void PipeReader::onReadable() {
	std::array<char, 4096> chunk {};

	while (true) {
		const auto count = read(this->fd, chunk.data(), chunk.size());
		if (count == -1 && errno == EINTR) continue;
		if (count == -1 && errno == EAGAIN) return;

		if (count <= 0) {
			this->finish(count == 0 ? this->data : QByteArray());
			return;
		}

		this->data.append(chunk.data(), count);

		if (this->data.size() > MAX_COPY) {
			qCWarning(logClipboard) << "Not copying a text of a sandboxed worker that is over" << MAX_COPY
			                        << "bytes.";
			this->finish({});
			return;
		}
	}
}

void PipeReader::finish(const QByteArray& data) {
	if (this->fd == -1) return;
	this->notifier->setEnabled(false);
	// Before anyone hears of it, so that a worker that still writes is let go.
	close(this->fd);
	this->fd = -1;
	this->deleteLater();
	emit this->finished(data);
}

PipeWriter::PipeWriter(int fd, QByteArray data, QObject* parent)
    : QObject(parent)
    , data(std::move(data)) {
	struct stat info = {};

	// Opened again, as the worker could make the one it sent block at any time.
	if (fstat(fd, &info) == 0 && S_ISFIFO(info.st_mode)) {
		const auto path = QByteArray("/proc/self/fd/") + QByteArray::number(fd);
		this->fd = open(path.constData(), O_WRONLY | O_NONBLOCK | O_CLOEXEC); // NOLINT(*-vararg)
	}

	closeSent(fd);
}

PipeWriter::~PipeWriter() {
	if (this->fd != -1) close(this->fd);
}

bool PipeWriter::write() {
	while (this->fd != -1 && this->written < this->data.size()) {
		const auto rest = QByteArrayView(this->data).sliced(this->written);
		const auto count = ::write(this->fd, rest.data(), static_cast<size_t>(rest.size()));
		if (count == -1 && errno == EINTR) continue;
		if (count == -1 && errno == EAGAIN) return false;
		if (count <= 0) return true;
		this->written += count;
	}

	return true;
}

void PipeWriter::writeRest() {
	auto* notifier = new QSocketNotifier(this->fd, QSocketNotifier::Write, this);

	QObject::connect(notifier, &QSocketNotifier::activated, this, [this, notifier] {
		if (!this->write()) return;
		notifier->setEnabled(false);
		emit this->finished();
	});

	QTimer::singleShot(PIPE_TIMEOUT, this, &PipeWriter::finished);
}

Clipboard::Clipboard(ClientSession* session): QObject(session), session(session) {
	const auto* host = QGuiApplication::clipboard();
	QObject::connect(host, &QClipboard::dataChanged, this, &Clipboard::onHostChanged);
}

// Something was copied after the worker's copy, unless that is what it was.
void Clipboard::onHostChanged() {
	if (!this->source) return;
	const auto* host = QGuiApplication::clipboard();
	// Another program's text is only fetched to paste it, as that can take its time.
	const auto canBeSame = host->ownsClipboard() && !this->lastCopied.isEmpty();
	if (canBeSame && host->text() == this->lastCopied) return;
	this->sourceAge.invalidate();
}

void Clipboard::data_device_release(Resource* resource) { wl_resource_destroy(resource->handle); }

void Clipboard::data_device_start_drag(
    Resource* /*resource*/,
    wl_resource* source,
    wl_resource* /*origin*/,
    wl_resource* /*icon*/,
    uint32_t /*serial*/
) {
	// Without this the worker would wait for the drag to end.
	if (auto* dragged = DataSource::fromResource(source)) dragged->send_cancelled();
}

void Clipboard::data_device_set_selection(
    Resource* resource,
    wl_resource* source,
    uint32_t serial
) {
	auto* copied = DataSource::fromResource(source);
	if (copied && copied == this->source) return;

	// Only in answer to a click or a key: the user's clipboard is not a worker's to change at a
	// time of its choosing.
	if (!Compositor::instance()->seat()->hadInput(resource->client(), serial)) {
		if (copied) copied->send_cancelled();
		return;
	}

	this->withdraw();
	this->setSource(copied);
	if (!copied || copied->textType().isEmpty() || this->readQueued) return;

	const auto wait =
	    this->sinceRead.isValid() ? COPY_INTERVAL.count() - this->sinceRead.elapsed() : 0;

	if (wait <= 0) {
		this->readSource();
	} else {
		this->readQueued = true;
		QTimer::singleShot(std::chrono::milliseconds(wait), this, &Clipboard::readSource);
	}
}

void Clipboard::setSource(DataSource* source) {
	if (this->source) {
		this->source->clipboard = nullptr;
		this->source->send_cancelled();
	}

	// What it still sends of the one before is no longer what was copied.
	if (this->reader) {
		QObject::disconnect(this->reader, nullptr, this, nullptr);
		this->reader->deleteLater();
		this->reader = nullptr;
	}

	this->source = source;
	this->lastCopied.clear();
	if (!source) return;
	source->clipboard = this;
	this->sourceAge.start();
}

void Clipboard::readSource() {
	this->readQueued = false;
	if (!this->source || this->source->textType().isEmpty()) return;

	std::array<int, 2> pipe {};
	if (pipe2(pipe.data(), O_CLOEXEC) == -1) return;

	delete this->reader;
	this->reader = new PipeReader(pipe.at(0), this);
	QObject::connect(this->reader, &PipeReader::finished, this, &Clipboard::onRead);
	this->sinceRead.start();

	this->source->send_send(this->source->textType(), pipe.at(1));
	close(pipe.at(1));
	Compositor::instance()->scheduleFlush();
}

void Clipboard::onRead(const QByteArray& data) {
	if (data.isEmpty()) return;
	this->lastCopied = QString::fromUtf8(data);
	emit this->session->textCopied(this->lastCopied);
}

void Clipboard::offerUserText() {
	if (this->resourceMap().isEmpty()) return;

	// The shell may not have put it on the user's clipboard yet.
	if (this->source && this->sourceAge.isValid()
	    && this->sourceAge.elapsed() < OWN_COPY_LIFETIME.count())
	{
		return;
	}

	const auto* copied = QGuiApplication::clipboard()->mimeData();
	// With nothing there the worker's own copy is still the last.
	const auto replaces = copied && !copied->formats().isEmpty();
	const auto text = QGuiApplication::clipboard()->text().toUtf8();

	if (text.isEmpty() || text.size() > MAX_PASTE) {
		if (!text.isEmpty()) {
			qCWarning(logClipboard) << "Not pasting a text of over" << MAX_PASTE
			                        << "bytes into a sandboxed worker.";
		}

		// What was copied before that is not what the user means to paste.
		this->offering = this->offering || (replaces && this->source);
		if (replaces) this->setSource(nullptr);
		this->withdraw();
		return;
	}

	this->setSource(nullptr);
	this->offering = true;
	this->paste++;
	this->userTexts.insert(this->paste, text);

	for (auto* device: this->resourceMap()) {
		auto* offer = new DataOffer(this, device->client(), device->version(), this->paste);
		this->send_data_offer(device->handle, offer->resource()->handle);
		for (const auto type: TEXT_TYPES) offer->send_offer(type);
		this->send_selection(device->handle, offer->resource()->handle);
	}

	QTimer::singleShot(PASTE_LIFETIME, this, [this, paste = this->paste] {
		this->userTexts.remove(paste);
		if (paste == this->paste) this->withdraw();
	});

	Compositor::instance()->scheduleFlush();
}

void Clipboard::withdraw() {
	if (!this->offering) return;
	this->offering = false;
	for (auto* device: this->resourceMap()) this->send_selection(device->handle, nullptr);
	Compositor::instance()->scheduleFlush();
}

void Clipboard::give(quint32 paste, int fd) {
	const auto text = this->userTexts.value(paste);

	if (text.isEmpty() || this->writers >= MAX_WRITERS) {
		closeSent(fd);
		return;
	}

	auto* writer = new PipeWriter(fd, text, this);

	if (writer->write()) {
		delete writer;
		return;
	}

	this->writers++;

	QObject::connect(writer, &PipeWriter::finished, this, [this, writer] {
		// Once: its time can run out before it is deleted.
		QObject::disconnect(writer, nullptr, this, nullptr);
		this->writers--;
		writer->deleteLater();
	});

	writer->writeRest();
}

} // namespace qs::sandbox
