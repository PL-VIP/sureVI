//! sureVI: black bars above and below the picture (cutscenes), for frame
//! generation's area (`fsr.rs`, FidelityFX's `generationRect`, "the area of
//! the backbuffer that should be used for generation in case only a part of
//! the screen is used e.g. due to movie bars").
//!
//! With FSR 3 frame generation the bars of the title's cutscenes flickered
//! (the user, 2026-11-30): the scene's depth and motion vectors hold nothing
//! there, and the generated frames moved the picture into them. FidelityFX
//! was always given the whole back buffer.
//!
//! A compute pass over the colour FidelityFX is given marks each row that
//! has a pixel brighter than black (every fourth pixel looked at) into a
//! buffer of ours, copied to one the CPU reads a few presents later. Bars
//! count when the rows at the top and at the bottom are black, about as
//! many at each end (within a hundredth of the height), each between 4 and
//! 25 % of the height, and the same twice in a row: a dark sky alone does
//! not make a bottom bar. `VICTORY_FG_BARS=0`: the whole back buffer, as
//! before.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

const SOURCE: &str = r#"
#define RS "RootConstants(num32BitConstants=2, b0), DescriptorTable(SRV(t0)), UAV(u0)"
cbuffer Size : register(b0) { uint width; uint height; };
Texture2D<float4> picture : register(t0);
RWByteAddressBuffer rows : register(u0);
[RootSignature(RS)]
[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (id.x >= height) return;
    uint lit = 0u;
    [loop]
    for (uint x = 0u; x < width; x += 4u) {
        float3 c = picture.Load(int3(x, id.x, 0)).rgb;
        if (max(c.r, max(c.g, c.b)) > 0.004) { lit = 1u; break; }
    }
    rows.Store(id.x * 4u, lit);
}
"#;

/// The most rows looked at (8K).
const MOST_ROWS: u32 = 4320;
/// Read-back buffers in turn: one is read the fourth present after it was
/// copied to.
const RING: usize = 4;

/// Whether the bars are looked for (`VICTORY_FG_BARS`, on unless `0`).
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_FG_BARS").is_none_or(|v| v != "0"))
}

/// Presents with bars found, and with the whole picture, since the start.
pub(crate) static SEEN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

struct Scan {
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
    heap: ID3D12DescriptorHeap,
    step: u32,
    rows: ID3D12Resource,
    back: Vec<ID3D12Resource>,
    /// Presents recorded, and the bars of the last two reads (top, bottom).
    turn: u64,
    last: Option<(u32, u32)>,
    kept: Option<(u32, u32)>,
}
// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Scan {}

static SCAN: Mutex<Option<Option<Scan>>> = Mutex::new(None);

fn compile() -> windows::core::Result<ID3DBlob> {
    let mut code: Option<ID3DBlob> = None;
    // SAFETY: the source and names live through the call.
    unsafe {
        D3DCompile(SOURCE.as_ptr().cast(), SOURCE.len(), s!("bars"), None, None, s!("main"), s!("cs_5_1"), 0, 0, &mut code, None)?;
    }
    code.ok_or_else(windows::core::Error::empty)
}

fn buffer(device: &ID3D12Device, bytes: u64, heap: D3D12_HEAP_TYPE, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES) -> windows::core::Result<ID3D12Resource> {
    let props = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: flags,
        ..Default::default()
    };
    let mut out: Option<ID3D12Resource> = None;
    // SAFETY: plain descriptions; the out pointer is ours.
    unsafe { device.CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut out)? };
    out.ok_or_else(windows::core::Error::empty)
}

