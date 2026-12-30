//! uboot-shim for a PC: where its PCI devices are.
#![no_std]

uboot_shim::shim!(|_| uboot_shim::Platform { far: uboot_shim::pci::far(), ..Default::default() });
