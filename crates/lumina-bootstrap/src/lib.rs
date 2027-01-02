//! Shared bootstrap logic for `luminabase.exe` and `luminabase-static.exe`.
//!
//! The bootstrap appends `[LUMI magic][u64 length][serialized program]` when it
//! builds a single file, or reads the program out of `app.dll`'s `.lumina`
//! section in the framework-dependent layout.

/// Selects how the runtime is obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeMode {
    /// Load `luminart.dll` next to the executable at run time.
    Dynamic,
    /// Use the runtime linked into this executable (`--single-file`).
    Static,
}

/// Reserved 256 KB resource section filled by `lumina build`.
#[cfg(target_os = "windows")]
#[used]
#[link_section = ".rsrc"]
static RSRC_RESERVED: [u8; 256 * 1024] = [0; 256 * 1024];

/// Runs the embedded program with the requested runtime linkage.
#[cfg(target_os = "windows")]
pub fn run(mode: RuntimeMode) {
    // Force the linker to keep the reserved resource section.
    std::hint::black_box(&RSRC_RESERVED);
    windows_impl::run(mode);
}

/// Reports that only Windows is supported.
#[cfg(not(target_os = "windows"))]
pub fn run(_mode: RuntimeMode) {
    eprintln!(
        "{}",
        bootstrap_message(
            "bootstrap.only_windows",
            "luminabase: only Windows is supported in L3e; Linux ELF bootstrap is L3h"
        )
    );
    std::process::exit(1);
}

/// Formats a bootstrap message in the active language, falling back to the
/// hardcoded English text.
pub fn bootstrap_message(key: &str, fallback: &'static str) -> String {
    lumina_diag::i18n::lookup(key, lumina_diag::i18n::current_lang())
        .unwrap_or(fallback)
        .to_owned()
}

#[cfg(target_os = "windows")]
mod windows_impl {
    use super::RuntimeMode;

    const INVALID_HANDLE: *mut u8 = usize::MAX as *mut u8;

    /// Magic prefix of the appended program trailer written by `lumina build`.
    #[cfg(feature = "static-runtime")]
    pub const BLOB_MAGIC: &[u8; 4] = b"LUMI";

    extern "system" {
        fn GetModuleFileNameW(h: *mut u8, buf: *mut u16, size: u32) -> u32;
        fn LoadLibraryW(path: *const u16) -> *mut u8;
        fn GetProcAddress(module: *mut u8, name: *const u8) -> *mut u8;
        fn CreateFileW(
            path: *const u16,
            access: u32,
            share: u32,
            security: *mut u8,
            disposition: u32,
            flags: u32,
            template: *mut u8,
        ) -> *mut u8;
        fn ReadFile(
            file: *mut u8,
            buf: *mut u8,
            to_read: u32,
            read: *mut u32,
            overlapped: *mut u8,
        ) -> i32;
        fn CloseHandle(h: *mut u8) -> i32;
        fn GetCommandLineW() -> *const u16;
        fn GetFileAttributesW(path: *const u16) -> u32;
        fn GetEnvironmentVariableW(name: *const u16, buf: *mut u16, size: u32) -> u32;
        fn GetSystemDirectoryW(buf: *mut u16, size: u32) -> u32;
        fn ExitProcess(code: u32) -> !;
    }

    pub fn run(mode: RuntimeMode) {
        unsafe {
            let mut exe_path = [0u16; 512];
            let n = GetModuleFileNameW(std::ptr::null_mut(), exe_path.as_mut_ptr(), 512) as usize;
            if n == 0 || n >= exe_path.len() {
                ExitProcess(9);
            }
            let (args_ptr, arg_count) = parse_args(GetCommandLineW());
            let code = match mode {
                RuntimeMode::Dynamic => start_dynamic(&exe_path, n, args_ptr, arg_count),
                RuntimeMode::Static => start_static(&exe_path, args_ptr, arg_count),
            };
            exit(code);
        }
    }

