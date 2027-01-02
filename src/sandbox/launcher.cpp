#include "launcher.hpp"
#include <algorithm>
#include <memory>
#include <utility>

#include <dlfcn.h>
#include <qbytearray.h>
#include <qbytearrayview.h>
#include <qchar.h>
#include <qcoreapplication.h>
#include <qdir.h>
#include <qfile.h>
#include <qfileinfo.h>
#include <qlibraryinfo.h>
#include <qlist.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qmap.h>
#include <qminmax.h>
#include <qnamespace.h>
#include <qprocess.h>
#include <qregularexpression.h>
#include <qstandardpaths.h>
#include <qstring.h>
#include <qtemporarydir.h>
#include <qtenvironmentvariables.h>
#include <qtypes.h>
#include <ranges>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <sys/sysmacros.h>
#include <unistd.h>

#include "../core/common.hpp"
#include "../core/logcat.hpp"
#include "confine.hpp"
#include "hostfile.hpp"
#include "program.hpp"

// The executable that src/sandbox/program.cpp makes.
// NOLINTNEXTLINE(hicpp-no-assembler)
asm(R"(
	.pushsection .rodata
	.globl dqr_worker_program
	.hidden dqr_worker_program
	.globl dqr_worker_program_end
	.hidden dqr_worker_program_end
dqr_worker_program:
	.incbin ")" WORKER_PROGRAM_FILE R"("
dqr_worker_program_end:
	.popsection
)");

extern "C" {
// NOLINTBEGIN(modernize-avoid-c-arrays, readability-identifier-naming)
extern const char dqr_worker_program[];
extern const char dqr_worker_program_end[];
// NOLINTEND(modernize-avoid-c-arrays, readability-identifier-naming)
}

