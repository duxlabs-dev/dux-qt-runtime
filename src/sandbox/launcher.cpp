#include "launcher.hpp"
#include <algorithm>

#include <dlfcn.h>
#include <qbytearray.h>
#include <qchar.h>
#include <qcoreapplication.h>
#include <qdir.h>
#include <qfile.h>
#include <qfileinfo.h>
#include <qlibraryinfo.h>
#include <qlist.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qnamespace.h>
#include <qprocess.h>
#include <qstandardpaths.h>
#include <qstring.h>
#include <qtenvironmentvariables.h>
#include <sys/stat.h>
#include <sys/sysmacros.h>
#include <unistd.h>

#include "../core/common.hpp"
#include "../core/logcat.hpp"
#include "confine.hpp"

namespace qs::sandbox {

namespace {
QS_LOGGING_CATEGORY(logLauncher, "quickshell.sandbox.launcher", QtWarningMsg);

constexpr QChar ARGUMENT_SEPARATOR = QChar(0x1f);

QString libraryPath() {
	Dl_info info;
	// Any symbol of this library does.
	if (dladdr(reinterpret_cast<void*>(&Launcher::recordEntry), &info) == 0
	    || !info.dli_fname) { // NOLINT
		return {};
	}

	// As it was loaded: the loader looks for the soname, which is a link to the real file.
	return QFileInfo(QFile::decodeName(info.dli_fname)).absoluteFilePath();
}

bool validPath(const QString& path) {
	return path.startsWith('/') && !path.contains(QChar(0)) && QDir::cleanPath(path) == path;
}

bool isBeneath(const QString& inner, const QString& parent) {
	if (parent == "/") return true;
	return inner == parent || inner.startsWith(parent + '/');
}

// If no part of `inner` below `parent`, which it is beneath, is a link. A worker that can write
// to `parent` could have put one there in an earlier run, and Bubblewrap follows it.
bool hasNoLinks(const QString& inner, const QString& parent) {
	auto current = parent;

	for (const auto& part: inner.sliced(parent.size()).split('/', Qt::SkipEmptyParts)) {
		current += (current.endsWith('/') ? "" : "/") + part;
		if (QFileInfo(current).isSymLink()) return false;
	}

	return true;
}

struct Mount {
	QString path;
	bool writable = false;
};

class Mounts {
public:
	[[nodiscard]] bool covers(const QString& path) const {
		return std::ranges::any_of(this->mounts, [&](const Mount& mount) {
			return isBeneath(path, mount.path);
		});
	}

	// Skips what an earlier read only mount already shows.
	void read(const QString& path) {
		if (path.isEmpty() || !QFileInfo::exists(path)) return;

		const auto covered = std::ranges::any_of(this->mounts, [&](const Mount& mount) {
			return !mount.writable && isBeneath(path, mount.path);
		});

		if (!covered) this->mounts.append({.path = path, .writable = false});
	}

	void write(const QString& path) { this->mounts.append({.path = path, .writable = true}); }

