//! Frame-generation-safe overlay synchronization state (platform-independent for host tests).
//!
//! Covers the three failure modes that cause D3D12 HUD overlays to flicker under Windows frame
//! generation (DLSS-G 2x–4x via Streamline, AMD FSR FG pacer, Intel XeSS FG, OptiScaler):
//! 1. Deep GPU queues exhausting a 3-slot command allocator ring and silently dropping draws.
//! 2. Proxy swapchains (pre-FG) racing or shadowing the real `System32\dxgi.dll` swapchain
//!    (post-FG), causing the overlay to draw only on real frames or get warped by optical flow.
//! 3. `DXGI_ERROR_WAS_STILL_DRAWING` retries double-blending straight-alpha HUD onto the same
//!    backbuffer.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicUsize, Ordering::*};

/// Deep enough for 4x Multi-Frame Generation with multiple real frames in flight without ever
/// exhausting command allocators or RTV descriptors.
pub const RING_LEN: usize = 16;

/// Swapchain registry capacity (covers dynamic swapchain recreation on FG toggle plus any
/// throwaway swapchains created by other overlays/mods).
pub const REG_LEN: usize = 16;

/// Presents from another non-proxy swapchain without the current primary presenting before
/// taking over (low enough to recover quickly on FG swapchain recreation, high enough that a
/// one-shot probe swapchain never steals primary).
pub const PRIMARY_SWITCH_PRESENTS: u32 = 4;

const FLAG_NATIVE: u8 = 1 << 0;
const FLAG_PROXY: u8 = 1 << 1;

/// Ring of `RING_LEN` GPU submission fence values.
pub struct FrameRing {
    fence: [u64; RING_LEN],
    next: usize,
}

impl FrameRing {
    pub const fn new() -> Self {
        Self {
            fence: [0; RING_LEN],
            next: 0,
        }
    }

    /// Returns `Ok(slot)` for the first completed slot starting at `self.next`, or
    /// `Err((oldest_slot, oldest_fence))` if every slot is still in flight on the GPU.
    pub fn acquire(&self, completed: u64) -> Result<usize, (usize, u64)> {
        for off in 0..RING_LEN {
            let idx = (self.next + off) % RING_LEN;
            if self.fence[idx] <= completed {
                return Ok(idx);
            }
        }
        let mut oldest_idx = self.next;
        let mut oldest_fence = self.fence[oldest_idx];
        for off in 1..RING_LEN {
            let idx = (self.next + off) % RING_LEN;
            if self.fence[idx] < oldest_fence {
                oldest_idx = idx;
                oldest_fence = self.fence[idx];
            }
        }
        Err((oldest_idx, oldest_fence))
    }

    pub fn commit(&mut self, slot: usize, fence_value: u64) {
        self.fence[slot] = fence_value;
        self.next = (slot + 1) % RING_LEN;
    }
}

/// Decision for a `Present` / `Present1` call on a swapchain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentTarget {
    /// Swapchain was not created through any hooked factory (no queue known).
    Unregistered,
    /// Skip drawing: either a proxy wrapping a native swapchain, or a secondary swapchain
    /// while the primary is still actively presenting.
    Skip,
    /// Draw the overlay onto this swapchain using `queue`. `switched_from` is `Some(old)` when
    /// this call promoted `sc` to become the new primary swapchain.
    Draw {
        queue: usize,
        switched_from: Option<usize>,
    },
}

/// Lock-free registry mapping hooked swapchains to their owning D3D12 command queues while
/// keeping native `System32\dxgi.dll` swapchains preferred over pre-FG proxy swapchains.
pub struct SwapChainRegistry {
    sc: [AtomicUsize; REG_LEN],
    queue: [AtomicUsize; REG_LEN],
    flags: [AtomicU8; REG_LEN],
    primary: AtomicUsize,
    primary_idle: AtomicU32,
    primary_presented: AtomicBool,
    last_drawn: AtomicUsize,
}

