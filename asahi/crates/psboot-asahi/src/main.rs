//! The Macs' psboot: psboot as it is, with the kernel bundle.
#[global_allocator]
static HEAP: psboot_rt::Heap = psboot_rt::Heap;

fn main() {
    psboot::screen();
    psboot::autoload();
    psboot::run("psboot", bundle_boot::builtin())
}
