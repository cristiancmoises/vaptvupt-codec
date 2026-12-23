// SPDX-License-Identifier: Apache-2.0

//! C ABI for the Rust codec. See include/vaptvupt.h and
//! include/vaptvupt_api.h for the corresponding C declarations.

#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::{c_int, c_uint};
use std::ptr;
use std::slice;

use vaptvupt_decoder as decoder;
use vaptvupt_encoder::{self as encoder, Filter, Mode, Options};
use vaptvupt_xxh64::{self as xxh64, Xxh64};

const PARAM: i64 = -6;
const CORRUPT: i64 = -2;
const OVERFLOW: i64 = -4;
const NOMEM: i64 = -3;
const MAX_SLICE: usize = isize::MAX as usize;
const DEFAULT_CHUNK: usize = 4 << 20;

/// Mirror of vv_options_t. Use an integer for the mode so unknown C values
/// can be rejected before constructing a Rust enum.
#[repr(C)]
pub struct COptions {
    mode: c_int,
    window_log: u8,
    checksum: c_int,
    verbose: c_int,
    format_v2: c_int,
    compat_v246_5_decoder: c_int,
    filter_x86: c_int,
    filter_arm64: c_int,
    filter_auto: c_int,
    depth_override: u32,
    accel: u32,
    no_rep: c_int,
}

impl COptions {
    fn convert(&self) -> Result<Options, i64> {
        let mode = match self.mode {
            0 => Mode::Fast,
            1 => Mode::Balanced,
            2 => Mode::Extreme,
            _ => return Err(PARAM),
        };
        if self.window_log != 0 && !(10..=24).contains(&self.window_log) {
            return Err(PARAM);
        }
        let filter = match (
            self.filter_x86 != 0,
            self.filter_arm64 != 0,
            self.filter_auto != 0,
        ) {
            (true, true, _) => return Err(PARAM),
            (true, false, _) => Filter::X86,
            (false, true, _) => Filter::Arm64,
            (false, false, true) => Filter::Auto,
            _ => Filter::None,
        };
        Ok(Options {
            mode,
            window_log: self.window_log,
            checksum: self.checksum != 0,
            filter,
            depth: self.depth_override,
            accel: self.accel,
            no_rep: self.no_rep != 0,
            format_v2: self.format_v2 != 0,
            compat_v246_5: self.compat_v246_5_decoder != 0,
        })
    }
}

#[repr(C)]
pub struct CFrameInfo {
    version: u8,
    has_checksum: u8,
    mode_hint: u8,
    window_log: u8,
    content_size: u64,
}

#[no_mangle]
pub extern "C" fn vv_compress_bound(src_len: usize) -> usize {
    encoder::compress_bound(src_len).unwrap_or(0)
}

// The caller grants read access to the whole source for this call.
// Empty C inputs may use NULL where the entry point allows it.
unsafe fn input<'a>(src: *const u8, len: usize) -> &'a [u8] {
    if len == 0 {
        &[]
    } else {
        // SAFETY: the ABI caller supplies a valid source of at least len
        // bytes. The entry point rejects NULL and lengths exceeding isize.
        unsafe { slice::from_raw_parts(src, len) }
    }
}

// C destinations can be uninitialized. Only copy initialized result bytes
// across the boundary and never construct a Rust reference to the C output.
struct Scratch(Vec<u8>);

impl Drop for Scratch {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&self.0);
    }
}

unsafe fn write_output(output: &Scratch, written: usize, dst: *mut u8) {
    if written != 0 {
        // SAFETY: the caller provides a destination of at least its declared
        // capacity. The codec validated that written fits, and the private
        // allocation cannot overlap the caller's destination.
        unsafe { ptr::copy_nonoverlapping(output.0.as_ptr(), dst, written) };
    }
}

unsafe fn compress(
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
    dst_cap: usize,
    options: Options,
    chunk: Option<usize>,
) -> i64 {
    if dst.is_null() || (src.is_null() && src_len != 0) {
        return PARAM;
    }
    if src_len > MAX_SLICE || (chunk.is_none() && src_len > encoder::MAX_INPUT) {
        return OVERFLOW;
    }
    let bound = if let Some(chunk) = chunk.filter(|&n| src_len > n) {
        if chunk > encoder::MAX_INPUT {
            return OVERFLOW;
        }
        let full = encoder::compress_bound(chunk).expect("one-shot bound");
        let len = src_len % chunk;
        let tail = if len == 0 {
            0
        } else {
            encoder::compress_bound(len).expect("one-shot bound")
        };
        (src_len / chunk)
            .checked_mul(full)
            .and_then(|n| n.checked_add(tail))
    } else {
        if src_len > encoder::MAX_INPUT {
            return OVERFLOW;
        }
        encoder::compress_bound(src_len)
    };
    let mut output = Scratch(Vec::new());
    let cap = bound.unwrap_or(usize::MAX).min(dst_cap);
    if cap > MAX_SLICE {
        return OVERFLOW;
    }
    if output.0.try_reserve_exact(cap).is_err() {
        return NOMEM;
    }
    output.0.resize(cap, 0);
    // SAFETY: the entry point passes through the caller's source contract.
    let source = unsafe { input(src, src_len) };
    let result = if let Some(chunk) = chunk {
        encoder::compress_chunked(source, &mut output.0, &options, chunk)
    } else {
        encoder::compress(source, &mut output.0, &options)
    };
    match result {
        Ok(written) => {
            // SAFETY: only the successfully encoded prefix is copied.
            unsafe { write_output(&output, written, dst) };
            written as i64
        }
        Err(err) => i64::from(err.c_code()),
    }
}

