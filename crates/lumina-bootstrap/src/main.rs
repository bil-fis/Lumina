//! Bootstrap executable template for Lumina applications.
//!
//! `lumina build` copies this EXE verbatim and appends
//! `[LUMI magic][u64 length][serialized program]` to the file. At runtime the
//! executable reads itself, locates the appended blob, loads `luminart.dll` from
//! its own directory and calls `LuminaRuntimeStart`.

/// Reserved 256 KB resource section filled by `lumina build`.
#[cfg(target_os = "windows")]
#[used]
#[link_section = ".rsrc"]
static RSRC_RESERVED: [u8; 256 * 1024] = [0; 256 * 1024];

#[cfg(target_os = "windows")]
fn main() {
    // Force the linker to keep the reserved resource section.
    std::hint::black_box(&RSRC_RESERVED);
    windows_impl::run();
}

#[cfg(not(target_os = "windows"))]
fn main() {
    eprintln!("luminabase: only Windows is supported in L3e; Linux ELF bootstrap is L3h");
    std::process::exit(1);
}

#[cfg(target_os = "windows")]
#[allow(static_mut_refs)]
mod windows_impl {
    use std::process::exit;

    const INVALID_HANDLE: *mut u8 = usize::MAX as *mut u8;

    extern "system" {
        fn GetModuleFileNameW(h: *mut u8, buf: *mut u16, size: u32) -> u32;
        fn LoadLibraryW(path: *const u16) -> *mut u8;
        fn GetProcAddress(module: *mut u8, name: *const u8) -> *mut u8;
        fn CreateFileW(
            path: *const u16,
            access: u32,
            share: u32,
            sa: *mut u8,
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
        fn ExitProcess(code: u32) -> !;
    }

    pub fn run() {
        unsafe {
            let mut exe_path = [0u16; 512];
            let n = GetModuleFileNameW(std::ptr::null_mut(), exe_path.as_mut_ptr(), 512) as usize;
            if n == 0 || n >= exe_path.len() {
                ExitProcess(9);
            }

            // Derive app.dll path from app.exe (replace trailing ".exe").
            let mut app_dll_path = exe_path;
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

            let file = CreateFileW(
                app_dll_path.as_ptr(),
                0x8000_0000, // GENERIC_READ
                1,           // FILE_SHARE_READ
                std::ptr::null_mut(),
                3, // OPEN_EXISTING
                0,
                std::ptr::null_mut(),
            );
            if file == INVALID_HANDLE || file.is_null() {
                ExitProcess(5); // app.dll missing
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
                ExitProcess(7);
            }

            let bytes = &buf[..read as usize];
            let (blob_ptr, blob_len) = match find_lumina_section(bytes) {
                Some(value) => value,
                None => ExitProcess(6), // app.dll has no .lumina section
            };

            // Derive luminart.dll path (same directory as the EXE).
            let mut dll_path = exe_path;
            let slash = exe_path[..n]
                .iter()
                .rposition(|unit| *unit == b'\\' as u16 || *unit == b'/' as u16)
                .unwrap_or(0);
            let name: &[u8] = b"luminart.dll\0";
            for (index, byte) in name.iter().enumerate() {
                dll_path[slash + 1 + index] = *byte as u16;
            }

            let runtime = LoadLibraryW(dll_path.as_ptr());
            if runtime.is_null() {
                ExitProcess(3);
            }
            let start = GetProcAddress(runtime, c"LuminaRuntimeStart".as_ptr() as *const u8);
            if start.is_null() {
                ExitProcess(4);
            }

            // Convert the UTF-16 app.dll path to UTF-8 for the runtime, which
            // checks the assembly for its `Lumina.Runtime` reference.
            let mut app_dll_name = [0u8; 512];
            let mut app_dll_name_len = 0;
            while app_dll_name_len < app_dll_path.len() && app_dll_path[app_dll_name_len] != 0 {
                let unit = app_dll_path[app_dll_name_len];
                app_dll_name[app_dll_name_len] = if unit < 0x80 { unit as u8 } else { b'?' };
                app_dll_name_len += 1;
            }

            let (args_ptr, arg_count) = parse_args(GetCommandLineW());
            let runtime_start: unsafe extern "system" fn(
                *const u8,
                usize,
                *const u8,
                usize,
                *const *const u8,
                usize,
            ) -> i32 = std::mem::transmute(start);
            let code = runtime_start(
                blob_ptr,
                blob_len,
                app_dll_name.as_ptr(),
                app_dll_name_len,
                args_ptr,
                arg_count,
            );
            exit(code);
        }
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
            let size = if size == 0 { raw_size } else { size.min(raw_size) };
            let data = pe.get(offset..offset.checked_add(size)?)?;
            return Some((data.as_ptr(), size));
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
                ARGS_UTF8[index][length] = if unit < 128 {
                    unit as u8
                } else {
                    b'?'
                };
                length += 1;
            }
            ARGS_UTF8[index][length] = 0;
            ARGS_PTR[index] = ARGS_UTF8[index].as_ptr();
        }
        (ARGS_PTR.as_ptr(), count)
    }
}