impl SwapChainRegistry {
    pub const fn new() -> Self {
        Self {
            sc: [const { AtomicUsize::new(0) }; REG_LEN],
            queue: [const { AtomicUsize::new(0) }; REG_LEN],
            flags: [const { AtomicU8::new(0) }; REG_LEN],
            primary: AtomicUsize::new(0),
            primary_idle: AtomicU32::new(0),
            primary_presented: AtomicBool::new(false),
            last_drawn: AtomicUsize::new(0),
        }
    }

    fn find(&self, sc: usize) -> Option<usize> {
        if sc == 0 {
            return None;
        }
        (0..REG_LEN).find(|&i| self.sc[i].load(Acquire) == sc)
    }

    fn flags_of(&self, sc: usize) -> u8 {
        self.find(sc).map_or(0, |i| self.flags[i].load(Acquire))
    }

    fn has_active_native(&self) -> bool {
        (0..REG_LEN).any(|i| {
            self.sc[i].load(Acquire) != 0
                && self.queue[i].load(Acquire) != 0
                && (self.flags[i].load(Acquire) & (FLAG_NATIVE | FLAG_PROXY)) == FLAG_NATIVE
        })
    }

    /// Registers `(sc, queue)` with whether its vtable lives inside `System32\dxgi.dll`.
    /// Returns `true` if `sc` is now the primary swapchain.
    pub fn register(&self, sc: usize, queue: usize, native: bool) -> bool {
        if sc == 0 || queue == 0 {
            return false;
        }
        let native_bit = if native { FLAG_NATIVE } else { 0 };
        let idx = if let Some(i) = self.find(sc) {
            self.queue[i].store(queue, Release);
            // Re-creation at the same address clears stale proxy flag if newly native.
            if native {
                self.flags[i].store(FLAG_NATIVE, Release);
            } else {
                self.flags[i].fetch_and(!FLAG_PROXY, AcqRel);
            }
            i
        } else if let Some(i) =
            (0..REG_LEN).find(|&i| self.sc[i].compare_exchange(0, sc, AcqRel, Relaxed).is_ok())
        {
            self.flags[i].store(native_bit, Release);
            self.queue[i].store(queue, Release);
            i
        } else {
            // Table full: evict a non-primary slot (preferring a proxy slot).
            let primary = self.primary.load(Acquire);
            let victim = (0..REG_LEN)
                .find(|&i| {
                    let s = self.sc[i].load(Acquire);
                    s != primary && (self.flags[i].load(Acquire) & FLAG_PROXY) != 0
                })
                .or_else(|| (0..REG_LEN).find(|&i| self.sc[i].load(Acquire) != primary))
                .unwrap_or(0);
            self.flags[victim].store(native_bit, Release);
            self.queue[victim].store(queue, Release);
            self.sc[victim].store(sc, Release);
            victim
        };
        let _ = idx;

        let cur = self.primary.load(Acquire);
        let cur_flags = self.flags_of(cur);
        let cur_native = (cur_flags & FLAG_NATIVE) != 0;
        let cur_proxy = (cur_flags & FLAG_PROXY) != 0;
        let cur_presented = self.primary_presented.load(Acquire);

        let promote = cur == 0
            || cur == sc
            || cur_proxy
            || (native && !cur_native)
            || (!cur_presented && (native || !cur_native));

        if promote {
            self.primary.store(sc, Release);
            self.primary_idle.store(0, Relaxed);
            if cur != sc {
                self.primary_presented.store(false, Release);
            }
            true
        } else {
            false
        }
    }

    /// Updates the owning command queue after `IDXGISwapChain3::ResizeBuffers1` supplies new queues.
    pub fn update_queue(&self, sc: usize, queue: usize) -> bool {
        if queue == 0 {
            return false;
        }
        if let Some(i) = self.find(sc) {
            let old = self.queue[i].swap(queue, AcqRel);
            return old != queue;
        }
        false
    }