/// # Safety
/// `src` and `dst` must obey the buffer contract in vaptvupt.h. Non-null
/// `options` must point to an initialized, aligned vv_options_t.
#[no_mangle]
pub unsafe extern "C" fn vv_compress(
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
    dst_cap: usize,
    options: *const COptions,
) -> i64 {
    // SAFETY: non-null options are valid for reading by the API contract.
    let options = match unsafe { options.as_ref() }
        .map(COptions::convert)
        .transpose()
    {
        Ok(options) => options.unwrap_or_default(),
        Err(code) => return code,
    };
    // SAFETY: this entry point inherits the caller's buffer contract.
    unsafe { compress(src, src_len, dst, dst_cap, options, None) }
}

/// Sequential variant of vv_compress_mt (matching the default C build).
///
/// # Safety
/// Same source, destination and options contract as [vv_compress].
#[no_mangle]
pub unsafe extern "C" fn vv_compress_mt(
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
    dst_cap: usize,
    options: *const COptions,
    _nthreads: c_uint,
    chunk_size: usize,
) -> i64 {
    // SAFETY: non-null options are valid for reading by the API contract.
    let options = match unsafe { options.as_ref() }
        .map(COptions::convert)
        .transpose()
    {
        Ok(options) => options.unwrap_or_default(),
        Err(code) => return code,
    };
    let chunk = if chunk_size == 0 {
        DEFAULT_CHUNK
    } else {
        chunk_size.max(decoder::MAX_BLOCK_SIZE)
    };
    // SAFETY: this entry point inherits the caller's buffer contract.
    unsafe { compress(src, src_len, dst, dst_cap, options, Some(chunk)) }
}

/// # Safety
/// The buffers must obey the source and destination contract in vaptvupt.h.
#[no_mangle]
pub unsafe extern "C" fn vv_decompress_flags(
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
    dst_cap: usize,
    flags: u32,
) -> i64 {
    if src.is_null() || dst.is_null() {
        return PARAM;
    }
    if src_len > MAX_SLICE {
        return OVERFLOW;
    }
    // SAFETY: the caller supplies readable input of the declared length.
    let source = unsafe { input(src, src_len) };
    let options = decoder::Options {
        skip_checksum: flags & 1 != 0,
    };
    // When the block headers fit the output, decode in place: no block can
    // overflow, so the result equals the growing path's. Otherwise that
    // path reports errors in C's order.
    if let Ok(size) = decoder::decompressed_size(source, dst_cap.min(MAX_SLICE)) {
        // SAFETY: dst is writable for dst_cap >= size bytes and does not
        // overlap src; zeroing makes the slice initialized.
        let out = unsafe {
            ptr::write_bytes(dst, 0, size);
            slice::from_raw_parts_mut(dst, size)
        };
        return match decoder::decompress_with(source, out, options) {
            Ok(written) => written as i64,
            Err(err) => i64::from(err.c_code()),
        };
    }
    let mut output = Scratch(Vec::new());
    match decoder::decompress_grow(source, &mut output.0, dst_cap.min(MAX_SLICE), options) {
        Ok(written) => {
            // SAFETY: the decoder constrained the result to dst_cap.
            unsafe { write_output(&output, written, dst) };
            written as i64
        }
        Err(err) => i64::from(err.c_code()),
    }
}

/// # Safety
/// Same buffer contract as [vv_decompress_flags].
#[no_mangle]
pub unsafe extern "C" fn vv_decompress(
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
    dst_cap: usize,
) -> i64 {
    // SAFETY: this entry point inherits the caller's buffer contract.
    unsafe { vv_decompress_flags(src, src_len, dst, dst_cap, 0) }
}

/// # Safety
/// The source must be readable for src_len bytes. Non-null info must point
/// to aligned writable storage for vv_frame_info_t.
#[no_mangle]
pub unsafe extern "C" fn vv_get_frame_info(
    src: *const u8,
    src_len: usize,
    info: *mut CFrameInfo,
) -> c_int {
    if src.is_null() || info.is_null() {
        return PARAM as c_int;
    }
    // SAFETY: the caller provides src_len readable bytes. Only the first
    // 16 are needed, so a larger advertised size cannot overflow a slice.
    let source = unsafe { input(src, src_len.min(16)) };
    match decoder::frame_info(source) {
        Ok(header) => {
            // SAFETY: info is aligned, valid writable storage; no existing
            // initialized value is required.
            unsafe {
                info.write(CFrameInfo {
                    version: header.version,
                    has_checksum: header.has_checksum,
                    mode_hint: header.mode_hint,
                    window_log: header.window_log,
                    content_size: header.content_size,
                });
            }
            0
        }
        Err(err) => err.c_code(),
    }
}

#[no_mangle]
pub extern "C" fn vvz_compress_bound(src_len: usize) -> usize {
    vv_compress_bound(src_len)
}

/// # Safety
/// Same source and destination contract as [vv_compress].
#[no_mangle]
pub unsafe extern "C" fn vvz_compress(
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
    dst_cap: usize,
    level: c_int,
) -> i64 {
    let mode = match level {
        ..=2 => Mode::Fast,
        3..=7 => Mode::Balanced,
        _ => Mode::Extreme,
    };
    // SAFETY: this entry point inherits the caller's buffer contract.
    unsafe {
        compress(
            src,
            src_len,
            dst,
            dst_cap,
            Options {
                mode,
                ..Options::default()
            },
            None,
        )
    }
}

/// # Safety
/// Same source and destination contract as [vv_decompress].
#[no_mangle]
pub unsafe extern "C" fn vvz_decompress(
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
    dst_cap: usize,
) -> i64 {
    // SAFETY: this entry point inherits the caller's buffer contract.
    unsafe { vv_decompress(src, src_len, dst, dst_cap) }
}

