#pragma once

#if !defined(_WIN32)
#define DQR_EXPORT
#elif defined(DQR_BUILD)
#define DQR_EXPORT __declspec(dllexport)
#else
#define DQR_EXPORT __declspec(dllimport)
#endif

#ifdef __cplusplus
extern "C" {
#endif

/* Runs the quickshell command line (same argv contract as the qs binary,
 * argv[0] included) and returns its exit code. Call once per process from
 * the main thread. */
DQR_EXPORT int dqr_main(int argc, char** argv);

DQR_EXPORT const char* dqr_version(void);
DQR_EXPORT const char* dqr_git_revision(void);
DQR_EXPORT void dqr_set_app_handler(void (*handler)(int event, const char *text));

#ifdef __cplusplus
}
#endif
