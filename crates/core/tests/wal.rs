// SQLite's Unix VFS syscall overrides are process-wide. Keep this test in its own binary.
#![cfg(unix)]

use std::sync::atomic::{AtomicBool, Ordering};

use libc::{MAP_FAILED, c_int, c_void, off_t};
use rusqlite::{Connection, ffi};
use rvw_core::{Settings, Store};

static MAPPING_ATTEMPTED: AtomicBool = AtomicBool::new(false);

extern "C" fn fail_mmap(
    _: *mut c_void,
    _: usize,
    _: c_int,
    _: c_int,
    _: c_int,
    _: off_t,
) -> *mut c_void {
    MAPPING_ATTEMPTED.store(true, Ordering::Relaxed);
    MAP_FAILED
}

#[tokio::test]
async fn failed_shared_memory_mapping_leaves_the_store_writable_across_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("store");
    // Start with committed data in a rollback journal store.
    let legacy = format!("file:{}?vfs=unix-dotfile", file.display());
    let store = Store::open(legacy, vec![], Settings::default())
        .await
        .unwrap();
    store.register_scope("before".into()).await.unwrap();
    store.shutdown().await;

    // SAFETY: No SQLite connections are open. The VFS takes a generic function
    // pointer and casts it back to mmap's C signature before calling it.
    unsafe {
        let vfs = ffi::sqlite3_vfs_find(c"unix".as_ptr());
        assert!(!vfs.is_null());
        let set = (*vfs).xSetSystemCall.unwrap();
        let fail = std::mem::transmute::<*const (), unsafe extern "C" fn()>(fail_mmap as *const ());
        assert_eq!(set(vfs, c"mmap".as_ptr(), Some(fail)), ffi::SQLITE_OK);
    }

    for scope in ["after", "restart"] {
        assert!(!dir.path().join("store-wal").exists());
        assert!(!dir.path().join("store-shm").exists());
        let store = Store::open(&file, vec![], Settings::default())
            .await
            .unwrap();
        assert!(MAPPING_ATTEMPTED.swap(false, Ordering::Relaxed));
        store.register_scope(scope.into()).await.unwrap();
        store.shutdown().await;
        assert_eq!(&std::fs::read(&file).unwrap()[18..20], &[1, 1]);
    }
    let db = Connection::open(&file).unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM scopes", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        3
    );
}