// The global allocator and Box use the same allocation layout. Allocating
// explicitly makes create return NULL when allocation of the handle fails.
fn handle<T>(value: T) -> *mut T {
    // SAFETY: T is nonzero-sized and has a valid Layout. No reference is
    // formed until allocation succeeds and the value has been initialized.
    let memory = unsafe { std::alloc::alloc(std::alloc::Layout::new::<T>()).cast::<T>() };
    if !memory.is_null() {
        // SAFETY: memory is aligned and large enough for T.
        unsafe { memory.write(value) };
    }
    memory
}

pub struct CStream {
    stream: encoder::StreamEncoder,
    output: Scratch,
}

pub struct DStream {
    stream: decoder::StreamDecoder,
    output: Scratch,
    published: usize,
    finished: bool,
}

/// # Safety
/// Non-null options must be an initialized, aligned vv_options_t.
#[no_mangle]
pub unsafe extern "C" fn vv_cstream_create(options: *const COptions) -> *mut CStream {
    // SAFETY: valid non-null options are guaranteed by the C contract.
    let options = match unsafe { options.as_ref() }
        .map(COptions::convert)
        .transpose()
    {
        Ok(options) => options.unwrap_or_default(),
        Err(_) => return ptr::null_mut(),
    };
    match encoder::StreamEncoder::new(&options) {
        Ok(stream) => handle(CStream {
            stream,
            output: Scratch(Vec::new()),
        }),
        Err(_) => ptr::null_mut(),
    }
}

/// # Safety
/// ctx must be NULL or a live, exclusive handle from vv_cstream_create.
/// Non-null options must be an initialized, aligned vv_options_t.
#[no_mangle]
pub unsafe extern "C" fn vv_cstream_reset(ctx: *mut CStream, options: *const COptions) -> c_int {
    // SAFETY: a non-null ctx is a valid exclusive stream handle.
    let Some(ctx) = (unsafe { ctx.as_mut() }) else {
        return PARAM as c_int;
    };
    // SAFETY: valid non-null options are guaranteed by the C contract.
    let options = match unsafe { options.as_ref() }
        .map(COptions::convert)
        .transpose()
    {
        Ok(options) => options,
        Err(code) => return code as c_int,
    };
    match ctx.stream.reset(options.as_ref()) {
        Ok(()) => {
            ctx.output.0.fill(0);
            ctx.output.0.clear();
            0
        }
        Err(err) => err.c_code(),
    }
}

/// # Safety
/// ctx is an exclusive live handle. Source, destination and written obey
/// the buffer and nonoverlap requirements in vaptvupt.h.
#[no_mangle]
pub unsafe extern "C" fn vv_cstream_compress_chunk(
    ctx: *mut CStream,
    chunk: *const u8,
    chunk_len: usize,
    dst: *mut u8,
    dst_cap: usize,
    written: *mut usize,
    is_last: c_int,
) -> c_int {
    if ctx.is_null()
        || dst.is_null()
        || written.is_null()
        || (chunk.is_null() && chunk_len != 0)
        || chunk_len > decoder::MAX_BLOCK_SIZE
    {
        return PARAM as c_int;
    }
    // SAFETY: all non-null pointers obey the caller's stream contract.
    let ctx = unsafe { &mut *ctx };
    // SAFETY: written points to valid writable size_t storage.
    unsafe { written.write(0) };
    let cap = (encoder::compress_bound(chunk_len).expect("block bound") + 24).min(dst_cap);
    ctx.output.0.fill(0);
    ctx.output.0.clear();
    if ctx.output.0.try_reserve(cap).is_err() {
        return NOMEM as c_int;
    }
    ctx.output.0.resize(cap, 0);
    // SAFETY: nonempty chunk has a valid source of at most one block.
    let source = unsafe { input(chunk, chunk_len) };
    match ctx
        .stream
        .compress_chunk(source, &mut ctx.output.0, is_last != 0)
    {
        Ok(n) => {
            // SAFETY: n fits the destination and written is writable.
            unsafe {
                write_output(&ctx.output, n, dst);
                written.write(n);
            }
            0
        }
        Err(err) => err.c_code(),
    }
}

/// # Safety
/// ctx must be NULL or an unreleased handle from vv_cstream_create.
/// No other call may use it during or after destruction.
#[no_mangle]
pub unsafe extern "C" fn vv_cstream_destroy(ctx: *mut CStream) {
    if !ctx.is_null() {
        // SAFETY: handle uses the global allocator with Box's exact layout.
        unsafe { drop(Box::from_raw(ctx)) };
    }
}

#[no_mangle]
pub extern "C" fn vv_dstream_create() -> *mut DStream {
    handle(DStream {
        stream: decoder::StreamDecoder::new(),
        output: Scratch(Vec::new()),
        published: 0,
        finished: false,
    })
}

/// # Safety
/// ctx must be NULL or an exclusive live handle from vv_dstream_create.
#[no_mangle]
pub unsafe extern "C" fn vv_dstream_reset(ctx: *mut DStream) -> c_int {
    // SAFETY: non-null ctx is an exclusive live stream handle.
    let Some(ctx) = (unsafe { ctx.as_mut() }) else {
        return PARAM as c_int;
    };
    ctx.stream.reset();
    ctx.output.0.fill(0);
    ctx.output.0.clear();
    ctx.published = 0;
    ctx.finished = false;
    0
}

