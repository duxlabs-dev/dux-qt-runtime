#include "confine.hpp"

#include <qstring.h>

#ifdef __linux__

#include <algorithm>
#include <array>
#include <cerrno>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <utility>
#include <vector>

#include <fcntl.h>
#include <linux/audit.h>
#include <linux/bpf_common.h>
#include <linux/capability.h>
#include <linux/filter.h>
#include <linux/prctl.h>
#include <linux/seccomp.h>
#include <qbytearray.h>
#include <qfile.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <sys/utsname.h>
#include <unistd.h>

// clang-format off
#ifdef __x86_64__
#define DQB_AUDIT_ARCH AUDIT_ARCH_X86_64
#elif defined(__aarch64__)
#define DQB_AUDIT_ARCH AUDIT_ARCH_AARCH64
#elif defined(__riscv) && __riscv_xlen == 64
#define DQB_AUDIT_ARCH AUDIT_ARCH_RISCV64
#elif defined(__powerpc64__) && __BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__
#define DQB_AUDIT_ARCH AUDIT_ARCH_PPC64LE
#elif defined(__loongarch64)
#define DQB_AUDIT_ARCH AUDIT_ARCH_LOONGARCH64
#endif
// clang-format on

namespace qs::sandbox {

#ifdef DQB_AUDIT_ARCH

namespace {

// If the running kernel is this version or a later one.
bool kernelAtLeast(int major, int minor) {
	utsname name = {};
	if (uname(&name) != 0) return false;

	auto haveMajor = 0;
	auto haveMinor = 0;
	// NOLINTNEXTLINE(cert-err34-c)
	if (sscanf(name.release, "%d.%d", &haveMajor, &haveMinor) != 2) return false;
	return haveMajor > major || (haveMajor == major && haveMinor >= minor);
}

// Landlock's ABI, spelled out here so the build does not depend on how new the kernel headers
// are. The kernel is asked which version it has at run time.
namespace landlock {
constexpr int SYS_CREATE_RULESET = 444;
constexpr int SYS_ADD_RULE = 445;
constexpr int SYS_RESTRICT_SELF = 446;
// The flags as the kernel's headers write them.
// NOLINTBEGIN(bugprone-signed-bitwise)
constexpr uint32_t CREATE_RULESET_VERSION = 1U << 0;
constexpr int RULE_PATH_BENEATH = 1;

constexpr uint64_t FS_EXECUTE = 1ULL << 0;
constexpr uint64_t FS_WRITE_FILE = 1ULL << 1;
constexpr uint64_t FS_READ_FILE = 1ULL << 2;
constexpr uint64_t FS_READ_DIR = 1ULL << 3;
constexpr uint64_t FS_REMOVE_DIR = 1ULL << 4;
constexpr uint64_t FS_REMOVE_FILE = 1ULL << 5;
constexpr uint64_t FS_MAKE_CHAR = 1ULL << 6;
constexpr uint64_t FS_MAKE_DIR = 1ULL << 7;
constexpr uint64_t FS_MAKE_REG = 1ULL << 8;
constexpr uint64_t FS_MAKE_SOCK = 1ULL << 9;
constexpr uint64_t FS_MAKE_FIFO = 1ULL << 10;
constexpr uint64_t FS_MAKE_BLOCK = 1ULL << 11;
constexpr uint64_t FS_MAKE_SYM = 1ULL << 12;
constexpr uint64_t FS_REFER = 1ULL << 13;     // ABI 2
constexpr uint64_t FS_TRUNCATE = 1ULL << 14;  // ABI 3
constexpr uint64_t FS_IOCTL_DEV = 1ULL << 15; // ABI 5

constexpr uint64_t NET_BIND_TCP = 1ULL << 0;    // ABI 4
constexpr uint64_t NET_CONNECT_TCP = 1ULL << 1; // ABI 4

constexpr uint64_t SCOPE_ABSTRACT_UNIX_SOCKET = 1ULL << 0; // ABI 6
constexpr uint64_t SCOPE_SIGNAL = 1ULL << 1;               // ABI 6
// NOLINTEND(bugprone-signed-bitwise)

struct RulesetAttr {
	uint64_t handledAccessFs;
	uint64_t handledAccessNet;
	uint64_t scoped;
};

constexpr int RULE_NET_PORT = 2; // ABI 4

struct NetPortAttr {
	uint64_t allowedAccess;
	uint64_t port;
};

struct [[gnu::packed]] PathBeneathAttr {
	uint64_t allowedAccess;
	int32_t parentFd;
};

// All that the first ABI can refuse.
constexpr uint64_t FS_ABI_1 = FS_EXECUTE | FS_WRITE_FILE | FS_READ_FILE | FS_READ_DIR
                            | FS_REMOVE_DIR | FS_REMOVE_FILE | FS_MAKE_CHAR | FS_MAKE_DIR
                            | FS_MAKE_REG | FS_MAKE_SOCK | FS_MAKE_FIFO | FS_MAKE_BLOCK
                            | FS_MAKE_SYM;

constexpr uint64_t FS_READ = FS_EXECUTE | FS_READ_FILE | FS_READ_DIR;

// No FS_EXECUTE and no device nodes: what a worker can write, it cannot run.
constexpr uint64_t FS_WRITE = FS_READ_FILE | FS_READ_DIR | FS_WRITE_FILE | FS_REMOVE_DIR
                            | FS_REMOVE_FILE | FS_MAKE_DIR | FS_MAKE_REG | FS_MAKE_SYM | FS_REFER
                            | FS_TRUNCATE;

constexpr uint64_t FS_DEVICES = FS_READ_FILE | FS_READ_DIR | FS_WRITE_FILE | FS_IOCTL_DEV;
} // namespace landlock

// Syscalls the filter refuses that older kernel headers do not name. From 424 on a syscall
// has the same number on every architecture.
namespace sys {
constexpr int IO_URING_SETUP = 425;
constexpr int IO_URING_ENTER = 426;
constexpr int IO_URING_REGISTER = 427;
constexpr int OPEN_TREE = 428;
constexpr int MOVE_MOUNT = 429;
constexpr int FSOPEN = 430;
constexpr int FSCONFIG = 431;
constexpr int FSMOUNT = 432;
constexpr int FSPICK = 433;
constexpr int CLONE3 = 435;
constexpr int PIDFD_GETFD = 438;
constexpr int MOUNT_SETATTR = 442;
constexpr int QUOTACTL_FD = 443;
constexpr int OPEN_TREE_ATTR = 467;
} // namespace sys

bool allowPath(int ruleset, const QString& path, uint64_t access) {
	auto fd = open(QFile::encodeName(path).constData(), O_PATH | O_CLOEXEC);
	// A path the sandbox does not have needs no rule.
	if (fd == -1) return errno == ENOENT || errno == ENOTDIR || errno == EACCES;

	landlock::PathBeneathAttr attr = {.allowedAccess = access, .parentFd = fd};
	auto result = syscall(landlock::SYS_ADD_RULE, ruleset, landlock::RULE_PATH_BENEATH, &attr, 0);
	const auto error = errno;
	close(fd);

	// EINVAL for a regular file given directory-only rights: retry with what a file can have.
	if (result == -1 && error == EINVAL) {
		constexpr auto fileAccess = landlock::FS_EXECUTE | landlock::FS_WRITE_FILE
		                          | landlock::FS_READ_FILE | landlock::FS_TRUNCATE
		                          | landlock::FS_IOCTL_DEV;

		fd = open(QFile::encodeName(path).constData(), O_PATH | O_CLOEXEC);
		if (fd == -1) return false;
		attr = {.allowedAccess = access & fileAccess, .parentFd = fd};
		result = syscall(landlock::SYS_ADD_RULE, ruleset, landlock::RULE_PATH_BENEATH, &attr, 0);
		close(fd);
	}

	return result == 0;
}

// strerror: all of this runs in the worker's start-up, before Qt starts any threads.
// NOLINTBEGIN(concurrency-mt-unsafe)
bool applyLandlock(const Confinement& confinement, int& abi, QString& error) {
	abi = static_cast<int>(
	    syscall(landlock::SYS_CREATE_RULESET, nullptr, 0, landlock::CREATE_RULESET_VERSION)
	);

	if (abi < 1) {
		// Not built into this kernel, or not enabled. The namespaces and the syscall filter
		// still hold.
		abi = 0;
		return true;
	}

	auto fsMask = landlock::FS_ABI_1;
	if (abi >= 2) fsMask |= landlock::FS_REFER;
	if (abi >= 3) fsMask |= landlock::FS_TRUNCATE;
	if (abi >= 5) fsMask |= landlock::FS_IOCTL_DEV;

	landlock::RulesetAttr attr = {.handledAccessFs = fsMask, .handledAccessNet = 0, .scoped = 0};
	size_t attrSize = sizeof(uint64_t);

	if (abi >= 4) {
		attrSize = 2 * sizeof(uint64_t);
		if (!confinement.network)
			attr.handledAccessNet = landlock::NET_BIND_TCP | landlock::NET_CONNECT_TCP;
	}

	if (abi >= 6) {
		attrSize = 3 * sizeof(uint64_t);
		attr.scoped = landlock::SCOPE_ABSTRACT_UNIX_SOCKET | landlock::SCOPE_SIGNAL;
	}

	const auto ruleset = static_cast<int>(syscall(landlock::SYS_CREATE_RULESET, &attr, attrSize, 0));
	if (ruleset == -1) {
		error =
		    QStringLiteral("landlock_create_ruleset: %1").arg(QString::fromLocal8Bit(strerror(errno)));
		return false;
	}

	auto ok = true;

	// A right to a directory reaches everything beneath it, a writable path among that.
	const auto holdsWritable = [&](const QString& path) {
		return std::ranges::any_of(confinement.writePaths, [&](const QString& writable) {
			return writable == path || writable.startsWith(path.endsWith('/') ? path : path + '/');
		});
	};

	for (const auto& path: confinement.readPaths) {
		auto access = landlock::FS_READ & fsMask;
		if (holdsWritable(path) || confinement.dataPaths.contains(path))
			access &= ~landlock::FS_EXECUTE;
		ok = ok && allowPath(ruleset, path, access);
	}

	for (const auto& path: confinement.writePaths) {
		ok = ok && allowPath(ruleset, path, landlock::FS_WRITE & fsMask);
	}

	for (const auto& path: confinement.fifoPaths) {
		ok = ok && allowPath(ruleset, path, landlock::FS_MAKE_FIFO);
	}

	ok = ok && allowPath(ruleset, QStringLiteral("/dev"), landlock::FS_DEVICES & fsMask);
	// Only there when the worker has a GPU, and then only that device's own directory.
	ok = ok
	  && allowPath(ruleset, QStringLiteral("/sys"), landlock::FS_READ_FILE | landlock::FS_READ_DIR);
	ok = ok
	  && allowPath(ruleset, QStringLiteral("/proc"), landlock::FS_READ_FILE | landlock::FS_READ_DIR);

	if (ok && abi >= 4 && !confinement.network && confinement.proxyPort != 0) {
		landlock::NetPortAttr port = {
		    .allowedAccess = landlock::NET_CONNECT_TCP,
		    .port = static_cast<uint64_t>(confinement.proxyPort),
		};

		ok = syscall(landlock::SYS_ADD_RULE, ruleset, landlock::RULE_NET_PORT, &port, 0) == 0;
	}

	if (!ok) {
		error = QStringLiteral("landlock_add_rule: %1").arg(QString::fromLocal8Bit(strerror(errno)));
		close(ruleset);
		return false;
	}

	if (syscall(landlock::SYS_RESTRICT_SELF, ruleset, 0) == -1) {
		error =
		    QStringLiteral("landlock_restrict_self: %1").arg(QString::fromLocal8Bit(strerror(errno)));
		close(ruleset);
		return false;
	}

	close(ruleset);
	return true;
}

// Low word of a syscall argument.
constexpr uint32_t argOffset(int index) {
#if __BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__
	return static_cast<uint32_t>(offsetof(seccomp_data, args) + index * sizeof(uint64_t));
#else
	return static_cast<uint32_t>(offsetof(seccomp_data, args) + index * sizeof(uint64_t) + 4);
#endif
}

bool dropCapabilities() {
	__user_cap_header_struct header = {.version = _LINUX_CAPABILITY_VERSION_3, .pid = 0};
	std::array<__user_cap_data_struct, _LINUX_CAPABILITY_U32S_3> sets = {};
	if (syscall(SYS_capget, &header, sets.data()) == -1) return false;

	const auto isEmpty = [](const auto& set) {
		return set.effective == 0 && set.permitted == 0 && set.inheritable == 0;
	};

	// Some containers refuse to set them, even to what they are.
	if (std::ranges::all_of(sets, isEmpty)) return true;
	sets = {};
	return syscall(SYS_capset, &header, sets.data()) == 0;
}

class Filter {
public:
	void stmt(uint16_t code, uint32_t k) { this->program.push_back(BPF_STMT(code, k)); }

