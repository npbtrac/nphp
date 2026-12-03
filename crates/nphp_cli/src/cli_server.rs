//! `nphp -S`: PHP's built-in web server.

use std::process::ExitCode;

use nphp_vm::VmSetting;

pub fn run_cli_server(
    _server_address: &[u8],
    _document_root: Option<&[u8]>,
    _router_path: Option<&[u8]>,
    _vm_setting: VmSetting,
) -> ExitCode {
    ExitCode::from(1)
}