/// # Safety
/// ctx is an exclusive live handle. All buffers and counters obey the
/// streaming contract in vaptvupt.h. Keep the destination address stable
/// for the frame and preserve the bytes already written to it.
#[no_mangle]
pub unsafe extern "C" fn vv_dstream_decompress_chunk(
    ctx: *mut DStream,
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
    dst_cap: usize,
    consumed: *mut usize,
    written: *mut usize,
) -> c_int {
    if ctx.is_null()
        || dst.is_null()
        || consumed.is_null()
        || written.is_null()
        || (src.is_null() && src_len != 0)
    {
        return PARAM as c_int;
    }
    // SAFETY: the counters are valid writable size_t storage.
    unsafe {
        consumed.write(0);
        written.write(0);
    }
    if src_len > MAX_SLICE {
        return OVERFLOW as c_int;
    }
    // SAFETY: the caller provides an exclusive live context and readable
    // source of src_len bytes, with NULL allowed for empty input.
    let ctx = unsafe { &mut *ctx };
    let source = unsafe { input(src, src_len) };
    match ctx.stream.decompress_chunk_grow(
        source,
        &mut ctx.output.0,
        dst_cap.min(MAX_SLICE),
        dst as usize,
    ) {
        Ok(progress) => {
            // BCJ inversion rewrites earlier output once the frame ends.
            // Intermediate calls copy just the new blocks. A post-completion
            // call can change destination/capacity in C, so copy nothing when
            // the cumulative output was already published in full.
            let start = if progress.finished && !ctx.finished {
                0
            } else {
                ctx.published
            };
            let end = progress.written;
            if start < end {
                // SAFETY: decoding checked the current destination capacity
                // before new output. The private initialized prefix cannot
                // overlap the caller's destination.
                unsafe {
                    ptr::copy_nonoverlapping(
                        ctx.output.0.as_ptr().add(start),
                        dst.add(start),
                        end - start,
                    );
                }
            }
            ctx.published = end;
            ctx.finished = progress.finished;
            // SAFETY: both counters are valid writable storage.
            unsafe {
                consumed.write(progress.consumed);
                written.write(progress.written);
            }
            c_int::from(progress.finished)
        }
        Err(failure) => {
            // SAFETY: consumed is writable even when decoding failed.
            unsafe { consumed.write(failure.consumed) };
            failure.error.c_code()
        }
    }
}

/// # Safety
/// ctx must be NULL or an unreleased handle from vv_dstream_create.
/// No other call may use it during or after destruction.
#[no_mangle]
pub unsafe extern "C" fn vv_dstream_destroy(ctx: *mut DStream) {
    if !ctx.is_null() {
        // SAFETY: handle uses the global allocator with Box's exact layout.
        unsafe { drop(Box::from_raw(ctx)) };
    }
}

pub struct FastContext {
    options: Options,
    max_input: usize,
    next_base: u32,
}

#[no_mangle]
pub extern "C" fn vv_fast_context_alignment() -> usize {
    std::mem::align_of::<FastContext>()
}

#[no_mangle]
pub extern "C" fn vv_fast_context_size(max_input: usize) -> usize {
    encoder::page::scratch_size(max_input).map_or(0, |scratch| {
        std::mem::size_of::<FastContext>()
            + encoder::page::ROOTS * std::mem::size_of::<u16>()
            + max_input.next_power_of_two() * std::mem::size_of::<u16>()
            + scratch
    })
}

/// # Safety
/// Storage is caller-owned writable memory. Non-null options and out_ctx
/// are aligned and valid for their declared C types. Storage, options and
/// out_ctx do not overlap. Keep initialized storage at a stable address
/// until the caller has finished using the context.
#[no_mangle]
pub unsafe extern "C" fn vv_fast_context_init(
    storage: *mut std::ffi::c_void,
    storage_cap: usize,
    max_input: usize,
    options: *const COptions,
    out_ctx: *mut *mut FastContext,
) -> c_int {
    if out_ctx.is_null() {
        return PARAM as c_int;
    }
    // SAFETY: out_ctx points to writable pointer storage.
    unsafe { out_ctx.write(ptr::null_mut()) };
    let required = vv_fast_context_size(max_input);
    if required == 0
        || storage.is_null()
        || options.is_null()
        || storage as usize % vv_fast_context_alignment() != 0
    {
        return PARAM as c_int;
    }
    // SAFETY: options points to initialized caller-provided C options.
    let options = match unsafe { &*options }.convert() {
        Ok(options) if options.mode == Mode::Fast && options.filter == Filter::None => options,
        _ => return PARAM as c_int,
    };
    if storage_cap < required {
        return OVERFLOW as c_int;
    }
    let ctx = storage.cast::<FastContext>();
    // SAFETY: validated size and alignment cover the metadata, roots,
    // chain and frame scratch. Zero the chain and scratch now; the roots
    // stay uninitialized until the first compression zeroes them, as C
    // clears its roots lazily. No references have escaped.
    unsafe {
        let roots_end =
            std::mem::size_of::<FastContext>() + encoder::page::ROOTS * std::mem::size_of::<u16>();
        ptr::write_bytes(storage.cast::<u8>().add(roots_end), 0, required - roots_end);
        ctx.write(FastContext {
            options,
            max_input,
            next_base: 0,
        });
        out_ctx.write(ctx);
    }
    0
}

