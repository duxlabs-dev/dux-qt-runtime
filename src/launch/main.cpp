#include "main.hpp"
#include <cerrno>
#include <cstring>

#include <fcntl.h>
#include <qcoreapplication.h>
#include <qdatastream.h>
#include <qdatetime.h>
#include <qdebug.h>
#include <qlogging.h>
#include <qtenvironmentvariables.h>
#include <unistd.h>

#ifdef __GLIBC__
#include <malloc.h>
#endif

#include "../core/instanceinfo.hpp"
#include "../core/logging.hpp"
#include "../core/paths.hpp"
#include "build.hpp"
#include "launch_p.hpp"

#if CRASH_HANDLER
#include "../crash/main.hpp"
#endif

#ifdef QS_SANDBOX
#include "../sandbox/launcher.hpp"
#include "../sandbox/worker.hpp"
#endif

namespace qs::launch {

namespace {

void configureAllocator() {
#ifdef __GLIBC__
	const auto tunables = qgetenv("GLIBC_TUNABLES");
	if (qEnvironmentVariableIsSet("MALLOC_MMAP_THRESHOLD_")
	    || qEnvironmentVariableIsSet("MALLOC_TRIM_THRESHOLD_")
	    || tunables.contains("glibc.malloc.mmap_threshold=")
	    || tunables.contains("glibc.malloc.trim_threshold="))
		return;

	// glibc starts at these values; setting them stops it raising both after large frees.
	// Runs before Qt starts any threads.
	// NOLINTBEGIN(concurrency-mt-unsafe)
	mallopt(M_MMAP_THRESHOLD, 128 * 1024);
	mallopt(M_TRIM_THRESHOLD, 128 * 1024);
	// NOLINTEND(concurrency-mt-unsafe)
#endif
}

#ifdef QS_SANDBOX
// A sandboxed worker confines itself here, before Qt starts and before any config is read.
int runSandboxWorker(int argc, char** argv) {
	QString entry;
	if (const auto code = qs::sandbox::prepareWorker(argc, argv, entry); code != 0) return code;

	LogManager::init(false, false, true, QtWarningMsg, "");
	return launch({.configPath = entry, .sandboxWorker = true}, argv);
}
#endif

void checkCrashRelaunch(char** argv) {
#if CRASH_HANDLER
	auto lastInfoFdStr = qEnvironmentVariable("__QUICKSHELL_CRASH_INFO_FD");
	auto dumpPid = qEnvironmentVariable("__QUICKSHELL_CRASH_DUMP_PID").toInt();

	if (!lastInfoFdStr.isEmpty()) {
		auto lastInfoFd = lastInfoFdStr.toInt();

		RelaunchInfo info;

		{
			QFile file;
			if (!file.open(lastInfoFd, QFile::ReadOnly, QFile::AutoCloseHandle)) {
				qFatal() << "Failed to open crash info fd. Cannot restart.";
			}

			file.seek(0);

			auto ds = QDataStream(&file);
			ds >> info;
		}

		qunsetenv("__QUICKSHELL_CRASH_INFO_FD");
		qunsetenv("__QUICKSHELL_CRASH_DUMP_PID");
		qunsetenv("__QUICKSHELL_CRASH_SIGNAL");

		LogManager::init(
		    !info.noColor,
		    info.timestamp,
		    info.sparseLogsOnly,
		    info.defaultLogLevel,
		    info.logRules
		);

		qCritical().nospace() << "Quickshell has crashed under pid " << dumpPid
		                      << " (Coredumps will be available under that pid.)";

		qCritical() << "Further crash information is stored under"
		            << QsPaths::crashDir(info.instance.instanceId).path();

		if (info.instance.launchTime.msecsTo(QDateTime::currentDateTime()) < 10000) {
			qCritical() << "Quickshell crashed within 10 seconds of launching. Not restarting to avoid "
			               "a crash loop.";
			exit(-1); // NOLINT
		} else {
			qCritical() << "Quickshell has been restarted.";

			launch({.configPath = info.instance.configPath}, argv);
		}
	}
#endif
}

} // namespace

int DAEMON_PIPE = -1; // NOLINT

void exitDaemon(int code) {
	if (DAEMON_PIPE == -1) return;

	if (write(DAEMON_PIPE, &code, sizeof(int)) == -1) {
		qCritical().nospace() << "Failed to write daemon exit command with error code " << errno << ": "
		                      << qt_error_string();
	}

	close(DAEMON_PIPE);

	auto fd = open("/dev/null", O_RDWR);
	if (fd == -1) {
		qCritical().nospace() << "Failed to open /dev/null for daemon stdio" << errno << ": "
		                      << qt_error_string();
		return;
	}

	if (dup2(fd, STDIN_FILENO) != STDIN_FILENO) { // NOLINT
		qCritical().nospace() << "Failed to set daemon stdin to /dev/null" << errno << ": "
		                      << qt_error_string();
	}

	if (dup2(fd, STDOUT_FILENO) != STDOUT_FILENO) { // NOLINT
		qCritical().nospace() << "Failed to set daemon stdout to /dev/null" << errno << ": "
		                      << qt_error_string();
	}

	if (dup2(fd, STDERR_FILENO) != STDERR_FILENO) { // NOLINT
		qCritical().nospace() << "Failed to set daemon stderr to /dev/null" << errno << ": "
		                      << qt_error_string();
	}

	close(fd);
}

int main(int argc, char** argv) {
	configureAllocator();
	QCoreApplication::setApplicationName("quickshell");
	QCoreApplication::setApplicationVersion(QS_VERSION);

#ifdef QS_SANDBOX
	if (argc >= 2 && strcmp(argv[1], qs::sandbox::WORKER_ARGUMENT) == 0) { // NOLINT
		return runSandboxWorker(argc, argv);
	}

	qs::sandbox::Launcher::recordEntry(argc, argv);
#endif

#if CRASH_HANDLER
	qsCheckCrash(argc, argv);
#endif

	checkCrashRelaunch(argv);
	auto code = runCommand(argc, argv);

	exitDaemon(code);
	return code;
}

} // namespace qs::launch
