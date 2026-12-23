//! 验证构建数据库的发现和解析行为。

use super::*;

fn entry(file: &str) -> CompileCommand {
    CompileCommand {
        directory: PathBuf::from("/repo"),
        file: file.into(),
        arguments: None,
        command: Some("\"/tools/LLVM 22/clang++\" -c source.cc".into()),
    }
}

#[test]
fn keeps_handwritten_cxx_and_tests_without_generated_code_or_headers() {
    let entries = [
        "native/app/main.cpp",
        "native/app/window_chrome_metrics_mac.mm",
        "tests/cpp/ffi/test.cc",
        "tests/qml/main.cpp",
        "tests/performance/gpu/viewport_benchmark.cpp",
        "crates/caret-ffi/src/ffi_support.cc",
        "target/cxxbridge/lib.rs.cc",
        "native/app/main.h",
        "native-external/file.cc",
    ]
    .map(entry)
    .to_vec();
    let selected = owned(entries, Path::new("/repo"));
    assert_eq!(selected.len(), 6);
    assert!(
        selected
            .iter()
            .any(|entry| entry.file == Path::new("crates/caret-ffi/src/ffi_support.cc"))
    );
}

#[test]
fn handles_compiler_paths_with_spaces_and_rejects_missing_commands() {
    let mut entry = entry("source.cc");
    assert_eq!(
        entry.compiler().unwrap_or_else(|e| panic!("{e}")),
        Path::new("/tools/LLVM 22/clang++")
    );
    entry.arguments = Some(vec!["/tools/compiler with spaces".into(), "-c".into()]);
    assert_eq!(
        entry.compiler().unwrap_or_else(|e| panic!("{e}")),
        Path::new("/tools/compiler with spaces")
    );
    entry.arguments = Some(vec![]);
    assert!(entry.compiler().is_err());

    let mut wrapped = CompileCommand {
        directory: PathBuf::from("/repo"),
        file: "source.cc".into(),
        arguments: None,
        command: Some(r#""/usr/bin/ccache" "/tools/LLVM 22/clang++" -c source.cc"#.into()),
    };
    assert_eq!(
        wrapped.compiler().unwrap_or_else(|e| panic!("{e}")),
        Path::new("/tools/LLVM 22/clang++")
    );
    wrapped
        .strip_compiler_launcher()
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        wrapped.arguments,
        Some(vec![
            "/tools/LLVM 22/clang++".into(),
            "-c".into(),
            "source.cc".into(),
        ])
    );
    assert!(wrapped.command.is_none());
}

#[test]
fn library_model_removes_only_the_selected_dependency_includes() -> Result<(), String> {
    let mut entry = entry("source.cc");
    entry.command = Some(
            r#""/tools/LLVM 22/clang++" -I"/repo/target/qt/include" -isystem "/repo/target/qt/lib/Qt Core" -I /repo/native -I/repo/target/qt-extra -DQT_CORE_LIB=1 -c source.cc"#.into(),
        );
    entry.exclude_include_root(Path::new("/repo/target/qt"))?;
    assert_eq!(
        entry.arguments,
        Some(vec![
            "/tools/LLVM 22/clang++".into(),
            "-I".into(),
            "/repo/native".into(),
            "-I/repo/target/qt-extra".into(),
            "-DQT_CORE_LIB=1".into(),
            "-c".into(),
            "source.cc".into(),
        ])
    );
    assert!(entry.command.is_none());
    entry.arguments = Some(vec![
        "clang-cl.exe".into(),
        "/I/repo/target/qt/include".into(),
        "-imsvc".into(),
        "/sdk/include".into(),
    ]);
    entry.exclude_include_root(Path::new("/repo/target/qt"))?;
    assert_eq!(entry.arguments.as_ref().map(Vec::len), Some(3));
    Ok(())
}