	void jump(uint16_t code, uint32_t k, uint8_t jt, uint8_t jf) {
		this->program.push_back(BPF_JUMP(code, k, jt, jf));
	}

	void loadNr() { this->stmt(BPF_LD | BPF_W | BPF_ABS, offsetof(seccomp_data, nr)); }
	void loadArg(int index) { this->stmt(BPF_LD | BPF_W | BPF_ABS, argOffset(index)); }
	void ret(uint32_t action) { this->stmt(BPF_RET | BPF_K, action); }
	void deny(int error) {
		this->ret(SECCOMP_RET_ERRNO | (static_cast<uint32_t>(error) & SECCOMP_RET_DATA));
	}

	// Every rule starts by loading the syscall number, so a rule may clobber the accumulator.
	void denySyscall(int nr, int error = EPERM) {
		this->loadNr();
		this->jump(BPF_JMP | BPF_JEQ | BPF_K, static_cast<uint32_t>(nr), 0, 1);
		this->deny(error);
	}

	// Runs body only for the syscall; body must be exactly length instructions.
	void forSyscall(int nr, uint8_t length) {
		this->loadNr();
		this->jump(BPF_JMP | BPF_JEQ | BPF_K, static_cast<uint32_t>(nr), 0, length);
	}

	std::vector<sock_filter> program;
};

bool applySeccomp(const Confinement& confinement, QString& error) {
	Filter filter;

	// A syscall made through another ABI would be matched against the wrong numbers.
	filter.stmt(BPF_LD | BPF_W | BPF_ABS, offsetof(seccomp_data, arch));
	filter.jump(BPF_JMP | BPF_JEQ | BPF_K, DQB_AUDIT_ARCH, 1, 0);
	filter.ret(SECCOMP_RET_KILL_PROCESS);

#ifdef __x86_64__
	// The x32 ABI shares the architecture value and has its own numbers.
	filter.loadNr();
	filter.jump(BPF_JMP | BPF_JGE | BPF_K, 0x40000000U, 0, 1);
	filter.deny(ENOSYS);
#endif

	// Other processes, the kernel's wider interfaces and anything that changes namespaces.
	// Most need privileges the worker does not have; the filter does not rely on that.
	const std::array denied = {
	    SYS_ptrace,
	    SYS_process_vm_readv,
	    SYS_process_vm_writev,
	    SYS_kcmp,
	    SYS_mount,
	    SYS_umount2,
	    SYS_pivot_root,
	    SYS_chroot,
	    SYS_setns,
	    SYS_unshare,
	    SYS_keyctl,
	    SYS_add_key,
	    SYS_request_key,
	    SYS_bpf,
	    SYS_perf_event_open,
	    SYS_userfaultfd,
	    // Counted for all of the user's programs together.
	    SYS_fanotify_init,
	    // And these for the whole system.
	    SYS_io_setup,
	    SYS_kexec_load,
	    SYS_init_module,
	    SYS_finit_module,
	    SYS_delete_module,
	    SYS_reboot,
	    SYS_swapon,
	    SYS_swapoff,
	    SYS_acct,
	    SYS_quotactl,
	    SYS_syslog,
	    SYS_settimeofday,
	    SYS_clock_settime,
	    SYS_clock_adjtime,
	    SYS_adjtimex,
	    SYS_open_by_handle_at,
	    SYS_name_to_handle_at,
#ifdef SYS_kexec_file_load
	    SYS_kexec_file_load,
#endif
	    sys::PIDFD_GETFD,
	    sys::IO_URING_SETUP,
	    sys::IO_URING_ENTER,
	    sys::IO_URING_REGISTER,
	    sys::OPEN_TREE,
	    sys::MOVE_MOUNT,
	    sys::FSOPEN,
	    sys::FSCONFIG,
	    sys::FSMOUNT,
	    sys::FSPICK,
	    sys::MOUNT_SETATTR,
	    sys::QUOTACTL_FD,
	    sys::OPEN_TREE_ATTR,
	};

	for (const auto nr: denied) filter.denySyscall(nr);

	// Its flags are behind a pointer the filter cannot read. libc falls back to clone.
	filter.denySyscall(sys::CLONE3, ENOSYS);

#ifdef SYS_socketcall
	// The older way to every socket call, with its arguments behind a pointer as well.
	filter.denySyscall(SYS_socketcall, ENOSYS);
#endif

	// clone may make threads and processes, not namespaces.
	constexpr uint32_t namespaceFlags = 0x7E020000U;
	filter.forSyscall(SYS_clone, 3);
	filter.loadArg(0);
	filter.jump(BPF_JMP | BPF_JSET | BPF_K, namespaceFlags, 0, 1);
	filter.deny(EPERM);

	// Typing into the controlling terminal, and the console's own ioctls.
	constexpr uint32_t tiocsti = 0x5412;
	constexpr uint32_t tioclinux = 0x541C;
	filter.forSyscall(SYS_ioctl, 4);
	filter.loadArg(1);
	filter.jump(BPF_JMP | BPF_JEQ | BPF_K, tiocsti, 1, 0);
	filter.jump(BPF_JMP | BPF_JEQ | BPF_K, tioclinux, 0, 1);
	filter.deny(EPERM);

	// The shell closes what the worker sends it, and the last close of a socket that lingers waits
	// for its peer. None can be made to, which whoever asks does not need to know.
	filter.forSyscall(SYS_setsockopt, 5);
	filter.loadArg(1);
	filter.jump(BPF_JMP | BPF_JEQ | BPF_K, SOL_SOCKET, 0, 3); // NOLINT(misc-include-cleaner)
	filter.loadArg(2);
	filter.jump(BPF_JMP | BPF_JEQ | BPF_K, SO_LINGER, 0, 1); // NOLINT(misc-include-cleaner)
	filter.deny(0);

	// Only the default execution domain, or asking which one is set.
	filter.forSyscall(SYS_personality, 4);
	filter.loadArg(0);
	filter.jump(BPF_JMP | BPF_JEQ | BPF_K, 0, 2, 0);
	filter.jump(BPF_JMP | BPF_JEQ | BPF_K, 0xffffffffU, 1, 0);
	filter.deny(EPERM);

	// New sockets: none without the network grant, internet sockets with it. The worker's two
	// connections to the shell were made for it, and socketpair stays available for a pair of
	// connected AF_UNIX sockets, which reach each other and nothing else. A datagram socket can
	// send to any other by its name, even one of a pair. socket never makes one of either, so
	// nothing can be reached by path or by abstract name.
	filter.forSyscall(SYS_socketpair, 7);
	filter.loadArg(0);
	filter.jump(BPF_JMP | BPF_JEQ | BPF_K, AF_UNIX, 0, 4);
	filter.loadArg(1);
	filter.stmt(BPF_ALU | BPF_AND | BPF_K, 0xf);
	filter.jump(BPF_JMP | BPF_JEQ | BPF_K, SOCK_STREAM, 2, 0);
	filter.jump(BPF_JMP | BPF_JEQ | BPF_K, SOCK_SEQPACKET, 1, 0);
	filter.deny(EAFNOSUPPORT);

	if (confinement.network) {
		filter.forSyscall(SYS_socket, 8);
		filter.loadArg(0);
		filter.jump(BPF_JMP | BPF_JEQ | BPF_K, AF_INET, 5, 0);
		filter.jump(BPF_JMP | BPF_JEQ | BPF_K, AF_INET6, 4, 0);
		filter.jump(BPF_JMP | BPF_JEQ | BPF_K, AF_NETLINK, 0, 2);
		// Routing lookups, which resolving a name needs.
		filter.loadArg(2);
		filter.jump(BPF_JMP | BPF_JEQ | BPF_K, 0, 1, 0);
		filter.deny(EAFNOSUPPORT);
		filter.ret(SECCOMP_RET_ALLOW);
	} else if (confinement.proxyPort != 0) {
		// The worker's network namespace has a loopback and nothing else. A TCP socket there
		// reaches the relay to the shell's proxy, which Landlock narrows to that one port.
		filter.forSyscall(SYS_socket, 10);
		filter.loadArg(0);
		filter.jump(BPF_JMP | BPF_JEQ | BPF_K, AF_INET, 0, 3);
		filter.loadArg(1);
		filter.stmt(BPF_ALU | BPF_AND | BPF_K, 0xf);
		filter.jump(BPF_JMP | BPF_JEQ | BPF_K, SOCK_STREAM, 4, 3);
		filter.jump(BPF_JMP | BPF_JEQ | BPF_K, AF_NETLINK, 0, 2);
		filter.loadArg(2);
		filter.jump(BPF_JMP | BPF_JEQ | BPF_K, 0, 1, 0);
		filter.deny(EAFNOSUPPORT);
		filter.ret(SECCOMP_RET_ALLOW);
	} else {
		filter.denySyscall(SYS_socket, EAFNOSUPPORT);
	}

	filter.ret(SECCOMP_RET_ALLOW);

	sock_fprog program = {
	    .len = static_cast<decltype(sock_fprog::len)>(filter.program.size()),
	    .filter = filter.program.data(),
	};

	const auto result =
	    syscall(SYS_seccomp, SECCOMP_SET_MODE_FILTER, SECCOMP_FILTER_FLAG_TSYNC, &program);

	if (result == -1) {
		error = QStringLiteral("seccomp: %1").arg(QString::fromLocal8Bit(strerror(errno)));
		return false;
	}

	// The id of a thread that could not take the filter. Then none of them has it.
	if (result != 0) {
		error = QStringLiteral("seccomp: thread %1 could not take the filter").arg(result);
		return false;
	}

	return true;
}

} // namespace

bool confinementSupported() { return true; }

void limitWatchers() {
	// Each FileView that watches has one.
	const std::array limits = {std::pair("instances", "32"), std::pair("watches", "2048")};

	for (const auto& [of, most]: limits) {
		auto file = QFile(QStringLiteral("/proc/sys/user/max_inotify_%1").arg(QString::fromLatin1(of)));
		if (file.open(QFile::WriteOnly | QFile::Unbuffered)) file.write(most);
	}
}

bool confineFiles(const Confinement& confinement, int& landlockAbi, QString& error) {
	if (!dropCapabilities()) {
		error = QStringLiteral("capabilities: %1").arg(QString::fromLocal8Bit(strerror(errno)));
		return false;
	}

	if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == -1) {
		error = QStringLiteral("no_new_privs: %1").arg(QString::fromLocal8Bit(strerror(errno)));
		return false;
	}

