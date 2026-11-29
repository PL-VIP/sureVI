//! Host-memory admission for speculative texture work and reusable upload storage.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;
static PRESSURED: AtomicBool = AtomicBool::new(false);
static HEADROOM: AtomicU64 = AtomicU64::new(u64::MAX);

fn memory_status() -> Option<MEMORYSTATUSEX> {
    // SAFETY: the API initializes the fields of a correctly sized structure.
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status)
}

/// sureVI: the PC's physical memory in bytes.
pub fn physical_memory_bytes() -> Option<u64> {
    memory_status().map(|s| s.ullTotalPhys)
}

/// sureVI: committed, untouched memory held as an emergency reserve
/// ([`grow_commit_limit`]), released at once when the commit left falls
/// under [`RESERVE_FLOOR`] ([`release_reserve_if_short`]).
static RESERVE: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());
/// The pieces the reserve and the page file's growth are committed in.
const PIECE: usize = 256 << 20;
/// Commit left under which the reserve goes. (sureVI: 3 GiB, was 2: the
/// skipped opening cutscene's load took the last 1.6 GiB within a second and
/// the title wrote through a null pointer, 2026-11-28 run play-base.)
const RESERVE_FLOOR: u64 = 3 * GIB;

/// sureVI: how often [`start_commit_watch`]'s thread looks at the commit left.
const WATCH_EVERY: std::time::Duration = std::time::Duration::from_millis(20);

/// sureVI: a thread of ours that gives the emergency reserve back the moment
/// the commit left falls under [`RESERVE_FLOOR`] (`VICTORY_COMMIT_WATCH`; on
/// with a reserve, `0`: off). Without it the reserve was looked at once a
/// second (the submissions' sweep) or when the texture pass sampled the
/// commit, and a scene's load outran both: the commit went from 6 to 1.6 GiB
/// left between two samples and the title failed an allocation. A look is one
/// `GlobalMemoryStatusEx`; the reserve is filled again as before
/// ([`rearm_reserve`], from the sweep).
pub fn start_commit_watch() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    if std::env::var_os("VICTORY_COMMIT_WATCH").is_some_and(|v| v == "0") {
        return;
    }
    STARTED.call_once(|| {
        let _ = std::thread::Builder::new().name("sureVI commit watch".into()).spawn(|| {
            loop {
                std::thread::sleep(WATCH_EVERY);
                if RESERVE_WANTED.load(Ordering::Relaxed) == 0 {
                    continue;
                }
                if let Some(status) = memory_status() {
                    let available = status.ullAvailPageFile;
                    AVAILABLE_COMMIT.store(available, Ordering::Relaxed);
                    drop_idle_lists_if_short(available);
                    release_reserve(available, true);
                }
            }
        });
    });
}

/// sureVI: whether the commit is short (the reserve mostly given back and
/// less than [`LISTS_FLOOR`] left): the host list pool stays small meanwhile.
static SHORT: AtomicBool = AtomicBool::new(false);

/// sureVI: see [`SHORT`].
pub(crate) fn commit_short() -> bool {
    SHORT.load(Ordering::Relaxed)
}

/// sureVI: commit left under which the watch destroys the idle host lists
/// first (`crate::list::drop_idle_lists`), a little above [`RESERVE_FLOOR`]
/// so that they go before the reserve does.
const LISTS_FLOOR: u64 = 4 * GIB;

/// sureVI: [`start_commit_watch`]'s first step when the commit runs short:
/// the idle host lists go, at most once every 2 s. A crash on skipping the
/// second prison cutscene (2026-11-29, the user's run) was `E_OUTOFMEMORY`
/// when host lists were reset, with the reserve already given back.
fn drop_idle_lists_if_short(available: u64) {
    static NEXT_MS: AtomicU64 = AtomicU64::new(0);
    // The reserve counts as left: it holds the commit low on purpose, and with
    // `available` alone the lists went every 2 s for whole runs (253 times in
    // ten minutes) and were made anew each time. So they go once the reserve is
    // mostly given back and the commit is still short.
    let held = RESERVE.try_lock().map_or(u64::MAX / 2, |r| (r.len() * PIECE) as u64);
    let left = available.saturating_add(held);
    // Short until 1 GB above the line again (the pool stays small meanwhile).
    if left >= LISTS_FLOOR + GIB {
        SHORT.store(false, Ordering::Relaxed);
    }
    if left >= LISTS_FLOOR {
        return;
    }
    SHORT.store(true, Ordering::Relaxed);
    let now = crate::host::coarse_ms();
    if now < NEXT_MS.load(Ordering::Relaxed) {
        return;
    }
    NEXT_MS.store(now.saturating_add(2_000), Ordering::Relaxed);
    let n = crate::list::drop_idle_lists();
    if n > 0 {
        tracing::warn!(lists = n, available_commit_mib = available >> 20, "sureVI: commit short: idle host lists destroyed");
    }
}