/// # Safety
/// ctx is an exclusive, initialized context from vv_fast_context_init and
/// remains at its original address. The source, destination and complete
/// context storage are valid for the declared lengths and do not overlap.
/// The destination may contain uninitialized bytes.
#[no_mangle]
pub unsafe extern "C" fn vv_fast_context_compress(
    ctx: *mut FastContext,
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
    dst_cap: usize,
) -> i64 {
    if ctx.is_null() || dst.is_null() || (src.is_null() && src_len != 0) {
        return PARAM;
    }
    // SAFETY: the caller supplies an exclusive initialized context.
    let metadata = unsafe { &mut *ctx };
    if src_len > metadata.max_input {
        return PARAM;
    }
    if dst_cap < encoder::compress_bound(src_len).expect("page bound") {
        return OVERFLOW;
    }
    if metadata.next_base == 0 {
        // SAFETY: the roots follow the metadata; zeroing initializes them
        // before any reference is formed (see vv_fast_context_init).
        unsafe {
            ptr::write_bytes(
                ctx.cast::<u8>()
                    .add(std::mem::size_of::<FastContext>())
                    .cast::<u16>(),
                0,
                encoder::page::ROOTS,
            )
        };
    }
    let chain_slots = metadata.max_input.next_power_of_two();
    let scratch_len = encoder::page::scratch_size(metadata.max_input).expect("initialized page");
    // SAFETY: initialization reserved these disjoint, correctly aligned
    // sections and initialized every byte. They lie after the metadata,
    // so borrowing them does not alias the metadata reference.
    let (roots, chain, scratch) = unsafe {
        let roots = ctx
            .cast::<u8>()
            .add(std::mem::size_of::<FastContext>())
            .cast::<u16>();
        let chain = roots.add(encoder::page::ROOTS);
        let scratch = chain.add(chain_slots).cast::<u8>();
        (
            slice::from_raw_parts_mut(roots, encoder::page::ROOTS),
            slice::from_raw_parts_mut(chain, chain_slots),
            slice::from_raw_parts_mut(scratch, scratch_len),
        )
    };
    // SAFETY: a nonempty source is readable for src_len bytes and does
    // not overlap the context or destination.
    let source = unsafe { input(src, src_len) };
    let result = encoder::page::compress(
        source,
        scratch,
        roots,
        chain,
        &mut metadata.next_base,
        &metadata.options,
    );
    // The scratch is all zero between calls. A compressed frame wrote only
    // its own bytes; a raw fallback may have left abandoned tokens anywhere.
    let mut dirty = scratch.len();
    let code = match result {
        Ok(written) => {
            // SAFETY: the page bound fits dst_cap, and scratch is initialized
            // independent storage. Copy only the encoded frame prefix.
            unsafe { ptr::copy_nonoverlapping(scratch.as_ptr(), dst, written) };
            if scratch[16] & 3 == 1 {
                dirty = written;
            }
            written as i64
        }
        Err(err) => i64::from(err.c_code()),
    };
    scratch[..dirty].fill(0);
    std::hint::black_box(scratch);
    code
}

/// Mirror of vv_xxh64_state_t. `buf_len` is always `total_len % 32`.
#[repr(C)]
pub struct CXxh64State {
    lanes: [u64; 4],
    total_len: u64,
    seed: u64,
    buf: [u8; 32],
    buf_len: usize,
}

impl CXxh64State {
    fn load(&self) -> Xxh64 {
        Xxh64::from_parts(self.seed, self.lanes, self.buf, self.total_len)
    }

    fn store(&mut self, state: &Xxh64) {
        let (lanes, buf, total_len) = state.parts();
        self.lanes = lanes;
        self.buf = buf;
        self.total_len = total_len;
        self.buf_len = (total_len % 32) as usize;
    }
}

/// # Safety
/// A nonzero len requires data readable for len bytes.
#[no_mangle]
pub unsafe extern "C" fn vv_xxh64(data: *const std::ffi::c_void, len: usize, seed: u64) -> u64 {
    if data.is_null() || len > MAX_SLICE {
        return xxh64::hash(&[], seed);
    }
    // SAFETY: the caller supplies len readable bytes.
    xxh64::hash(unsafe { input(data.cast(), len) }, seed)
}

/// # Safety
/// A non-null s is aligned and writable for one vv_xxh64_state_t.
#[no_mangle]
pub unsafe extern "C" fn vv_xxh64_init(s: *mut CXxh64State, seed: u64) {
    if s.is_null() {
        return;
    }
    let mut state = CXxh64State {
        lanes: [0; 4],
        total_len: 0,
        seed,
        buf: [0; 32],
        buf_len: 0,
    };
    state.store(&Xxh64::new(seed));
    // SAFETY: s is valid for writes and may be uninitialized.
    unsafe { s.write(state) };
}

/// # Safety
/// A non-null s was initialized by vv_xxh64_init. A nonzero len requires
/// data readable for len bytes that do not overlap s.
#[no_mangle]
pub unsafe extern "C" fn vv_xxh64_update(
    s: *mut CXxh64State,
    data: *const std::ffi::c_void,
    len: usize,
) {
    if s.is_null() || (data.is_null() && len != 0) || len > MAX_SLICE {
        return;
    }
    // SAFETY: s is an exclusive initialized state.
    let s = unsafe { &mut *s };
    let mut state = s.load();
    // SAFETY: the caller supplies len readable bytes.
    state.update(unsafe { input(data.cast(), len) });
    s.store(&state);
}

/// # Safety
/// A non-null s was initialized by vv_xxh64_init.
#[no_mangle]
pub unsafe extern "C" fn vv_xxh64_finalize(s: *const CXxh64State) -> u64 {
    if s.is_null() {
        return 0;
    }
    // SAFETY: s points to an initialized state.
    unsafe { &*s }.load().digest()
}

// A nonempty buffer must be writable for size bytes. NULL or oversized
// buffers are left untouched, matching the C filters' zero return.
unsafe fn filter_buffer<'a>(data: *mut u8, size: usize) -> Option<&'a mut [u8]> {
    if data.is_null() || size == 0 || size > MAX_SLICE {
        return None;
    }
    // SAFETY: the caller supplies size writable bytes.
    Some(unsafe { slice::from_raw_parts_mut(data, size) })
}

/// # Safety
/// A nonzero size requires data writable for size bytes.
#[no_mangle]
pub unsafe extern "C" fn vv_bcj_x86(data: *mut u8, size: usize, ip: u32, encoding: c_int) -> usize {
    // SAFETY: forwarded caller contract.
    unsafe { filter_buffer(data, size) }.map_or(0, |buf| decoder::bcj::x86(buf, ip, encoding != 0))
}