    /// Records that `outer_sc::Present` nested into `inner_sc::Present`: `outer_sc` is a proxy
    /// wrapper (e.g. DLSS-G / XeFG / OptiScaler) and `inner_sc` is the downstream swapchain.
    /// Returns `true` if `outer_sc` was newly marked as a proxy.
    pub fn mark_proxy_wrapping(&self, outer_sc: usize, inner_sc: usize) -> bool {
        let mut newly_marked = false;
        if let Some(i) = self.find(outer_sc) {
            let prev = self.flags[i].fetch_or(FLAG_PROXY, AcqRel);
            newly_marked = (prev & FLAG_PROXY) == 0;
        }
        if let Some(j) = self.find(inner_sc)
            && self.queue[j].load(Acquire) != 0
            && (self.flags[j].load(Acquire) & FLAG_PROXY) == 0
        {
            let cur = self.primary.load(Acquire);
            if cur == 0 || cur == outer_sc || (self.flags_of(cur) & FLAG_PROXY) != 0 {
                self.primary.store(inner_sc, Release);
                self.primary_idle.store(0, Relaxed);
            }
        }
        newly_marked
    }

    /// Returns `true` when `sc` is known to be a pre-FG proxy (either observed wrapping an inner
    /// swapchain or non-native while an active native `System32\dxgi.dll` swapchain exists).
    pub fn is_shadowed_proxy(&self, sc: usize) -> bool {
        let Some(i) = self.find(sc) else {
            return false;
        };
        let f = self.flags[i].load(Acquire);
        if (f & FLAG_PROXY) != 0 {
            return true;
        }
        (f & FLAG_NATIVE) == 0 && self.has_active_native()
    }

    /// Decides whether `on_present` should draw on `sc` and with which command queue.
    pub fn select_for_present(&self, sc: usize) -> PresentTarget {
        let Some(i) = self.find(sc) else {
            return PresentTarget::Unregistered;
        };
        let queue = self.queue[i].load(Acquire);
        if queue == 0 {
            return PresentTarget::Unregistered;
        }
        let f = self.flags[i].load(Acquire);
        if (f & FLAG_PROXY) != 0 {
            return PresentTarget::Skip;
        }
        let is_native = (f & FLAG_NATIVE) != 0;
        if !is_native && self.has_active_native() {
            return PresentTarget::Skip;
        }

        let cur = self.primary.load(Acquire);
        if cur == sc {
            self.primary_idle.store(0, Relaxed);
            self.primary_presented.store(true, Release);
            return PresentTarget::Draw {
                queue,
                switched_from: None,
            };
        }

        let cur_flags = self.flags_of(cur);
        let cur_native = (cur_flags & FLAG_NATIVE) != 0;
        let cur_proxy = (cur_flags & FLAG_PROXY) != 0;
        if cur == 0 || cur_proxy || (is_native && !cur_native) {
            self.primary.store(sc, Release);
            self.primary_idle.store(0, Relaxed);
            self.primary_presented.store(true, Release);
            return PresentTarget::Draw {
                queue,
                switched_from: (cur != 0).then_some(cur),
            };
        }

        if self.primary_idle.fetch_add(1, Relaxed) + 1 >= PRIMARY_SWITCH_PRESENTS {
            self.primary.store(sc, Release);
            self.primary_idle.store(0, Relaxed);
            self.primary_presented.store(true, Release);
            PresentTarget::Draw {
                queue,
                switched_from: Some(cur),
            }
        } else {
            PresentTarget::Skip
        }
    }

    pub fn note_drawn(&self, sc: usize) {
        self.last_drawn.store(sc, Release);
    }

    pub fn primary(&self) -> usize {
        self.primary.load(Acquire)
    }

    pub fn needs_resize_drain(&self, sc: usize) -> bool {
        sc != 0 && (self.primary.load(Acquire) == sc || self.last_drawn.load(Acquire) == sc)
    }
}