	QList<Mount> mounts;
};

// The nodes NVIDIA's driver talks to for the GPU at a PCI address: its own, not another GPU's.
QList<QString> nvidiaDevices(const QString& pciAddress) {
	QList<QString> devices = {"/dev/nvidiactl", "/dev/nvidia-uvm", "/dev/nvidia-uvm-tools"};

	auto information = QFile("/proc/driver/nvidia/gpus/" + pciAddress + "/information");
	if (information.open(QFile::ReadOnly)) {
		for (const auto& line: information.readAll().split('\n')) {
			if (!line.startsWith("Device Minor:")) continue;
			devices.append("/dev/nvidia" + QString::fromLatin1(line.sliced(13).trimmed()));
		}
	}

	devices.removeIf([](const QString& device) { return !QFileInfo::exists(device); });
	return devices;
}

// Outcome of starting an empty sandbox once, which finds a kernel or policy that denies
// unprivileged user namespaces before a plugin is blamed for it.
QString probe(const QString& bwrap) {
	QProcess process;
	process.setProcessChannelMode(QProcess::MergedChannels);
	process.setStandardInputFile(QProcess::nullDevice());

	// With every kind of option the real sandbox uses, so one too old for any of them is found.
	process.start(
	    bwrap,
	    {
	        "--unshare-user",
	        "--unshare-pid",
	        "--unshare-ipc",
	        "--unshare-net",
	        "--ro-bind",
	        "/",
	        "/",
	        "--proc",
	        "/proc",
	        "--dev",
	        "/dev",
	        "--size",
	        "65536",
	        "--tmpfs",
	        "/tmp",
	        "--",
	        "/proc/self/exe",
	        "--version",
	    }
	);

	if (!process.waitForFinished(5000)) {
		process.kill();
		process.waitForFinished(1000);
		return QStringLiteral("bubblewrap did not start a test sandbox in time");
	}

	if (process.exitStatus() == QProcess::NormalExit && process.exitCode() == 0) return {};

	const auto output = QString::fromLocal8Bit(process.readAll()).trimmed();
	return QStringLiteral("bubblewrap cannot create a sandbox here: %1").arg(output);
}
// What a worker can put in memory through files, in bytes.
constexpr const char* TMP_SIZE = "67108864";
constexpr const char* RUNTIME_SIZE = "16777216";
constexpr const char* RUNTIME_DIR = "/run/sandbox";
constexpr const char* HOME_SIZE = "33554432";
constexpr const char* SHM_SIZE = "16777216";
// Processes and threads in one sandbox.

// If a transient scope can be made in the user's systemd, which is what can limit a sandbox
// as a whole.
bool probeScope(const QString& systemdRun) {
	QProcess process;
	process.setProcessChannelMode(QProcess::MergedChannels);
	process.setStandardInputFile(QProcess::nullDevice());

	process.start(
	    systemdRun,
	    {
	        "--user",
	        "--scope",
	        "--quiet",
	        "--collect",
	        "-p",
	        "MemoryMax=64M",
	        "-p",
	        "TasksMax=16",
	        "--",
	        "true",
	    }
	);

	if (!process.waitForFinished(5000)) {
		process.kill();
		process.waitForFinished(1000);
		return false;
	}

	return process.exitStatus() == QProcess::NormalExit && process.exitCode() == 0;
}
} // namespace

bool Launcher::limitsEnforced() {
	static const auto enforced = [] {
		const auto systemdRun = QStandardPaths::findExecutable("systemd-run");
		return !systemdRun.isEmpty() && probeScope(systemdRun);
	}();

	return enforced;
}

void Launcher::recordEntry(int argc, char** argv) {
	if (qEnvironmentVariableIsSet(SELF_COMMAND_ENV)) return;

	QList<QByteArray> real;
	auto cmdline = QFile("/proc/self/cmdline");
	if (cmdline.open(QFile::ReadOnly)) {
		real = cmdline.readAll().split('\0');
		if (!real.isEmpty() && real.last().isEmpty()) real.removeLast();
	}

	QList<QByteArray> passed;
	for (auto i = 1; i < argc; i++) passed.append(QByteArray(argv[i])); // NOLINT

	// Whatever the process was given before the arguments that reached dqr_main is how its
	// wrapper routes a command line here, `qs` for dms.
	QList<QString> prefix;
	if (real.size() > passed.size() && real.mid(real.size() - passed.size()) == passed) {
		for (const auto& encoded: real.mid(1, real.size() - passed.size() - 1)) {
			auto argument = QFile::decodeName(encoded);

			// The script of an interpreter, which the worker looks for from another directory.
			const auto isPath = argument.contains('/') || argument.contains('.');
			if (isPath && QFileInfo(argument).isFile()) {
				argument = QFileInfo(argument).absoluteFilePath();
			}

			prefix.append(argument);
		}
	}

	qputenv(SELF_COMMAND_ENV, prefix.join(ARGUMENT_SEPARATOR).toLocal8Bit());
}

QList<QString> Launcher::selfCommand() {
	QList<QString> command = {QCoreApplication::applicationFilePath()};
	const auto prefix = qEnvironmentVariable(SELF_COMMAND_ENV);
	if (!prefix.isEmpty()) command += prefix.split(ARGUMENT_SEPARATOR);
	return command;
}

bool Launcher::isHostProgram(const QList<QString>& programs, const QList<QString>& command) {
	if (programs.isEmpty()) return true;
	if (command.isEmpty()) return false;

	// A file anywhere else is the plugin's own, whatever its name, and runs in the sandbox.
	static const auto systemDirs = QList<QString> {"", "/usr/bin/", "/bin/", "/usr/local/bin/"};
	const auto& program = command.first();
	const auto name = program.lastIndexOf('/') + 1;
	return systemDirs.contains(program.first(name)) && programs.contains(program.sliced(name));
}

QString Launcher::unavailableReason() {
	static const auto reason = [] {
#ifndef __linux__
		return QStringLiteral("sandboxed workers are only implemented for Linux");
#else
		if (!confinementSupported()) {
			return QStringLiteral("sandboxed workers are not implemented for this architecture");
		}

		const auto bwrap = QStandardPaths::findExecutable("bwrap");
		if (bwrap.isEmpty()) return QStringLiteral("bubblewrap (bwrap) is not installed");

		return probe(bwrap);
#endif
	}();

	return reason;
}

bool Launcher::plan(const LaunchRequest& request, LaunchPlan& plan, QString& error) {
	const auto reason = unavailableReason();
	if (!reason.isEmpty()) {
		error = reason;
		return false;
	}

	for (const auto& mount: request.mounts) {
		if (!validPath(mount.source) || !validPath(mount.target) || mount.target == "/") {
			error =
			    QStringLiteral("not a clean absolute path: %1").arg(mount.source + " -> " + mount.target);
			return false;
		}

		if (!QFileInfo::exists(mount.source)) {
			error = QStringLiteral("mount source does not exist: %1").arg(mount.source);
			return false;
		}
	}

	// The entry may be something only the sandbox has at that path.
	auto entryOnHost = request.entry;
	auto entryMounted = false;

	for (const auto& mount: request.mounts) {
		if (!isBeneath(request.entry, mount.target)) continue;
		entryOnHost = mount.source + request.entry.mid(mount.target.size());
		entryMounted = true;
	}

	const auto entry = QFileInfo(entryOnHost);
	if (!validPath(request.entry) || !entry.isFile()) {
		error = QStringLiteral("entry is not an absolute path to a file: %1").arg(request.entry);
		return false;
	}

	for (const auto& path: request.readPaths + request.writePaths) {
		if (!validPath(path)) {
			error = QStringLiteral("not a clean absolute path: %1").arg(path);
			return false;
		}
	}

	if (!request.home.isEmpty() && (!validPath(request.home) || !QFileInfo(request.home).isDir())) {
		error = QStringLiteral("home is not an existing directory: %1").arg(request.home);
		return false;
	}

	for (const auto& path: request.writePaths) {
		if (path == "/" || !QFileInfo(path).isDir()) {
			error = QStringLiteral("writable path is not an existing directory: %1").arg(path);
			return false;
		}
	}

	// A home of the worker's own at the real path, so fontconfig's caches and the paths the
	// shell passes mean the same on both sides. Only fonts and icons are shown from the real one.
	auto home = QDir::cleanPath(QDir::homePath());
	if (!validPath(home) || home == "/") home = "/tmp/home";

	// What a worker may replace with a link before the next launch. One that may write all of the
	// user's home reaches whatever a link of its would lead to anyway.
	const auto writesHome = std::ranges::any_of(request.writePaths, [&](const QString& path) {
		return isBeneath(home, path);
	});

	auto hostWritable = writesHome ? QList<QString>() : request.writePaths;
	if (!request.home.isEmpty()) hostWritable.append(request.home);

	// Why `source` cannot be shown at `target`, empty if it can.
	const auto refusal = [&](const QString& source, const QString& target) {
		for (const auto& path: hostWritable) {
			if (source == path || !isBeneath(source, path)) continue;
			const auto info = QFileInfo(source);

			if (!hasNoLinks(source, path) || (!info.isFile() && !info.isDir())) {
				return QStringLiteral(
				           "%1 is inside %2, which the worker can write, and is a link or missing"
				)
				    .arg(source, path);
			}
		}

		// Where it goes can be a link as well. A path inside a granted one was looked at above,
		// as the two are the same there.
		if (!request.home.isEmpty() && target != home && isBeneath(target, home)) {
			const auto place = request.home + target.sliced(home.size());

			if (!hasNoLinks(place, request.home)) {
				return QStringLiteral("the place for %1 in the worker's home is a link: %2")
				    .arg(target, place);
			}
		}

		return QString();
	};

	auto asked = request.mounts;
	if (!request.home.isEmpty()) asked.append({.source = request.home, .target = home});

	for (const auto& path: request.readPaths + request.writePaths) {
		asked.append({.source = path, .target = path});
	}

	for (const auto& mount: asked) {
		error = refusal(mount.source, mount.target);
		if (!error.isEmpty()) return false;
	}

	QList<QString> args = {
	    "--unshare-user",
	    "--unshare-pid",
	    "--unshare-ipc",
	    "--unshare-uts",
	    "--unshare-cgroup-try",
	    "--die-with-parent",
	    "--new-session",
	    "--hostname",
	    "sandbox",
	    "--chdir",
	    "/",
	};

	if (!request.network) args.append("--unshare-net");
	if (geteuid() == 0) args.append({"--cap-drop", "ALL"});

	// Files in a tmpfs are memory, so each has a size.
	args.append({"--proc", "/proc", "--dev", "/dev"});
	args.append({"--size", SHM_SIZE, "--tmpfs", "/dev/shm"});
	args.append({"--size", TMP_SIZE, "--tmpfs", "/tmp"});
	// The worker's own runtime directory. Not under /tmp, which a host can share with it.
	args.append({"--size", RUNTIME_SIZE, "--tmpfs", RUNTIME_DIR});

	// The GPU the shell draws with, and only what a driver needs to know it by: the render
	// node, never the mode setting one, and that device's own corner of sysfs.
	if (!request.renderNode.isEmpty()) {
		args.append({"--dev-bind", request.renderNode, request.renderNode});

		struct stat node = {};
		if (stat(QFile::encodeName(request.renderNode).constData(), &node) == 0) {
			const auto link =
			    QStringLiteral("/sys/dev/char/%1:%2").arg(major(node.st_rdev)).arg(minor(node.st_rdev));
			const auto drmDir = QFileInfo(link).canonicalFilePath();
			const auto deviceDir = QFileInfo(drmDir + "/device").canonicalFilePath();

			if (!drmDir.isEmpty() && deviceDir.startsWith("/sys/devices/")) {
				args.append({"--ro-bind", deviceDir, deviceDir});
				args.append({"--symlink", drmDir, link});
				plan.readPaths.append(deviceDir);

				// NVIDIA's driver gives up on Wayland unless the device's mode setting node is
				// there to stat. It does not open it, so what is there is not the node.
				if (QFileInfo(deviceDir + "/driver").symLinkTarget().endsWith("/nvidia")) {
					const auto cards = QDir(deviceDir + "/drm").entryList({"card*"}, QDir::Dirs);
					for (const auto& card: cards) {
						args.append({"--ro-bind", "/dev/null", "/dev/dri/" + card});
					}

					for (const auto& device: nvidiaDevices(QFileInfo(deviceDir).fileName())) {
						args.append({"--dev-bind", device, device});
					}

					// It asks the kernel module if it is loaded before it does anything.
					if (QFileInfo::exists("/sys/module/nvidia")) {
						args.append({"--ro-bind", "/sys/module/nvidia", "/sys/module/nvidia"});
						plan.readPaths.append("/sys/module/nvidia");
					}
				}
			}
		}
	}

	// The system the worker runs on is the host's, read only. Nothing of /home, /run, /var or
	// the rest of /etc comes along.
	Mounts mounts;
	mounts.read("/usr");

	for (const auto* path: {"/bin", "/sbin", "/lib", "/lib64", "/lib32", "/libx32"}) {
		const auto info = QFileInfo(path);

		if (info.isSymLink()) args.append({"--symlink", info.symLinkTarget(), path});
		else mounts.read(path);
	}

	for (const auto* path:
	     {
	         "/etc/fonts",
	         "/etc/ld.so.cache",
	         "/etc/ld.so.conf",
	         "/etc/ld.so.conf.d",
	         "/etc/alternatives",
	         "/etc/glvnd",
	         "/etc/drirc",
	         "/etc/static",
	         "/nix/store",
	         "/gnu/store",
	         "/run/current-system",
	         "/run/opengl-driver",
	         "/var/cache/fontconfig",
	     })
	{
		mounts.read(path);
	}

	// Certificates, for a worker that makes TLS connections of its own.
	if (request.network || request.proxy) {
		for (const auto* path: {"/etc/ssl", "/etc/pki", "/etc/ca-certificates", "/etc/crypto-policies"})
		{
			mounts.read(path);
		}
	}

	if (request.network) {
		for (const auto* path:
		     {
		         "/etc/resolv.conf",
		         "/etc/hosts",
		         "/etc/nsswitch.conf",
		         "/etc/host.conf",
		         "/etc/gai.conf",
		         "/etc/services",
		         "/etc/protocols",
		     })
		{
			mounts.read(path);
		}
	}

	// Qt reads the zone's name from where the link points.
	const auto localtime = QFileInfo("/etc/localtime");
	if (localtime.isSymLink())
		args.append({"--symlink", localtime.symLinkTarget(), "/etc/localtime"});
	else mounts.read("/etc/localtime");

	QList<QString> writable = {"/tmp", "/dev/shm", RUNTIME_DIR, home};
	if (request.home.isEmpty()) args.append({"--size", HOME_SIZE, "--tmpfs", home});
	else args.append({"--bind", request.home, home});

	for (const auto* path:
	     {
	         ".fonts",
	         ".local/share/fonts",
	         ".config/fontconfig",
	         ".cache/fontconfig",
	         ".icons",
	         ".local/share/icons",
	         ".nix-profile",
	     })
	{
		mounts.read(home + '/' + path);
	}

	// The shell may have replaced the user's font configuration with one that includes it.
	for (const auto& path:
	     {
	         qEnvironmentVariable("FONTCONFIG_FILE"),
	         Common::INITIAL_ENVIRONMENT.value("FONTCONFIG_FILE"),
	     })
	{
		if (validPath(path) && QFileInfo(path).isFile()) mounts.read(path);
	}

	// A Qt outside of the system directories, and the program itself.
	for (const auto location:
	     {
	         QLibraryInfo::PrefixPath,
	         QLibraryInfo::LibrariesPath,
	         QLibraryInfo::PluginsPath,
	         QLibraryInfo::QmlImportsPath,
	     })
	{
		mounts.read(QLibraryInfo::path(location));
	}

	auto command = selfCommand();
	mounts.read(command.first());

	// The script, if an interpreter loaded the library.
	for (const auto& argument: command.sliced(1)) {
		if (!validPath(argument) || !QFileInfo(argument).isFile()) continue;
		mounts.read(argument);
		break;
	}

	// The directory, not the file: a host that carries the library inside itself unpacks it
	// next to a marker and looks for both before it loads it again in the worker.
	mounts.read(QFileInfo(libraryPath()).absolutePath());
	if (!entryMounted) mounts.read(entry.absolutePath());

	// None of these was asked for, so one the worker may have replaced is left out.
	mounts.mounts.removeIf([&](const Mount& mount) {
		return !refusal(mount.path, mount.path).isEmpty();
	});

	// Deeper paths later, so a grant inside another is not hidden by it.
	QList<Mount> granted;
	for (const auto& path: request.readPaths) granted.append({.path = path, .writable = false});
	for (const auto& path: request.writePaths) granted.append({.path = path, .writable = true});

	std::ranges::stable_sort(granted, [](const Mount& a, const Mount& b) {
		return a.path.size() < b.path.size();
	});

	for (const auto& mount: granted) {
		if (mount.writable) mounts.write(mount.path);
		else if (QFileInfo::exists(mount.path)) mounts.mounts.append(mount);
		else qCDebug(logLauncher) << "Readable path does not exist, leaving it out:" << mount.path;
	}

	for (const auto& mount: mounts.mounts) {
		args.append({mount.writable ? "--bind" : "--ro-bind", mount.path, mount.path});
		if (mount.writable) writable.append(mount.path);
		else plan.readPaths.append(mount.path);
	}

	for (const auto& mount: request.mounts) {
		// Bubblewrap can only make the place for it where the sandbox's own file system is,
		// not inside something of the host's.
		const auto inside = std::ranges::any_of(mounts.mounts, [&](const Mount& other) {
			return isBeneath(mount.target, other.path) || isBeneath(other.path, mount.target);
		});

		if (inside) {
			error =
			    QStringLiteral("mount target overlaps another path of the sandbox: %1").arg(mount.target);
			return false;
		}

		args.append({"--ro-bind", mount.source, mount.target});
		plan.readPaths.append(mount.target);

		// A file lands in a directory Bubblewrap makes for it, which the worker has to be able
		// to list: a module is found by what its directory holds.
		if (QFileInfo(mount.source).isFile()) {
			const auto directory = mount.target.left(mount.target.lastIndexOf('/'));

			// One the worker can write to can be listed already, and nothing in it may be run.
			const auto covered = plan.readPaths.contains(directory)
			                  || std::ranges::any_of(writable, [&](const QString& path) {
				                     return isBeneath(directory, path);
			                     });

			if (!directory.isEmpty() && !covered) plan.readPaths.append(directory);
		}
	}

	plan.writePaths = writable;

	// A right to a directory reaches what is mounted beneath it.
	auto shared = request.writePaths;
	if (!request.home.isEmpty()) shared.append(home);

	for (const auto& path: writable) {
		const auto holdsShared =
		    std::ranges::any_of(shared, [&](const QString& other) { return isBeneath(other, path); });

		if (!holdsShared) plan.fifoPaths.append(path);
	}

	plan.runtimeDir = RUNTIME_DIR;

	// Bubblewrap stays in the sandbox as pid 1, and what it was started with can be read there
	// from /proc. systemd-run needs the real environment, so it is dropped in between.
	const auto bwrap = QStandardPaths::findExecutable("bwrap");
	plan.program = QStandardPaths::findExecutable("env");

	if (bwrap.isEmpty() || plan.program.isEmpty()) {
		error = QStringLiteral("%1 is not installed").arg(bwrap.isEmpty() ? "bwrap" : "env");
		return false;
	}

	// The worker starts from an empty environment: no session bus address, no compositor
	// socket, no tokens.
	const auto host = QProcessEnvironment::systemEnvironment();
	QList<QString> env = {"--clearenv"};
	const auto setenv = [&](const QString& name, const QString& value) {
		env.append({"--setenv", name, value});
	};

	for (const auto* name:
	     {
	         "PATH",
	         "LANG",
	         "LANGUAGE",
	         "LC_ALL",
	         "LC_CTYPE",
	         "LC_NUMERIC",
	         "LC_TIME",
	         "LC_COLLATE",
	         "LC_MONETARY",
	         "LC_MESSAGES",
	         "LC_MEASUREMENT",
	         "TZ",
	         "NO_COLOR",
	         "LD_LIBRARY_PATH",
	         "QT_PLUGIN_PATH",
	         "QML_IMPORT_PATH",
	         "QML2_IMPORT_PATH",
	         "NIXPKGS_QT6_QML_IMPORT_PATH",
	         "QT_LOGGING_RULES",
	         "WAYLAND_DEBUG",
	         "QS_ICON_THEME",
	         "FONTCONFIG_FILE",
	         "FONTCONFIG_PATH",
	         "XCURSOR_PATH",
	         "XCURSOR_THEME",
	         "XCURSOR_SIZE",
	         "XKB_CONFIG_ROOT",
	         "QT_XKB_CONFIG_ROOT",
	         "LIBGL_DRIVERS_PATH",
	         "MESA_LOADER_DRIVER_OVERRIDE",
	         "GBM_BACKENDS_PATH",
	         "__EGL_VENDOR_LIBRARY_DIRS",
	         "XDG_DATA_DIRS",
	         // Who and where the user is, by name: code reads these to tell desktops apart
	         // and to find its files. None of them is a way to reach anything.
	         "USER",
	         "LOGNAME",
	         "XDG_CURRENT_DESKTOP",
	         "XDG_SESSION_DESKTOP",
	         "XDG_SESSION_TYPE",
	         "DESKTOP_SESSION",
	         "XDG_CONFIG_HOME",
	         "XDG_DATA_HOME",
	         "XDG_STATE_HOME",
	         "XDG_CACHE_HOME",
	         SELF_COMMAND_ENV,
	     })
	{
		if (host.contains(name)) setenv(name, host.value(name));
	}

	// Names the driver of the GPU the shell draws on. Without the GPU that driver draws nothing.
	const auto* eglVendor = "__EGL_VENDOR_LIBRARY_FILENAMES";
	if (!request.renderNode.isEmpty() && host.contains(eglVendor)) {
		setenv(eglVendor, host.value(eglVendor));
	}

	setenv("HOME", home);
	setenv("XDG_RUNTIME_DIR", plan.runtimeDir);
	setenv("QT_QPA_PLATFORM", "wayland");
	setenv("WAYLAND_SOCKET", QString::number(WORKER_WAYLAND_FD));
	setenv("QT_WAYLAND_DISABLE_WINDOWDECORATION", "1");
	setenv("QS_DISABLE_CRASH_HANDLER", "1");
	// Without the GPU, shaders run on the CPU, on one thread: worker surfaces are small and
	// a core per worker is not worth the memory.
	if (request.renderNode.isEmpty()) {
		setenv("LIBGL_ALWAYS_SOFTWARE", "1");
		setenv("LP_NUM_THREADS", "1");
	}

	setenv("QSG_RENDER_LOOP", "basic");
	if (request.softwareRenderer) setenv("QT_QUICK_BACKEND", "software");

	args += env;
	args.append("--");
	args.append(command);
	args.append(WORKER_ARGUMENT);
	args.append(QString::number(WORKER_CONTROL_FD));
	args.append(QString::number(WORKER_WAYLAND_FD));
	plan.arguments = QList<QString> {"-i", bwrap} + args;

	if (limitsEnforced()) {
		// systemd-run puts itself in the scope and then becomes the command, so the process
		// tree, the inherited sockets and dying with the shell stay as they are without it.
		QList<QString> scope = {
		    "--user",
		    "--scope",
		    "--quiet",
		    "--collect",
		    "-p",
		    QStringLiteral("TasksMax=%1").arg(Launcher::MAX_TASKS),
		};

		if (request.memoryLimit > 0) {
			scope.append({"-p", QStringLiteral("MemoryMax=%1M").arg(request.memoryLimit)});
			scope.append({"-p", "MemorySwapMax=0"});
			// Over the limit the whole sandbox goes, not whichever process the kernel picks.
			scope.append({"-p", "OOMPolicy=kill"});
		}

		scope.append("--");
		scope.append(plan.program);
		plan.arguments = scope + plan.arguments;
		plan.program = QStandardPaths::findExecutable("systemd-run");
	}

	return true;
}

} // namespace qs::sandbox
