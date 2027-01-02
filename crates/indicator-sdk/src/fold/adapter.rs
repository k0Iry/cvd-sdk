//! Author-facing fold trait and the WASM glue that serves [`OP_FOLD`].
//!
//! Every other operation is delegated unchanged to [`WasmGlue`].

use super::{decode_request, encode_result, MAX_FOLD_INPUT};
use crate::abi::{OP_FOLD, STATUS_ERROR, STATUS_INVALID_ARGUMENT, STATUS_OK};
use crate::wasm::WasmGlue;
use crate::{resolve_params, Bars, Indicator, InputBar, Output, PluginError, Scope, SeriesSet};

/// The only fold contract a descriptor may opt into.
const FOLD_CONTRACT: &str = "lines-v1";

/// A bar indicator that can extend a closed prefix from a compact state.
///
/// `state` is `None` for a chunk starting at the anchor; otherwise it is exactly
/// the bytes returned for the sealed prefix. The returned series cover
/// only `bars`. The state schema belongs to the module and is opaque to the host,
/// so implementations must reject bytes they do not recognise.
///
/// `bars` may be the one forming bar after that prefix, and the same `state` may
/// be passed again with a replacement of it (see [`crate::fold`]).
/// Implementations must not infer finality from the invocation, the bar times or
/// the number of bars.
pub trait Fold: Indicator<Domain = Bars> {
    fn fold(&self, scope: &Scope, bars: &[InputBar], state: Option<&[u8]>)
        -> Result<(SeriesSet, Vec<u8>), PluginError>;
}

/// [`WasmGlue`] plus the fold operation.
///
/// Only the raw creation parameters are retained for folding. Each fold builds a
/// fresh indicator, so nothing computed by one call can reach another.
pub struct FoldGlue<T: Fold> {
    inner: WasmGlue<T>,
    /// Raw parameters of the live session, if any.
    params: Option<Vec<u8>>,
    /// Result slot of the latest call when that call was a fold.
    folded: Option<Vec<u8>>,
}

impl<T: Fold> Default for FoldGlue<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Fold> FoldGlue<T> {
    pub const fn new() -> Self {
        Self { inner: WasmGlue::new(), params: None, folded: None }
    }

    pub fn result(&self) -> &[u8] {
        match &self.folded {
            Some(v) => v,
            None => self.inner.result(),
        }
    }

    pub fn describe(&mut self) -> i32 {
        self.folded = None;
        self.inner.describe()
    }

    pub fn create(&mut self, params: &[u8]) -> i32 {
        self.folded = None;
        let status = self.inner.create(params);
        // A rejected create leaves any live session, and its parameters, in place.
        if status == STATUS_OK {
            self.params = Some(params.to_vec());
        }
        status
    }

    pub fn invoke(&mut self, op: u32, input: &[u8]) -> i32 {
        if op != OP_FOLD {
            self.folded = None;
            return self.inner.invoke(op, input);
        }
        // An empty fold slot also hides the result of any earlier operation.
        self.folded = Some(Vec::new());
        let Some(raw) = self.params.as_deref() else { return STATUS_INVALID_ARGUMENT };
        if input.len() > MAX_FOLD_INPUT {
            return STATUS_INVALID_ARGUMENT;
        }
        match run_fold::<T>(raw, input) {
            Ok(v) => {
                self.folded = Some(v);
                STATUS_OK
            }
            Err(e) => {
                self.folded = Some(serde_json::to_vec(&e).unwrap_or_default());
                STATUS_ERROR
            }
        }
    }

    pub fn destroy(&mut self) {
        self.folded = None;
        self.params = None;
        self.inner.destroy();
    }
}

fn run_fold<T: Fold>(raw: &[u8], input: &[u8]) -> Result<Vec<u8>, PluginError> {
    let d = T::descriptor();
    d.validate()?;
    if d.context.fold.as_deref() != Some(FOLD_CONTRACT) {
        return Err(PluginError::invalid_input("descriptor does not opt into fold"));
    }
    let params = resolve_params(&d, raw)?;
    let req = decode_request(input)?;
    if d.history_anchor(&params) != Some(req.anchor) {
        return Err(PluginError::invalid_input("fold anchor does not match parameters"));
    }

    let indicator = T::new(&params)?;
    let (series, state) = indicator.fold(&req.scope, &req.bars, req.state.as_deref())?;

    let times: Vec<i64> = req.bars.iter().map(|b| b.time).collect();
    let output = Output { times: times.clone(), series };
    output.validate(&d, Some(&times))?;
    encode_result(output, state)
}

/// Export a [`Fold`] indicator through the standard WASM entry points.
///
/// Use in place of `export_indicator!`; the set of WASM exports is the same.
/// Exporting a [`Fold`] type with `export_indicator!` by mistake still compiles,
/// but leaves `OP_FOLD` unserved even if the descriptor declares it.
///
/// The macro expands to nothing on other targets, so the [`Fold`] bound is only
/// checked when building for `wasm32`.
#[macro_export]
macro_rules! export_fold {
    ($ty:ty) => {
        #[cfg(target_arch = "wasm32")]
        $crate::__export_wasm!(@glue $crate::fold::FoldGlue<$ty>, $crate::fold::FoldGlue::new());
    };
}
