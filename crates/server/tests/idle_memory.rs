//! What a dropped index leaves behind in the allocator. It has a process of its
//! own, because the allocator's settings and arenas are shared by all threads.
#![cfg(all(target_os = "linux", target_env = "gnu"))]

fn resident() -> usize {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|l| l.starts_with("VmRSS:")).unwrap();
    line.split_whitespace()
        .nth(1)
        .unwrap()
        .parse::<usize>()
        .unwrap()
        >> 10
}

#[test]
fn memory_of_ended_threads_goes_back_when_another_thread_drops_it() {
    // SAFETY: nothing else in this process has allocated from another arena yet.
    unsafe { rvw_server::navigation::limit_idle_memory() };
    let before = resident();
    // Parse workers end after each batch. Their many small results stay in the
    // index, and the worker drops it.
    let symbols = || {
        (0..400_000)
            .map(|i| vec![1u8; 24 + i % 90])
            .collect::<Vec<_>>()
    };
    let index = std::thread::scope(|s| {
        let workers = [(); 3].map(|()| s.spawn(symbols));
        workers.map(|w| w.join().unwrap())
    });
    let full = resident();
    assert!(full > before + 60, "only {full} MiB");
    drop(index);
    // SAFETY: malloc_trim takes no pointers and is thread safe.
    unsafe { libc::malloc_trim(0) };
    let left = resident();
    assert!(
        left < before + 15,
        "{before} MiB, then {full}, and {left} left"
    );
}