    /// Framework-dependent startup: read `app.dll`, then `luminart.dll`.
    unsafe fn start_dynamic(
        exe_path: &[u16; 512],
        n: usize,
        args_ptr: *const *const u8,
        arg_count: usize,
    ) -> i32 {
        // Derive app.dll path from app.exe (replace trailing ".exe").
        let mut app_dll_path = *exe_path;
        let dot = exe_path[..n]
            .iter()
            .rposition(|unit| *unit == b'.' as u16)
            .unwrap_or(n);
        if dot + 4 > n {
            ExitProcess(2);
        }
        for (index, byte) in b"dll".iter().enumerate() {
            app_dll_path[dot + 1 + index] = *byte as u16;
        }
        app_dll_path[dot + 4] = 0;

        let bytes = match read_file(app_dll_path.as_ptr()) {
            Ok(bytes) => bytes,
            Err(code) => ExitProcess(code as u32),
        };
        let (blob_ptr, blob_len) = match find_lumina_section(&bytes) {
            Some(value) => value,
            None => ExitProcess(6), // app.dll has no .lumina section
        };

        // Convert the UTF-16 app.dll path to UTF-8 for the runtime, which checks
        // the assembly for its `Lumina.Runtime` reference.
        let mut app_dll_name = [0u8; 512];
        let mut app_dll_name_len = 0;
        while app_dll_name_len < app_dll_path.len() && app_dll_path[app_dll_name_len] != 0 {
            let unit = app_dll_path[app_dll_name_len];
            app_dll_name[app_dll_name_len] = if unit < 0x80 { unit as u8 } else { b'?' };
            app_dll_name_len += 1;
        }

        // Locate the runtime DLL: next to the EXE, then `LUMINA_ROOT`, then the
        // system directory. Exit code 7 means it was not found anywhere.
        let Some(dll_path) = find_luminart_dll(exe_path, n) else {
            ExitProcess(7);
        };

        let runtime = LoadLibraryW(dll_path.as_ptr());
        if runtime.is_null() {
            ExitProcess(3);
        }
        let start = GetProcAddress(runtime, c"LuminaRuntimeStart".as_ptr() as *const u8);
        if start.is_null() {
            ExitProcess(4);
        }

        let runtime_start: unsafe extern "system" fn(
            *const u8,
            usize,
            *const u8,
            usize,
            *const *const u8,
            usize,
        ) -> i32 = std::mem::transmute(start);
        runtime_start(
            blob_ptr,
            blob_len,
            app_dll_name.as_ptr(),
            app_dll_name_len,
            args_ptr,
            arg_count,
        )
    }

    /// Single-file startup: the program trailer lives in this executable and the
    /// runtime is linked in, so no DLL is loaded and nothing is extracted.
    #[cfg(feature = "static-runtime")]
    unsafe fn start_static(
        exe_path: &[u16; 512],
        args_ptr: *const *const u8,
        arg_count: usize,
    ) -> i32 {
        let bytes = match read_file(exe_path.as_ptr()) {
            Ok(bytes) => bytes,
            Err(code) => return code,
        };
        let Some((blob_ptr, blob_len)) = find_appended_blob(&bytes) else {
            return 6;
        };
        let mut exe_name = [0u8; 512];
        let mut exe_name_len = 0;
        while exe_name_len < exe_path.len() && exe_path[exe_name_len] != 0 {
            let unit = exe_path[exe_name_len];
            exe_name[exe_name_len] = if unit < 0x80 { unit as u8 } else { b'?' };
            exe_name_len += 1;
        }
        luminart::LuminaRuntimeStart(
            blob_ptr,
            blob_len,
            exe_name.as_ptr(),
            exe_name_len,
            args_ptr,
            arg_count,
        )
    }

    /// Single-file startup without a linked runtime.
    #[cfg(not(feature = "static-runtime"))]
    unsafe fn start_static(
        _exe_path: &[u16; 512],
        _args_ptr: *const *const u8,
        _arg_count: usize,
    ) -> i32 {
        eprintln!(
            "{}",
            super::bootstrap_message(
                "bootstrap.no_static_runtime",
                "luminabase: built without the static runtime"
            )
        );
        1
    }

