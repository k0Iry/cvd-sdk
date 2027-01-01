//! Standalone browser WASM ABI (`cvd-wasm` v1) for indicator modules.
//!
//! See `docs/plugin-wasm-v1.md`. Only `i32` scalars cross the
//! module boundary: no function pointers, no Rust types, no imports.
//!
//! One runtime ([`WasmGlue`](crate::wasm::WasmGlue)) serves every [`Indicator`] domain; the domain's
//! [`WasmSession`](crate::wasm::WasmSession) ([`BarSession`](crate::wasm::BarSession), [`BookSession`](crate::wasm::BookSession)) supplies request
//! semantics. The glue is target independent so its behaviour is unit-tested
//! natively; [`crate::export_indicator!`] only emits the `extern "C"` exports on
//! `target_arch = "wasm32"`.

use crate::abi::{
    OP_BOOK, OP_BOOK_UPDATE, OP_HISTORY, OP_LIVE_INIT, OP_LIVE_UPDATE, STATUS_ERROR, STATUS_INVALID_ARGUMENT, STATUS_OK,
};
use crate::author::Instance;
use crate::book::{check_book_meta, decode_full_book, BookDelta, BookSnapshot};
use crate::model::{codes, resolve_params, BookMetaField, Descriptor, DrawingPackage, PluginError};
use crate::plugin::{Bars, Book, Domain, Indicator};

/// WASM ABI version returned by `cvd_wasm_abi_version`.
pub const WASM_ABI_VERSION: u32 = 1;
/// Maximum single input buffer the module will allocate for the host.
pub const MAX_INPUT_BYTES: usize = 32 << 20;
/// Maximum result the host accepts.
pub const MAX_OUTPUT_BYTES: usize = 32 << 20;
/// Maximum descriptor JSON.
pub const MAX_DESCRIPTOR_BYTES: usize = 256 << 10;
/// Maximum params JSON.
pub const MAX_PARAMS_BYTES: usize = 64 << 10;
/// Maximum module file size.
pub const MAX_MODULE_BYTES: usize = 16 << 20;
/// Maximum linear memory after any call.
pub const MAX_MEMORY_BYTES: u64 = 512 << 20;
/// Maximum initial memory pages declared by a module (16 MiB).
pub const MAX_INITIAL_PAGES: u64 = 256;
/// Maximum declared maximum pages (512 MiB).
pub const MAX_DECLARED_PAGES: u64 = 8192;

/// Required function exports and their `(params, results)` arity (all `i32`).
pub const REQUIRED_FUNCS: &[(&str, usize, usize)] = &[
    ("cvd_wasm_abi_version", 0, 1),
    ("cvd_alloc", 1, 1),
    ("cvd_dealloc", 2, 0),
    ("cvd_describe", 0, 1),
    ("cvd_create", 2, 1),
    ("cvd_invoke", 3, 1),
    ("cvd_destroy", 0, 0),
    ("cvd_result_ptr", 0, 1),
    ("cvd_result_len", 0, 1),
];
/// Optional linker-generated global exports that are tolerated.
pub const OPTIONAL_GLOBALS: &[&str] = &["__data_end", "__heap_base"];

/// Domain session adapter behind [`WasmGlue`]: one created plugin instance
/// plus its domain request semantics. Errors are the exact `PluginError` the
/// module reports; the glue owns statuses, caps and the result slot.
pub trait WasmSession: Sized {
    /// Domain admission of the descriptor at `cvd_describe`.
    /// Descriptor/domain agreement, enforced by both `describe` and `create`.
    fn descriptor_ok(d: &Descriptor) -> bool;
    fn create(params: &[u8]) -> Result<Self, PluginError>;
    /// Ops handled by this session; anything else is `STATUS_INVALID_ARGUMENT`.
    fn accepts(&self, op: u32) -> bool;
    /// Run one accepted op, returning the serialised result.
    fn invoke(&mut self, op: u32, input: &[u8]) -> Result<Vec<u8>, PluginError>;
}

