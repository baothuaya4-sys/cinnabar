//! iOS app entry; elsewhere this program does nothing, so desktop builds still compile it.

// Compiled on the host only so its tests run; only the iOS app calls into it.
#[cfg(any(target_os = "ios", test))]
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
mod assets_import;
#[cfg(target_os = "ios")]
mod ios;

// Keep live heap accounting available to the cooperative in-app shader compiler.
#[cfg(target_os = "ios")]
#[global_allocator]
static ALLOCATOR: shaderpack::worker::BudgetAllocator<std::alloc::System> =
    shaderpack::worker::BudgetAllocator(std::alloc::System);

fn main() {
    #[cfg(target_os = "ios")]
    ios::main();
}
