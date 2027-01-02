function (qs_test name)
	add_executable(${name} ${ARGN})
	target_link_libraries(${name} PRIVATE Qt::Core Qt::Test)
	add_test(NAME ${name} WORKING_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}" COMMAND $<TARGET_FILE:${name}>)
endfunction()

qs_test(sandbox-channel channel.cpp ../channel.cpp ../sentfiles.cpp)
qs_test(sandbox-hostfile hostfile.cpp ../hostfile.cpp ../hostfile.hpp)
qs_test(sandbox-playbackposition playbackposition.cpp ../playbackposition.cpp ../playbackposition.hpp)
target_link_libraries(sandbox-playbackposition PRIVATE Qt::Qml)

# e2e needs bubblewrap and user namespaces. layers and dmabuf also need a compositor, which
# DQR_TEST_WAYLAND_DISPLAY names, so that they never use the one of the session.
function (qs_skippable_test name)
	add_test(NAME ${name} WORKING_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}" COMMAND $<TARGET_FILE:${name}>)
	set_tests_properties(${name} PROPERTIES SKIP_REGULAR_EXPRESSION "SKIP: ;SKIP   : [A-Za-z]+::initTestCase")
endfunction()

add_executable(sandbox-e2e e2e.cpp support.cpp)
target_link_libraries(sandbox-e2e PRIVATE Qt::Quick Qt::Network Qt::Test quickshell)
target_compile_definitions(sandbox-e2e PRIVATE SANDBOX_TEST_DATA="${CMAKE_CURRENT_SOURCE_DIR}/e2e")
qs_skippable_test(sandbox-e2e)

add_executable(sandbox-layers layers.cpp support.cpp)
target_link_libraries(sandbox-layers PRIVATE
	Qt::Quick Qt::Test quickshell PkgConfig::sandbox-deps wlsp-wayland wlsp-xdg-shell wlsp-layer-shell
)
target_compile_definitions(sandbox-layers PRIVATE SANDBOX_TEST_DATA="${CMAKE_CURRENT_SOURCE_DIR}/layers")
qs_skippable_test(sandbox-layers)

set(XDG_SHELL_CLIENT_HEADER "${CMAKE_CURRENT_BINARY_DIR}/wayland-xdg-shell-client-protocol.h")
add_custom_command(
	OUTPUT "${XDG_SHELL_CLIENT_HEADER}"
	COMMAND Wayland::Scanner client-header "${SANDBOX_WAYLAND_PROTOCOLS}/stable/xdg-shell/xdg-shell.xml" "${XDG_SHELL_CLIENT_HEADER}"
)

set(LAYER_SHELL_CLIENT_HEADER "${CMAKE_CURRENT_BINARY_DIR}/wayland-wlr-layer-shell-unstable-v1-client-protocol.h")
add_custom_command(
	OUTPUT "${LAYER_SHELL_CLIENT_HEADER}"
	COMMAND Wayland::Scanner client-header "${CMAKE_CURRENT_SOURCE_DIR}/../../wayland/wlr_layershell/wlr-layer-shell-unstable-v1.xml" "${LAYER_SHELL_CLIENT_HEADER}"
)

add_executable(sandbox-hostile
	hostile.cpp
	support.cpp
	"${XDG_SHELL_CLIENT_HEADER}"
	"${LAYER_SHELL_CLIENT_HEADER}"
)

target_include_directories(sandbox-hostile PRIVATE "${CMAKE_CURRENT_BINARY_DIR}")
target_link_libraries(sandbox-hostile PRIVATE
	Qt::Quick Qt::Test quickshell wayland-client
	PkgConfig::sandbox-deps
	wlsp-wayland wlsp-xdg-shell wlsp-viewporter wlsp-fractional-scale wlsp-layer-shell
)
add_test(NAME sandbox-hostile WORKING_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}" COMMAND $<TARGET_FILE:sandbox-hostile>)

if (TARGET wlsp-linux-dmabuf)
	set(LINUX_DMABUF_CLIENT_HEADER "${CMAKE_CURRENT_BINARY_DIR}/wayland-linux-dmabuf-v1-client-protocol.h")
	add_custom_command(
		OUTPUT "${LINUX_DMABUF_CLIENT_HEADER}"
		COMMAND Wayland::Scanner client-header "${SANDBOX_WAYLAND_PROTOCOLS}/stable/linux-dmabuf/linux-dmabuf-v1.xml" "${LINUX_DMABUF_CLIENT_HEADER}"
	)

	add_executable(sandbox-dmabuf dmabuf.cpp support.cpp "${LINUX_DMABUF_CLIENT_HEADER}" "${XDG_SHELL_CLIENT_HEADER}")
	target_include_directories(sandbox-dmabuf PRIVATE "${CMAKE_CURRENT_BINARY_DIR}")
	target_link_libraries(sandbox-dmabuf PRIVATE
		Qt::Quick Qt::Test quickshell wayland-client
		PkgConfig::sandbox-deps PkgConfig::sandbox-drm
		wlsp-wayland wlsp-xdg-shell wlsp-viewporter wlsp-fractional-scale wlsp-layer-shell
		wlsp-linux-dmabuf
		wl-proto-xdg-shell-wl wl-proto-linux-dmabuf-v1-wl
	)
	qs_skippable_test(sandbox-dmabuf)
endif()

if (NETWORK)
	qs_test(sandbox-netproxy netproxy.cpp)
	target_link_libraries(sandbox-netproxy PRIVATE Qt::Network quickshell)
endif()
