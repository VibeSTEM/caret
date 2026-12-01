if("${CARET_APP_VERSION}" STREQUAL "")
  message(FATAL_ERROR "缺少 Cargo 提供的应用版本")
endif()

execute_process(
  COMMAND "${CARET_APP_EXECUTABLE}" --version
  RESULT_VARIABLE _result
  OUTPUT_VARIABLE _stdout)
if(NOT "${_result}" STREQUAL "0" OR NOT "${_stdout}" STREQUAL "${CARET_APP_VERSION}\n")
  message(FATAL_ERROR "期望 --version 输出 ${CARET_APP_VERSION} 并成功退出，实际退出码 ${_result}，输出 [${_stdout}]")
endif()