/// # Safety
/// A nonzero size requires data writable for size bytes.
#[no_mangle]
pub unsafe extern "C" fn vv_bcj_arm64(
    data: *mut u8,
    size: usize,
    ip: u32,
    encoding: c_int,
) -> usize {
    // SAFETY: forwarded caller contract.
    unsafe { filter_buffer(data, size) }
        .map_or(0, |buf| decoder::bcj::arm64(buf, ip, encoding != 0))
}

/// # Safety
/// A nonzero size requires data readable for size bytes.
#[no_mangle]
pub unsafe extern "C" fn vv_bcj_detect(data: *const u8, size: usize) -> c_int {
    if data.is_null() || size > MAX_SLICE {
        return 0;
    }
    // SAFETY: the caller supplies size readable bytes.
    match encoder::detect_filter(unsafe { input(data, size) }) {
        Filter::X86 => 1,
        Filter::Arm64 => 2,
        _ => 0,
    }
}

/// # Safety
/// dst is writable and src readable for n bytes.
#[no_mangle]
pub unsafe extern "C" fn vv_copy_fast(dst: *mut u8, src: *const u8, n: usize) {
    if n != 0 {
        // SAFETY: caller contract; memmove tolerates any overlap.
        unsafe { ptr::copy(src, dst, n) };
    }
}

/// Copy an LZ match whose source starts offset bytes before dst. Bytes
/// written earlier in the same call feed later ones when offset < length.
///
/// # Safety
/// dst - offset through dst + length are valid, and dst is writable for
/// length bytes.
#[no_mangle]
pub unsafe extern "C" fn vv_copy_match(dst: *mut u8, offset: u32, length: usize) {
    let offset = offset as usize;
    // SAFETY: caller contract covers every address used below.
    unsafe {
        let src = dst.sub(offset);
        if offset >= length {
            ptr::copy_nonoverlapping(src, dst, length);
        } else {
            for i in 0..length {
                dst.add(i).write(src.add(i).read());
            }
        }
    }
}

// vva_bound and vvh_bound from include/vv_ans.h and include/vv_huffman.h.
fn ans_bound(n: usize) -> usize {
    n.saturating_mul(15).saturating_add(7) / 8 + 12288 + 16
}

fn huffman_bound(n: usize) -> usize {
    n.saturating_mul(15).saturating_add(7) / 8 + 129 + 8
}

// Every sequence costs at most 92 bits plus its literals, and a sequence
// needs at least one token byte, so this exceeds any encoded size.
fn sequence_bound(n: usize) -> usize {
    n.saturating_mul(16).saturating_add(1 << 16)
}

// Shared entry for the entropy encoders. Codes beyond `bound` cannot
// succeed, so capping the private output there leaves results unchanged.
unsafe fn entropy_encode(
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
    dst_cap: usize,
    dst_len: *mut usize,
    bound: fn(usize) -> usize,
    code: impl FnOnce(&[u8], &mut [u8]) -> Result<usize, i32>,
) -> c_int {
    if dst_len.is_null() {
        return PARAM as c_int;
    }
    if src_len == 0 {
        // SAFETY: dst_len is a writable size_t.
        unsafe { dst_len.write(0) };
        return 0;
    }
    if src.is_null() || dst.is_null() || src_len > MAX_SLICE {
        return PARAM as c_int;
    }
    let cap = dst_cap.min(bound(src_len));
    let mut output = Scratch(Vec::new());
    if output.0.try_reserve_exact(cap).is_err() {
        return NOMEM as c_int;
    }
    output.0.resize(cap, 0);
    // SAFETY: the caller supplies src_len readable bytes.
    match code(unsafe { input(src, src_len) }, &mut output.0) {
        Ok(written) => {
            // SAFETY: written fits cap <= dst_cap; dst_len is writable.
            unsafe {
                write_output(&output, written, dst);
                dst_len.write(written);
            }
            0
        }
        Err(code) => code,
    }
}

fn literal(result: Result<usize, encoder::entropy::Failed>) -> Result<usize, i32> {
    // The literal coders fail only where C returns VVA_ERR_OVERFLOW.
    result.map_err(|_| OVERFLOW as i32)
}

macro_rules! literal_encoder {
    ($name:ident, $bound:ident, $coder:ident) => {
        /// # Safety
        /// src is readable for src_len bytes, dst writable for dst_cap
        /// bytes and dst_len writable.
        #[no_mangle]
        pub unsafe extern "C" fn $name(
            src: *const u8,
            src_len: usize,
            dst: *mut u8,
            dst_cap: usize,
            dst_len: *mut usize,
        ) -> c_int {
            // SAFETY: forwarded caller contract.
            unsafe {
                entropy_encode(src, src_len, dst, dst_cap, dst_len, $bound, |s, d| {
                    literal(encoder::entropy::$coder(s, d))
                })
            }
        }
    };
}

literal_encoder!(vva_encode, ans_bound, ans);
literal_encoder!(vva_encode4, ans_bound, ans4);
literal_encoder!(vvh_encode, huffman_bound, huffman);
literal_encoder!(vvh_encode4, huffman_bound, huffman4);
literal_encoder!(vva_encode_ctx, ans_bound, context);

// C reads a 3-byte offset when off_bytes is 3 and two bytes otherwise, but
// advances by off_bytes; values other than 2 and 3 are rejected here.
unsafe fn encode_sequences(
    tokens: *const u8,
    tok_len: usize,
    dst: *mut u8,
    dst_cap: usize,
    dst_len: *mut usize,
    off_bytes: c_int,
    v2: bool,
    disable_huf4: c_int,
) -> c_int {
    if tok_len != 0 && !matches!(off_bytes, 2 | 3) {
        return PARAM as c_int;
    }
    // SAFETY: forwarded caller contract.
    unsafe {
        entropy_encode(
            tokens,
            tok_len,
            dst,
            dst_cap,
            dst_len,
            sequence_bound,
            |s, d| {
                encoder::entropy::sequences(s, d, off_bytes as usize, v2, disable_huf4 != 0)
                    .map_err(encoder::entropy::SeqError::c_code)
            },
        )
    }
}