/// Bar session. `OP_HISTORY`
/// always runs on a FRESH `Instance` built from the stored create-params and
/// dropped after the call; `OP_LIVE_*` run on the one persistent live
/// instance, which a History request never touches.
pub struct BarSession<P: Indicator<Domain = Bars>> {
    live: Instance<P>,
    params: Vec<u8>,
}

impl<P: Indicator<Domain = Bars>> WasmSession for BarSession<P> {
    fn descriptor_ok(d: &Descriptor) -> bool {
        !d.is_book()
    }
    fn create(params: &[u8]) -> Result<Self, PluginError> {
        Ok(Self { live: Instance::<P>::create(params)?, params: params.to_vec() })
    }
    fn accepts(&self, op: u32) -> bool {
        matches!(op, OP_HISTORY | OP_LIVE_INIT | OP_LIVE_UPDATE)
    }
    fn invoke(&mut self, op: u32, input: &[u8]) -> Result<Vec<u8>, PluginError> {
        let r = if op == OP_HISTORY {
            // Stateless: fresh instance per request, live instance untouched.
            Instance::<P>::create(&self.params).and_then(|mut fresh| fresh.invoke(op, input))
        } else {
            self.live.invoke(op, input)
        };
        r.and_then(|o| {
            serde_json::to_vec(&o).map_err(|_| PluginError::new(codes::INVALID_OUTPUT, "output serialisation failed"))
        })
    }
}

/// Book session: one plugin instance persisting across `OP_BOOK` snapshots.
/// With `context.book_delta` it also keeps the last accepted book as the basis
/// for `OP_BOOK_UPDATE`; every failed call drops it. Without the opt-in no book
/// is retained and `OP_BOOK_UPDATE` is an unknown operation, as in older modules.
pub struct BookSession<P: Indicator<Domain = Book>> {
    inst: P,
    /// `context.book_delta` and `context.book`, read once at create.
    book_delta: bool,
    book_meta: Vec<BookMetaField>,
    basis: Option<BookSnapshot>,
}

impl<P: Indicator<Domain = Book>> WasmSession for BookSession<P> {
    fn descriptor_ok(d: &Descriptor) -> bool {
        d.is_book()
    }
    fn create(params: &[u8]) -> Result<Self, PluginError> {
        let d = P::descriptor();
        d.validate()?;
        let inst = P::new(&resolve_params(&d, params)?)?;
        Ok(Self { inst, book_delta: d.context.book_delta, book_meta: d.context.book, basis: None })
    }
    fn accepts(&self, op: u32) -> bool {
        op == OP_BOOK || (op == OP_BOOK_UPDATE && self.book_delta)
    }
    fn invoke(&mut self, op: u32, input: &[u8]) -> Result<Vec<u8>, PluginError> {
        // Taken up front so every early return leaves no basis behind.
        let basis = self.basis.take();
        let (book, out) = if op == OP_BOOK_UPDATE {
            let prev = basis.ok_or_else(|| PluginError::invalid_input("book update without an accepted full book"))?;
            let delta = serde_json::from_slice::<BookDelta>(input)
                .map_err(|_| PluginError::invalid_input("malformed book delta body"))?;
            let book = delta.apply(&prev)?;
            check_book_meta(&self.book_meta, &book)?;
            let out = self.inst.book_update(&book, &delta)?;
            (book, out)
        } else {
            let book = decode_full_book(input)?;
            book.check()?;
            check_book_meta(&self.book_meta, &book)?;
            let out = self.inst.compute(&book)?;
            (book, out)
        };
        out.validate(&book)?;
        let json =
            serde_json::to_vec(&out).map_err(|_| PluginError::new(codes::INVALID_OUTPUT, "serialisation failed"))?;
        if self.book_delta {
            self.basis = Some(book);
        }
        Ok(json)
    }
}

type SessionOf<P> = <<P as Indicator>::Domain as Domain>::Session<P>;

