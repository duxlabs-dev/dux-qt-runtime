#pragma once

#include <qlist.h>
#include <qprocess.h>
#include <qstring.h>

namespace qs::sandbox {

// File descriptors the worker finds its two connections to the shell on.
constexpr int WORKER_CONTROL_FD = 3;
constexpr int WORKER_WAYLAND_FD = 4;
// Where it finds the socket it hands its outgoing connections to the shell on, if it has one.
constexpr int WORKER_PROXY_FD = 5;
// The application id of a worker's windows that the shell shows inside of itself, by their
// names. A window with another one is the worker's own window among the user's.
constexpr const char* SURFACE_APP_ID = "dux.sandbox.surface";
// Hidden first argument that makes dqr_main run as a worker.
constexpr const char* WORKER_ARGUMENT = "--private-sandbox-worker";

// Where a shell remembers how it was started, for its workers. Nothing else it starts gets this.
constexpr const char* SELF_COMMAND_ENV = "DQB_SELF_COMMAND";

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
};

struct LaunchPlan {
	QString program;
	QList<QString> arguments;
	// What ended up mounted, for the worker's own second layer of confinement.
	QList<QString> readPaths;
	QList<QString> writePaths;
	// The writable ones that hold nothing of the host's.
	QList<QString> fifoPaths;
	QString runtimeDir;
};

class Launcher {
public:
	// Processes and threads a worker and everything it starts may be, together.
	static constexpr int MAX_TASKS = 256;

	// Remembers how this process reached dqr_main, so a worker can be started the same way.
	static void recordEntry(int argc, char** argv);
	// The command that re-enters dqr_main in a new process, without the worker's own arguments.
	[[nodiscard]] static QList<QString> selfCommand();

	// If a command is one the shell is asked for, going by Sandbox.hostPrograms. The worker uses
	// it to choose where to start a program, and the shell to hold the worker to it.
	[[nodiscard]] static bool
	isHostProgram(const QList<QString>& programs, const QList<QString>& command);

	// Empty if sandboxed workers can be started here, otherwise why not.
	[[nodiscard]] static QString unavailableReason();
	// If workers run in a systemd scope, which caps the memory and process count of
	// everything in the sandbox together.
	[[nodiscard]] static bool limitsEnforced();

	// False, with a reason, if the request cannot be confined.
	[[nodiscard]] static bool plan(const LaunchRequest& request, LaunchPlan& plan, QString& error);
};

} // namespace qs::sandbox
