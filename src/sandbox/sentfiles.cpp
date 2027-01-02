#include "sentfiles.hpp"
#include <array>
#include <cerrno>
#include <cstddef>
#include <cstring>
#include <system_error>
#include <thread>
#include <vector>

#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <unistd.h>

namespace qs::sandbox {

namespace {
// The most that Linux takes with one message. What there is no room for it would close at once.
constexpr size_t MAX_FILES = 253;

void closeElsewhere(const std::vector<int>& fds) {
	const auto closeAll = [fds] {
		for (const auto fd: fds) close(fd);
	};

	try {
		std::thread(closeAll).detach();
	} catch (const std::system_error&) {
		// There are too many threads already.
		closeAll();
	}
}
} // namespace

ssize_t receive(int fd, char* data, size_t size, bool& files) {
	iovec io = {.iov_base = data, .iov_len = size}; // NOLINT(misc-include-cleaner)
	alignas(cmsghdr) std::array<char, CMSG_SPACE(MAX_FILES * sizeof(int))> control {};

	msghdr message = {};
	message.msg_iov = &io;
	message.msg_iovlen = 1;
	message.msg_control = control.data();
	message.msg_controllen = control.size();

	const auto count = recvmsg(fd, &message, MSG_DONTWAIT | MSG_CMSG_CLOEXEC);
	if (count == -1) return -1;

	const auto error = errno;
	std::vector<int> fds;

	// NOLINTBEGIN
	for (auto* header = CMSG_FIRSTHDR(&message); header; header = CMSG_NXTHDR(&message, header)) {
		if (header->cmsg_level != SOL_SOCKET || header->cmsg_type != SCM_RIGHTS) continue;
		const auto before = fds.size();
		const auto bytes = header->cmsg_len - CMSG_LEN(0);
		fds.resize(before + bytes / sizeof(int));
		memcpy(fds.data() + before, CMSG_DATA(header), bytes);
	}
	// NOLINTEND

	files = !fds.empty() || (message.msg_flags & MSG_CTRUNC) != 0;
	if (!fds.empty()) closeElsewhere(fds);
	errno = error;
	return count;
}

bool closeSent(int fd) {
	struct stat info = {};

	if (fstat(fd, &info) == 0 && S_ISFIFO(info.st_mode)) {
		close(fd);
		return true;
	}

	closeElsewhere({fd});
	return false;
}

} // namespace qs::sandbox
