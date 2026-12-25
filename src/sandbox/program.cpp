#include <array>
#include <cerrno>
#include <csignal> // NOLINT
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <utility>

#include <dlfcn.h>
#include <fcntl.h>
#include <linux/limits.h>
#include <linux/prctl.h>
#include <poll.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <unistd.h>

#include "program.hpp"

// What a worker's process starts as: the least that gets from an executable into the library, so
// that a worker carries nothing of the program its shell lives in. It is built into the library,
// which hands it to each sandbox; see workerProgram().
//
// Under any other name it stands in for the program of that name, which the shell runs. What is
// not the shell's to run after all it starts as if it had not been there.

// NOLINTBEGIN(cppcoreguidelines-pro-bounds-pointer-arithmetic, concurrency-mt-unsafe, misc-include-cleaner, google-runtime-int)
namespace {
using namespace qs::sandbox;

void waitFor(int fd, short events) {
	pollfd waiting = {.fd = fd, .events = events, .revents = 0};
	(void) poll(&waiting, 1, -1);
}

bool writeAll(int fd, const void* data, size_t size) {
	const auto* bytes = static_cast<const char*>(data);

	while (size > 0) {
		const auto count = write(fd, bytes, size);

		if (count == -1 && errno == EAGAIN) waitFor(fd, POLLOUT);
		if (count == -1 && (errno == EAGAIN || errno == EINTR)) continue;
		if (count <= 0) return false;
		bytes += count;
		size -= static_cast<size_t>(count);
	}

	return true;
}

bool readAll(int fd, void* data, size_t size) {
	auto* bytes = static_cast<char*>(data);

	while (size > 0) {
		const auto count = read(fd, bytes, size);

		if (count == -1 && errno == EAGAIN) waitFor(fd, POLLIN);
		if (count == -1 && (errno == EAGAIN || errno == EINTR)) continue;
		if (count <= 0) return false;
		bytes += count;
		size -= static_cast<size_t>(count);
	}

	return true;
}

bool sendFrame(int fd, char type, const char* data, uint32_t size) {
	std::array<char, FRAME_HEAD> head = {type};
	for (auto i = 0; i < 4; i++) head.at(i + 1) = static_cast<char>((size >> (8 * i)) & 0xff);
	return writeAll(fd, head.data(), head.size()) && (size == 0 || writeAll(fd, data, size));
}

int unreachable(const char* name) {
	(void) fprintf(stderr, "%s: the shell cannot be reached from here\n", name);
	return 126;
}

struct Call {
	std::array<char, 64> dir = {};
	// Open for both, so that neither end of the input waits for the other to open it.
	int hold = -1;
	int input = -1;
	int output = -1;
};

// Once the call is made, for passSignal().
int signalPipe = -1; // NOLINT(cppcoreguidelines-avoid-non-const-global-variables)
// NOLINTNEXTLINE(cppcoreguidelines-avoid-non-const-global-variables)
std::array<char, RELAY_SIGNAL_LENGTH + 1> signalLine = {};

// Over the pipe that the worker always reads: what the program is given as input can be stuck.
void passSignal(int number) {
	const auto error = errno;
	auto line = signalLine;
	line.at(RELAY_CALL_LENGTH) = static_cast<char>('0' + number / 10);
	line.at(RELAY_CALL_LENGTH + 1) = static_cast<char>('0' + number % 10);
	line.at(RELAY_SIGNAL_LENGTH) = '\n';
	(void) write(signalPipe, line.data(), line.size());
	errno = error;
}

// What the shell's program is to get in this one's place. SIGSTOP cannot be caught; see
// ProgramRelay::passStop().
sigset_t passedSignals() {
	sigset_t signals;
	sigemptyset(&signals);
	for (const auto number: {SIGHUP, SIGINT, SIGQUIT, SIGUSR1, SIGUSR2, SIGTERM, SIGCONT}) {
		sigaddset(&signals, number);
	}
	for (auto number = SIGRTMIN; number <= SIGRTMAX; number++) sigaddset(&signals, number);

	// As nohup leaves it. A script leaves SIGINT like that for what it starts in the background,
	// and a recorder that is stopped with it there still takes it.
	struct sigaction action = {};
	if (sigaction(SIGHUP, nullptr, &action) == 0 && action.sa_handler == SIG_IGN) {
		sigdelset(&signals, SIGHUP);
	}

	return signals;
}

void passSignals(int calls, const Call& call, const sigset_t& signals) {
	signalPipe = calls;
	memcpy(signalLine.data(), strrchr(call.dir.data(), '/') + 1, RELAY_CALL_LENGTH);

	struct sigaction action = {};
	action.sa_handler = &passSignal;
	action.sa_flags = SA_RESTART;
	for (auto number = 1; number <= SIGRTMAX; number++) {
		if (sigismember(&signals, number) == 1) sigaction(number, &action, nullptr);
	}

	sigprocmask(SIG_UNBLOCK, &signals, nullptr);
}

// Takes back a call that the worker does not have.
void removeCall(const Call& call) {
	for (const auto* file: {"request", "in", "out"}) unlink(file);
	rmdir(call.dir.data());
}

// Fills the call's directory with what was asked for and its pipes. False if it could not.
bool fillCall(Call& call, const char* cwd, int argc, char** argv) {
	const auto request = open("request", O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0600);
	if (request == -1) return false;

	const auto put = [&](const char* text) { return writeAll(request, text, strlen(text) + 1); };
	const auto* callers = getenv(CALLERS_VARIABLE);
	std::array<char, 16> pid = {};
	(void) snprintf(pid.data(), pid.size(), "%d", getpid());
	auto ok = put(callers ? callers : "") && put(cwd) && put(pid.data());
	for (auto i = 0; i < argc; i++) ok = ok && put(argv[i]);
	close(request);

	if (!ok || mkfifo("in", 0600) == -1 || mkfifo("out", 0600) == -1) return false;

	call.hold = open("in", O_RDWR | O_CLOEXEC);
	call.input = call.hold == -1 ? -1 : open("in", O_WRONLY | O_CLOEXEC);
	call.output = open("out", O_RDONLY | O_NONBLOCK | O_CLOEXEC);
	return call.input != -1 && call.output != -1;
}

// Tells the worker of a new call. False if it cannot be told.
bool sendCall(int calls, Call& call, int argc, char** argv) {
	std::array<char, 4096> cwd = {};
	if (!getcwd(cwd.data(), cwd.size())) cwd.at(0) = '\0';

	(void) snprintf(call.dir.data(), call.dir.size(), "%s/%sXXXXXX", RELAY_DIR, RELAY_CALL_PREFIX);
	if (!mkdtemp(call.dir.data()) || chdir(call.dir.data()) == -1) return false;

	if (!fillCall(call, cwd.data(), argc, argv)) {
		removeCall(call);
		return false;
	}

	// Less than what a pipe takes in one piece, so calls do not mix.
	std::array<char, RELAY_CALL_LENGTH + 1> line = {};
	memcpy(line.data(), strrchr(call.dir.data(), '/') + 1, RELAY_CALL_LENGTH);
	line.at(RELAY_CALL_LENGTH) = '\n';

	while (write(calls, line.data(), line.size()) == -1) {
		if (errno == EAGAIN) waitFor(calls, POLLOUT);
		else if (errno != EINTR) {
			removeCall(call);
			return false;
		}
	}

	return true;
}

// Stands in for the program it is named as: asks the worker for it, and is its input, its
// output and its exit code. Signals go to that program, and what it does about them is up to it.
int relayProgram(const char* name, int argc, char** argv) {
	// Started without one of these, the pipes below would take its number.
	for (auto fd = STDIN_FILENO; fd <= STDERR_FILENO; fd++) {
		if (fcntl(fd, F_GETFD) == -1) (void) open("/dev/null", O_RDWR);
	}

	// The shell's program may end without reading its input, and its exit code still counts.
	(void) signal(SIGPIPE, SIG_IGN);

	// Kept back until the worker knows whose they are.
	const auto signals = passedSignals();
	sigprocmask(SIG_BLOCK, &signals, nullptr);

	const auto calls = open(RELAY_PIPE, O_WRONLY | O_NONBLOCK | O_CLOEXEC);
	Call call;
	if (calls == -1 || !sendCall(calls, call, argc, argv)) return unreachable(name);
	passSignals(calls, call, signals);

	const auto giveUp = [&] {
		removeCall(call);
		return unreachable(name);
	};

	std::array<char, FRAME_MAX> data = {};
	// Input is read once the pipe to the worker has room for a frame of this size, which is when
	// it is writable at all. So writing never waits, and the output is always seen to end.
	constexpr size_t inputSize = PIPE_BUF - FRAME_HEAD;
	// Milliseconds that the worker gets to take the call.
	constexpr auto takenLimit = 30000;
	auto inputWanted = false;
	auto inputReady = false;
	auto inputEnded = false;
	// If the worker has answered at all. The first it sends is FRAME_TAKEN.
	auto taken = false;
	timespec started = {};
	(void) clock_gettime(CLOCK_MONOTONIC, &started);

	while (true) {
		auto limit = -1;

		if (!taken) {
			timespec now = {};
			(void) clock_gettime(CLOCK_MONOTONIC, &now);
			const auto waited =
			    (now.tv_sec - started.tv_sec) * 1000 + (now.tv_nsec - started.tv_nsec) / 1000000;
			if (waited >= takenLimit) return giveUp();
			limit = static_cast<int>(takenLimit - waited);
		}

		const auto readInput = inputWanted && !inputEnded && !inputReady;
		std::array<pollfd, 4> waiting = {{
		    {.fd = call.output, .events = POLLIN, .revents = 0},
		    {.fd = call.input, .events = static_cast<short>(inputReady ? POLLOUT : 0), .revents = 0},
		    {.fd = readInput ? STDIN_FILENO : -1, .events = POLLIN, .revents = 0},
		    {.fd = taken ? -1 : calls, .events = 0, .revents = 0},
		}};

		if (poll(waiting.data(), waiting.size(), limit) == -1) {
			if (errno == EINTR) continue;
			return 126;
		}

		const auto gone = (waiting.at(1).revents & POLLERR) != 0;
		if (waiting.at(3).revents != 0) return giveUp();

		if (waiting.at(0).revents != 0) {
			std::array<unsigned char, FRAME_HEAD> head = {};
			if (!readAll(call.output, head.data(), head.size())) return unreachable(name);
			uint32_t size = 0;
			for (auto i = 0; i < 4; i++) size |= static_cast<uint32_t>(head.at(i + 1)) << (8 * i);
			if (size > data.size() || !readAll(call.output, data.data(), size)) return unreachable(name);

			if (!taken) close(call.hold);
			taken = true;

			const auto type = static_cast<char>(head.at(0));
			if (type == FRAME_TAKEN) continue;
			if (type == FRAME_EXIT) return size == 1 ? static_cast<unsigned char>(data.at(0)) : 126;

			if (type == FRAME_INPUT_WANTED) {
				inputWanted = true;
				continue;
			}

			// With nobody left to read it this ends here, as the program itself would.
			if (!writeAll(type == FRAME_STDERR ? STDERR_FILENO : STDOUT_FILENO, data.data(), size)) {
				return 128 + SIGPIPE;
			}
		} else if (gone) {
			// The worker writes the last of the output before it closes the input.
			pollfd last = {.fd = call.output, .events = POLLIN, .revents = 0};
			if (poll(&last, 1, 0) == 0) return unreachable(name);
			continue;
		}

		if (waiting.at(2).revents != 0) inputReady = true;
		if (!inputReady || (waiting.at(1).revents & POLLOUT) == 0) continue;

		inputReady = false;
		const auto count = read(STDIN_FILENO, data.data(), inputSize);
		if (count == -1 && (errno == EINTR || errno == EAGAIN)) continue;
		inputEnded = count <= 0;
		const auto type = inputEnded ? FRAME_INPUT_END : FRAME_INPUT;
		const auto size = inputEnded ? 0 : static_cast<uint32_t>(count);
		if (!sendFrame(call.input, type, data.data(), size)) inputEnded = true;
	}
}

bool exists(const char* dir, const char* name, const char* inside = nullptr) {
	std::array<char, PATH_MAX> path = {};
	const auto* slash = inside ? "/" : "";
	const auto size =
	    snprintf(path.data(), path.size(), "%s/%s%s%s", dir, name, slash, inside ? inside : "");
	return std::cmp_less(size, path.size()) && access(path.data(), F_OK) == 0;
}

// If the shell runs this command, going by what the launcher made of Sandbox.hostPrograms.
bool isHostProgram(const char* name, const char* argument) {
	if (!exists(HOST_PROGRAMS_DIR, name)) return false;
	if (!exists(HOST_PROGRAMS_ONLY, name)) return true;
	if (!argument || *argument == '\0' || *argument == '.' || strchr(argument, '/')) return false;
	return exists(HOST_PROGRAMS_ONLY, name, argument);
}

int cannotRun(const char* name) {
	const auto missing = errno == ENOENT;
	(void) fprintf(stderr, "%s: %s\n", name, missing ? "not found" : strerror(errno));
	return missing ? 127 : 126;
}

// Runs the program that has this name on the rest of the PATH.
int runFromPath(const char* name, char** argv) {
	const auto* path = getenv("PATH");
	if (!path) path = "/usr/local/bin:/usr/bin:/bin";
	auto error = ENOENT;

	while (true) {
		const auto length = strcspn(path, ":");
		std::array<char, PATH_MAX> program = {};
		std::array<char, PATH_MAX> real = {};
		const auto size = snprintf(
		    program.data(),
		    program.size(),
		    "%.*s/%s",
		    static_cast<int>(length),
		    length == 0 ? "." : path,
		    name
		);

		if (std::cmp_less(size, program.size()) && realpath(program.data(), real.data())
		    && strcmp(real.data(), WORKER_PROGRAM) != 0)
		{
			execv(program.data(), argv);
			if (errno != ENOENT && errno != ENOTDIR) error = errno;
		}

		if (path[length] == '\0') break;
		path += length + 1;
	}

	errno = error;
	return cannotRun(name);
}

// Runs what a stand-in at a path of the system's is in the place of.
int runOwn(const char* name, char** argv) {
	std::array<char, PATH_MAX> real = {};
	std::array<char, PATH_MAX> own = {};
	if (!realpath(argv[0], real.data())) return cannotRun(name);

	const auto size = snprintf(own.data(), own.size(), "%s%s", HOST_PROGRAMS_OWN, real.data());
	if (std::cmp_less(size, own.size())) execv(own.data(), argv);
	return cannotRun(name);
}
} // namespace

