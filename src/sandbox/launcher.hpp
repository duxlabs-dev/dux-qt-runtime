#pragma once

#include <qbytearrayview.h>
#include <qlist.h>
#include <qprocess.h>
#include <qstring.h>

#include "program.hpp"

namespace qs::sandbox {

// File descriptors the worker finds its two connections to the shell on.
constexpr int WORKER_CONTROL_FD = 3;
constexpr int WORKER_WAYLAND_FD = 4;
// Where Bubblewrap reads the program the worker starts as.
constexpr int WORKER_PROGRAM_FD = 5;
// Where it finds the socket it hands its outgoing connections to the shell on, if it has one.
constexpr int WORKER_PROXY_FD = 6;
// The application id of a worker's windows that the shell shows inside of itself, by their
// names. A window with another one is the worker's own window among the user's.
constexpr const char* SURFACE_APP_ID = "dux.sandbox.surface";
// Hidden first argument that makes dqr_main run as a worker.
constexpr const char* WORKER_ARGUMENT = "--private-sandbox-worker";

// A file or directory of the host shown read only at another path in the sandbox.
struct LaunchMount {
	QString source;
	QString target;
};

struct LaunchRequest {
	// The QML file the worker runs, as a path in the sandbox.
	QString entry;
	QList<QString> readPaths;
	QList<QString> writePaths;
	QList<LaunchMount> mounts;
	// Cameras the worker can open.
	QList<QString> devicePaths;
	bool network = false;
	// The worker reaches named hosts through the shell, and needs the certificates to know them by.
	bool proxy = false;
	bool softwareRenderer = false;
	// A directory of the host that is the worker's home, empty for one that does not last.
	QString home;
	// The DRM render node the worker renders on, empty to render on the CPU.
	QString renderNode;
	// Megabytes, 0 for no limit.
	int memoryLimit = 0;
	// Programs the shell runs for the worker, as in Sandbox.hostPrograms. Scripts in the sandbox
	// find a stand-in for each that is installed.
	QList<QString> hostPrograms;
};

struct LaunchPlan {
	QString program;
	QList<QString> arguments;
	// What ended up mounted, for the worker's own second layer of confinement.
	QList<QString> readPaths;
	QList<QString> writePaths;
	// The writable ones that hold nothing of the host's.
	QList<QString> fifoPaths;
	// Readable paths from which nothing may be run, as the worker may have written it.
	QList<QString> dataPaths;
	QString runtimeDir;
};

class Launcher {
public:
	// Processes and threads a worker and everything it starts may be, together.
	static constexpr int MAX_TASKS = 256;

	// The program a worker starts as, for the plan's WORKER_PROGRAM_FD.
	[[nodiscard]] static QByteArrayView program();

	// If a command is one the shell is asked for, going by Sandbox.hostPrograms. The worker uses
	// it to choose where to start a program, and the shell to hold the worker to it.
	[[nodiscard]] static bool
	isHostProgram(const QList<QString>& programs, const QList<QString>& command);

	// Empty if sandboxed workers can be started here, otherwise why not.
	[[nodiscard]] static QString unavailableReason();
	// If workers run in a systemd scope, which caps the memory and process count of
	// everything in the sandbox together.
	[[nodiscard]] static bool limitsEnforced();

	// Megabytes for a sandbox that is given this limit, or 0 for no limit. The kernel lets all of
	// the user's programs together wait for only so many files with epoll, and nothing but its
	// memory keeps a sandbox from taking all of these watches. 0 of them if it isn't known.
	[[nodiscard]] static qint64 mostMemory(int limit, quint64 watches);

	// False, with a reason, if the request cannot be confined.
	[[nodiscard]] static bool plan(const LaunchRequest& request, LaunchPlan& plan, QString& error);
};

} // namespace qs::sandbox
