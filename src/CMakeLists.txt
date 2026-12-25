include(GNUInstallDirs)

# Every module links into the `quickshell` target, so the target name stays
# while the artifact becomes libdux-qt-runtime.so with a C entry point.
qt_add_library(quickshell SHARED capi.cpp)

set_target_properties(quickshell PROPERTIES
	OUTPUT_NAME dux-qt-runtime
	VERSION ${PROJECT_VERSION}
	SOVERSION 0
)

target_compile_definitions(quickshell PRIVATE DQR_BUILD)

target_include_directories(quickshell PUBLIC
	$<BUILD_INTERFACE:${CMAKE_SOURCE_DIR}/include>
	$<INSTALL_INTERFACE:${CMAKE_INSTALL_INCLUDEDIR}>
)

install(TARGETS quickshell
	LIBRARY DESTINATION ${CMAKE_INSTALL_LIBDIR}
	ARCHIVE DESTINATION ${CMAKE_INSTALL_LIBDIR}
	RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR}
)
install(DIRECTORY ${CMAKE_SOURCE_DIR}/include/dux-qt-runtime DESTINATION ${CMAKE_INSTALL_INCLUDEDIR})

# Type info for linters and editors only; the library loads its modules from compiled-in resources.
set(QS_QML_TYPES_DIR ${CMAKE_INSTALL_FULL_DATADIR}/dux-qt-runtime/qml)
set(QS_QML_TYPES_BUILD_DIR ${QT_QML_OUTPUT_DIRECTORY})
file(RELATIVE_PATH QS_QML_TYPES_LIB_RELATIVE ${CMAKE_INSTALL_FULL_LIBDIR} ${QS_QML_TYPES_DIR})
file(RELATIVE_PATH QS_QML_TYPES_PREFIX_RELATIVE ${CMAKE_INSTALL_PREFIX} ${QS_QML_TYPES_DIR})
if(QS_QML_TYPES_PREFIX_RELATIVE MATCHES "^\\.\\./")
	set(QS_PC_QML_TYPES_DIR ${QS_QML_TYPES_DIR})
else()
	set(QS_PC_QML_TYPES_DIR "\${prefix}/${QS_QML_TYPES_PREFIX_RELATIVE}")
endif()

# Lint scripts find these dirs by the marker, however the path to them is spelled.
file(MAKE_DIRECTORY ${QT_QML_OUTPUT_DIRECTORY})
file(TOUCH ${QT_QML_OUTPUT_DIRECTORY}/.dux-qt-runtime)
install(DIRECTORY ${QT_QML_OUTPUT_DIRECTORY}/
	DESTINATION ${CMAKE_INSTALL_DATADIR}/dux-qt-runtime/qml
	FILES_MATCHING PATTERN "qmldir" PATTERN "*.qmltypes" PATTERN "*.qml" PATTERN ".dux-qt-runtime"
)

configure_file(${CMAKE_SOURCE_DIR}/dux-qt-runtime.pc.in ${CMAKE_BINARY_DIR}/dux-qt-runtime.pc @ONLY)
install(FILES ${CMAKE_BINARY_DIR}/dux-qt-runtime.pc DESTINATION ${CMAKE_INSTALL_LIBDIR}/pkgconfig)

if (BUILD_EXECUTABLE)
	qt_add_executable(dux-qt-runtime-bin main.cpp)
	set_target_properties(dux-qt-runtime-bin PROPERTIES OUTPUT_NAME dux-qt-runtime)
	target_link_libraries(dux-qt-runtime-bin PRIVATE quickshell)
	install(TARGETS dux-qt-runtime-bin RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
endif()

add_subdirectory(build)
target_link_libraries(quickshell PRIVATE quickshell-build)
add_subdirectory(launch)
add_subdirectory(core)
add_subdirectory(debug)
add_subdirectory(ipc)
add_subdirectory(window)
add_subdirectory(io)
add_subdirectory(widgets)
add_subdirectory(ui)
add_subdirectory(windowmanager)

if (CRASH_HANDLER)
	add_subdirectory(crash)
endif()

if (DBUS)
	add_subdirectory(dbus)
endif()

# Without wayland the Quickshell.Wayland types that apps use stay importable.
if (WAYLAND)
	add_subdirectory(wayland)
else()
	add_subdirectory(wayland/fallback)
endif()

# After wayland: reuses its protocol targets.
if (WAYLAND AND SANDBOX)
	add_subdirectory(sandbox)
endif()

if (X11)
	add_subdirectory(x11)
endif()

if (I3)
	add_subdirectory(x11/i3)
endif()

add_subdirectory(services)

if (BLUETOOTH)
	add_subdirectory(bluetooth)
endif()

if (NETWORK)
	add_subdirectory(network)
endif()