int main(int argc, char** argv) {
	if (argc < 1) return 64;

	if (strcmp(argv[0], WORKER_PROGRAM) != 0) {
		// As the interpreter of a script, with the script's path before its arguments.
		const auto inPlace = argc > 1 && strcmp(argv[0], HOST_PROGRAMS_RUN) == 0;
		argc -= inPlace ? 1 : 0;
		argv += inPlace ? 1 : 0;

		const auto* slash = strrchr(argv[0], '/');
		const auto* name = slash ? slash + 1 : argv[0];

		if (!isHostProgram(name, argc > 1 ? argv[1] : nullptr)) {
			if (inPlace) return runOwn(name, argv);
			if (exists(HOST_PROGRAMS_DIR, name)) return runFromPath(name, argv);
		}

		return relayProgram(name, argc, argv);
	}

	// Arguments: the library, and dqr_main's own.
	if (argc < 2) return 64;
	auto* const args = argv + 1;

	// Where the kernel gives out huge pages freely, each of a worker's many small heaps would hold
	// a whole one.
	(void) prctl(PR_SET_THP_DISABLE, 1, 0, 0, 0);

	auto* library = dlopen(*args, RTLD_NOW | RTLD_GLOBAL);
	auto* symbol = library ? dlsym(library, "dqr_main") : nullptr;

	if (!symbol) {
		(void) fprintf(stderr, "%s\n", dlerror());
		return 127;
	}

	// NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
	return reinterpret_cast<int (*)(int, char**)>(symbol)(argc - 1, args);
}
// NOLINTEND(cppcoreguidelines-pro-bounds-pointer-arithmetic, concurrency-mt-unsafe, misc-include-cleaner, google-runtime-int)
