#pragma once

// What a worker and the programs it stands in for agree on. Used by program.cpp, which has
// nothing but the C library.

namespace qs::sandbox {

// The program's path in the sandbox, and so the name of a worker's process.
constexpr const char* WORKER_PROGRAM = "/dux-qt-worker";
// First on the sandbox's PATH: the programs the shell runs for the worker, by name, each a link
// to the worker's own.
constexpr const char* HOST_PROGRAMS_DIR = "/dux-programs";
// In it, a directory for each program the shell runs only with some first arguments, which holds
// one directory for each of those.
constexpr const char* HOST_PROGRAMS_ONLY = "/dux-programs/.only";
// A script that starts the worker's program under this name is in the place of each host program
// in the system's directories, as one a script calls by its path. What was there is below the
// other, at the same path.
constexpr const char* HOST_PROGRAMS_RUN = "/dux-programs/.run";
constexpr const char* HOST_PROGRAMS_OWN = "/dux-programs/.own";

// The worker's own runtime directory, and what the relay has in it.
constexpr const char* RUNTIME_DIR = "/run/sandbox";
constexpr const char* RELAY_DIR = "/run/sandbox/programs";
constexpr const char* RELAY_PIPE = "/run/sandbox/programs/calls";
// Each call has a directory with this prefix and six more letters.
constexpr const char* RELAY_CALL_PREFIX = "call.";
constexpr int RELAY_CALL_LENGTH = 11;
// On the pipe, a line with a call's name is a new call. With two digits after it, it is a signal
// that the program got.
constexpr int RELAY_SIGNAL_LENGTH = RELAY_CALL_LENGTH + 2;

// Whose code started a process, for the program it may end up asking for: files, a line each.
constexpr const char* CALLERS_VARIABLE = "DUX_SANDBOX_CALLERS";

// In a call's directory: `request` holds the callers, the working directory, the program's
// process id and the command line, each ending in a NUL. The pipe `in` leads to the worker and
// `out` back. Both carry frames of a type, a length of four bytes with the lowest first, and that
// many bytes.
// The program is gone when `in` has no writer left.
//
// The worker has opened both pipes and removed their names, and so they end with it.
constexpr char FRAME_TAKEN = 't';
constexpr char FRAME_INPUT = 'i';
constexpr char FRAME_INPUT_END = 'e';
// The shell's program runs and takes input. Until then the program's own is left alone, as a
// script may have more to read from it.
constexpr char FRAME_INPUT_WANTED = 'w';
constexpr char FRAME_STDOUT = 'o';
constexpr char FRAME_STDERR = 'r';
// One byte, the exit code.
constexpr char FRAME_EXIT = 'x';
constexpr int FRAME_HEAD = 5;
constexpr int FRAME_MAX = 65536;

} // namespace qs::sandbox
