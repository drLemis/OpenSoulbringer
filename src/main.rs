use opensoulbringer::diagnostics::{DiagnosticContext, install_panic_hook, report_process_failure};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let context = DiagnosticContext::from_args("engine", &args);
    install_panic_hook(context.clone());
    let code = opensoulbringer::run(args);
    if code != 0 {
        report_process_failure(&context, code);
    }
    std::process::exit(code);
}
