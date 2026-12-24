#include <cstdio>

#include <dlfcn.h>
#include <linux/prctl.h>
#include <sys/prctl.h>

// What a worker's process starts as: the least that gets from an executable into the library, so
// that a worker carries nothing of the program its shell lives in. It is built into the library,
// which hands it to each sandbox; see workerProgram().
//
// Arguments: the library, and dqr_main's own.
int main(int argc, char** argv) {
	if (argc < 2) return 64;
	auto* const args = argv + 1; // NOLINT(cppcoreguidelines-pro-bounds-pointer-arithmetic)

	// Where the kernel gives out huge pages freely, each of a worker's many small heaps would hold
	// a whole one.
	(void) prctl(PR_SET_THP_DISABLE, 1, 0, 0, 0);

	auto* library = dlopen(*args, RTLD_NOW | RTLD_GLOBAL);
	auto* symbol = library ? dlsym(library, "dqr_main") : nullptr;

	if (!symbol) {
		(void) fprintf(stderr, "%s\n", dlerror()); // NOLINT(concurrency-mt-unsafe)
		return 127;
	}

	// NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
	return reinterpret_cast<int (*)(int, char**)>(symbol)(argc - 1, args);
}
