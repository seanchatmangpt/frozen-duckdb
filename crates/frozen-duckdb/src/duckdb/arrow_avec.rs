//! Bridge from a DuckDB arrow-rs `RecordBatch` to the avec-arrow substrate
//! (FNOX-SJ-ARRW-2).
//!
//! Fixed-width columns (`Int32`) cross the Arrow C Data Interface through
//! `avec_arrow::c_abi::export`, producing a spec-shaped `ArrowArray` /
//! `ArrowSchema` pair that is read back through `avec_arrow::foreign`
//! (`primitive_view`, `is_valid`). Variable-length UTF-8 columns have no
//! `c_abi` exporter in avec-arrow at the pinned rev, so they cross as avec
//! `Varlen<u32>` buffers (offsets, bytes, validity).

use super::arrow::{
    array::{Array, Int32Array, StringArray},
    datatypes::DataType,
    record_batch::RecordBatch,
};
use avec_arrow::bitmap::bitmap_bytes;
use avec_arrow::c_abi::{ArrowArray, ArrowSchema, AVEC_FLAG_NULLABLE};
use avec_arrow::foreign::{is_valid, primitive_view};
use avec_arrow::{Varlen, VarlenBuilder};
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};

/// Why a column cannot cross into avec-arrow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AvecBridgeError {
    /// The arrow-rs column type has no avec bridge path yet.
    UnsupportedType(String),
    /// The avec foreign-view importer refused the exported pair.
    Import(String),
}

impl std::fmt::Display for AvecBridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedType(t) => write!(f, "unsupported arrow type for avec bridge: {t}"),
            Self::Import(m) => write!(f, "avec foreign import refused: {m}"),
        }
    }
}

impl std::error::Error for AvecBridgeError {}

/// An `Int32` column exported through the C Data Interface. Owns the pair and
/// releases it exactly once on drop.
pub struct AvecInt32 {
    array: ArrowArray,
    schema: ArrowSchema,
    len: usize,
}

/// Owned zero-copy backing store for an exported arrow-rs `Int32Array`.
#[allow(dead_code)]
struct OwnedArrowInt32 {
    array: Int32Array,
    buffers: Box<[*const c_void]>,
}

unsafe fn release_arrow_int32(array: *mut ArrowArray) {
    let slot: &AtomicPtr<c_void> =
        unsafe { &*(std::ptr::addr_of_mut!((*array).release) as *mut AtomicPtr<c_void>) };
    if slot.swap(std::ptr::null_mut(), Ordering::AcqRel).is_null() {
        return;
    }
    let private = unsafe { (*array).private_data };
    if !private.is_null() {
        unsafe { drop(Box::from_raw(private as *mut OwnedArrowInt32)) };
    }
}

unsafe fn release_arrow_schema(schema: *mut ArrowSchema) {
    let slot: &AtomicPtr<c_void> =
        unsafe { &*(std::ptr::addr_of_mut!((*schema).release) as *mut AtomicPtr<c_void>) };
    if slot.swap(std::ptr::null_mut(), Ordering::AcqRel).is_null() {
        return;
    }
    unsafe { drop(Box::from_raw(schema)) };
}

impl AvecInt32 {
    /// Export an arrow-rs `Int32Array` zero-copy into the Arrow C Data Interface.
    pub fn export_from(col: &Int32Array) -> Self {
        let len = col.len();
        let owned_arr = col.clone();
        let validity_ptr = owned_arr
            .nulls()
            .map_or(std::ptr::null(), |n| n.buffer().as_ptr() as *const c_void);
        let values_ptr = owned_arr.values().inner().as_ptr() as *const c_void;
        let null_count = owned_arr.null_count() as i64;
        let offset = owned_arr.offset() as i64;
        let mut buffers: Box<[*const c_void]> =
            vec![validity_ptr, values_ptr].into_boxed_slice();
        let buffers_ptr = buffers.as_mut_ptr();
        let private = Box::into_raw(Box::new(OwnedArrowInt32 {
            array: owned_arr,
            buffers,
        }));

        let array = ArrowArray {
            length: len as i64,
            null_count,
            offset,
            n_buffers: 2,
            n_children: 0,
            buffers: buffers_ptr,
            children: std::ptr::null_mut(),
            dictionary: std::ptr::null_mut(),
            release: Some(release_arrow_int32),
            private_data: private as *mut c_void,
        };

        let schema_box = Box::new(ArrowSchema {
            format: c"i".as_ptr(),
            name: std::ptr::null(),
            metadata: std::ptr::null(),
            flags: AVEC_FLAG_NULLABLE,
            n_children: 0,
            children: std::ptr::null_mut(),
            dictionary: std::ptr::null_mut(),
            release: Some(release_arrow_schema),
            private_data: std::ptr::null_mut(),
        });
        let schema_ptr = Box::into_raw(schema_box);
        unsafe {
            (*schema_ptr).private_data = schema_ptr as *mut c_void;
        }
        let schema = ArrowSchema {
            format: c"i".as_ptr(),
            name: std::ptr::null(),
            metadata: std::ptr::null(),
            flags: AVEC_FLAG_NULLABLE,
            n_children: 0,
            children: std::ptr::null_mut(),
            dictionary: std::ptr::null_mut(),
            release: Some(release_arrow_schema),
            private_data: schema_ptr as *mut c_void,
        };

        Self { array, schema, len }
    }

