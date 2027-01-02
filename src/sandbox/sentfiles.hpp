#pragma once

#include <cstddef>

#include <sys/types.h>

namespace qs::sandbox {

// A worker can send files over the sockets it shares with the shell. To close one can take as long
// as its driver or the other side of it likes, and everything in the shell would wait for that.

// Reads from such a socket without waiting, as read() does. Sets `files` if any came along, which
// are closed on a thread of their own.
ssize_t receive(int fd, char* data, size_t size, bool& files);

// Closes a file that a worker sent, at once only if it is a pipe. False if it was not one.
bool closeSent(int fd);

} // namespace qs::sandbox
