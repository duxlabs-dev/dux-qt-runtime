#pragma once

#include <memory>

#include <qlist.h>
#include <qstring.h>
#include <qtclasshelpermacros.h>
#include <qtemporarydir.h>
#include <qtypes.h>
#include <qvariant.h>

namespace qs::sandbox {

// The file system as a running worker sees it, for the shell to open files in.
class WorkerRoot {
public:
	enum class Mode : quint8 {
		Read,
		Write,
		// The directory that the file is in or will be in.
		Directory,
	};

	WorkerRoot() = default;
	~WorkerRoot() { this->close(); }
	Q_DISABLE_COPY_MOVE(WorkerRoot);

	// Takes the root of the sandbox that this process, a child of ours, is the outer Bubblewrap
	// of. Only once the worker runs: before that it can still be the host's.
	void take(qint64 bwrap);
	void close();

	// A descriptor of what a path leads to for the worker, or -1. Links lead to what they do in
	// the sandbox, and never out of it.
	[[nodiscard]] int open(const QString& path, Mode mode, QString& error) const;

private:
	int fd = -1;
};

// The files of a worker that one program of the shell's is given.
class WorkerFiles {
public:
	~WorkerFiles();
	Q_DISABLE_COPY_MOVE(WorkerFiles);

	// Opens each of `files`, as in SandboxRequest::spawn(), and puts a path the program can open
	// into the command. Null, with a reason, if one of them cannot be had.
	static std::shared_ptr<WorkerFiles>
	open(const WorkerRoot& root, const QVariantList& files, QList<QString>& command, QString& error);

	// What the program has to inherit, by the same numbers.
	[[nodiscard]] const QList<int>& descriptors() const { return this->fds; }
	// Once the program has them.
	void closeDescriptors();
	// Keeps the paths when this goes, for a program that outlives it.
	void keep() { this->dir.setAutoRemove(false); }
	void remove() { this->dir.remove(); }

private:
	WorkerFiles();

	QList<int> fds;
	QTemporaryDir dir;
};

} // namespace qs::sandbox