/// Prevents double-blending straight-alpha HUD pixels onto the same backbuffer when
/// `Present` with `DXGI_PRESENT_DO_NOT_WAIT` returns `DXGI_ERROR_WAS_STILL_DRAWING`.
#[derive(Default)]
pub struct StillDrawingGuard {
    painted: Option<(usize, usize)>,
}

impl StillDrawingGuard {
    pub const fn new() -> Self {
        Self { painted: None }
    }

    /// True if this `(sc, backbuffer)` already has our overlay painted from a prior
    /// `WAS_STILL_DRAWING` attempt and must not be blended a second time.
    pub fn already_painted(&self, sc: usize, backbuffer: usize) -> bool {
        self.painted == Some((sc, backbuffer))
    }

    /// Updates state after the underlying `Present` / `Present1` returns.
    pub fn finish(&mut self, still_drawing: bool, painted_this_call: Option<(usize, usize)>) {
        if still_drawing {
            if let Some(target) = painted_this_call {
                self.painted = Some(target);
            }
        } else {
            self.painted = None;
        }
    }

    pub fn clear(&mut self) {
        self.painted = None;
    }

    pub fn is_armed(&self) -> bool {
        self.painted.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_ring_handles_4x_fg_in_flight_without_dropping() {
        let mut ring = FrameRing::new();
        // Queue 12 back-to-back presents (e.g. 4x MFG x 3 frames in flight) before GPU completes 1.
        for f in 1..=12u64 {
            let slot = ring
                .acquire(0)
                .expect("16-slot ring must not stall with 12 frames in flight");
            assert_eq!(slot, (f - 1) as usize);
            ring.commit(slot, f);
        }
        // Fill remaining 4 slots -> 16 total in flight.
        for f in 13..=16u64 {
            let slot = ring.acquire(0).unwrap();
            ring.commit(slot, f);
        }
        // 17th while completed=0 reports oldest slot (0, fence=1) so caller waits instead of dropping.
        assert_eq!(ring.acquire(0), Err((0, 1)));
        // Once fence 1 completes, slot 0 is immediately reusable.
        assert_eq!(ring.acquire(1), Ok(0));
    }

    #[test]
    fn native_dxgi_swapchain_beats_pre_fg_proxy_swapchain() {
        let reg = SwapChainRegistry::new();
        let real_sc = 0x1000;
        let proxy_sc = 0x2000;
        let q_real = 0xA000;
        let q_proxy = 0xB000;

        // Inner System32\dxgi.dll swapchain created first, then outer proxy wraps it.
        assert!(reg.register(real_sc, q_real, true));
        assert!(!reg.register(proxy_sc, q_proxy, false));
        assert_eq!(reg.primary(), real_sc);

        // Outer proxy must be skipped so we never draw pre-FG or starve generated frames.
        assert!(reg.is_shadowed_proxy(proxy_sc));
        assert_eq!(reg.select_for_present(proxy_sc), PresentTarget::Skip);

        // Real swapchain draws on every real and generated frame.
        assert_eq!(
            reg.select_for_present(real_sc),
            PresentTarget::Draw {
                queue: q_real,
                switched_from: None
            }
        );
    }

    #[test]
    fn native_swapchain_created_after_proxy_reclaims_primary() {
        let reg = SwapChainRegistry::new();
        let proxy_sc = 0x2000;
        let real_sc = 0x1000;

        assert!(reg.register(proxy_sc, 0xB000, false));
        assert_eq!(
            reg.select_for_present(proxy_sc),
            PresentTarget::Draw {
                queue: 0xB000,
                switched_from: None
            }
        );
        // Once the real System32\dxgi.dll swapchain appears, it immediately becomes primary.
        assert!(reg.register(real_sc, 0xA000, true));
        assert_eq!(reg.primary(), real_sc);
        assert_eq!(reg.select_for_present(proxy_sc), PresentTarget::Skip);
        assert_eq!(
            reg.select_for_present(real_sc),
            PresentTarget::Draw {
                queue: 0xA000,
                switched_from: None
            }
        );
    }

    #[test]
    fn nested_present_demotes_unknown_proxy_even_without_module_match() {
        let reg = SwapChainRegistry::new();
        let outer = 0x3000;
        let inner = 0x4000;

        // Neither matched SYS_DXGI_MOD (e.g. non-standard loader): outer was registered first.
        reg.register(outer, 0xC000, false);
        reg.select_for_present(outer);
        reg.register(inner, 0xD000, false);

        // Runtime observes outer::Present calling inner::Present.
        assert!(reg.mark_proxy_wrapping(outer, inner));
        assert!(reg.is_shadowed_proxy(outer));
        assert_eq!(reg.select_for_present(outer), PresentTarget::Skip);
        assert_eq!(
            reg.select_for_present(inner),
            PresentTarget::Draw {
                queue: 0xD000,
                switched_from: None
            }
        );
    }

    #[test]
    fn throwaway_native_swapchain_does_not_steal_active_primary_but_recreation_recovers() {
        let reg = SwapChainRegistry::new();
        let main_sc = 0x1000;
        let other_sc = 0x5000;

        assert!(reg.register(main_sc, 0xA000, true));
        assert_eq!(
            reg.select_for_present(main_sc),
            PresentTarget::Draw {
                queue: 0xA000,
                switched_from: None
            }
        );

        // A mod's throwaway native swapchain does not steal primary on creation.
        assert!(!reg.register(other_sc, 0xE000, true));
        assert_eq!(reg.primary(), main_sc);

        // If DLSS-G actually recreated the swapchain, main_sc stops presenting and other_sc
        // takes over cleanly after PRIMARY_SWITCH_PRESENTS presents.
        for _ in 0..(PRIMARY_SWITCH_PRESENTS - 1) {
            assert_eq!(reg.select_for_present(other_sc), PresentTarget::Skip);
        }
        assert_eq!(
            reg.select_for_present(other_sc),
            PresentTarget::Draw {
                queue: 0xE000,
                switched_from: Some(main_sc)
            }
        );
        assert_eq!(reg.primary(), other_sc);
    }

    #[test]
    fn resize_buffers1_updates_queue_and_tracks_last_drawn_drain() {
        let reg = SwapChainRegistry::new();
        reg.register(0x1000, 0xA000, true);
        reg.note_drawn(0x1000);
        assert!(reg.update_queue(0x1000, 0xA111));
        assert_eq!(
            reg.select_for_present(0x1000),
            PresentTarget::Draw {
                queue: 0xA111,
                switched_from: None
            }
        );
        assert!(reg.needs_resize_drain(0x1000));
        assert!(!reg.needs_resize_drain(0x2000));
    }

    #[test]
    fn still_drawing_guard_prevents_double_alpha_blend_on_retry() {
        let mut guard = StillDrawingGuard::new();
        assert!(!guard.is_armed());
        assert!(!guard.already_painted(0x1000, 0xBB0));
        // First Present drew onto (0x1000, 0xBB0) and DXGI returned WAS_STILL_DRAWING.
        guard.finish(true, Some((0x1000, 0xBB0)));
        assert!(guard.is_armed());
        assert!(guard.already_painted(0x1000, 0xBB0));
        assert!(!guard.already_painted(0x1000, 0xBB1));
        // Retry skipped draw and STILL returned WAS_STILL_DRAWING -> keeps guard armed.
        guard.finish(true, None);
        assert!(guard.is_armed());
        assert!(guard.already_painted(0x1000, 0xBB0));
        // Next retry succeeds -> guard clears for next frame.
        guard.finish(false, None);
        assert!(!guard.is_armed());
        assert!(!guard.already_painted(0x1000, 0xBB0));
        // Resize clears any armed state explicitly.
        guard.finish(true, Some((0x1000, 0xBB0)));
        guard.clear();
        assert!(!guard.is_armed());
    }
}
