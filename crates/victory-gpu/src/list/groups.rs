//! sureVI: what a title's barrier groups order (the enhanced barriers,
//! `Barrier(group count, groups)`), read at the call.
//!
//! Every barrier group was recorded as one unordered access barrier on every
//! resource, whatever it held: the groups were not read at all. On the RTX
//! 3060 Laptop that is a wait for the card to go idle, ~800 times a frame, and
//! the card's front end stood in such waits 36 % of a frame (Nsight GPU Trace,
//! 2026-11-28). A group says what it orders: the accesses before it and after
//! it of each barrier. One whose accesses before and after are all reads
//! orders no write, and so needs no wait; [`Kind`] says which a group is, and
//! `crate::list::recorded_groups` leaves the wait out where
//! `VICTORY_GROUP_ACCESS` allows it.
//!
//! The layouts are D3D12's (`D3D12_BARRIER_GROUP` and the three barrier
//! kinds, x64), which the console's headers share. Anything not as expected
//! (a type, a count, a bit this does not know) reads as [`Kind::Unread`],
//! which keeps the wait.

/// What a call's barrier groups order, the strongest of its barriers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    /// Before and after, reads only (or no access): nothing to wait for.
    Reads = 0,
    /// Texture barriers only, whose accesses before write render targets or
    /// depth and nothing else; no unordered access after. The host moves
    /// textures to the states their uses need, but a shader may read a
    /// render target through the view heap, which no transition follows.
    Targets = 1,
    /// A write before (unordered access, copy, resolve, ...) or a read
    /// before and a write after of a buffer or everything: the wait stays.
    Orders = 2,
    /// Not read (a layout or a value not as expected): the wait stays.
    Unread = 3,
}

impl Kind {
    /// From the word the thin stream keeps ([`Kind::word`]).
    pub(crate) fn of_word(word: Option<&u64>) -> Self {
        match word {
            Some(0) => Kind::Reads,
            Some(1) => Kind::Targets,
            Some(2) => Kind::Orders,
            _ => Kind::Unread,
        }
    }

    pub(crate) fn word(self) -> u64 {
        self as u64
    }
}

const TYPE_GLOBAL: u32 = 0;
const TYPE_TEXTURE: u32 = 1;
const TYPE_BUFFER: u32 = 2;

/// `D3D12_BARRIER_SYNC_SPLIT`.
const SYNC_SPLIT: u32 = 0x8000_0000;

/// `D3D12_BARRIER_ACCESS_*` bits D3D12 defines: up to VIDEO_ENCODE_WRITE
/// (0x400000), and NO_ACCESS. COMMON (0) is "any access".
const ACCESS_KNOWN: u32 = 0x007f_ffff | ACCESS_NONE;
const ACCESS_NONE: u32 = 0x8000_0000;
const ACCESS_RENDER_TARGET: u32 = 0x8;
const ACCESS_UNORDERED: u32 = 0x10;
const ACCESS_DEPTH_WRITE: u32 = 0x20;
/// Writes other than render targets and depth: unordered access, stream
/// output, copy and resolve destinations, acceleration structure writes and
/// the video writes.
const ACCESS_WRITES: u32 = ACCESS_UNORDERED | 0x100 | 0x400 | 0x1000 | 0x8000 | 0x4_0000 | 0x10_0000 | 0x40_0000;
const ACCESS_TARGETS: u32 = ACCESS_RENDER_TARGET | ACCESS_DEPTH_WRITE;

/// Most groups and barriers a call is read with; more is [`Kind::Unread`].
const MOST_GROUPS: u32 = 64;
const MOST_BARRIERS: u32 = 4096;

const GROUP_SIZE: usize = 16;
const GLOBAL_SIZE: usize = 16;
const TEXTURE_SIZE: usize = 64;
const BUFFER_SIZE: usize = 40;

#[cfg(windows)]
const _: () = {
    use windows::Win32::Graphics::Direct3D12::*;
    assert!(size_of::<D3D12_BARRIER_GROUP>() == GROUP_SIZE);
    assert!(size_of::<D3D12_GLOBAL_BARRIER>() == GLOBAL_SIZE);
    assert!(size_of::<D3D12_TEXTURE_BARRIER>() == TEXTURE_SIZE);
    assert!(size_of::<D3D12_BUFFER_BARRIER>() == BUFFER_SIZE);
};

