#include "hostfile.hpp"
#include <cstdio>
#include <utility>

#include <qcoreapplication.h>
#include <qdir.h>
#include <qfile.h>
#include <qfileinfo.h>
#include <qfilesystemwatcher.h>
#include <qlist.h>
#include <qnamespace.h>
#include <qobject.h>
#include <qsavefile.h>
#include <qstandardpaths.h>
#include <qstring.h>
#include <sys/stat.h>
#include <unistd.h>

namespace qs::sandbox {

namespace {
HostFile* ofSystem(const QString& path, const QString& name, HostFile::Kind kind) {
	const auto runtimeDir = QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation);
	if (runtimeDir.isEmpty()) return nullptr;

	auto* file = new HostFile(path, runtimeDir + '/' + name, kind, QCoreApplication::instance());
	if (file->update()) return file;
	delete file;
	return nullptr;
}
} // namespace

HostFile::HostFile(QString path, QString directory, Kind kind, QObject* parent)
    : QObject(parent)
    , mPath(std::move(path))
    , mDirectory(std::move(directory))
    , kind(kind) {
	const auto changed = [this] {
		this->follow();
		this->update();
	};

	QObject::connect(&this->watcher, &QFileSystemWatcher::directoryChanged, this, changed);
	QObject::connect(&this->watcher, &QFileSystemWatcher::fileChanged, this, changed);
	this->follow();
	this->update();
}

HostFile* HostFile::nameServers() {
	static auto* file = ofSystem("/etc/resolv.conf", "dux-sandbox-resolver", Kind::Text);
	return file;
}

HostFile* HostFile::timeZone() {
	static auto* file = ofSystem("/etc/localtime", "dux-sandbox-zone", Kind::Link);
	return file;
}

QString HostFile::copyName() const { return QFileInfo(this->mPath).fileName(); }

// Each directory on the way to it in which a link can lead elsewhere, and the file itself, which can
// be written as it is. All anew, so that none stays that is no longer on the way.
void HostFile::follow() {
	const auto before = this->watcher.directories() + this->watcher.files();
	if (!before.isEmpty()) this->watcher.removePaths(before);

	auto rest = this->mPath.split('/', Qt::SkipEmptyParts);
	QString directory = "/";
	auto links = 0;

	while (!rest.isEmpty()) {
		const auto info = QFileInfo(QDir(directory).filePath(rest.takeFirst()));

		if (info.isSymLink() && links++ < 32) {
			this->watcher.addPath(directory);
			rest = info.symLinkTarget().split('/', Qt::SkipEmptyParts) + rest;
			directory = "/";
		} else if (rest.isEmpty() || !info.isDir()) {
			// It is in this one, or what it is in will be made there.
			this->watcher.addPath(directory);
			break;
		} else {
			directory = info.filePath();
		}
	}

	if (QFileInfo::exists(this->mPath)) this->watcher.addPath(this->mPath);
}

bool HostFile::update() {
	const auto directory = QFile::encodeName(this->mDirectory);
	mkdir(directory.constData(), S_IRWXU);

	// A link could have been made by a worker that can write beside it.
	struct stat status = {};
	if (lstat(directory.constData(), &status) != 0 || !S_ISDIR(status.st_mode)) return false;

	const auto copy = this->mDirectory + '/' + this->copyName();
	const auto info = QFileInfo(this->mPath);

	if (this->kind == Kind::Link && info.isSymLink()) {
		const auto target = info.symLinkTarget();
		if (QFileInfo(copy).isSymLink() && QFileInfo(copy).symLinkTarget() == target) return true;

		const auto made = QStringLiteral("%1/new.%2").arg(this->mDirectory).arg(getpid());
		QFile::remove(made);
		return QFile::link(target, made)
		    && rename(QFile::encodeName(made).constData(), QFile::encodeName(copy).constData()) == 0;
	}

	QFile file(this->mPath);

	if (!file.open(QFile::ReadOnly)) {
		// The zone is UTC then. Without name servers the last ones stay: there is no network either.
		if (this->kind == Kind::Link) QFile::remove(copy);
		return true;
	}

	const auto text = file.readAll();
	// It is saved to where a link leads.
	if (QFileInfo(copy).isSymLink()) QFile::remove(copy);
	QFile old(copy);
	if (old.open(QFile::ReadOnly) && old.readAll() == text) return true;

	QSaveFile saved(copy);
	return saved.open(QFile::WriteOnly) && saved.write(text) == text.size() && saved.commit();
}

} // namespace qs::sandbox
