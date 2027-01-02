#pragma once

#include <qlist.h>
#include <qstring.h>

namespace qs::sandbox {

// What the worker process may still do once it has confined itself. Bubblewrap has already
// given it its own mount, pid, ipc and (without the network grant) network namespaces; this is
// the second layer, applied by the worker's own trusted start-up code before any config loads.
struct Confinement {
	// Readable and executable.
	QList<QString> readPaths;
	// Those of them from which nothing may be run, as the worker may have written it.
	QList<QString> dataPaths;
	// Readable and writable, never executable.
	QList<QString> writePaths;
	// The writable ones where a named pipe can be made: only the worker opens files there. A
	// program outside that opened one would wait on the worker.
	QList<QString> fifoPaths;
	bool network = false;
	// The port on the worker's own loopback that leads to the shell's proxy, 0 for none. It
	// is the one place a worker without the network can connect to.
	int proxyPort = 0;
	// Megabytes of private writable memory, 0 for no limit.
	int memoryLimit = 0;
	// Processes and threads together, 0 for no limit of the worker's own.
	int taskLimit = 0;
};

// True if the syscall filter exists for this architecture and operating system.
[[nodiscard]] bool confinementSupported();

// Limits how many watchers of files the worker has and how much they watch, for its own user
// namespace. The kernel counts both for all of the user's programs together, and they could watch
// nothing any more once it had taken all. Takes the capability that bubblewrap starts it with for
// that, without which, as where AppArmor takes it away, there is no limit.
void limitWatchers();

// The two halves of confining the calling process, for good. Each returns false, with a
// reason, if it could not be applied; the caller must then not go on to load anything.
//
// The first drops all capabilities and the ability to gain privileges, caps memory and applies Landlock, which
// reports its ABI version, 0 when the kernel has none. Landlock only binds the calling
// thread and what it starts afterwards.
[[nodiscard]] bool confineFiles(const Confinement& confinement, int& landlockAbi, QString& error);
// The second installs the syscall filter on every thread.
[[nodiscard]] bool confineSyscalls(const Confinement& confinement, QString& error);

// Number of threads in the process.
[[nodiscard]] int threadCount();

} // namespace qs::sandbox