/// One barrier's syncs and accesses: the first four words of all three kinds.
#[derive(Clone, Copy)]
struct Access {
    sync_before: u32,
    sync_after: u32,
    before: u32,
    after: u32,
}

/// What one barrier of type `kind` orders.
fn one(kind: u32, a: Access) -> Kind {
    if (a.sync_before | a.sync_after) & SYNC_SPLIT != 0 {
        return Kind::Unread;
    }
    if a.before == 0 || a.after == 0 || a.before & !ACCESS_KNOWN != 0 || a.after & !ACCESS_KNOWN != 0 {
        // COMMON is any access, and bits this does not know may be writes.
        return Kind::Orders;
    }
    if a.before & ACCESS_WRITES != 0 {
        return Kind::Orders;
    }
    let writes_after = a.after & (ACCESS_WRITES | ACCESS_TARGETS) != 0;
    match kind {
        TYPE_TEXTURE if a.after & ACCESS_UNORDERED != 0 => Kind::Orders,
        TYPE_TEXTURE if a.before & ACCESS_TARGETS != 0 => Kind::Targets,
        // A read before and a target written after: the target's own
        // transition orders it only if the host knew of the read.
        TYPE_TEXTURE if writes_after => Kind::Targets,
        TYPE_TEXTURE => Kind::Reads,
        _ if a.before & ACCESS_TARGETS != 0 || writes_after => Kind::Orders,
        _ => Kind::Reads,
    }
}

/// The stages and accesses of all of a call's barriers, joined: what a
/// narrow barrier ([`narrow`]) is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Scope {
    pub(crate) sync_before: u32,
    pub(crate) sync_after: u32,
    pub(crate) access_before: u32,
    pub(crate) access_after: u32,
}

impl Scope {
    /// The two words the thin stream keeps.
    pub(crate) fn words(self) -> [u64; 2] {
        [
            u64::from(self.sync_before) | u64::from(self.sync_after) << 32,
            u64::from(self.access_before) | u64::from(self.access_after) << 32,
        ]
    }

    /// From [`Scope::words`]; none kept reads as an empty scope, which
    /// [`narrow`] turns down.
    pub(crate) fn of_words(syncs: Option<&u64>, accesses: Option<&u64>) -> Self {
        let (s, a) = (syncs.copied().unwrap_or(0), accesses.copied().unwrap_or(0));
        Scope {
            sync_before: s as u32,
            sync_after: (s >> 32) as u32,
            access_before: a as u32,
            access_after: (a >> 32) as u32,
        }
    }
}

/// `D3D12_BARRIER_SYNC_*` stages at which shaders run (DRAW, VERTEX_SHADING,
/// PIXEL_SHADING, COMPUTE_SHADING, ALL_SHADING, NON_PIXEL_SHADING), and ALL.
const SYNC_SHADING: u32 = 0x2 | 0x8 | 0x10 | 0x80 | 0x1000 | 0x2000;
const SYNC_ALL: u32 = 0x1;
/// After shader writes, also what reads buffers outside shaders:
/// INDEX_INPUT and EXECUTE_INDIRECT.
const SYNC_READS_AFTER: u32 = 0x4 | 0x800;
/// Accesses a narrow barrier may name after: vertex, constant and index
/// buffers, unordered access, shader resources, indirect arguments.
const ACCESS_AFTER_NARROW: u32 = 0x1 | 0x2 | 0x4 | ACCESS_UNORDERED | 0x80 | 0x200;
/// Reads that may stand before beside the shader writes: as
/// [`ACCESS_AFTER_NARROW`] without unordered access, and depth read.
const ACCESS_READS: u32 = 0x1 | 0x2 | 0x4 | 0x40 | 0x80 | 0x200 | 0x800;

/// A global barrier narrower than "every stage before every stage".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Narrow {
    pub(crate) sync_before: u32,
    pub(crate) sync_after: u32,
    /// Always unordered access: the writes it makes visible.
    pub(crate) access_before: u32,
    pub(crate) access_after: u32,
}