namespace qs::sandbox {

namespace {
QS_LOGGING_CATEGORY(logLauncher, "quickshell.sandbox.launcher", QtWarningMsg);

QString libraryPath() {
	Dl_info info;
	// Any symbol of this library does.
	if (dladdr(reinterpret_cast<void*>(&Launcher::isHostProgram), &info) == 0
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

// If it names a camera, one that is not plugged in included.
bool isCamera(const QString& path) {
	static const auto name = QRegularExpression(QStringLiteral("^/dev/(video|media)[0-9]+\\z"));
	if (!name.match(path).hasMatch()) return false;

	struct stat node = {};
	return lstat(QFile::encodeName(path).constData(), &node) == -1 || S_ISCHR(node.st_mode);
}

// If a link that a worker could have made is on the way to where a path leads. Links outside of
// what it can write are followed, and those they lead to are looked at as well.
bool leadsThroughLinkIn(const QList<QString>& writable, const QString& path) {
	auto rest = path.split('/', Qt::SkipEmptyParts);
	QString current;

	for (auto links = 0; !rest.isEmpty();) {
		const auto part = rest.takeFirst();
		if (part == ".") continue;

		if (part == "..") {
			current.truncate(qMax<qsizetype>(0, current.lastIndexOf('/')));
			continue;
		}

		const auto next = current + '/' + part;
		const auto info = QFileInfo(next);

		if (!info.isSymLink()) {
			current = next;
			continue;
		}

		const auto made = std::ranges::any_of(writable, [&](const QString& other) {
			return next != other && isBeneath(next, other);
		});

		if (made || ++links > 40) return true;
		const auto target = info.readSymLink();
		if (target.startsWith('/')) current.clear();
		rest = target.split('/', Qt::SkipEmptyParts) + rest;
	}

	return false;
}

struct Mount {
	QString path;
	bool writable = false;
	// Where it is on the host, if that is somewhere else.
	QString source = {}; // NOLINT(readability-redundant-member-init)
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
	        "--cap-add",
	        "CAP_SYS_RESOURCE",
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
	        "--remount-ro",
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

// Where a program is the system's, whatever path it is called by.
const QList<QString>& systemDirs() {
	static const QList<QString> dirs = {"/usr/bin/", "/bin/", "/usr/local/bin/"};
	return dirs;
}

// The script that is shown in the place of each host program, one for all workers. Empty if
// there is no place for one that can be executed.
QString standInScript() {
	static std::unique_ptr<QTemporaryDir> dir;
	const auto path = [] { return dir->filePath("host-program"); };

	if (!dir || !QFileInfo::exists(path())) {
		const auto runtimeDir = QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation);
		dir = std::make_unique<QTemporaryDir>(runtimeDir + "/dux-sandbox-XXXXXX");
		QFile file(path());
		const auto text = QByteArray("#!") + HOST_PROGRAMS_RUN + '\n';

		if (!dir->isValid() || !file.open(QFile::WriteOnly) || file.write(text) != text.size()
		    || !file.setPermissions(QFile::ReadOwner | QFile::ExeOwner))
		{
			dir.reset();
			return {};
		}
	}

	struct statvfs mount = {};
	if (statvfs(QFile::encodeName(path()).constData(), &mount) != 0) return {};
	return (mount.f_flag & ST_NOEXEC) == 0 ? path() : QString();
}

// What puts a stand-in for each host program into the sandbox: on its PATH, and in the place of
// the program itself where `shown` says that the sandbox has the host's file.
template <typename Shown>
QList<QString> standIns(const QList<QString>& programs, const Shown& shown) {
	static const QRegularExpression simple("^[A-Za-z0-9_-][A-Za-z0-9_.+-]*\\z");
	// The first arguments of each that are the shell's, none for all of the program.
	QMap<QString, QList<QString>> names;

	for (const auto& program: programs) {
		const auto space = program.indexOf(' ');
		const auto name = program.first(space == -1 ? program.size() : space);
		const auto argument = space == -1 ? QString() : program.sliced(space + 1);

		if (!simple.match(name).hasMatch()) continue;
		if (space != -1 && !simple.match(argument).hasMatch()) continue;

		const auto known = names.constFind(name);
		if (known == names.constEnd() && QStandardPaths::findExecutable(name).isEmpty()) continue;

		if (space == -1) names.insert(name, {});
		else if (known == names.constEnd() || !known->isEmpty()) names[name].append(argument);
	}

	if (names.isEmpty()) return {};

	QList<QString> args =
	    {"--dir", HOST_PROGRAMS_DIR, "--symlink", WORKER_PROGRAM, HOST_PROGRAMS_RUN};
	const auto script = standInScript();
	QList<QString> replaced;

	for (auto it = names.constBegin(); it != names.constEnd(); ++it) {
		const auto& name = it.key();
		args.append(
		    {"--symlink", WORKER_PROGRAM, QStringLiteral("%1/%2").arg(HOST_PROGRAMS_DIR, name)}
		);

		for (const auto& argument: it.value()) {
			args.append({"--dir", QStringLiteral("%1/%2/%3").arg(HOST_PROGRAMS_ONLY, name, argument)});
		}

		if (!it->isEmpty() || script.isEmpty()) continue;

		for (const auto& dir: systemDirs()) {
			// Bubblewrap mounts on no link. The file one leads to can have other names, which
			// the stand-in tells apart.
			const auto file = QFileInfo(QFileInfo(dir + name).canonicalFilePath());
			const auto path = file.filePath();
			if (!file.isFile() || !file.isExecutable() || replaced.contains(path) || !shown(path))
				continue;

			replaced.append(path);
			args.append({"--ro-bind", path, HOST_PROGRAMS_OWN + path});
			args.append({"--ro-bind", script, path});
		}
	}

	return args;
}

// What a worker can put in memory through files, in bytes.
constexpr const char* TMP_SIZE = "67108864";
constexpr const char* RUNTIME_SIZE = "16777216";
constexpr const char* HOME_SIZE = "33554432";
constexpr const char* SHM_SIZE = "16777216";

// Over the limit the whole sandbox goes, not whichever process the kernel picks.
const QList<QString>& endsAll() {
	static const QList<QString> option = {"-p", "OOMPolicy=kill"};
	return option;
}

// If a transient scope can be made in the user's systemd, which is what can limit a sandbox
// as a whole.
bool probeScope(const QString& systemdRun, const QList<QString>& options) {
	QProcess process;
	process.setProcessChannelMode(QProcess::MergedChannels);
	process.setStandardInputFile(QProcess::nullDevice());

	const QList<QString> scope = {"--user", "--scope", "--quiet", "--collect"};
	const QList<QString> limits = {"-p", "MemoryMax=64M", "-p", "TasksMax=16"};
	process.start(systemdRun, scope + limits + options + QList<QString> {"--", "true"});

	if (!process.waitForFinished(5000)) {
		process.kill();
		process.waitForFinished(1000);
		return false;
	}

	return process.exitStatus() == QProcess::NormalExit && process.exitCode() == 0;
}

// Where else a worker looks for libraries, as far as it cannot put one there: they are loaded
// before it confines itself.
QString
safeLibraryPath(const QString& value, const QList<Mount>& mounts, const QList<QString>& writable) {
	static const QRegularExpression separator("[:;]");
	QList<QString> safe;

	// The last that holds it is the one that is seen.
	const auto isShown = [&](const QString& path) {
		for (const auto& mount: mounts | std::views::reverse) {
			if (isBeneath(path, mount.path)) return !mount.writable;
		}

		return false;
	};

	// What a link that is shown leads to can be in a folder that the worker's own is in the place of.
	const auto isInMount = [&](const QString& path, const QString& real) {
		for (const auto& mount: mounts | std::views::reverse) {
			if (!isBeneath(path, mount.path)) continue;
			const auto& source = mount.source.isEmpty() ? mount.path : mount.source;
			return !mount.writable && isBeneath(real, QFileInfo(source).canonicalFilePath());
		}

		return false;
	};

	for (const auto& dir: value.split(separator, Qt::SkipEmptyParts)) {
		const auto real = QFileInfo(dir).canonicalFilePath();
		if (!dir.startsWith('/') || real.isEmpty()) continue;
		const auto clean = QDir::cleanPath(dir);

		if (isInMount(clean, real)) {
			safe.append(clean);
			continue;
		}

		const auto isWritable = [&](const QString& path) {
			return !isShown(path) && std::ranges::any_of(writable, [&](const QString& other) {
				return isBeneath(path, other);
			});
		};

		if (isWritable(real)) continue;
		// By way of a link that the worker can change, it is named by where that leads now.
		safe.append(isWritable(clean) || leadsThroughLinkIn(writable, clean) ? real : clean);
	}

	return safe.join(':');
}

struct Limits {
	bool enforced = false;
	// From systemd 253 on.
	bool endAll = false;
};

const Limits& scopeLimits() {
	static const auto limits = [] {
		const auto systemdRun = QStandardPaths::findExecutable("systemd-run");
		if (systemdRun.isEmpty()) return Limits();
		if (probeScope(systemdRun, endsAll())) return Limits {.enforced = true, .endAll = true};
		return Limits {.enforced = probeScope(systemdRun, {})};
	}();

	return limits;
}
} // namespace

bool Launcher::limitsEnforced() { return scopeLimits().enforced; }

QByteArrayView Launcher::program() {
	return {
	    static_cast<const char*>(dqr_worker_program),
	    static_cast<const char*>(dqr_worker_program_end),
	};
}

bool Launcher::isHostProgram(const QList<QString>& programs, const QList<QString>& command) {
	if (programs.isEmpty()) return true;
	if (command.isEmpty()) return false;

	// A file anywhere else is the plugin's own, whatever its name, and runs in the sandbox.
	const auto& program = command.first();
	const auto slash = program.lastIndexOf('/') + 1;
	if (slash != 0 && !systemDirs().contains(program.first(slash))) return false;

	const auto name = program.sliced(slash);
	// Not a program, but one and its first argument.
	if (name.contains(' ')) return false;
	return programs.contains(name)
	    || (command.size() > 1 && programs.contains(name + ' ' + command.at(1)));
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

qint64 Launcher::mostMemory(int limit, quint64 watches) {
	const qint64 wanted = std::max(limit, 0);
	if (watches == 0) return wanted;
	// Each takes 128 bytes or more. The least is enough to draw without a GPU, and less than all
	// of them take with 4 GB.
	constexpr quint64 bytes = 112;
	constexpr quint64 least = 96;
	const auto most = static_cast<qint64>(std::max(watches / (1048576 / bytes), least));
	return wanted > 0 ? std::min(wanted, most) : most;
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

	for (const auto& path: request.devicePaths) {
		if (!isCamera(path)) {
			error = QStringLiteral("not a camera device: %1").arg(path);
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

	for (const auto& path: QList(hostWritable)) {
		const auto real = QFileInfo(path).canonicalFilePath();
		if (!real.isEmpty() && !hostWritable.contains(real)) hostWritable.append(real);
	}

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

		if (leadsThroughLinkIn(hostWritable, source)) {
			return QStringLiteral("%1 leads through a link that the worker could have made").arg(source);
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

	// Bubblewrap mounts on no link. One in a directory that is shown leads to where it does on the
	// host, so that is where its target goes.
	const auto placed = [&](const QList<QString>& paths) {
		QList<QString> places;

		for (const auto& path: paths) {
			const auto real = QFileInfo(path).canonicalFilePath();

			const auto inside = [&](const QList<QString>& others, const QString& place) {
				return std::ranges::any_of(others, [&](const QString& other) {
					return other != path && isBeneath(place, other);
				});
			};

			const auto isLink = !real.isEmpty() && real != path;
			// Writable with the directory it is in.
			if (isLink && inside(request.writePaths, path) && inside(request.writePaths, real)) continue;

			const auto shown = inside(request.readPaths, path)
			                || (!entryMounted && isBeneath(path, entry.absolutePath()));
			places.append(isLink && shown && !inside(request.writePaths, path) ? real : path);
		}

		return places;
	};

	const auto readPaths = placed(request.readPaths);
	const auto writePaths = placed(request.writePaths);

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
	// The worker limits its own user namespace with the one it gets, and then drops it. One that
	// runs as root would have it again with the next program it starts.
	if (geteuid() == 0) args.append({"--cap-drop", "ALL"});
	else args.append({"--cap-add", "CAP_SYS_RESOURCE"});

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

	// The worker's Landlock rules already let it use whatever there is in its /dev.
	for (const auto& path: request.devicePaths) args.append({"--dev-bind-try", path, path});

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
	         // Where /etc/localtime leads on NixOS.
	         "/etc/zoneinfo",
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
		for (const auto* path:
		     {
		         "/etc/ssl",
		         "/etc/pki",
		         "/etc/ca-certificates",
		         "/etc/crypto-policies",
		         // Where the links in /etc/ssl lead on openSUSE.
		         "/var/lib/ca-certificates",
		     })
		{
			mounts.read(path);
		}
	}

	// What the worker sees as links to copies that are kept as the files are.
	QList<QString> followed;

	const auto follow = [&](const HostFile* file) {
		if (!file) return false;
		const auto& source = file->directory();

		const auto isIn = [&](const QString& path) { return isBeneath(source, path); };
		if (!validPath(source) || !refusal(source, source).isEmpty()) return false;
		if (std::ranges::any_of(hostWritable + writePaths, isIn)) return false;

		const auto shownAt = '/' + QFileInfo(source).fileName();
		args.append({"--ro-bind", source, shownAt});
		args.append({"--symlink", shownAt + '/' + file->copyName(), file->path()});
		plan.readPaths.append(shownAt);
		followed.append(file->path());
		return true;
	};

	if (request.network) {
		if (!follow(HostFile::nameServers())) mounts.read("/etc/resolv.conf");

		for (const auto* path:
		     {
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
	if (!follow(HostFile::timeZone())) {
		const auto localtime = QFileInfo("/etc/localtime");
		if (localtime.isSymLink())
			args.append({"--symlink", localtime.symLinkTarget(), "/etc/localtime"});
		else mounts.read("/etc/localtime");
	}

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
	         ".local/state/nix/profile",
	         ".guix-profile",
	         ".guix-home/profile",
	         ".local/share/flatpak/exports/share",
	         ".local/share/flatpak/app",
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

	// A Qt outside of the system directories, and this library.
	QList<QString> loaded;

	for (const auto location:
	     {
	         QLibraryInfo::PrefixPath,
	         QLibraryInfo::LibrariesPath,
	         QLibraryInfo::PluginsPath,
	         QLibraryInfo::QmlImportsPath,
	     })
	{
		loaded.append(QLibraryInfo::path(location));
	}

	// The directory, not the file: what the library was loaded as is a link in it.
	const auto library = libraryPath();
	loaded.append(QFileInfo(library).absolutePath());

	// The worker is not confined yet when it loads them. Left out, its own would be in their place.
	for (const auto& path: std::as_const(loaded)) {
		if (path.isEmpty() || !QFileInfo::exists(path)) continue;
		const auto reason = refusal(path, path);

		if (!reason.isEmpty()) {
			error = QStringLiteral("what a worker needs to start cannot be shown to it: %1").arg(reason);
			return false;
		}

		mounts.read(path);
	}

	// None of these was asked for, so one the worker may have replaced is left out. One in a
	// path it can write is there already, and must not become executable.
	mounts.mounts.removeIf([&](const Mount& mount) {
		return !refusal(mount.path, mount.path).isEmpty()
		    || std::ranges::any_of(writePaths, [&](const QString& path) {
			       return isBeneath(mount.path, path);
		       });
	});

	// Deeper paths later, so a grant inside another is not hidden by it.
	QList<Mount> granted;
	const auto entryDir = entry.absolutePath();

	if (!entryMounted && !mounts.covers(entryDir) && refusal(entryDir, entryDir).isEmpty()) {
		granted.append({.path = entryDir, .writable = false});
	}

	for (const auto& path: readPaths) {
		if (!followed.contains(path)) granted.append({.path = path, .writable = false});
	}

	for (const auto& path: writePaths) granted.append({.path = path, .writable = true});

	// What is read only and in a folder that the worker writes is that there too, also if the folder
	// has another name.
	struct Written {
		QString real;
		QString path;
	};

	QList<Written> written;

	for (const auto& path: writePaths) {
		written.append({.real = QFileInfo(path).canonicalFilePath(), .path = path});
	}

	if (!request.home.isEmpty()) {
		written.append({.real = QFileInfo(request.home).canonicalFilePath(), .path = home});
	}

	for (const auto& mount: QList(granted)) {
		const auto real = QFileInfo(mount.path).canonicalFilePath();
		if (mount.writable || real.isEmpty()) continue;

		for (const auto& folder: std::as_const(written)) {
			if (real == folder.real || !isBeneath(real, folder.real)) continue;
			const auto path = folder.path + real.sliced(folder.real.size());

			// One of these has something else in its place.
			const auto known = std::ranges::any_of(granted + mounts.mounts, [&](const Mount& other) {
				return other.path == path
				    || (other.source.isEmpty() && other.path != folder.path
				        && isBeneath(other.path, folder.path) && isBeneath(path, other.path));
			});

			if (!known) granted.append({.path = path, .writable = false, .source = mount.path});
		}
	}

	// The worker may have made what is in one of its folders the last time, whatever name it has now.
	const auto isWritten = [&](const QString& source) {
		const auto real = QFileInfo(source).canonicalFilePath();

		return std::ranges::any_of(written, [&](const Written& folder) {
			return isBeneath(real, folder.real) || isBeneath(folder.real, real);
		});
	};

	std::ranges::stable_sort(granted, [](const Mount& a, const Mount& b) {
		return a.path.size() < b.path.size();
	});

	for (const auto& mount: granted) {
		if (mount.writable) mounts.write(mount.path);
		else if (!mount.source.isEmpty() || QFileInfo::exists(mount.path)) mounts.mounts.append(mount);
		else qCDebug(logLauncher) << "Readable path does not exist, leaving it out:" << mount.path;
	}

	for (const auto& mount: mounts.mounts) {
		const auto& source = mount.source.isEmpty() ? mount.path : mount.source;
		args.append({mount.writable ? "--bind" : "--ro-bind", source, mount.path});
		if (mount.writable) writable.append(mount.path);
		else plan.readPaths.append(mount.path);
		if (!mount.writable && isWritten(source)) plan.dataPaths.append(mount.path);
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
		if (isWritten(mount.source)) plan.dataPaths.append(mount.target);

		// A file lands in a directory Bubblewrap makes for it, which the worker has to be able
		// to list: a module is found by what its directory holds.
		if (QFileInfo(mount.source).isFile()) {
			const auto directory = mount.target.left(mount.target.lastIndexOf('/'));

			// One the worker can write to can be listed already, and nothing in it may be run.
			const auto covered = plan.readPaths.contains(directory)
			                  || std::ranges::any_of(writable, [&](const QString& path) {
				                     return isBeneath(directory, path);
			                     });

			if (!directory.isEmpty() && !covered) {
				plan.readPaths.append(directory);
				// It would allow that for all that is below it. The file itself has a right of its own.
				plan.dataPaths.append(directory);
			}
		}
	}

	args.append({"--perms", "0755", "--ro-bind-data"});
	args.append({QString::number(WORKER_PROGRAM_FD), WORKER_PROGRAM});
	plan.readPaths.append(WORKER_PROGRAM);

	const auto hostPrograms = standIns(request.hostPrograms, [&](const QString& path) {
		return (isBeneath(path, "/usr") || isBeneath(path, "/bin")) && mounts.covers(path);
	});

	args.append(hostPrograms);
	if (!hostPrograms.isEmpty()) plan.readPaths.append(HOST_PROGRAMS_DIR);

	// What Bubblewrap made the places of the mounts in is not the worker's to write, and so not
	// for a program that the shell gives one of its files.
	args.append({"--remount-ro", "/"});
	plan.writePaths = writable;

	// A right to a directory reaches what is mounted beneath it.
	auto shared = writePaths;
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
	     })
	{
		if (host.contains(name)) setenv(name, host.value(name));
	}

	const auto* libraries = "LD_LIBRARY_PATH";
	if (host.contains(libraries)) {
		setenv(libraries, safeLibraryPath(host.value(libraries), mounts.mounts, writable));
	}

	// Names the driver of the GPU the shell draws on. Without the GPU that driver draws nothing.
	const auto* eglVendor = "__EGL_VENDOR_LIBRARY_FILENAMES";
	if (!request.renderNode.isEmpty() && host.contains(eglVendor)) {
		setenv(eglVendor, host.value(eglVendor));
	}

	if (!hostPrograms.isEmpty()) {
		setenv(
		    "PATH",
		    QStringLiteral("%1:%2").arg(HOST_PROGRAMS_DIR, host.value("PATH", "/usr/bin:/bin"))
		);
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
	args.append(WORKER_PROGRAM);
	args.append(library);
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

		auto watches = QFile("/proc/sys/fs/epoll/max_user_watches");
		const auto known = watches.open(QFile::ReadOnly);
		const auto most = known ? watches.readAll().trimmed().toULongLong() : 0;

		if (const auto memory = Launcher::mostMemory(request.memoryLimit, most); memory > 0) {
			scope.append({"-p", QStringLiteral("MemoryMax=%1M").arg(memory)});
			scope.append({"-p", "MemorySwapMax=0"});
			if (scopeLimits().endAll) scope.append(endsAll());
		}

		scope.append("--");
		scope.append(plan.program);
		plan.arguments = scope + plan.arguments;
		plan.program = QStandardPaths::findExecutable("systemd-run");
	}

	return true;
}

} // namespace qs::sandbox
