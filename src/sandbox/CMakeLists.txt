find_package(PkgConfig REQUIRED)
find_package(WaylandScanner REQUIRED)
pkg_check_modules(sandbox-deps REQUIRED IMPORTED_TARGET wayland-server xkbcommon)

pkg_get_variable(SANDBOX_WAYLAND_PROTOCOLS wayland-protocols pkgdatadir)
pkg_get_variable(SANDBOX_WAYLAND_CORE wayland-scanner pkgdatadir)

# Server side of a protocol, with qtwaylandscanner's C++ wrappers. The interface symbols come
# from the client target of the same protocol when one exists, and from libwayland for the core.
function (wl_server_proto target name dir)
	set(PROTO_BUILD_PATH ${CMAKE_CURRENT_BINARY_DIR}/wl-proto/${name})
	file(MAKE_DIRECTORY ${PROTO_BUILD_PATH})

	set(WS_SERVER_HEADER "${PROTO_BUILD_PATH}/wayland-${name}-server-protocol.h")
	set(QWS_SERVER_HEADER "${PROTO_BUILD_PATH}/qwayland-server-${name}.h")
	set(QWS_SERVER_CODE "${PROTO_BUILD_PATH}/qwayland-server-${name}.cpp")
	set(PATH "${dir}/${name}.xml")

	add_custom_command(
		OUTPUT "${WS_SERVER_HEADER}"
		COMMAND Wayland::Scanner server-header "${PATH}" "${WS_SERVER_HEADER}"
		DEPENDS Wayland::Scanner "${PATH}"
	)

	add_custom_command(
		OUTPUT "${QWS_SERVER_HEADER}"
		COMMAND Qt6::qtwaylandscanner server-header "${PATH}" > "${QWS_SERVER_HEADER}"
		DEPENDS Qt6::qtwaylandscanner "${PATH}"
	)

	add_custom_command(
		OUTPUT "${QWS_SERVER_CODE}"
		COMMAND Qt6::qtwaylandscanner server-code "${PATH}" > "${QWS_SERVER_CODE}"
		DEPENDS Qt6::qtwaylandscanner "${PATH}"
	)

	add_library(${target} STATIC ${WS_SERVER_HEADER} ${QWS_SERVER_HEADER} ${QWS_SERVER_CODE})
	target_include_directories(${target} PUBLIC ${PROTO_BUILD_PATH})
	target_link_libraries(${target} PUBLIC Qt6::Core PkgConfig::sandbox-deps)

	if ("${name}" STREQUAL "wayland")
		return()
	endif()

	if (NOT TARGET wl-proto-${name}-wl)
		set(WS_CODE "${PROTO_BUILD_PATH}/wayland-${name}.c")

		add_custom_command(
			OUTPUT "${WS_CODE}"
			COMMAND Wayland::Scanner private-code "${PATH}" "${WS_CODE}"
			DEPENDS Wayland::Scanner "${PATH}"
		)

		add_library(wl-proto-${name}-wl STATIC ${WS_CODE})
	endif()

	target_link_libraries(${target} PUBLIC wl-proto-${name}-wl)
endfunction()

wl_server_proto(wlsp-wayland wayland "${SANDBOX_WAYLAND_CORE}")
wl_server_proto(wlsp-xdg-shell xdg-shell "${SANDBOX_WAYLAND_PROTOCOLS}/stable/xdg-shell")
wl_server_proto(wlsp-viewporter viewporter "${SANDBOX_WAYLAND_PROTOCOLS}/stable/viewporter")
wl_server_proto(wlsp-fractional-scale fractional-scale-v1 "${SANDBOX_WAYLAND_PROTOCOLS}/staging/fractional-scale")
wl_server_proto(wlsp-layer-shell wlr-layer-shell-unstable-v1 "${CMAKE_CURRENT_SOURCE_DIR}/../wayland/wlr_layershell")
# Its popups are xdg-shell's.
target_link_libraries(wl-proto-wlr-layer-shell-unstable-v1-wl wl-proto-xdg-shell-wl)

qt_add_library(quickshell-sandbox STATIC
	channel.cpp
	sentfiles.cpp
	clipboard.cpp
	compositor.cpp
	surface.cpp
	shm.cpp
	xdgshell.cpp
	layershell.cpp
	layerhost.cpp
	seat.cpp
	hostkeyboard.cpp
	launcher.cpp
	hostfile.cpp
	hostprocess.cpp
	programrelay.cpp
	workerfiles.cpp
	playbackposition.cpp
	confine.cpp
	sandbox.cpp
	surfaceitem.cpp
	window.cpp
	worker.cpp
)

# What workers start as, which launcher.cpp holds.
set(WORKER_PROGRAM_DIR "${CMAKE_CURRENT_BINARY_DIR}/program")
add_executable(dux-qt-worker program.cpp)
set_target_properties(dux-qt-worker PROPERTIES RUNTIME_OUTPUT_DIRECTORY "${WORKER_PROGRAM_DIR}")
target_link_libraries(dux-qt-worker PRIVATE ${CMAKE_DL_LIBS})
target_link_options(dux-qt-worker PRIVATE -s LINKER:--as-needed)

set_source_files_properties(launcher.cpp PROPERTIES OBJECT_DEPENDS "${WORKER_PROGRAM_DIR}/dux-qt-worker")
target_compile_definitions(quickshell-sandbox PRIVATE
	WORKER_PROGRAM_FILE="${WORKER_PROGRAM_DIR}/dux-qt-worker"
)

qt_add_qml_module(quickshell-sandbox
	URI Quickshell.Sandbox
	VERSION 0.1
	DEPENDENCIES QtQuick
)

qs_add_module_deps_light(quickshell-sandbox quickshell-core quickshell-window)

target_link_libraries(quickshell-sandbox PRIVATE
	Qt::Quick Qt::QuickPrivate Qt::WaylandClient Qt::WaylandClientPrivate wayland-client
	PkgConfig::sandbox-deps
	wlsp-wayland wlsp-xdg-shell wlsp-viewporter wlsp-fractional-scale wlsp-layer-shell
)

# Workers on the GPU hand over dmabufs, which the buffer module knows how to sample.
if (TARGET quickshell-wayland-buffer)
	wl_server_proto(wlsp-linux-dmabuf linux-dmabuf-v1 "${SANDBOX_WAYLAND_PROTOCOLS}/stable/linux-dmabuf")
	pkg_check_modules(sandbox-drm REQUIRED IMPORTED_TARGET libdrm)
	find_package(VulkanHeaders REQUIRED)

	target_sources(quickshell-sandbox PRIVATE dmabuf.cpp)
	target_compile_definitions(quickshell-sandbox PRIVATE QS_SANDBOX_DMABUF)
	target_link_libraries(quickshell-sandbox PRIVATE
		quickshell-wayland-buffer wlsp-linux-dmabuf PkgConfig::sandbox-drm Vulkan::Headers
	)
endif()

# Workers reach the hosts they were given through the shell.
if (NETWORK)
	target_sources(quickshell-sandbox PRIVATE netproxy.cpp)
	target_compile_definitions(quickshell-sandbox PRIVATE QS_SANDBOX_PROXY)
	target_link_libraries(quickshell-sandbox PRIVATE Qt::Network)
endif()

qs_module_pch(quickshell-sandbox SET large)

target_link_libraries(quickshell PRIVATE quickshell-sandboxplugin)

target_compile_definitions(quickshell-launch PRIVATE QS_SANDBOX)
target_link_libraries(quickshell-launch PRIVATE quickshell-sandbox)

if (BUILD_TESTING)
	add_subdirectory(test)
endif()