	const rlimit noCore = {.rlim_cur = 0, .rlim_max = 0};
	setrlimit(RLIMIT_CORE, &noCore);

	// Of these too there are only so many for all of the user's programs: signals that wait, and
	// with them timers, and messages in queues.
	const rlimit fewSignals = {.rlim_cur = 1024, .rlim_max = 1024};
	setrlimit(RLIMIT_SIGPENDING, &fewSignals);
	const rlimit noQueues = {.rlim_cur = 0, .rlim_max = 0};
	setrlimit(RLIMIT_MSGQUEUE, &noQueues);
	// What a socket sends without copying counts as locked for the user, not for the program.
	const rlimit littleLocked = {.rlim_cur = 65536, .rlim_max = 65536};
	setrlimit(RLIMIT_MEMLOCK, &littleLocked);

	// The kernel counts the files on their way through sockets for all of the user's programs
	// together, and lets none of them send more once there are as many as its own limit, which is
	// 1024 for most.
	struct rlimit files = {};
	constexpr rlim_t mostFiles = 512;

	if (getrlimit(RLIMIT_NOFILE, &files) == 0) {
		files.rlim_cur = std::min(files.rlim_cur, mostFiles);
		files.rlim_max = std::min(files.rlim_max, mostFiles);
	}

	if (files.rlim_cur == 0 || setrlimit(RLIMIT_NOFILE, &files) == -1) {
		error = QStringLiteral("limit of open files: %1").arg(QString::fromLocal8Bit(strerror(errno)));
		return false;
	}

