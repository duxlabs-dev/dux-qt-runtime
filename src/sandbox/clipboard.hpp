#pragma once

#include <cstdint>

#include <qbytearray.h>
#include <qelapsedtimer.h>
#include <qhash.h>
#include <qobject.h>
#include <qpointer.h>
#include <qstring.h>
#include <qtclasshelpermacros.h>
#include <qtmetamacros.h>
#include <qtypes.h>
#include <qwayland-server-wayland.h>
#include <wayland-server-core.h>

class QSocketNotifier;

namespace qs::sandbox {

class Clipboard;
class ClientSession;

// The clipboard of each worker, which is not the user's: a worker's own copies go to the shell,
// and it is offered the user's text only for a press of the paste keys. There is no drag and
// drop, so one that a worker starts ends at once.
class DataDeviceManager: public QtWaylandServer::wl_data_device_manager {
public:
	explicit DataDeviceManager(wl_display* display);

protected:
	void data_device_manager_create_data_source(Resource* resource, uint32_t id) override;
	void
	data_device_manager_get_data_device(Resource* resource, uint32_t id, wl_resource* seat) override;
};

// Something a worker offers to copy.
// NOLINTNEXTLINE(cppcoreguidelines-virtual-class-destructor)
class DataSource: public QtWaylandServer::wl_data_source {
public:
	DataSource(wl_client* client, uint32_t id, int version);
	Q_DISABLE_COPY_MOVE(DataSource);

	static DataSource* fromResource(wl_resource* resource);
	// The type to ask for its text as, empty if it has none.
	[[nodiscard]] const QString& textType() const { return this->mTextType; }

	// Set while it is what that clipboard holds.
	Clipboard* clipboard = nullptr;

protected:
	~DataSource() override;
	void data_source_destroy_resource(Resource* resource) override;
	void data_source_offer(Resource* resource, const QString& mimeType) override;
	void data_source_destroy(Resource* resource) override;

private:
	QString mTextType;
};

// The user's text as a worker is offered it for one press of the paste keys.
// NOLINTNEXTLINE(cppcoreguidelines-virtual-class-destructor)
class DataOffer: public QtWaylandServer::wl_data_offer {
public:
	DataOffer(Clipboard* clipboard, wl_client* client, int version, quint32 paste);
	Q_DISABLE_COPY_MOVE(DataOffer);

protected:
	~DataOffer() override = default;
	void data_offer_destroy_resource(Resource* resource) override;
	void data_offer_receive(Resource* resource, const QString& mimeType, int32_t fd) override;
	void data_offer_destroy(Resource* resource) override;

private:
	QPointer<Clipboard> clipboard;
	quint32 paste;
};

// Reads what a worker writes to a pipe, up to a size and a time, without waiting for it.
class PipeReader: public QObject {
	Q_OBJECT;

public:
	// Takes the end to read from.
	PipeReader(int fd, QObject* parent);
	~PipeReader() override;
	Q_DISABLE_COPY_MOVE(PipeReader);

signals:
	// Everything the worker wrote, or nothing if that was too much or took too long.
	void finished(const QByteArray& data);

private slots:
	void onReadable();

private:
	void finish(const QByteArray& data);

	int fd;
	QSocketNotifier* notifier;
	QByteArray data;
};

// Writes to a pipe of a worker's, for a time and without waiting for it to read.
class PipeWriter: public QObject {
	Q_OBJECT;

public:
	// Takes the file the worker sent, whatever it is.
	PipeWriter(int fd, QByteArray data, QObject* parent);
	~PipeWriter() override;
	Q_DISABLE_COPY_MOVE(PipeWriter);

	// False if there is more to write once the worker has read some.
	bool write();
	void writeRest();

signals:
	void finished();

private:
	int fd = -1;
	QByteArray data;
	qsizetype written = 0;
};

// The clipboard as one worker sees it.
// NOLINTNEXTLINE(misc-multiple-inheritance)
class Clipboard
    : public QObject
    , public QtWaylandServer::wl_data_device {
	Q_OBJECT;

public:
	explicit Clipboard(ClientSession* session);
	~Clipboard() override = default;
	Q_DISABLE_COPY_MOVE(Clipboard);

	// Offers the worker the text on the user's clipboard, for a moment. Only to be called for a
	// key the user pressed to paste into it, before it is sent that key.
	void offerUserText();
	void sourceDestroyed() { this->source = nullptr; }
	// Writes the text offered for that press to a file the worker sent, if it still may have it.
	void give(quint32 paste, int fd);

protected:
	void data_device_start_drag(
	    Resource* resource,
	    wl_resource* source,
	    wl_resource* origin,
	    wl_resource* icon,
	    uint32_t serial
	) override;
	void data_device_set_selection(Resource* resource, wl_resource* source, uint32_t serial) override;
	void data_device_release(Resource* resource) override;

private slots:
	void onHostChanged();
	void readSource();
	void onRead(const QByteArray& data);

private:
	void setSource(DataSource* source);
	void withdraw();

	ClientSession* session;
	// What the worker copied last, while it still has it.
	DataSource* source = nullptr;
	QElapsedTimer sourceAge;
	// What the shell was last given of it, which it may put on the user's clipboard.
	QString lastCopied;
	QPointer<PipeReader> reader;
	QElapsedTimer sinceRead;
	bool readQueued = false;

	// What the worker was offered by the presses of the last moments, by their number. One that is
	// busy can read the text of one after the next.
	QHash<quint32, QByteArray> userTexts;
	quint32 paste = 0;
	// If the worker is offered something now.
	bool offering = false;
	int writers = 0;
};

} // namespace qs::sandbox