/// Per-module-instantiation glue for any [`Indicator`]: at most one session plus
/// the plugin-owned result slot.
pub struct WasmGlue<P: Indicator> {
    inst: Option<SessionOf<P>>,
    result: Vec<u8>,
}

impl<P: Indicator> Default for WasmGlue<P> {
    fn default() -> Self {
        Self::new()
    }
}

fn err_json(e: &PluginError) -> Vec<u8> {
    serde_json::to_vec(e).unwrap_or_default()
}

impl<P: Indicator> WasmGlue<P> {
    pub const fn new() -> Self {
        Self { inst: None, result: Vec::new() }
    }

    pub fn result(&self) -> &[u8] {
        &self.result
    }

    pub fn describe(&mut self) -> i32 {
        let d = P::descriptor();
        match serde_json::to_vec(&d) {
            Ok(v) if v.len() <= MAX_DESCRIPTOR_BYTES && SessionOf::<P>::descriptor_ok(&d) => {
                self.result = v;
                STATUS_OK
            }
            _ => {
                self.result = err_json(&PluginError::new(codes::INCOMPATIBLE, "descriptor serialisation failed"));
                STATUS_ERROR
            }
        }
    }

    pub fn create(&mut self, params: &[u8]) -> i32 {
        self.result.clear();
        if self.inst.is_some() || params.len() > MAX_PARAMS_BYTES {
            return STATUS_INVALID_ARGUMENT;
        }
        // Same descriptor/domain admission as `describe`, before any constructor.
        if !SessionOf::<P>::descriptor_ok(&P::descriptor()) {
            self.result = err_json(&PluginError::new(codes::INCOMPATIBLE, "descriptor does not match domain"));
            return STATUS_ERROR;
        }
        match SessionOf::<P>::create(params) {
            Ok(s) => {
                self.inst = Some(s);
                STATUS_OK
            }
            Err(e) => {
                self.result = err_json(&e);
                STATUS_ERROR
            }
        }
    }

    pub fn invoke(&mut self, op: u32, input: &[u8]) -> i32 {
        self.result.clear();
        let Some(s) = self.inst.as_mut() else { return STATUS_INVALID_ARGUMENT };
        if !s.accepts(op) || input.len() > MAX_INPUT_BYTES {
            return STATUS_INVALID_ARGUMENT;
        }
        match s.invoke(op, input) {
            Ok(v) => {
                self.result = v;
                STATUS_OK
            }
            Err(e) => {
                self.result = err_json(&e);
                STATUS_ERROR
            }
        }
    }

    pub fn destroy(&mut self) {
        self.inst = None;
        self.result.clear();
    }
}

/// Glue for a declarative drawing package: it is described and created at import
/// and never computes, so every invoke is refused.
pub struct DrawingGlue {
    package: fn() -> DrawingPackage,
    created: bool,
    result: Vec<u8>,
}

impl DrawingGlue {
    pub const fn new(package: fn() -> DrawingPackage) -> Self {
        Self { package, created: false, result: Vec::new() }
    }

    pub fn result(&self) -> &[u8] {
        &self.result
    }

    pub fn describe(&mut self) -> i32 {
        let described = self.admitted().and_then(|p| match serde_json::to_vec(&p) {
            Ok(v) if v.len() <= MAX_DESCRIPTOR_BYTES => Ok(v),
            _ => Err(PluginError::new(codes::INCOMPATIBLE, "drawing package serialisation failed")),
        });
        self.finish(described)
    }

    /// Drawing packages take no params: only an empty JSON object is accepted.
    pub fn create(&mut self, params: &[u8]) -> i32 {
        self.result.clear();
        if self.created || params.len() > MAX_PARAMS_BYTES {
            return STATUS_INVALID_ARGUMENT;
        }
        let created = self.admitted().and_then(|_| {
            match serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(params) {
                Ok(p) if p.is_empty() => Ok(Vec::new()),
                _ => Err(PluginError::invalid_input("drawing packages take no params")),
            }
        });
        self.created = created.is_ok();
        self.finish(created)
    }