impl Scan {
    fn new(device: &ID3D12Device) -> windows::core::Result<Scan> {
        let code = compile()?;
        // SAFETY: the blob's own bytes, alive through the calls.
        unsafe {
            let bytes = std::slice::from_raw_parts(code.GetBufferPointer().cast::<u8>(), code.GetBufferSize());
            let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes)?;
            let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.GetBufferPointer(), BytecodeLength: code.GetBufferSize() },
                ..Default::default()
            };
            let pso: ID3D12PipelineState = device.CreateComputePipelineState(&desc)?;
            let heap: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: RING as u32,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?;
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            let bytes = u64::from(MOST_ROWS) * 4;
            let rows = buffer(device, bytes, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
            let back = (0..RING)
                .map(|_| buffer(device, bytes, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST))
                .collect::<windows::core::Result<Vec<_>>>()?;
            Ok(Scan { root, pso, heap, step, rows, back, turn: 0, last: None, kept: None })
        }
    }
}

/// A typed format for reading `format` in a shader; `None` if it is not
/// one of the colours a back buffer has.
fn readable(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    Some(match format {
        DXGI_FORMAT_R8G8B8A8_TYPELESS => DXGI_FORMAT_R8G8B8A8_UNORM,
        DXGI_FORMAT_B8G8R8A8_TYPELESS => DXGI_FORMAT_B8G8R8A8_UNORM,
        DXGI_FORMAT_R10G10B10A2_TYPELESS => DXGI_FORMAT_R10G10B10A2_UNORM,
        DXGI_FORMAT_R16G16B16A16_TYPELESS => DXGI_FORMAT_R16G16B16A16_FLOAT,
        DXGI_FORMAT_R8G8B8A8_UNORM
        | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
        | DXGI_FORMAT_B8G8R8A8_UNORM
        | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
        | DXGI_FORMAT_R10G10B10A2_UNORM
        | DXGI_FORMAT_R11G11B10_FLOAT
        | DXGI_FORMAT_R16G16B16A16_FLOAT => format,
        _ => return None,
    })
}

/// The bars rows `lit` show (a flag a row): the black rows at the top and at
/// the bottom, if they look like bars (see the module's note).
pub(crate) fn bars_of(lit: &[u32]) -> Option<(u32, u32)> {
    let height = lit.len() as u32;
    if height < 64 {
        return None;
    }
    let top = lit.iter().take_while(|&&l| l == 0).count() as u32;
    if top == height {
        return None; // all black: a fade, not bars
    }
    let bottom = lit.iter().rev().take_while(|&&l| l == 0).count() as u32;
    let (least, most) = (height / 25, height / 4);
    let even = top.abs_diff(bottom) <= height / 100 + 2;
    (top >= least && bottom >= least && top <= most && bottom <= most && even).then_some((top, bottom))
}

