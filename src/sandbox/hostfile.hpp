#pragma once

#include <qfilesystemwatcher.h>
#include <qobject.h>
#include <qstring.h>
#include <qtmetamacros.h>
#include <qtypes.h>

namespace qs::sandbox {

// A file of the system that says something else while workers run: which name servers there are, or
// the time zone. It is replaced whenever that changes, and a mount of it would stay the old one. So
// they see a directory with a copy of it, which is kept as the file is.
class HostFile: public QObject {
	Q_OBJECT;

public:
	enum class Kind : quint8 {
		Text,
		// Where it leads says something too: the name of the zone.
		Link,
	};

	// The copy has the name of the file, and the directory is one for all of the user's shells.
	HostFile(QString path, QString directory, Kind kind, QObject* parent = nullptr);

	// One for all workers, null if there is no place for it.
	static HostFile* nameServers();
	static HostFile* timeZone();

	[[nodiscard]] const QString& path() const { return this->mPath; }
	[[nodiscard]] const QString& directory() const { return this->mDirectory; }
	[[nodiscard]] QString copyName() const;
	// Makes the copy as the file is now. False if it cannot be made.
	bool update();

private:
	void follow();

	QString mPath;
	QString mDirectory;
	Kind kind;
	QFileSystemWatcher watcher;
};

} // namespace qs::sandbox