    /// Windows `GetFileAttributesW` result for a missing path.
    const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;

    /// Windows `FILE_ATTRIBUTE_DIRECTORY`.
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;

    /// Returns whether `path` names an existing file.
    unsafe fn is_file(path: *const u16) -> bool {
        let attributes = GetFileAttributesW(path);
        attributes != INVALID_FILE_ATTRIBUTES && attributes & FILE_ATTRIBUTE_DIRECTORY == 0
    }

    /// Joins `dir` and `name` into a NUL-terminated UTF-16 path.
    fn join_path(dir: &[u16], name: &str) -> Option<[u16; 512]> {
        let mut path = [0u16; 512];
        let mut at = 0;
        for unit in dir {
            if *unit == 0 || at + 2 >= path.len() {
                break;
            }
            path[at] = *unit;
            at += 1;
        }
        if at > 0 && path[at - 1] != b'\\' as u16 && path[at - 1] != b'/' as u16 {
            path[at] = b'\\' as u16;
            at += 1;
        }
        for byte in name.bytes() {
            if at + 1 >= path.len() {
                return None;
            }
            path[at] = byte as u16;
            at += 1;
        }
        path[at] = 0;
        Some(path)
    }

    /// Finds `luminart.dll`: EXE directory, `LUMINA_ROOT`, system directory.
    unsafe fn find_luminart_dll(exe_path: &[u16; 512], n: usize) -> Option<[u16; 512]> {
        let slash = exe_path[..n]
            .iter()
            .rposition(|unit| *unit == b'\\' as u16 || *unit == b'/' as u16)
            .unwrap_or(0);
        if let Some(candidate) = join_path(&exe_path[..slash], "luminart.dll") {
            if is_file(candidate.as_ptr()) {
                return Some(candidate);
            }
        }

        let mut variable = [0u16; 16];
        for (index, byte) in b"LUMINA_ROOT\0".iter().enumerate() {
            variable[index] = *byte as u16;
        }
        let mut root = [0u16; 512];
        let len = GetEnvironmentVariableW(variable.as_ptr(), root.as_mut_ptr(), root.len() as u32);
        if len > 0 && (len as usize) < root.len() {
            if let Some(candidate) = join_path(&root[..len as usize], "luminart.dll") {
                if is_file(candidate.as_ptr()) {
                    return Some(candidate);
                }
            }
        }

        let mut system = [0u16; 512];
        let len = GetSystemDirectoryW(system.as_mut_ptr(), system.len() as u32);
        if len > 0 && (len as usize) < system.len() {
            if let Some(candidate) = join_path(&system[..len as usize], "luminart.dll") {
                if is_file(candidate.as_ptr()) {
                    return Some(candidate);
                }
            }
        }
        None
    }

    /// Reads a whole file.
    ///
    /// Returns `Err(5)` when the file cannot be opened and `Err(7)` when reading
    /// it fails, matching the bootstrap exit codes.
    unsafe fn read_file(path: *const u16) -> Result<Vec<u8>, i32> {
        let file = CreateFileW(
            path,
            0x8000_0000, // GENERIC_READ
            1,           // FILE_SHARE_READ
            std::ptr::null_mut(),
            3, // OPEN_EXISTING
            0,
            std::ptr::null_mut(),
        );
        if file == INVALID_HANDLE || file.is_null() {
            return Err(5);
        }
        let mut buf = vec![0u8; 64 * 1024 * 1024];
        let mut read = 0u32;
        let ok = ReadFile(
            file,
            buf.as_mut_ptr(),
            buf.len() as u32,
            &mut read,
            std::ptr::null_mut(),
        );
        CloseHandle(file);
        if ok == 0 {
            return Err(7);
        }
        buf.truncate(read as usize);
        Ok(buf)
    }

    /// Reads a little-endian u16 from a PE image.
    fn u16le(bytes: &[u8], at: usize) -> Option<u16> {
        Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
    }

