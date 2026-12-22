use declutter::{config::Config, models::DirEntry, scanner::Scanner};
use std::{
    ffi::{c_char, c_void, CStr},
    os::unix::ffi::OsStrExt,
    path::Path,
};

type Visit = extern "C" fn(*mut c_void, usize, *const u8, usize, bool, u64, u64, bool) -> usize;

fn emit(node: DirEntry, parent: usize, context: *mut c_void, visit: Visit) {
    let name = node
        .path
        .file_name()
        .unwrap_or(node.path.as_os_str())
        .as_bytes();
    let id = visit(
        context,
        parent,
        name.as_ptr(),
        name.len(),
        node.is_dir,
        node.usage.allocated,
        node.usage.logical,
        !node.is_dir && node.usage.sparse(),
    );
    for child in node.children.into_iter().flatten() {
        emit(child, id, context, visit);
    }
}

/// Traversal and callbacks finish before returning. The visitor copies each name.
/// # Safety
/// path must be a live C string and context must remain valid for all calls to visit.
#[no_mangle]
pub unsafe extern "C" fn dc_scan(path: *const c_char, context: *mut c_void, visit: Visit) -> bool {
    std::panic::catch_unwind(|| {
        let path = Path::new(std::ffi::OsStr::from_bytes(CStr::from_ptr(path).to_bytes()));
        if std::fs::read_dir(path).is_err() {
            return false;
        }
        let scanner = Scanner::new(Config::load().unwrap_or_default());
        let Ok(tree) = scanner.scan(path) else {
            return false;
        };
        emit(tree, usize::MAX, context, visit);
        true
    })
    .unwrap_or(false)
}