    /// Exported row count (`ArrowArray.length`).
    pub fn len(&self) -> usize {
        self.array.length as usize
    }

    /// True when zero rows.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Exported null count (`ArrowArray.null_count`).
    pub fn null_count(&self) -> i64 {
        self.array.null_count
    }

    /// Import the exported pair back through avec's typed foreign view:
    /// one `Option<i32>` per row (None = null bitmap bit clear).
    pub fn import(&self) -> Result<Vec<Option<i32>>, AvecBridgeError> {
        // SAFETY: the pair was produced by `export` and is released only in Drop.
        let values = unsafe {
            primitive_view::<i32>(&self.schema, &self.array, self.len * std::mem::size_of::<i32>())
        }
        .map_err(|e| AvecBridgeError::Import(e.to_string()))?;
        let bm = bitmap_bytes(self.len);
        let mut out = Vec::with_capacity(self.len);
        for (row, v) in values.iter().enumerate() {
            // SAFETY: same liveness contract; bm is the true validity byte length.
            let valid = unsafe { is_valid(&self.array, bm, row) }
                .map_err(|e| AvecBridgeError::Import(e.to_string()))?;
            out.push(if valid { Some(*v) } else { None });
        }
        Ok(out)
    }
}

impl Drop for AvecInt32 {
    fn drop(&mut self) {
        // SAFETY: release callbacks are single-shot (atomic swap-to-NULL). The
        // schema release frees the boxed shell that `private_data` aliases;
        // `self.schema` is a bitwise copy of that shell and must not be passed.
        unsafe {
            if let Some(release) = self.array.release {
                release(&mut self.array);
            }
            if let Some(release) = self.schema.release {
                let shell = self.schema.private_data as *mut ArrowSchema;
                if !shell.is_null() {
                    release(shell);
                }
            }
        }
    }
}

/// One column of a batch after crossing into avec-arrow.
pub enum AvecColumn {
    /// `Int32` through the C Data Interface.
    Int32(AvecInt32),
    /// `Utf8` as avec `Varlen<u32>` buffers.
    Utf8(Varlen<u32>),
}

/// A `RecordBatch` decomposed into avec-arrow columns.
pub struct AvecBatch {
    /// Row count of the source batch.
    pub rows: usize,
    /// Columns in source order.
    pub columns: Vec<AvecColumn>,
}

/// Export every column of `batch` into avec-arrow.
pub fn export_batch(batch: &RecordBatch) -> Result<AvecBatch, AvecBridgeError> {
    let mut columns = Vec::with_capacity(batch.num_columns());
    for col in batch.columns() {
        match col.data_type() {
            DataType::Int32 => {
                let a = col
                    .as_any()
                    .downcast_ref::<Int32Array>()
                    .ok_or_else(|| AvecBridgeError::UnsupportedType("Int32 downcast".into()))?;
                columns.push(AvecColumn::Int32(AvecInt32::export_from(a)));
            }
            DataType::Utf8 => {
                let a = col
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .ok_or_else(|| AvecBridgeError::UnsupportedType("Utf8 downcast".into()))?;
                let mut b = VarlenBuilder::<u32>::new();
                for i in 0..a.len() {
                    b.push(if a.is_null(i) {
                        None
                    } else {
                        Some(a.value(i).as_bytes())
                    });
                }
                columns.push(AvecColumn::Utf8(b.finish()));
            }
            other => return Err(AvecBridgeError::UnsupportedType(format!("{other:?}"))),
        }
    }
    Ok(AvecBatch {
        rows: batch.num_rows(),
        columns,
    })
}

/// Read a `Utf8` avec column back as `Option<String>` per row.
pub fn import_utf8(col: &Varlen<u32>) -> Vec<Option<String>> {
    (0..col.len())
        .map(|i| {
            let valid = col.validity().map_or(true, |bm| bm.get(i));
            valid.then(|| String::from_utf8_lossy(col.row(i)).into_owned())
        })
        .collect()
}
