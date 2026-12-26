# Caret.Shell。qt_add_qml_module 与 qml/ 目录放在一起。模块不链接 Rust。

set_source_files_properties(Themes/Theme.qml PROPERTIES QT_QML_SINGLETON_TYPE TRUE)
set(QT_QML_OUTPUT_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}/..")

set(CARET_SHELL_QML_FILES
    App.qml
    WindowTitleBar.qml
    WindowCloseFlow.qml
    WindowCommandBar.qml
    PageSurface.qml
    WindowStatusBar.qml
    Themes/Theme.qml
    Components/Atoms/CommandBarTabButton.qml
    Components/Atoms/ThemedNumericField.qml
    Components/Atoms/ThemedButton.qml
    Components/Atoms/ThemedCheckBox.qml
    Components/Atoms/ThemedSwitch.qml
    Components/Atoms/TitleBarPillButton.qml
    Components/Atoms/CommandCandidateItem.qml
    Components/Atoms/AutoScrollText.qml
    Components/Atoms/HighlightBackground.qml
    Components/Atoms/ScrollableListView.qml
    Components/Atoms/ThemedRadioButton.qml
    Components/Atoms/ThemedComboBox.qml
    Components/Atoms/ThemedLabel.qml
    Components/Atoms/ThemedToolButton.qml
    Components/Atoms/ThemedTextField.qml
    Components/Atoms/ThemedIcon.qml
    Canvas/DocumentCanvasPointerHandler.qml
    Canvas/CommandCompletion.qml
    Canvas/CommandPopupFrame.qml
    Canvas/CommandSuggestionPopup.qml
    Canvas/FontPickerPopup.qml
    Canvas/CommandInputHandler.qml
    Components/Composites/DocumentModeSelector.qml
    Components/Composites/ShareButton.qml
    Components/Composites/DialogTitleBar.qml
    Components/Composites/DialogWindow.qml
    Components/Composites/DialogFrame.qml
    Components/Composites/DialogButtonRow.qml
    Components/Composites/SuggestionListPopup.qml
    Dialogs/NewProjectDialog.qml
    Dialogs/RecoveryDialog.qml
    Dialogs/SaveConflictDialog.qml
    Dialogs/UnsavedChangesDialog.qml
    Dialogs/SettingsDialog.qml
    Dialogs/LanguageSettingsPage.qml
    Dialogs/ThemeSettingsPage.qml
    Dialogs/PreferencesSettingsPage.qml)

if(UNIX AND NOT APPLE)
  # Linux 上 qtpaths 与 ICU 73 的 qmlls 辅助文件可以跳过，不影响资源和 typeinfo。
  set(CARET_QML_MODULE_OPTIONS __QT_INTERNAL_NO_GENERATE_QMLLS_BUILD_INI)
endif()

qt_add_qml_module(
  caret_shell
  STATIC
  URI
  Caret.Shell
  VERSION
  1.0
  DEPENDENCIES
  Caret.Adapters
  Caret.Canvas
  Caret.ViewModels
  RESOURCE_PREFIX
  /qt/qml
  ${CARET_QML_MODULE_OPTIONS}
  QML_FILES
  ${CARET_SHELL_QML_FILES})
set_target_properties(caret_shell PROPERTIES EXPORT_NAME shell)
caret_native_defaults(caret_shell)
add_library(caret::shell ALIAS caret_shell)
target_link_libraries(caret_shell PRIVATE caret::adapters Qt6::QuickDialogs2)

qt_add_resources(
  caret_shell
  caret_shell_themes
  PREFIX
  "/qt/qml/Caret/Shell"
  FILES
  Themes/gui-default.vs
  Themes/light.vs
  Themes/dark.vs)

set(CARET_SHELL_ICON_FILES
    icons/caret.svg
    icons/check.svg
    icons/close.svg
    icons/comments.svg
    icons/mode-edit.svg
    icons/mode-review.svg
    icons/mode-view.svg
    icons/open.svg
    icons/redo.svg
    icons/right.svg
    icons/save.svg
    icons/search.svg
    icons/share.svg
    icons/settings.svg
    icons/undo.svg
    icons/zoom-in.svg
    icons/zoom-out.svg)
qt_add_resources(caret_shell "caret_shell_icons" PREFIX "/qt/qml/Caret/Shell" FILES
                 ${CARET_SHELL_ICON_FILES})

