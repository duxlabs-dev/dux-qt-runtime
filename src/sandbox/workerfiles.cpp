#include "workerfiles.hpp"
#include <cerrno>
#include <cstdint>
#include <memory>
#include <utility>

#include <fcntl.h>
#include <linux/magic.h>
#include <qbytearray.h>
#include <qcontainerfwd.h>
#include <qdir.h>
#include <qfile.h>
#include <qlist.h>
#include <qlogging.h>
#include <qstandardpaths.h>
#include <qstring.h>
#include <qtypes.h>
#include <qvariant.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <sys/syscall.h> // NOLINT(misc-include-cleaner)
#include <sys/types.h>
#include <unistd.h>

namespace qs::sandbox {

namespace {
constexpr qsizetype MAX_FILES = 16;

// openat2, spelled out so the build does not depend on how new the headers are.
constexpr int SYS_OPENAT2 = 437;
constexpr uint64_t NO_MAGIC_LINKS = 0x02;
constexpr uint64_t IN_ROOT = 0x10;

struct OpenHow {
	uint64_t flags;
	uint64_t mode;
	uint64_t resolve;
};

// NOLINTBEGIN(cppcoreguidelines-pro-type-vararg)
int openIn(int root, const QByteArray& path, int flags, mode_t mode = 0) {
	OpenHow how = {
	    .flags = static_cast<uint64_t>(flags | O_CLOEXEC),
	    .mode = mode,
	    .resolve = NO_MAGIC_LINKS | IN_ROOT,
	};

	return static_cast<int>(syscall(SYS_OPENAT2, root, path.constData(), &how, sizeof(how)));
}

// The same file again, with rights to what is in it.
int reopen(int fd, int flags) {
	const auto path = "/proc/self/fd/" + QByteArray::number(fd);
	return ::open(path.constData(), flags | O_NONBLOCK | O_CLOEXEC);
}

QByteArray readIn(int dir, const char* name) {
	QFile file;
	const auto fd = openat(dir, name, O_RDONLY | O_CLOEXEC);
	if (fd == -1 || !file.open(fd, QFile::ReadOnly, QFile::AutoCloseHandle)) return {};
	return file.readAll();
}
} // namespace

void WorkerRoot::take(qint64 bwrap) {
	this->close();

	const auto parent = QByteArray::number(bwrap);
	const auto children = readIn(AT_FDCWD, ("/proc/" + parent + "/task/" + parent + "/children"));
	const auto child = children.left(children.indexOf(' '));
	if (child.isEmpty()) return;

	// This directory stays that process's, whoever gets its number later.
	const auto process = ::open(("/proc/" + child).constData(), O_PATH | O_DIRECTORY | O_CLOEXEC);
	if (process == -1) return;
	const auto root = openat(process, "root", O_PATH | O_DIRECTORY | O_CLOEXEC);
	const auto ours = readIn(process, "status").contains("\nPPid:\t" + parent + '\n');
	::close(process);
	if (root == -1) return;

	struct stat inside = {};
	struct stat host = {};
	const auto known = fstat(root, &inside) == 0 && stat("/", &host) == 0;

	if (ours && known && (inside.st_dev != host.st_dev || inside.st_ino != host.st_ino)) {
		this->fd = root;
	} else ::close(root);
}

void WorkerRoot::close() {
	if (this->fd != -1) ::close(this->fd);
	this->fd = -1;
}

int WorkerRoot::open(const QString& path, Mode mode, QString& error) const {
	const auto name = QFile::encodeName(path);
	const auto fail = [&](const QString& reason) {
		error = QStringLiteral("%1: %2").arg(path, reason);
		return -1;
	};

	if (this->fd == -1) return fail(QStringLiteral("the worker's files cannot be reached"));

	const auto isDirectory = mode == Mode::Directory;
	// Without opening it: a pipe or a device can do something when it is.
	const auto found = openIn(this->fd, name, O_PATH | (isDirectory ? O_DIRECTORY : 0));

	if (found == -1) {
		if (errno != ENOENT || mode != Mode::Write) return fail(qt_error_string(errno));
		const auto made = openIn(this->fd, name, O_WRONLY | O_CREAT | O_EXCL | O_NONBLOCK, 0600);
		return made == -1 ? fail(qt_error_string(errno)) : made;
	}

	struct stat info = {};
	struct statfs system = {};
	const auto known = fstat(found, &info) == 0 && fstatfs(found, &system) == 0;
	const auto isPlain = isDirectory || S_ISREG(info.st_mode);

	// The kernel's own files, which the worker is kept from by more than what it can see.
	if (!known || !isPlain || system.f_type == PROC_SUPER_MAGIC || system.f_type == SYSFS_MAGIC) {
		::close(found);
		return fail(QStringLiteral("not a regular file"));
	}

	if (isDirectory) return found;
	const auto opened = reopen(found, mode == Mode::Read ? O_RDONLY : O_WRONLY);
	const auto openError = errno;
	::close(found);
	return opened == -1 ? fail(qt_error_string(openError)) : opened;
}
// NOLINTEND(cppcoreguidelines-pro-type-vararg)

WorkerFiles::WorkerFiles()
    : dir(QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation) + "/dux-files-XXXXXX") {
}