	// Counted for the worker's own user namespace from Linux 5.14 on. Before that it counts
	// everything the user runs, and would stop the worker at once.
	if (confinement.taskLimit > 0 && kernelAtLeast(5, 14)) {
		const auto tasks = static_cast<rlim_t>(confinement.taskLimit);
		const rlimit limit = {.rlim_cur = tasks, .rlim_max = tasks};
		setrlimit(RLIMIT_NPROC, &limit);
	}

	if (confinement.memoryLimit > 0) {
		const auto bytes = static_cast<rlim_t>(confinement.memoryLimit) * 1024 * 1024;
		const rlimit data = {.rlim_cur = bytes, .rlim_max = bytes};

		if (setrlimit(RLIMIT_DATA, &data) == -1) {
			error = QStringLiteral("memory limit: %1").arg(QString::fromLocal8Bit(strerror(errno)));
			return false;
		}
	}

	return applyLandlock(confinement, landlockAbi, error);
}

bool confineSyscalls(const Confinement& confinement, QString& error) {
	// The kernel takes no filter from a process without it.
	if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == -1) {
		error = QStringLiteral("no_new_privs: %1").arg(QString::fromLocal8Bit(strerror(errno)));
		return false;
	}

	return applySeccomp(confinement, error);
}
// NOLINTEND(concurrency-mt-unsafe)

