//! The kernel bundle's part in psboot.
mod kernel;

use psboot::Plugin;

/// psboot's built-in plugins and the kernel bundle's, which is first: the others' prepare sees the kernel that boots.
pub fn builtin() -> Vec<&'static dyn Plugin> {
    let kernel: &'static dyn Plugin = &kernel::KERNEL;
    // psboot's own, until it has none.
    let others = psboot::builtin().into_iter().filter(|p| p.name() != kernel.name());
    std::iter::once(kernel).chain(others).collect()
}

#[cfg(test)]
mod tests {
    use psboot::Plugin as _;

    #[test]
    fn one_bundle_plugin_and_it_is_first() {
        let names: Vec<_> = super::builtin().iter().map(|p| p.name()).collect();
        assert_eq!(names[0], super::kernel::KERNEL.name());
        assert_eq!(names.iter().filter(|n| **n == names[0]).count(), 1);
        assert!(names.len() > 1);
    }
}