macro_rules! sequence_encoder {
    ($name:ident, $v2:expr) => {
        /// # Safety
        /// tokens is readable for tok_len bytes, dst writable for dst_cap
        /// bytes and dst_len writable.
        #[no_mangle]
        pub unsafe extern "C" fn $name(
            tokens: *const u8,
            tok_len: usize,
            dst: *mut u8,
            dst_cap: usize,
            dst_len: *mut usize,
            off_bytes: c_int,
        ) -> c_int {
            // SAFETY: forwarded caller contract.
            unsafe { encode_sequences(tokens, tok_len, dst, dst_cap, dst_len, off_bytes, $v2, 0) }
        }
    };
    ($name:ident, $v2:expr, compat) => {
        /// # Safety
        /// tokens is readable for tok_len bytes, dst writable for dst_cap
        /// bytes and dst_len writable.
        #[no_mangle]
        pub unsafe extern "C" fn $name(
            tokens: *const u8,
            tok_len: usize,
            dst: *mut u8,
            dst_cap: usize,
            dst_len: *mut usize,
            off_bytes: c_int,
            disable_huf4: c_int,
        ) -> c_int {
            // SAFETY: forwarded caller contract.
            unsafe {
                encode_sequences(
                    tokens,
                    tok_len,
                    dst,
                    dst_cap,
                    dst_len,
                    off_bytes,
                    $v2,
                    disable_huf4,
                )
            }
        }
    };
}

sequence_encoder!(vva_encode_sequences, false);
sequence_encoder!(vva_encode_sequences_v2, true);
sequence_encoder!(vva_encode_sequences_compat, false, compat);
sequence_encoder!(vva_encode_sequences_v2_compat, true, compat);

// ─── Literal decoders (vv_huffman.h, vv_ans.h) ─────────────────────────────

use decoder::literals::Coder;

// sizeof and _Alignof of vvh_dec_table_t (u32[4096], u16[256], u8[256],
// u8[256], int) and of ANS_L vva_dec_entry_t entries (u8, u8, u16). The
// Rust decoders keep their tables on the stack; the workspace is checked
// like C and otherwise unused.
const HUFFMAN_WORKSPACE: (usize, usize) = (4096 * 4 + 256 * 2 + 256 + 256 + 4, 4);
const ANS_WORKSPACE: (usize, usize) = (4096 * 4, 2);

#[no_mangle]
pub extern "C" fn vvh_decode_workspace_size() -> usize {
    HUFFMAN_WORKSPACE.0
}

#[no_mangle]
pub extern "C" fn vvh_decode_workspace_alignment() -> usize {
    HUFFMAN_WORKSPACE.1
}

#[no_mangle]
pub extern "C" fn vva_decode_workspace_size() -> usize {
    ANS_WORKSPACE.0
}

#[no_mangle]
pub extern "C" fn vva_decode_workspace_alignment() -> usize {
    ANS_WORKSPACE.1
}

// The body shared by every literal decoder once arguments are checked.
// The destination is zeroed first so it can be borrowed as initialized.
unsafe fn decode_literals(
    coder: Coder,
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
    dst_cap: usize,
    num_literals: usize,
    src_consumed: *mut usize,
) -> c_int {
    if src_consumed.is_null() {
        return PARAM as c_int;
    }
    if num_literals == 0 {
        // SAFETY: src_consumed is a writable size_t.
        unsafe { src_consumed.write(0) };
        return 0;
    }
    if num_literals > dst_cap {
        return OVERFLOW as c_int;
    }
    if dst.is_null() || (src.is_null() && src_len != 0) || src_len > MAX_SLICE {
        return PARAM as c_int;
    }
    // SAFETY: dst is writable for dst_cap >= num_literals bytes and does not
    // overlap src; zeroing makes the slice initialized.
    let out = unsafe {
        ptr::write_bytes(dst, 0, num_literals);
        slice::from_raw_parts_mut(dst, num_literals)
    };
    // SAFETY: the caller supplies src_len readable bytes.
    match decoder::literals::decode(coder, unsafe { input(src, src_len) }, out) {
        Ok(consumed) => {
            // SAFETY: src_consumed is a writable size_t.
            unsafe { src_consumed.write(consumed) };
            0
        }
        Err(err) => err.c_code(),
    }
}

// Argument checks of the *_with_workspace entry points, in C's order.
unsafe fn decode_with_workspace(
    coder: Coder,
    (size, align): (usize, usize),
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
    dst_cap: usize,
    num_literals: usize,
    src_consumed: *mut usize,
    workspace: *mut std::ffi::c_void,
    workspace_cap: usize,
) -> c_int {
    if src_consumed.is_null() || (src.is_null() && src_len != 0) || (dst.is_null() && dst_cap != 0)
    {
        return PARAM as c_int;
    }
    if num_literals == 0 {
        // SAFETY: src_consumed is a writable size_t.
        unsafe { src_consumed.write(0) };
        return 0;
    }
    if src.is_null() || dst.is_null() {
        return PARAM as c_int;
    }
    if num_literals > dst_cap {
        return OVERFLOW as c_int;
    }
    if workspace.is_null() || workspace as usize % align != 0 {
        return PARAM as c_int;
    }
    if workspace_cap < size {
        return OVERFLOW as c_int;
    }
    // SAFETY: forwarded caller contract.
    unsafe {
        decode_literals(
            coder,
            src,
            src_len,
            dst,
            dst_cap,
            num_literals,
            src_consumed,
        )
    }
}