/// The barrier to record for a call of [`Kind::Orders`] with `scope`, if a
/// narrow one says all it orders: only shader writes before (unordered
/// access, beside reads), only shader stages and buffer reads around them,
/// no copies, render targets, depth writes or stages this does not know.
/// `None`: the old barrier (every write before everything) is recorded.
pub(crate) fn narrow(kind: Kind, scope: Scope) -> Option<Narrow> {
    let Scope {
        sync_before,
        sync_after,
        access_before,
        access_after,
    } = scope;
    let shading_before = SYNC_SHADING | SYNC_ALL;
    let shading_after = SYNC_SHADING | SYNC_ALL | SYNC_READS_AFTER;
    let fits = kind == Kind::Orders
        && sync_before != 0
        && sync_after != 0
        && sync_before & !shading_before == 0
        && sync_after & !shading_after == 0
        // No narrowing to be had from "all before all".
        && !(sync_before & SYNC_ALL != 0 && sync_after & SYNC_ALL != 0)
        && access_before & ACCESS_UNORDERED != 0
        && access_before & !(ACCESS_UNORDERED | ACCESS_READS) == 0
        && access_after != 0
        && access_after & !ACCESS_AFTER_NARROW == 0;
    fits.then_some(Narrow {
        sync_before,
        sync_after,
        access_before: ACCESS_UNORDERED,
        access_after,
    })
}

/// What the `count` groups at `groups` order ([`read`] without the scope).
///
/// # Safety
/// As [`read`].
#[cfg(test)]
unsafe fn summary(count: u32, groups: *const u8) -> Kind {
    // SAFETY: the caller's.
    unsafe { read(count, groups) }.0
}

/// What the `count` groups at `groups` order, and the stages and accesses
/// of all their barriers joined.
///
/// # Safety
/// `groups` is null or the title's array of `count` groups, each naming
/// `NumBarriers` barriers of its type, readable for the call.
pub(crate) unsafe fn read(count: u32, groups: *const u8) -> (Kind, Scope) {
    let mut scope = Scope::default();
    if count == 0 {
        return (Kind::Reads, scope);
    }
    if groups.is_null() || count > MOST_GROUPS {
        return (Kind::Unread, scope);
    }
    let mut worst = Kind::Reads;
    for g in 0..count as usize {
        // SAFETY: the caller's: `count` groups of 16 bytes.
        let (kind, n, at) = unsafe {
            let group = groups.add(g * GROUP_SIZE);
            (
                group.cast::<u32>().read_unaligned(),
                group.add(4).cast::<u32>().read_unaligned(),
                group.add(8).cast::<*const u8>().read_unaligned(),
            )
        };
        let size = match kind {
            TYPE_GLOBAL => GLOBAL_SIZE,
            TYPE_TEXTURE => TEXTURE_SIZE,
            TYPE_BUFFER => BUFFER_SIZE,
            _ => return (Kind::Unread, scope),
        };
        if n > MOST_BARRIERS || (n > 0 && at.is_null()) {
            return (Kind::Unread, scope);
        }
        for b in 0..n as usize {
            // SAFETY: the caller's: `n` barriers of the group's type.
            let words: [u32; 4] = unsafe { at.add(b * size).cast::<[u32; 4]>().read_unaligned() };
            scope.sync_before |= words[0];
            scope.sync_after |= words[1];
            scope.access_before |= words[2];
            scope.access_after |= words[3];
            let this = one(
                kind,
                Access {
                    sync_before: words[0],
                    sync_after: words[1],
                    before: words[2],
                    after: words[3],
                },
            );
            worst = worst.max(this);
            if worst == Kind::Unread {
                return (worst, scope);
            }
        }
    }
    // NO_ACCESS beside other accesses says nothing more.
    if scope.access_before != ACCESS_NONE {
        scope.access_before &= !ACCESS_NONE;
    }
    if scope.access_after != ACCESS_NONE {
        scope.access_after &= !ACCESS_NONE;
    }
    (worst, scope)
}