WorkerFiles::~WorkerFiles() { this->closeDescriptors(); }

void WorkerFiles::closeDescriptors() {
	for (const auto fd: std::as_const(this->fds)) ::close(fd);
	this->fds.clear();
}

std::shared_ptr<WorkerFiles> WorkerFiles::open(
    const WorkerRoot& root,
    const QVariantList& files,
    QList<QString>& command,
    QString& error
) {
	std::shared_ptr<WorkerFiles> opened(new WorkerFiles());

	if (!opened->dir.isValid() || files.size() > MAX_FILES) {
		error = files.size() > MAX_FILES ? QStringLiteral("too many files for one program")
		                                 : QStringLiteral("no place for the program's files");
		return nullptr;
	}

	QList<int> replaced;

	for (const auto& entry: files) {
		const auto file = entry.toMap();
		auto hasArgument = false;
		auto hasStart = false;
		const auto argument = file.value("arg").toInt(&hasArgument);
		const auto from = file.value("from", 0).toInt(&hasStart);
		const auto mode = file.value("mode").toString();

		if (!hasArgument || !hasStart || argument < 1 || argument >= command.size() || from < 0
		    || from >= command.at(argument).size() || replaced.contains(argument)
		    || (mode != "read" && mode != "write" && mode != "path"))
		{
			error = QStringLiteral("not a file of the command");
			return nullptr;
		}

		const auto path = command.at(argument).sliced(from);
		const auto slash = path.lastIndexOf('/') + 1;
		const auto name = path.sliced(slash);

		if (!path.startsWith('/') || path.contains(QChar(0)) || name.isEmpty() || name == "."
		    || name == "..")
		{
			error = QStringLiteral("not an absolute path to a file: %1").arg(path);
			return nullptr;
		}

		const auto inDirectory = mode == "path";
		const auto kind = inDirectory    ? WorkerRoot::Mode::Directory
		                : mode == "read" ? WorkerRoot::Mode::Read
		                                 : WorkerRoot::Mode::Write;
		const auto fd = root.open(inDirectory ? path.first(slash) : path, kind, error);
		if (fd == -1) return nullptr;
		opened->fds.append(fd);

		const auto target = QStringLiteral("/proc/self/fd/%1").arg(fd);
		QString place;

		if (inDirectory) {
			// The program would follow it to the host's file of that name.
			struct stat info = {};
			const auto exists =
			    fstatat(fd, QFile::encodeName(name).constData(), &info, AT_SYMLINK_NOFOLLOW) == 0;

			if (exists && S_ISLNK(info.st_mode)) {
				error = QStringLiteral("%1: is a link").arg(path);
				return nullptr;
			}

			place = target + '/' + name;
		} else {
			// By its own name, as programs go by the end of it.
			const auto directory = opened->dir.filePath(QString::number(replaced.size()));
			place = directory + '/' + name;

			if (!QDir().mkdir(directory) || !QFile::link(target, place)) {
				error = QStringLiteral("no place for the program's files");
				return nullptr;
			}
		}

		command[argument] = command.at(argument).first(from) + place;
		replaced.append(argument);
	}

	return opened;
}

} // namespace qs::sandbox