/// Into `list`, before FidelityFX's dispatches: the pass over `picture` (in
/// `state`, `size`) and the copy of its rows out. Returns the area frame
/// generation is to use: (top, rows), the whole height without bars.
pub(crate) fn area(device: &ID3D12Device, list: &ID3D12GraphicsCommandList, picture: (&ID3D12Resource, u32), size: [u32; 2]) -> (u32, u32) {
    let whole = (0, size[1]);
    if !on() || size[1] > MOST_ROWS || size[1] == 0 {
        return whole;
    }
    let mut guard = SCAN.lock().unwrap_or_else(|e| e.into_inner());
    let scan = guard.get_or_insert_with(|| match Scan::new(device) {
        Ok(scan) => Some(scan),
        Err(e) => {
            tracing::warn!(error = %e, "sureVI: no pass to find the bars above and below the picture; frame generation uses the whole of it");
            None
        }
    });
    let Some(scan) = scan.as_mut() else { return whole };
    // SAFETY: a live texture.
    let desc = unsafe { picture.0.GetDesc() };
    let Some(format) = readable(desc.Format) else {
        once_format(desc.Format);
        return whole;
    };
    let at = (scan.turn % RING as u64) as usize;
    // What the copy of `RING` presents ago holds (it has run by now: a
    // present waits for the ones three before it; a late one gives one
    // frame's bars a present late).
    if scan.turn >= RING as u64 {
        let mut lit = vec![0u32; size[1] as usize];
        let range = D3D12_RANGE { Begin: 0, End: lit.len() * 4 };
        let mut mapped = std::ptr::null_mut();
        // SAFETY: a read-back buffer of ours, mapped for reading only.
        if unsafe { scan.back[at].Map(0, Some(&range), Some(&mut mapped)) }.is_ok() {
            // SAFETY: the mapping holds `MOST_ROWS` rows.
            unsafe { std::ptr::copy_nonoverlapping(mapped.cast::<u32>(), lit.as_mut_ptr(), lit.len()) };
            // SAFETY: as mapped.
            unsafe { scan.back[at].Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 })) };
            let found = bars_of(&lit);
            // The same twice: kept; another: the whole until it holds.
            scan.kept = if found == scan.last { found } else { None };
            scan.last = found;
        }
    }
    // The pass, into this present's turn.
    // SAFETY: an open list on the present's queue, live objects of ours and
    // the picture in `state`, put back so after the pass.
    unsafe {
        let srv = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, ..Default::default() } },
        };
        let mut cpu = scan.heap.GetCPUDescriptorHandleForHeapStart();
        cpu.ptr += at * scan.step as usize;
        device.CreateShaderResourceView(picture.0, Some(&srv), cpu);
        let mut gpu = scan.heap.GetGPUDescriptorHandleForHeapStart();
        gpu.ptr += (at * scan.step as usize) as u64;
        let state = D3D12_RESOURCE_STATES(picture.1 as i32);
        let reading = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
        let moves = state & reading != reading;
        if moves {
            list.ResourceBarrier(&[transition(picture.0, state, reading)]);
        }
        list.SetComputeRootSignature(&scan.root);
        list.SetPipelineState(&scan.pso);
        list.SetDescriptorHeaps(&[Some(scan.heap.clone())]);
        list.SetComputeRoot32BitConstants(0, 2, [size[0], size[1]].as_ptr().cast(), 0);
        list.SetComputeRootDescriptorTable(1, gpu);
        list.SetComputeRootUnorderedAccessView(2, scan.rows.GetGPUVirtualAddress());
        list.Dispatch(size[1].div_ceil(64), 1, 1);
        list.ResourceBarrier(&[transition(&scan.rows, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
        list.CopyBufferRegion(&scan.back[at], 0, &scan.rows, 0, u64::from(size[1]) * 4);
        let mut back = vec![transition(&scan.rows, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)];
        if moves {
            back.push(transition(picture.0, reading, state));
        }
        list.ResourceBarrier(&back);
    }
    scan.turn += 1;
    match scan.kept {
        Some((top, bottom)) => {
            SEEN[0].fetch_add(1, Relaxed);
            (top, size[1] - top - bottom)
        }
        None => {
            SEEN[1].fetch_add(1, Relaxed);
            whole
        }
    }
}

fn once_format(format: DXGI_FORMAT) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| tracing::warn!(format = format.0, "sureVI: the picture frame generation is given is of a format the bar pass does not read; the whole of it is used"));
}

fn transition(resource: &ID3D12Resource, before: D3D12_RESOURCE_STATES, after: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: a borrowed pointer, not released by the barrier.
                pResource: unsafe { std::mem::transmute_copy(resource) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::bars_of;

    fn rows(top: usize, lit: usize, bottom: usize) -> Vec<u32> {
        [vec![0; top], vec![1; lit], vec![0; bottom]].concat()
    }

    #[test]
    fn even_bars_count_and_a_dark_sky_does_not() {
        // 1080 rows, 138 black at each end (a 2.39 picture): bars.
        assert_eq!(bars_of(&rows(138, 804, 138)), Some((138, 138)));
        // A black top and a lit bottom: no bars.
        assert_eq!(bars_of(&rows(200, 880, 0)), None);
        // Too thin, or uneven: none.
        assert_eq!(bars_of(&rows(10, 1060, 10)), None);
        assert_eq!(bars_of(&rows(100, 830, 150)), None);
        // All black (a fade): none.
        assert_eq!(bars_of(&vec![0; 1080]), None);
    }
}