/// Whether a group of `kind` may be left out under `VICTORY_GROUP_ACCESS`
/// `level` (0: none; 1: [`Kind::Reads`]; 2: also [`Kind::Targets`]).
pub(crate) fn may_leave_out(kind: Kind, level: u8) -> bool {
    match kind {
        Kind::Reads => level >= 1,
        Kind::Targets => level >= 2,
        Kind::Orders | Kind::Unread => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRV: u32 = 0x80;
    const COPY_SOURCE: u32 = 0x800;
    const COPY_DEST: u32 = 0x400;
    const SYNC_ALL: u32 = 0x1;
    const SYNC_COMPUTE: u32 = 0x80;

    fn group(kind: u32, n: u32, at: *const u8) -> [u8; 16] {
        let mut g = [0u8; 16];
        g[0..4].copy_from_slice(&kind.to_le_bytes());
        g[4..8].copy_from_slice(&n.to_le_bytes());
        g[8..16].copy_from_slice(&(at as u64).to_le_bytes());
        g
    }

    fn barrier(size: usize, before: u32, after: u32) -> Vec<u8> {
        let mut b = vec![0u8; size];
        b[0..4].copy_from_slice(&SYNC_ALL.to_le_bytes());
        b[4..8].copy_from_slice(&SYNC_COMPUTE.to_le_bytes());
        b[8..12].copy_from_slice(&before.to_le_bytes());
        b[12..16].copy_from_slice(&after.to_le_bytes());
        b
    }

    fn of(kind: u32, size: usize, before: u32, after: u32) -> Kind {
        let b = barrier(size, before, after);
        let g = group(kind, 1, b.as_ptr());
        // SAFETY: one group naming one barrier, both alive.
        unsafe { summary(1, g.as_ptr()) }
    }

    #[test]
    fn reads_on_both_sides_need_no_wait() {
        assert_eq!(of(TYPE_TEXTURE, TEXTURE_SIZE, SRV, COPY_SOURCE), Kind::Reads);
        assert_eq!(of(TYPE_BUFFER, BUFFER_SIZE, SRV, SRV | 0x2), Kind::Reads);
        assert_eq!(of(TYPE_GLOBAL, GLOBAL_SIZE, ACCESS_NONE, SRV), Kind::Reads);
    }

    #[test]
    fn writes_before_keep_the_wait() {
        assert_eq!(of(TYPE_GLOBAL, GLOBAL_SIZE, ACCESS_UNORDERED, SRV), Kind::Orders);
        assert_eq!(of(TYPE_BUFFER, BUFFER_SIZE, COPY_DEST, SRV), Kind::Orders);
        assert_eq!(of(TYPE_TEXTURE, TEXTURE_SIZE, ACCESS_UNORDERED, SRV), Kind::Orders);
    }

    #[test]
    fn a_read_then_a_write_of_a_buffer_keeps_the_wait() {
        assert_eq!(of(TYPE_BUFFER, BUFFER_SIZE, SRV, ACCESS_UNORDERED), Kind::Orders);
        assert_eq!(of(TYPE_GLOBAL, GLOBAL_SIZE, SRV, COPY_DEST), Kind::Orders);
    }

    #[test]
    fn render_targets_are_their_own_kind() {
        assert_eq!(of(TYPE_TEXTURE, TEXTURE_SIZE, ACCESS_RENDER_TARGET, SRV), Kind::Targets);
        assert_eq!(of(TYPE_TEXTURE, TEXTURE_SIZE, ACCESS_DEPTH_WRITE, SRV | 0x40), Kind::Targets);
        assert_eq!(of(TYPE_TEXTURE, TEXTURE_SIZE, SRV, ACCESS_RENDER_TARGET), Kind::Targets);
        // On anything but a texture, a target write before orders.
        assert_eq!(of(TYPE_GLOBAL, GLOBAL_SIZE, ACCESS_RENDER_TARGET, SRV), Kind::Orders);
        // Unordered access after a target: ordered.
        assert_eq!(of(TYPE_TEXTURE, TEXTURE_SIZE, ACCESS_RENDER_TARGET, ACCESS_UNORDERED), Kind::Orders);
    }

    #[test]
    fn common_and_unknown_bits_keep_the_wait() {
        assert_eq!(of(TYPE_TEXTURE, TEXTURE_SIZE, 0, SRV), Kind::Orders);
        assert_eq!(of(TYPE_TEXTURE, TEXTURE_SIZE, SRV, 0), Kind::Orders);
        assert_eq!(of(TYPE_BUFFER, BUFFER_SIZE, 0x0100_0000, SRV), Kind::Orders);
    }

    #[test]
    fn what_cannot_be_read_keeps_the_wait() {
        // SAFETY: null is allowed.
        assert_eq!(unsafe { summary(1, std::ptr::null()) }, Kind::Unread);
        let g = group(7, 1, std::ptr::null());
        // SAFETY: one group, alive.
        assert_eq!(unsafe { summary(1, g.as_ptr()) }, Kind::Unread);
        let g = group(TYPE_BUFFER, 1, std::ptr::null());
        // SAFETY: as above.
        assert_eq!(unsafe { summary(1, g.as_ptr()) }, Kind::Unread);
        let mut split = barrier(GLOBAL_SIZE, SRV, SRV);
        split[0..4].copy_from_slice(&(SYNC_ALL | SYNC_SPLIT).to_le_bytes());
        let g = group(TYPE_GLOBAL, 1, split.as_ptr());
        // SAFETY: as above.
        assert_eq!(unsafe { summary(1, g.as_ptr()) }, Kind::Unread);
    }

    #[test]
    fn the_strongest_barrier_of_all_groups_counts() {
        let reads = barrier(TEXTURE_SIZE, SRV, COPY_SOURCE);
        let mut two = reads.clone();
        two.extend(barrier(TEXTURE_SIZE, ACCESS_RENDER_TARGET, SRV));
        let writes = barrier(BUFFER_SIZE, ACCESS_UNORDERED, SRV);
        let mut groups = group(TYPE_TEXTURE, 2, two.as_ptr()).to_vec();
        // SAFETY: one group of two barriers, alive.
        assert_eq!(unsafe { summary(1, groups.as_ptr()) }, Kind::Targets);
        groups.extend(group(TYPE_BUFFER, 1, writes.as_ptr()));
        // SAFETY: two groups, alive.
        assert_eq!(unsafe { summary(2, groups.as_ptr()) }, Kind::Orders);
        // SAFETY: no groups.
        assert_eq!(unsafe { summary(0, std::ptr::null()) }, Kind::Reads);
    }

    fn barrier_with(size: usize, syncs: (u32, u32), before: u32, after: u32) -> Vec<u8> {
        let mut b = barrier(size, before, after);
        b[0..4].copy_from_slice(&syncs.0.to_le_bytes());
        b[4..8].copy_from_slice(&syncs.1.to_le_bytes());
        b
    }

    fn read_one(kind: u32, b: &[u8]) -> (Kind, Scope) {
        let g = group(kind, 1, b.as_ptr());
        // SAFETY: one group naming one barrier, both alive.
        unsafe { read(1, g.as_ptr()) }
    }

    const SYNC_PIXEL: u32 = 0x10;
    const SYNC_INDIRECT: u32 = 0x800;
    const SYNC_COPY: u32 = 0x200;
    const INDIRECT_ARGUMENT: u32 = 0x200;

    #[test]
    fn the_scope_joins_all_barriers() {
        let mut two = barrier_with(BUFFER_SIZE, (SYNC_COMPUTE, SYNC_PIXEL), ACCESS_UNORDERED, SRV);
        two.extend(barrier_with(BUFFER_SIZE, (SYNC_COMPUTE, SYNC_INDIRECT), ACCESS_UNORDERED, INDIRECT_ARGUMENT));
        let g = group(TYPE_BUFFER, 2, two.as_ptr());
        // SAFETY: one group of two barriers, alive.
        let (kind, scope) = unsafe { read(1, g.as_ptr()) };
        assert_eq!(kind, Kind::Orders);
        assert_eq!(
            scope,
            Scope {
                sync_before: SYNC_COMPUTE,
                sync_after: SYNC_PIXEL | SYNC_INDIRECT,
                access_before: ACCESS_UNORDERED,
                access_after: SRV | INDIRECT_ARGUMENT,
            }
        );
        let [s, a] = scope.words();
        assert_eq!(Scope::of_words(Some(&s), Some(&a)), scope);
        assert_eq!(Scope::of_words(None, None), Scope::default());
    }

    #[test]
    fn shader_writes_between_stages_narrow() {
        let b = barrier_with(BUFFER_SIZE, (SYNC_COMPUTE, SYNC_PIXEL), ACCESS_UNORDERED, SRV);
        let (kind, scope) = read_one(TYPE_BUFFER, &b);
        assert_eq!(
            narrow(kind, scope),
            Some(Narrow {
                sync_before: SYNC_COMPUTE,
                sync_after: SYNC_PIXEL,
                access_before: ACCESS_UNORDERED,
                access_after: SRV,
            })
        );
        // Compute to indirect arguments, as the culling passes do.
        let b = barrier_with(GLOBAL_SIZE, (SYNC_COMPUTE, SYNC_INDIRECT), ACCESS_UNORDERED, INDIRECT_ARGUMENT);
        let (kind, scope) = read_one(TYPE_GLOBAL, &b);
        assert!(narrow(kind, scope).is_some());
    }

    #[test]
    fn what_a_narrow_barrier_cannot_say_keeps_the_old_one() {
        // All before all: nothing to narrow.
        let b = barrier_with(BUFFER_SIZE, (SYNC_ALL, SYNC_ALL), ACCESS_UNORDERED, SRV);
        let (kind, scope) = read_one(TYPE_BUFFER, &b);
        assert_eq!(narrow(kind, scope), None);
        // A copy before.
        let b = barrier_with(BUFFER_SIZE, (SYNC_COPY, SYNC_COMPUTE), COPY_DEST, SRV);
        let (kind, scope) = read_one(TYPE_BUFFER, &b);
        assert_eq!(narrow(kind, scope), None);
        // A copy stage after.
        let b = barrier_with(BUFFER_SIZE, (SYNC_COMPUTE, SYNC_COPY), ACCESS_UNORDERED, COPY_SOURCE);
        let (kind, scope) = read_one(TYPE_BUFFER, &b);
        assert_eq!(narrow(kind, scope), None);
        // A render target written before, beside the shader writes.
        let mut two = barrier_with(TEXTURE_SIZE, (SYNC_PIXEL | 0x40, SYNC_COMPUTE), ACCESS_RENDER_TARGET, SRV);
        let buffer = barrier_with(BUFFER_SIZE, (SYNC_COMPUTE, SYNC_COMPUTE), ACCESS_UNORDERED, SRV);
        let mut groups = group(TYPE_TEXTURE, 1, two.as_ptr()).to_vec();
        groups.extend(group(TYPE_BUFFER, 1, buffer.as_ptr()));
        // SAFETY: two groups, alive.
        let (kind, scope) = unsafe { read(2, groups.as_ptr()) };
        assert_eq!(narrow(kind, scope), None);
        two.clear();
        // Only reads: not a barrier of shader writes at all.
        assert_eq!(narrow(Kind::Reads, Scope { sync_before: SYNC_COMPUTE, sync_after: SYNC_PIXEL, access_before: SRV, access_after: SRV }), None);
        // Not read.
        assert_eq!(narrow(Kind::Unread, Scope::default()), None);
        // Nothing kept in the stream.
        assert_eq!(narrow(Kind::Orders, Scope::default()), None);
    }

    #[test]
    fn levels() {
        assert!(!may_leave_out(Kind::Reads, 0));
        assert!(may_leave_out(Kind::Reads, 1));
        assert!(!may_leave_out(Kind::Targets, 1));
        assert!(may_leave_out(Kind::Targets, 2));
        assert!(!may_leave_out(Kind::Orders, 2));
        assert!(!may_leave_out(Kind::Unread, 2));
        assert_eq!(Kind::of_word(Some(&Kind::Targets.word())), Kind::Targets);
        assert_eq!(Kind::of_word(None), Kind::Unread);
    }
}