    /// Reads a little-endian u32 from a PE image.
    fn u32le(bytes: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
    }

    /// Finds the `.lumina` section in a PE image, returning its data and length.
    fn find_lumina_section(pe: &[u8]) -> Option<(*const u8, usize)> {
        if pe.get(..2)? != b"MZ" {
            return None;
        }
        let pe_offset = u32le(pe, 0x3c)? as usize;
        if pe.get(pe_offset..pe_offset + 4)? != b"PE\0\0" {
            return None;
        }
        let count = u16le(pe, pe_offset + 6)? as usize;
        let optional_size = u16le(pe, pe_offset + 20)? as usize;
        let sections = pe_offset + 24 + optional_size;
        for index in 0..count {
            let header = sections + index * 40;
            let name = pe.get(header..header + 8)?;
            let name_len = name.iter().position(|byte| *byte == 0).unwrap_or(8);
            if &name[..name_len] != b".lumina" {
                continue;
            }
            // VirtualSize is the exact blob length; SizeOfRawData is padded to
            // FileAlignment and its trailing zeros break the blob checksum.
            let size = u32le(pe, header + 8)? as usize;
            let raw_size = u32le(pe, header + 16)? as usize;
            let offset = u32le(pe, header + 20)? as usize;
            let size = if size == 0 {
                raw_size
            } else {
                size.min(raw_size)
            };
            let data = pe.get(offset..offset.checked_add(size)?)?;
            return Some((data.as_ptr(), size));
        }
        None
    }

    /// Finds the `[magic][u64 length][program]` trailer appended by `lumina build`.
    #[cfg(feature = "static-runtime")]
    fn find_appended_blob(bytes: &[u8]) -> Option<(*const u8, usize)> {
        let last = bytes.len().checked_sub(BLOB_MAGIC.len() + 8)?;
        for start in (0..=last).rev() {
            if &bytes[start..start + BLOB_MAGIC.len()] != BLOB_MAGIC {
                continue;
            }
            let len = u64::from_le_bytes(bytes[start + 4..start + 12].try_into().ok()?) as usize;
            if start.checked_add(12 + len)? == bytes.len() {
                return Some((bytes[start + 12..].as_ptr(), len));
            }
        }
        None
    }

    /// Parses a UTF-16 command line into NUL-terminated UTF-8 pointers.
    unsafe fn parse_args(cmdline: *const u16) -> (*const *const u8, usize) {
        static mut ARGS_WIDE: [*const u16; 64] = [std::ptr::null(); 64];
        static mut ARGS_UTF8: [[u8; 512]; 64] = [[0; 512]; 64];
        static mut ARGS_PTR: [*const u8; 64] = [std::ptr::null(); 64];

        let mut count = 0usize;
        let mut pointer = cmdline;
        while count < 64 && !pointer.is_null() && *pointer != 0 {
            while *pointer == b' ' as u16 {
                pointer = pointer.add(1);
            }
            if *pointer == 0 {
                break;
            }
            ARGS_WIDE[count] = pointer;
            while *pointer != 0 && *pointer != b' ' as u16 {
                pointer = pointer.add(1);
            }
            count += 1;
        }
        for index in 0..count {
            let mut length = 0usize;
            while length < 511 {
                let unit = *ARGS_WIDE[index].add(length);
                // Command-line tokens are space-separated but not NUL-terminated
                // in place; treat a space as the end of this argument.
                if unit == 0 || unit == 0x20 {
                    break;
                }
                ARGS_UTF8[index][length] = if unit < 128 { unit as u8 } else { b'?' };
                length += 1;
            }
            ARGS_UTF8[index][length] = 0;
            ARGS_PTR[index] = std::ptr::addr_of!(ARGS_UTF8[index]) as *const u8;
        }
        (std::ptr::addr_of!(ARGS_PTR) as *const *const u8, count)
    }

    /// Terminates the process with `code`.
    unsafe fn exit(code: i32) -> ! {
        ExitProcess(code as u32)
    }
}