    pub fn invoke(&mut self, _op: u32, _input: &[u8]) -> i32 {
        self.result.clear();
        STATUS_INVALID_ARGUMENT
    }

    pub fn destroy(&mut self) {
        self.created = false;
        self.result.clear();
    }

    /// The validated package, required by both `describe` and `create`.
    fn admitted(&self) -> Result<DrawingPackage, PluginError> {
        let package = (self.package)();
        package.validate()?;
        Ok(package)
    }

    fn finish(&mut self, outcome: Result<Vec<u8>, PluginError>) -> i32 {
        match outcome {
            Ok(v) => {
                self.result = v;
                STATUS_OK
            }
            Err(e) => {
                self.result = err_json(&e);
                STATUS_ERROR
            }
        }
    }
}

/// Raw allocation helpers used by the exported `cvd_alloc`/`cvd_dealloc`.
pub mod raw {
    use std::alloc::{alloc, dealloc, Layout};

    /// Returns 0 for `len == 0`, oversize or allocation failure.
    pub fn alloc_bytes(len: usize) -> usize {
        if len == 0 || len > super::MAX_INPUT_BYTES {
            return 0;
        }
        match Layout::from_size_align(len, 1) {
            // SAFETY: non-zero size layout.
            Ok(l) => unsafe { alloc(l) as usize },
            Err(_) => 0,
        }
    }

    /// # Safety
    /// `ptr/len` must come from a previous successful [`alloc_bytes`] call.
    pub unsafe fn dealloc_bytes(ptr: usize, len: usize) {
        if ptr == 0 || len == 0 || len > super::MAX_INPUT_BYTES {
            return;
        }
        if let Ok(l) = Layout::from_size_align(len, 1) {
            dealloc(ptr as *mut u8, l);
        }
    }

    /// # Safety
    /// `ptr/len` must describe readable module memory (host contract).
    pub unsafe fn input<'a>(ptr: usize, len: usize) -> Option<&'a [u8]> {
        if len == 0 {
            Some(&[])
        } else if ptr == 0 {
            None
        } else {
            Some(std::slice::from_raw_parts(ptr as *const u8, len))
        }
    }
}

/// Emits the `cvd-wasm` v1 exports for a [`Indicator`] of any domain. Internal:
/// use [`crate::export_indicator!`] or [`crate::export_drawing_tools!`].
#[doc(hidden)]
#[macro_export]
macro_rules! __export_wasm {
    ($ty:ty) => {
        $crate::__export_wasm!(@glue $crate::wasm::WasmGlue<$ty>, $crate::wasm::WasmGlue::new());
    };
    (@glue $glue:ty, $new:expr) => {
        #[doc(hidden)]
        mod __cvd_wasm_exports {
            use super::*;
            use $crate::wasm::{raw, WASM_ABI_VERSION};
            static GLUE: ::std::sync::Mutex<$glue> = ::std::sync::Mutex::new($new);
            fn glue() -> ::std::sync::MutexGuard<'static, $glue> {
                GLUE.lock().unwrap_or_else(|p| p.into_inner())
            }
            #[no_mangle]
            pub extern "C" fn cvd_wasm_abi_version() -> u32 {
                WASM_ABI_VERSION
            }
            #[no_mangle]
            pub extern "C" fn cvd_alloc(len: usize) -> usize {
                raw::alloc_bytes(len)
            }
            #[no_mangle]
            pub unsafe extern "C" fn cvd_dealloc(ptr: usize, len: usize) {
                raw::dealloc_bytes(ptr, len)
            }
            #[no_mangle]
            pub extern "C" fn cvd_describe() -> i32 {
                glue().describe()
            }
            #[no_mangle]
            pub unsafe extern "C" fn cvd_create(ptr: usize, len: usize) -> i32 {
                match raw::input(ptr, len) {
                    Some(p) => glue().create(p),
                    None => $crate::abi::STATUS_INVALID_ARGUMENT,
                }
            }
            #[no_mangle]
            pub unsafe extern "C" fn cvd_invoke(op: u32, ptr: usize, len: usize) -> i32 {
                match raw::input(ptr, len) {
                    Some(p) => glue().invoke(op, p),
                    None => $crate::abi::STATUS_INVALID_ARGUMENT,
                }
            }
            #[no_mangle]
            pub extern "C" fn cvd_destroy() {
                glue().destroy()
            }
            #[no_mangle]
            pub extern "C" fn cvd_result_ptr() -> usize {
                glue().result().as_ptr() as usize
            }
            #[no_mangle]
            pub extern "C" fn cvd_result_len() -> usize {
                glue().result().len()
            }
        }
    };
}

