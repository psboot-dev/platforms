//! What uboot-shim leaves in RESV; what psboot-stub reads of it is psboot-shim's. In RESV: page tables, GDT, saved e820, the platform's own,
//! stack.
pub use psboot_shim::{MAPSAVE, MAPSAVE_MAGIC, RESV, RESV_SIZE, STARTED, STARTED_MAGIC};

/// PML5, PML4, 2 PDPTs, 66 PDs and more PDPTs.
pub const PT_SIZE: u64 = 0x46000;
/// The GDT's descriptor, then the GDT at +0x10.
pub const GDT_DESC: u64 = RESV + PT_SIZE;