if(BUILD_TESTING)
  caret_require_googletest()
  add_executable(
    caret_code_font_failure_test
    ../native/adapters/fonts/code.cpp ../native/adapters/fonts/code.hpp
    ../tests/cpp/shell/code_font_failure_test.cpp)
  qt_add_resources(
    caret_code_font_failure_test
    caret_code_fonts
    PREFIX
    "/caret/fonts"
    BASE
    "${CMAKE_CURRENT_SOURCE_DIR}/../resources/fonts/code/jetbrains-mono"
    FILES
    "${CMAKE_CURRENT_SOURCE_DIR}/../resources/fonts/code/jetbrains-mono/JetBrainsMono-Regular.ttf")
  caret_native_defaults(caret_code_font_failure_test)
  target_include_directories(caret_code_font_failure_test
                             PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/../native/adapters/fonts")
  target_link_libraries(caret_code_font_failure_test PRIVATE Qt6::Gui Qt6::Test)
  if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
    if(NOT TARGET PkgConfig::Fontconfig)
      find_package(PkgConfig REQUIRED)
      pkg_check_modules(Fontconfig REQUIRED IMPORTED_TARGET fontconfig)
    endif()
    target_link_libraries(caret_code_font_failure_test PRIVATE PkgConfig::Fontconfig)
    target_compile_definitions(caret_code_font_failure_test PRIVATE CARET_TEST_FONTCONFIG_CLEANUP)
  endif()
  add_test(NAME caret_code_font_failure_test COMMAND caret_code_font_failure_test)
  set(_caret_code_font_failure_test_environment
      "QT_QPA_PLATFORM=offscreen;QT_PLUGIN_PATH=${QT_STAGING}/plugins;QT_FORCE_STDERR_LOGGING=1")
  set_tests_properties(
    caret_code_font_failure_test PROPERTIES LABELS "qml" ENVIRONMENT
                                            "${_caret_code_font_failure_test_environment}")

  if(APPLE AND NOT IOS)
    add_executable(caret_mac_key_translation_test ../tests/cpp/shell/mac_key_translation_test.cpp)
    caret_native_defaults(caret_mac_key_translation_test)
    target_link_libraries(caret_mac_key_translation_test PRIVATE caret_canvas Qt6::Gui Qt6::Test)
    caret_add_qml_test(Qml.MacKeyTranslation caret_mac_key_translation_test "")
  endif()

  add_executable(
    caret_shell_load_test
    ../tests/cpp/shell/main.cpp
    ../tests/cpp/shell/shell_test_support.cpp
    ../tests/cpp/shell/shell_test_support.hpp
    ../tests/cpp/shell/shell_load_test.cpp
    ../tests/cpp/shell/shell_load_test.hpp
    ../tests/cpp/shell/shell_document_path_test.cpp
    ../tests/cpp/shell/shell_document_path_test.hpp
    ../tests/cpp/shell/shell_window_chrome_test.cpp
    ../tests/cpp/shell/shell_window_chrome_test.hpp
    ../tests/cpp/shell/shell_document_canvas_test.cpp
    ../tests/cpp/shell/shell_document_canvas_test.hpp
    ../tests/cpp/shell/shell_document_interaction_test.cpp
    ../tests/cpp/shell/shell_document_interaction_test.hpp
    ../tests/cpp/shell/shell_document_file_test.cpp
    ../tests/cpp/shell/shell_document_file_test.hpp
    ../tests/cpp/shell/shell_document_close_test.cpp
    ../tests/cpp/shell/shell_document_close_test.hpp
    ../tests/cpp/shell/shell_document_navigation_test.cpp
    ../tests/cpp/shell/shell_document_navigation_test.hpp
    ../tests/cpp/shell/shell_layout_snapshot_validation_test.cpp
    ../tests/cpp/shell/shell_layout_snapshot_validation_test.hpp
    ../tests/cpp/shell/shell_document_autosave_test.cpp
    ../tests/cpp/shell/shell_document_autosave_test.hpp
    ../tests/cpp/shell/shell_document_recovery_test.cpp
    ../tests/cpp/shell/shell_document_recovery_test.hpp
    ../tests/cpp/shell/shell_theme_catalog_test.cpp
    ../tests/cpp/shell/shell_theme_catalog_test.hpp)
  caret_native_defaults(caret_shell_load_test)
  target_compile_definitions(
    caret_shell_load_test PRIVATE "CARET_SOURCE_DIR=\"${CMAKE_CURRENT_SOURCE_DIR}/..\""
                                  "CARET_QML_IMPORT_PATH=\"${QT_QML_OUTPUT_DIRECTORY}\"")
  target_link_libraries(
    caret_shell_load_test
    PRIVATE caret_adapters
            caret_adaptersplugin
            caret_shell
            caret_shellplugin
            caret_canvas
            caret_canvasplugin
            caret_viewmodels
            caret_viewmodelsplugin
            Qt6::Gui
            Qt6::Qml
            Qt6::Quick
            Qt6::QuickControls2
            Qt6::Test
            GTest::gmock)
  if(CARET_ENABLE_APP)
    target_compile_definitions(caret_shell_load_test PRIVATE CARET_ENABLE_APP=1)
    target_include_directories(caret_shell_load_test PRIVATE "${CARET_FFI_INCLUDE_DIR}")
    target_link_libraries(caret_shell_load_test PRIVATE caret_ffi)
    if(TARGET caret_i18n)
      target_link_libraries(caret_shell_load_test PRIVATE caret_i18n)
    endif()
  endif()
  # 下列 caret_shell_load_test 用例按测试类拆分为独立并行 CTest 项（对应
  # tests/cpp/shell/main.cpp 中的 0..11 索引）。会初始化 QML 引擎或创建窗口的项
  # 统一带 qt-qml-runtime label 供 Linux TSan 按类排除（见 crates/caret-xtask/src/sanitize.rs）。
  # PreferencesWithoutRuntime 只构造 PreferencesViewModel、不创建引擎，保持运行，不加该 label。
  caret_add_qml_test(Qml.ShellLoad caret_shell_load_test "qml;qt-qml-runtime" --caret-test-class 0)
  caret_add_qml_test(Qml.DocumentPath caret_shell_load_test "qml;qt-qml-runtime" --caret-test-class
                     1)
  caret_add_qml_test(Qml.WindowChrome caret_shell_load_test "qml;qt-qml-runtime" --caret-test-class
                     2)
  caret_add_qml_test(Qml.DocumentCanvas caret_shell_load_test "qml;qt-qml-runtime"
                     --caret-test-class 3)
  caret_add_qml_test(Qml.DocumentInteraction caret_shell_load_test "qml;qt-qml-runtime"
                     --caret-test-class 4)
  caret_add_qml_test(Qml.DocumentFile caret_shell_load_test "qml;qt-qml-runtime" --caret-test-class
                     5)
  caret_add_qml_test(Qml.DocumentClose caret_shell_load_test "qml;qt-qml-runtime"
                     --caret-test-class 6)
  caret_add_qml_test(Qml.DocumentNavigation caret_shell_load_test "qml;qt-qml-runtime"
                     --caret-test-class 7)
  caret_add_qml_test(Qml.LayoutSnapshotValidation caret_shell_load_test "qml;qt-qml-runtime"
                     --caret-test-class 8)
  caret_add_qml_test(Qml.DocumentAutoSave caret_shell_load_test "qml;qt-qml-runtime"
                     --caret-test-class 9)
  caret_add_qml_test(Qml.DocumentRecovery caret_shell_load_test "qml;qt-qml-runtime"
                     --caret-test-class 10)
  caret_add_qml_test(Qml.ThemeCatalog caret_shell_load_test "qml;qt-qml-runtime" --caret-test-class
                     11)
  caret_add_qml_test(Qml.MathTextDrag caret_shell_load_test "qml;qt-qml-runtime"
                     mathTextDragUsesSharedPreviewAndCommitProtocol)
  # 交互测试包含大量窗口与输入法重放；在 CI 慢速 runner 上留出 60s 余量。
  if(NOT _caret_sanitizers)
    set_tests_properties(Qml.DocumentInteraction PROPERTIES TIMEOUT 60)
  endif()
  if(CARET_ENABLE_APP)
    caret_add_qml_test(Qml.PreferencesWithoutRuntime caret_shell_load_test qml
                       preferencesWithoutRuntimeRejectChangesAndKeepDefaults)
    caret_add_qml_test(Qml.CloseUnedited caret_shell_load_test "qml;qt-qml-runtime"
                       closingAnUneditedWindowClosesImmediately)
    caret_add_qml_test(Qml.CloseCancelEdited caret_shell_load_test "qml;qt-qml-runtime"
                       cancellingEditedDocumentCloseKeepsChanges)
    caret_add_qml_test(Qml.CloseDiscardEdited caret_shell_load_test "qml;qt-qml-runtime"
                       discardingEditedDocumentClosesWithoutSaving)
    caret_add_qml_test(Qml.CloseSaveEdited caret_shell_load_test "qml;qt-qml-runtime"
                       savingEditedDocumentBeforeClosePersistsChanges)
    caret_add_qml_test(Qml.CloseAutoSaveFlush caret_shell_load_test "qml;qt-qml-runtime"
                       autoSaveFlushCompletesBeforeClosing)
    caret_add_qml_test(Qml.CloseAutoSaveFailure caret_shell_load_test "qml;qt-qml-runtime"
                       autoSaveFailureReopensCloseConfirmation)
    caret_add_qml_test(Qml.CloseInFlightSaveFailure caret_shell_load_test "qml;qt-qml-runtime"
                       closeRequestDuringFailedSaveDoesNotReopenConfirmation)
    caret_add_qml_test(Qml.CloseSaveConflict caret_shell_load_test "qml;qt-qml-runtime"
                       saveConflictKeepsWindowAndRecoveryCopy)
    caret_add_qml_test(Qml.CloseRecoveryWriteFailure caret_shell_load_test "qml;qt-qml-runtime"
                       recoveryWriteFailureReopensCloseConfirmation)
  endif()

  find_program(
    CARET_QMLFORMAT_EXECUTABLE
    NAMES qmlformat
    PATHS "${QT_STAGING}/bin"
    NO_DEFAULT_PATH REQUIRED)
  add_test(
    NAME Qml.FormatCheck
    COMMAND
      "${CMAKE_COMMAND}" "-DQMLFMT=${CARET_QMLFORMAT_EXECUTABLE}"
      "-DQML_DIR=${CMAKE_CURRENT_SOURCE_DIR}" -P
      "${CMAKE_CURRENT_SOURCE_DIR}/../native/cmake/tests/check-qml-format.cmake")
  set_tests_properties(Qml.FormatCheck PROPERTIES LABELS "qml")
endif()