/// Exports a declarative drawing package from a `fn() -> DrawingPackage`.
/// The `extern "C"` exports are only emitted on `target_arch = "wasm32"`.
#[macro_export]
macro_rules! export_drawing_tools {
    ($package:path) => {
        const _: fn() -> $crate::model::DrawingPackage = $package;
        #[cfg(target_arch = "wasm32")]
        $crate::__export_wasm!(@glue $crate::wasm::DrawingGlue, $crate::wasm::DrawingGlue::new($package));
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DrawingKind, DrawingTool};

    fn package() -> DrawingPackage {
        DrawingPackage {
            id: "demo".into(),
            name: "Demo".into(),
            version: "1.0.0".into(),
            abi: WASM_ABI_VERSION,
            tools: vec![DrawingTool {
                id: "level".into(),
                name: "Level".into(),
                anchors: vec!["price".into()],
                kind: DrawingKind::Horizontal,
                color: "#112233".into(),
                width: 1,
            }],
        }
    }

    fn without_tools() -> DrawingPackage {
        DrawingPackage { tools: Vec::new(), ..package() }
    }

    #[test]
    fn drawing_package_is_described_and_created_once_until_destroyed() {
        let mut glue = DrawingGlue::new(package);
        assert_eq!(glue.describe(), STATUS_OK);
        assert_eq!(serde_json::from_slice::<DrawingPackage>(glue.result()).unwrap(), package());

        assert_eq!(glue.create(b"{}"), STATUS_OK);
        assert!(glue.result().is_empty());
        assert_eq!(glue.create(b"{}"), STATUS_INVALID_ARGUMENT);

        glue.destroy();
        assert_eq!(glue.create(b"{}"), STATUS_OK);
    }

    #[test]
    fn drawing_package_accepts_only_empty_params() {
        let mut glue = DrawingGlue::new(package);
        for params in [&b""[..], b"null", b"[]", b"{\"width\":2}"] {
            assert_eq!(glue.create(params), STATUS_ERROR);
            assert!(!glue.result().is_empty());
        }
        assert_eq!(glue.create(&vec![b' '; MAX_PARAMS_BYTES + 1]), STATUS_INVALID_ARGUMENT);
        // A refused create leaves no instance behind.
        assert_eq!(glue.create(b"{}"), STATUS_OK);
    }

    #[test]
    fn drawing_package_refuses_every_invoke() {
        let mut glue = DrawingGlue::new(package);
        for created in [false, true] {
            if created {
                assert_eq!(glue.create(b"{}"), STATUS_OK);
            }
            for op in [0, OP_HISTORY, OP_LIVE_INIT, OP_LIVE_UPDATE, OP_BOOK, OP_BOOK_UPDATE] {
                assert_eq!(glue.describe(), STATUS_OK);
                assert_eq!(glue.invoke(op, b"{}"), STATUS_INVALID_ARGUMENT);
                assert!(glue.result().is_empty());
            }
        }
    }

    #[test]
    fn invalid_drawing_package_is_neither_described_nor_created() {
        let mut glue = DrawingGlue::new(without_tools);
        let expected = err_json(&without_tools().validate().unwrap_err());
        assert_eq!(glue.describe(), STATUS_ERROR);
        assert_eq!(glue.result(), expected);
        assert_eq!(glue.create(b"{}"), STATUS_ERROR);
        assert_eq!(glue.result(), expected);
    }
}