#[test]
fn rejects_system_compiler_even_when_managed_binary_exists() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!("caret-db-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let managed = root.join("managed compiler");
    let system = root.join("system compiler");
    for file in [&managed, &system] {
        std::fs::write(file, "binary").map_err(|e| e.to_string())?;
    }
    let mut command = entry("native/source.cc");
    command.arguments = Some(vec![managed.to_string_lossy().into_owned()]);
    verify(&[command.clone()], &managed)?;
    command.arguments = Some(vec![system.to_string_lossy().into_owned()]);
    assert!(verify(&[command], &managed).is_err());
    assert!(verify(&[], &managed).is_err());
    std::fs::remove_dir_all(root).map_err(|e| e.to_string())
}

#[test]
fn database_round_trip_and_malformed_command_errors() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!("caret-db-io-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let db_path = root.join("compile_commands.json");

    let valid = vec![entry("native/app/main.cpp")];
    write(&db_path, &valid)?;
    let parsed = read(&db_path)?;
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].file, PathBuf::from("native/app/main.cpp"));
    assert!(read(&root.join("missing.json")).is_err());

    let empty = CompileCommand {
        directory: root.clone(),
        file: "a.cpp".into(),
        arguments: None,
        command: Some("   ".into()),
    };
    assert!(empty.command_tokens().is_err());

    let unquoted = CompileCommand {
        directory: root.clone(),
        file: "a.cpp".into(),
        arguments: None,
        command: Some("\"unterminated".into()),
    };
    assert!(unquoted.command_tokens().is_err());

    let mut missing_compiler = CompileCommand {
        directory: root.clone(),
        file: "a.cpp".into(),
        arguments: Some(vec!["ccache".into()]),
        command: None,
    };
    assert!(missing_compiler.compiler().is_err());
    assert!(missing_compiler.strip_compiler_launcher().is_err());

    let mut missing_flag_arg = CompileCommand {
        directory: root.clone(),
        file: "a.cpp".into(),
        arguments: Some(vec!["clang++".into(), "-I".into()]),
        command: None,
    };
    assert!(missing_flag_arg.exclude_include_root(&root).is_err());

    let windows_cmd = r#""C:\Program Files\ccache\ccache.exe" C:\Toolchain\llvm\bin\clang-cl.exe /c /FoCMakeFiles\target.dir\file.cpp.obj -I"C:\Program Files\Qt\include" -DSTR="a\"b\\c" -DTRAIL="dir\\" -- C:\repo\native\file.cpp"#;
    let windows_tokens = split_command_tokens(windows_cmd, true)?;
    assert_eq!(
        windows_tokens,
        vec![
            r"C:\Program Files\ccache\ccache.exe",
            r"C:\Toolchain\llvm\bin\clang-cl.exe",
            "/c",
            r"/FoCMakeFiles\target.dir\file.cpp.obj",
            r"-IC:\Program Files\Qt\include",
            r#"-DSTR=a"b\\c"#,
            r"-DTRAIL=dir\",
            "--",
            r"C:\repo\native\file.cpp",
        ]
    );
    assert!(split_command_tokens(r#""C:\unterminated"#, true).is_err());
    assert!(split_command_tokens("clang++ a\0b", true).is_err());
    assert_eq!(
        split_command_tokens(r#"clang++ -DMSG="a""b"#, true)?,
        vec!["clang++", r#"-DMSG=a"b"#]
    );
    assert!(is_compiler_launcher(r"C:\Tools\CCACHE.EXE"));

    let mut win_entry = CompileCommand {
        directory: PathBuf::from("/repo"),
        file: r"native\foo.cpp".into(),
        arguments: None,
        command: Some(
            r#""C:\LLVM\bin\clang-cl.exe" -I"/repo/target/qt/include" -DWIN_ROOT="C:\repo\src" -c native\foo.cpp"#.into(),
        ),
    };
    win_entry.exclude_include_root_for(Path::new("/repo/target/qt"), true)?;
    assert_eq!(
        win_entry.arguments,
        Some(vec![
            r"C:\LLVM\bin\clang-cl.exe".into(),
            r"-DWIN_ROOT=C:\repo\src".into(),
            "-c".into(),
            r"native\foo.cpp".into(),
        ])
    );

    std::fs::remove_dir_all(&root).map_err(|e| e.to_string())
}