int threadCount() {
	auto status = QFile("/proc/self/status");
	if (!status.open(QFile::ReadOnly)) return 1;

	for (const auto& line: status.readAll().split('\n')) {
		if (line.startsWith("Threads:")) return line.mid(8).trimmed().toInt();
	}

	return 1;
}

#else // DQB_AUDIT_ARCH

bool confinementSupported() { return false; }
void limitWatchers() {}

bool confineFiles(const Confinement& /*confinement*/, int& /*landlockAbi*/, QString& error) {
	error = QStringLiteral("no syscall filter for this architecture");
	return false;
}

bool confineSyscalls(const Confinement& /*confinement*/, QString& error) {
	error = QStringLiteral("no syscall filter for this architecture");
	return false;
}

int threadCount() { return 1; }

#endif // DQB_AUDIT_ARCH

} // namespace qs::sandbox

#else // __linux__

namespace qs::sandbox {

bool confinementSupported() { return false; }
void limitWatchers() {}

bool confineFiles(const Confinement& /*confinement*/, int& /*landlockAbi*/, QString& error) {
	error = QStringLiteral("sandboxing is only implemented for Linux");
	return false;
}

bool confineSyscalls(const Confinement& /*confinement*/, QString& error) {
	error = QStringLiteral("sandboxing is only implemented for Linux");
	return false;
}

int threadCount() { return 1; }

} // namespace qs::sandbox

#endif // __linux__
