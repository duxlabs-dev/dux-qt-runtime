add_executable(xkb xkb.cpp)
target_link_libraries(xkb PRIVATE Qt::Test Qt::Qml quickshell-xkb)
add_test(NAME xkb WORKING_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}" COMMAND $<TARGET_FILE:xkb>)
