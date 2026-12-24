//! The extensions `get_loaded_extensions` and the like say nphp has
//! (`loaded_extensions.txt`).

use nphp_extension::{Extension, LoadedExtension};

/// In PHP's order.
pub static LOADED_EXTENSIONS: &[LoadedExtension] =
    include!(concat!(env!("OUT_DIR"), "/loaded_extensions.rs"));

/// The names of the functions of an extension, in its order.
#[allow(dead_code)]
const fn list_function_names<Extended: Extension, const NAME_COUNT: usize>()
-> [&'static str; NAME_COUNT] {
    let mut function_names = [""; NAME_COUNT];
    let mut name_index = 0;
    while name_index < NAME_COUNT {
        function_names[name_index] = Extended::FUNCTION_ITEMS[name_index].function_name;
        name_index += 1;
    }
    function_names
}