macro_rules! literal_decoder {
    ($name:ident, $workspace_name:ident, $coder:expr, $workspace:expr) => {
        literal_decoder!($name, $coder);

        /// # Safety
        /// As for the version without a workspace; a non-null workspace is
        /// writable for workspace_cap bytes.
        #[no_mangle]
        pub unsafe extern "C" fn $workspace_name(
            src: *const u8,
            src_len: usize,
            dst: *mut u8,
            dst_cap: usize,
            num_literals: usize,
            src_consumed: *mut usize,
            workspace: *mut std::ffi::c_void,
            workspace_cap: usize,
        ) -> c_int {
            // SAFETY: forwarded caller contract.
            unsafe {
                decode_with_workspace(
                    $coder,
                    $workspace,
                    src,
                    src_len,
                    dst,
                    dst_cap,
                    num_literals,
                    src_consumed,
                    workspace,
                    workspace_cap,
                )
            }
        }
    };
    ($name:ident, $coder:expr) => {
        /// # Safety
        /// src is readable for src_len bytes, dst writable for dst_cap
        /// bytes without overlapping src, and src_consumed writable.
        #[no_mangle]
        pub unsafe extern "C" fn $name(
            src: *const u8,
            src_len: usize,
            dst: *mut u8,
            dst_cap: usize,
            num_literals: usize,
            src_consumed: *mut usize,
        ) -> c_int {
            // SAFETY: forwarded caller contract.
            unsafe {
                decode_literals(
                    $coder,
                    src,
                    src_len,
                    dst,
                    dst_cap,
                    num_literals,
                    src_consumed,
                )
            }
        }
    };
}

literal_decoder!(
    vva_decode,
    vva_decode_with_workspace,
    Coder::Ans,
    ANS_WORKSPACE
);
literal_decoder!(
    vva_decode4,
    vva_decode4_with_workspace,
    Coder::Ans4,
    ANS_WORKSPACE
);
literal_decoder!(
    vvh_decode,
    vvh_decode_with_workspace,
    Coder::Huffman,
    HUFFMAN_WORKSPACE
);
literal_decoder!(
    vvh_decode4,
    vvh_decode4_with_workspace,
    Coder::Huffman4,
    HUFFMAN_WORKSPACE
);
literal_decoder!(vva_decode_ctx, Coder::Context);

// ─── Sequence decoders (vv_ans.h) ──────────────────────────────────────────

// History and output are decoded in private scratch: C reads the history
// through a const pointer, and only the written prefix is copied back.
// Matches reach at most max_offset bytes back, so older history is skipped
// without changing which offsets are valid.
unsafe fn decode_sequences(
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
    dst_cap: usize,
    dst_len: *mut usize,
    dst_base: *const u8,
    v2: bool,
    max_offset: u32,
) -> c_int {
    if dst_len.is_null()
        || dst_base.is_null()
        || (dst.is_null() && dst_cap != 0)
        || (src.is_null() && src_len != 0)
        || src_len > MAX_SLICE
        || (dst as usize) < (dst_base as usize)
    {
        return PARAM as c_int;
    }
    if max_offset == 0 || max_offset > 1 << 24 {
        return CORRUPT as c_int;
    }
    let history = (dst as usize - dst_base as usize).min(max_offset as usize);
    let Some(total) = history.checked_add(dst_cap).filter(|&n| n <= MAX_SLICE) else {
        return PARAM as c_int;
    };
    let mut frame = Scratch(Vec::new());
    if frame.0.try_reserve_exact(total).is_err() {
        return NOMEM as c_int;
    }
    frame.0.resize(total, 0);
    if history != 0 {
        // SAFETY: the caller's history [dst_base, dst) is readable, and
        // history bytes end at dst.
        unsafe { ptr::copy_nonoverlapping(dst.sub(history), frame.0.as_mut_ptr(), history) };
    }
    // SAFETY: the caller supplies src_len readable bytes.
    let payload = unsafe { input(src, src_len) };
    match decoder::sequences::decode(payload, &mut frame.0, history, v2, max_offset as usize) {
        Ok(written) => {
            // SAFETY: written <= dst_cap; dst and dst_len are writable.
            unsafe {
                if written != 0 {
                    ptr::copy_nonoverlapping(frame.0.as_ptr().add(history), dst, written);
                }
                dst_len.write(written);
            }
            0
        }
        Err(err) => err.c_code(),
    }
}

macro_rules! sequence_decoder {
    ($name:ident, $v2:expr) => {
        /// # Safety
        /// src is readable for src_len bytes, dst writable for dst_cap
        /// bytes, [dst_base, dst) readable history and dst_len writable.
        #[no_mangle]
        pub unsafe extern "C" fn $name(
            src: *const u8,
            src_len: usize,
            dst: *mut u8,
            dst_cap: usize,
            dst_len: *mut usize,
            dst_base: *const u8,
        ) -> c_int {
            // SAFETY: forwarded caller contract.
            unsafe { decode_sequences(src, src_len, dst, dst_cap, dst_len, dst_base, $v2, 1 << 24) }
        }
    };
    ($name:ident, $v2:expr, limited) => {
        /// # Safety
        /// As for the unlimited form.
        #[no_mangle]
        pub unsafe extern "C" fn $name(
            src: *const u8,
            src_len: usize,
            dst: *mut u8,
            dst_cap: usize,
            dst_len: *mut usize,
            dst_base: *const u8,
            max_offset: u32,
        ) -> c_int {
            // SAFETY: forwarded caller contract.
            unsafe {
                decode_sequences(
                    src, src_len, dst, dst_cap, dst_len, dst_base, $v2, max_offset,
                )
            }
        }
    };
}

sequence_decoder!(vva_decode_sequences, false);
sequence_decoder!(vva_decode_sequences_v2, true);
sequence_decoder!(vva_decode_sequences_limited, false, limited);
sequence_decoder!(vva_decode_sequences_v2_limited, true, limited);