/// sureVI: has Windows grow a system-managed page file before the title
/// runs, so that the commit limit is at least `want` bytes, and keeps
/// `keep` bytes of what was committed as an emergency reserve; returns the
/// limit before and after. Memory is committed in 256 MiB pieces, never
/// touched, so no physical memory is used.
///
/// On the 16 GB reference laptop the page file grew only while the title
/// ran, and once it lagged behind: a list's `Close` returned E_OUTOFMEMORY
/// at 34.6 GB of a 35.1 GB limit when a cutscene was skipped (2026-11-28).
/// A page file grown ahead and released again shrank back within 90 s, so
/// part of it is held: the reserve keeps that much of the limit in use and
/// is given back the moment the title's own memory needs it.
pub fn grow_commit_limit(want: u64, keep: u64) -> Option<(u64, u64)> {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree};
    let before = memory_status()?.ullTotalPageFile;
    let mut held: Vec<*mut core::ffi::c_void> = Vec::new();
    let mut refused = 0;
    loop {
        let status = memory_status()?;
        let enough_limit = status.ullTotalPageFile >= want;
        let enough_kept = (held.len() * PIECE) as u64 >= keep;
        if enough_limit && enough_kept || held.len() * PIECE >= (want as usize).saturating_mul(2) {
            break;
        }
        // SAFETY: a fresh allocation of our own, released below or kept and never touched.
        let p = unsafe { VirtualAlloc(std::ptr::null(), PIECE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
        if p.is_null() {
            // Windows may still be growing the page file: a few short waits.
            refused += 1;
            if refused > 10 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            continue;
        }
        held.push(p);
    }
    let after = memory_status()?.ullTotalPageFile;
    let kept = (keep / PIECE as u64) as usize;
    RESERVE_WANTED.store(keep, Ordering::Relaxed);
    {
        let mut reserve = RESERVE.lock().unwrap_or_else(|e| e.into_inner());
        while reserve.len() < kept
            && let Some(p) = held.pop()
        {
            reserve.push(p as usize);
        }
    }
    for p in held {
        // SAFETY: each is an allocation made above, released once.
        unsafe { VirtualFree(p, 0, MEM_RELEASE) };
    }
    Some((before, after))
}

/// sureVI: gives the reserve back, a piece at a time, while the commit left
/// (`available`) is under [`RESERVE_FLOOR`]: as much as that needs and no
/// more, so that what is left still covers the next scene's burst.
fn release_reserve_if_short(available: u64) {
    release_reserve(available, false);
}

/// [`release_reserve_if_short`]; `wait`: for the reserve's lock (the watch's
/// thread, which has nothing else to do), else not at all if it is taken.
fn release_reserve(available: u64, wait: bool) {
    use windows_sys::Win32::System::Memory::{MEM_RELEASE, VirtualFree};
    if available >= RESERVE_FLOOR {
        return;
    }
    let mut reserve = if wait {
        RESERVE.lock().unwrap_or_else(|e| e.into_inner())
    } else {
        let Ok(reserve) = RESERVE.try_lock() else { return };
        reserve
    };
    if reserve.is_empty() {
        return;
    }
    let short = RESERVE_FLOOR + GIB - available;
    let n = (short.div_ceil(PIECE as u64) as usize).min(reserve.len());
    for p in reserve.drain(..n) {
        // SAFETY: an allocation of `grow_commit_limit`'s, released once.
        unsafe { VirtualFree(p as *mut core::ffi::c_void, 0, MEM_RELEASE) };
    }
    tracing::warn!(
        released_mib = (n * PIECE) >> 20,
        left_mib = (reserve.len() * PIECE) >> 20,
        available_commit_mib = available >> 20,
        "sureVI: commit nearly exhausted: part of the emergency reserve was released"
    );
}

/// sureVI: how much the reserve is to hold again ([`rearm_reserve`]); 0
/// until [`grow_commit_limit`] keeps one.
static RESERVE_WANTED: AtomicU64 = AtomicU64::new(0);
static NEXT_REARM_MS: AtomicU64 = AtomicU64::new(0);

/// sureVI: once the commit left is back above the floor by a good margin
/// (the page file grew, a scene's load is over), the reserve is filled again,
/// at most every 30 s and never below [`RESERVE_FLOOR`] plus 2 GiB left.
fn rearm_reserve(available: u64) {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
    let wanted = RESERVE_WANTED.load(Ordering::Relaxed);
    let now = crate::host::coarse_ms();
    if wanted == 0 || now < NEXT_REARM_MS.load(Ordering::Relaxed) || available < RESERVE_FLOOR + 3 * GIB {
        return;
    }
    NEXT_REARM_MS.store(now.saturating_add(30_000), Ordering::Relaxed);
    let Ok(mut reserve) = RESERVE.try_lock() else { return };
    let mut left = available;
    let mut added = 0;
    while ((reserve.len() * PIECE) as u64) < wanted && left >= RESERVE_FLOOR + 2 * GIB + PIECE as u64 {
        // SAFETY: a fresh allocation of our own, kept and never touched.
        let p = unsafe { VirtualAlloc(std::ptr::null(), PIECE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
        if p.is_null() {
            break;
        }
        reserve.push(p as usize);
        left -= PIECE as u64;
        added += 1;
    }
    if added > 0 {
        tracing::info!(
            added_mib = (added * PIECE) >> 20,
            reserve_mib = (reserve.len() * PIECE) >> 20,
            "sureVI: emergency commit reserve filled again"
        );
    }
}

// The texture sweep may run for seconds inside a single submitted frame.
static NEXT_COMMIT_SAMPLE: AtomicU64 = AtomicU64::new(0);
static AVAILABLE_COMMIT: AtomicU64 = AtomicU64::new(u64::MAX);
static RETRY_UPLOAD_AT: AtomicU64 = AtomicU64::new(0);

pub(crate) fn allocation_error(error: &windows::core::Error) {
    if error.code() == windows::Win32::Foundation::E_OUTOFMEMORY {
        RETRY_UPLOAD_AT.fetch_max(crate::host::coarse_ms().saturating_add(500), Ordering::Relaxed);
    }
}

thread_local! {
    static STAGING_DEFERRED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn note_staging_deferred() {
    STAGING_DEFERRED.set(true);
}

pub(crate) fn take_staging_deferred() -> bool {
    STAGING_DEFERRED.replace(false)
}

pub(crate) fn upload_refused() -> bool {
    crate::host::coarse_ms() < RETRY_UPLOAD_AT.load(Ordering::Relaxed)
}

fn sample_commit(now: u64) -> u64 {
    let next = NEXT_COMMIT_SAMPLE.load(Ordering::Relaxed);
    if now >= next
        && NEXT_COMMIT_SAMPLE
            .compare_exchange(next, now.saturating_add(32), Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        && let Some(status) = memory_status()
    {
        AVAILABLE_COMMIT.store(status.ullAvailPageFile, Ordering::Relaxed);
        release_reserve_if_short(status.ullAvailPageFile);
    }
    AVAILABLE_COMMIT.load(Ordering::Relaxed)
}

fn has_upload_reserve(commit: u64, bake: bool) -> bool {
    // Keep a protective floor against Rust/game OOM aborts without starving
    // bindless world textures or one-shot ped decoration bakes when steady-state
    // commit headroom sits in the 1-4 GiB range on 32 GiB hosts.
    commit >= if bake { 256 * MIB } else { 512 * MIB }
}

fn has_growth_reserve(commit: u64, bake: bool) -> bool {
    // Growing a fresh 64 MiB upload block for speculative bindless prefetch
    // requires more headroom than reusing slices already committed inside the
    // staging pool.
    commit >= if bake { 256 * MIB } else { 1024 * MIB }
}

/// Leave commit for game allocations and submissions already in flight while
/// still letting bindless textures and one-shot material bakes upload.
pub(crate) fn admit_texture_pass(bake: bool) -> bool {
    let now = crate::host::coarse_ms();
    if now < RETRY_UPLOAD_AT.load(Ordering::Relaxed) {
        return false;
    }
    has_upload_reserve(sample_commit(now), bake)
}

/// Whether the staging allocator may commit a brand-new OS upload buffer
/// (reusing existing free ranges in already-committed pool blocks stays open
/// whenever `admit_texture_pass` is true).
pub(crate) fn allow_staging_growth(bake: bool) -> bool {
    let now = crate::host::coarse_ms();
    if now < RETRY_UPLOAD_AT.load(Ordering::Relaxed) {
        return false;
    }
    has_growth_reserve(sample_commit(now), bake)
}

pub(crate) fn limited_host_ram() -> bool {
    static LIMITED: OnceLock<bool> = OnceLock::new();
    *LIMITED.get_or_init(|| memory_status().is_some_and(|s| s.ullTotalPhys <= 32 * GIB))
}

fn next_pressure(was: bool, physical: u64, commit: u64) -> bool {
    if was {
        physical < 5 * GIB || commit < 6 * GIB
    } else {
        physical <= 3 * GIB || commit <= 4 * GIB
    }
}

/// Called by the once-per-second submission sweep. A failed sample keeps the last good state.
pub(crate) fn refresh() {
    let Some(status) = memory_status() else { return };
    let (physical, commit) = (status.ullAvailPhys, status.ullAvailPageFile);
    release_reserve_if_short(commit);
    rearm_reserve(commit);
    HEADROOM.store(physical.min(commit), Ordering::Relaxed);
    let was = pressured();
    let pressure = next_pressure(was, physical, commit);
    if pressure != was {
        PRESSURED.store(pressure, Ordering::Relaxed);
        if pressure {
            tracing::warn!(
                pid = std::process::id(),
                frame = crate::frame::current(),
                physical_free_mib = physical >> 20,
                available_commit_mib = commit >> 20,
                buffer_mirror_span_mib = crate::shadow::live_span_bytes() >> 20,
                texture_staging_mib = crate::texture::live_staging_bytes() >> 20,
                spare_scratch_mib = crate::host::ALIVE[4].load(Ordering::Relaxed) >> 20,
                game_filled_gpu_texture_mib = crate::resource::KINDS[1].load(Ordering::Relaxed) >> 20,
                "host memory pressure: limiting texture prefetch and idle upload storage"
            );
        } else {
            tracing::info!(physical_free_mib = physical >> 20, available_commit_mib = commit >> 20, "host memory pressure cleared");
        }
    }
}

pub(crate) fn headroom() -> Option<u64> {
    let bytes = HEADROOM.load(Ordering::Relaxed);
    (bytes != u64::MAX).then_some(bytes)
}

pub(crate) fn pressured() -> bool {
    PRESSURED.load(Ordering::Relaxed)
}

/// True when OS commit headroom is critically low (< 1.5 GiB) or an allocation
/// just failed with `E_OUTOFMEMORY`, requiring emergency throttling.
pub(crate) fn critical_commit() -> bool {
    let now = crate::host::coarse_ms();
    now < RETRY_UPLOAD_AT.load(Ordering::Relaxed) || sample_commit(now) < 1536 * MIB
}

/// A soft per-frame admission limit. A single texture can cross it. The
/// queue retains unserved slots so they can be retried on later frames.
pub(crate) fn prefetch_limit(bytes: u64, pressure: bool, critical: bool, limited: bool, staging: u64) -> u64 {
    if critical {
        bytes.min(16 << 20)
    } else if pressure || (limited && staging >= GIB) {
        bytes.min(64 << 20)
    } else {
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bake_and_lookahead_leave_room_for_live_game_allocations() {
        for (commit, bake, lookahead, growth) in [
            (128 * MIB, false, false, false),
            (256 * MIB, true, false, false),
            (512 * MIB, true, true, false),
            (768 * MIB, true, true, false),
            (1024 * MIB, true, true, true),
        ] {
            assert_eq!(has_upload_reserve(commit, true), bake);
            assert_eq!(has_upload_reserve(commit, false), lookahead);
            assert_eq!(has_growth_reserve(commit, false), growth);
        }
    }

    #[test]
    fn either_constraint_enters_pressure_and_both_must_recover() {
        assert!(next_pressure(false, 12 * GIB, 4 * GIB));
        assert!(next_pressure(false, 3 * GIB, 16 * GIB));
        assert!(next_pressure(true, 4 * GIB, 7 * GIB));
        assert!(next_pressure(true, 6 * GIB, 5 * GIB));
        assert!(!next_pressure(true, 5 * GIB, 6 * GIB));
        assert!(!next_pressure(false, 4 * GIB, 5 * GIB));
    }

    #[test]
    fn prefetch_respects_existing_budgets_and_resumes_after_recovery() {
        assert_eq!(prefetch_limit(512 << 20, false, false, true, GIB), 64 << 20);
        assert_eq!(prefetch_limit(512 << 20, false, false, true, GIB - 1), 512 << 20);
        assert_eq!(prefetch_limit(512 << 20, false, false, false, 2 * GIB), 512 << 20);
        assert_eq!(prefetch_limit(0, true, true, false, 0), 0);
        assert_eq!(prefetch_limit(8 << 20, true, true, false, 0), 8 << 20);
        assert_eq!(prefetch_limit(512 << 20, true, false, false, 0), 64 << 20);
        assert_eq!(prefetch_limit(512 << 20, true, true, false, 0), 16 << 20);
        assert_eq!(prefetch_limit(192 << 20, false, false, false, 0), 192 << 20);
    }
}
